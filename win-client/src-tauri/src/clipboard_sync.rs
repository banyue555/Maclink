//! Clipboard sync core (`docs/protocol.md` section 11): hashing, chunking, reassembly and the
//! echo-loop guard. Platform access to the Windows clipboard lives in `clipboard.rs`.

use std::collections::HashMap;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::protocol::CLIPBOARD_CHUNK_BYTES;

pub const MIME_TEXT: &str = "text/plain";
pub const MIME_PNG: &str = "image/png";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardPayload {
    Text(String),
    /// Raw PNG file bytes.
    Png(Vec<u8>),
}

impl ClipboardPayload {
    pub fn mime(&self) -> &'static str {
        match self {
            ClipboardPayload::Text(_) => MIME_TEXT,
            ClipboardPayload::Png(_) => MIME_PNG,
        }
    }
    /// Bytes the SHA-256 is computed over (UTF-8 text, or raw PNG bytes).
    pub fn content_bytes(&self) -> &[u8] {
        match self {
            ClipboardPayload::Text(s) => s.as_bytes(),
            ClipboardPayload::Png(b) => b,
        }
    }
    pub fn hash(&self) -> String {
        sha256_hex(self.content_bytes())
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut s = String::with_capacity(64);
    for b in digest {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Wire message of the `clipboard` DataChannel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardMsg {
    pub t: String,
    pub origin: String,
    pub seq: u64,
    pub hash: String,
    pub mime: String,
    pub encoding: String,
    pub chunk_index: u32,
    pub chunk_count: u32,
    pub data: String,
}

/// Splits `s` into pieces of at most `max` bytes without cutting a UTF-8 character.
fn split_utf8(s: &str, max: usize) -> Vec<&str> {
    if s.is_empty() {
        return vec![""];
    }
    let mut out = Vec::new();
    let mut start = 0;
    while start < s.len() {
        let mut end = (start + max).min(s.len());
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        out.push(&s[start..end]);
        start = end;
    }
    out
}

/// Builds the (possibly chunked) messages for a payload. `seq` is incremented per message.
pub fn build_messages(origin: &str, seq: &mut u64, payload: &ClipboardPayload) -> Vec<ClipboardMsg> {
    build_messages_with_chunk(origin, seq, payload, CLIPBOARD_CHUNK_BYTES)
}

pub fn build_messages_with_chunk(
    origin: &str,
    seq: &mut u64,
    payload: &ClipboardPayload,
    chunk: usize,
) -> Vec<ClipboardMsg> {
    let hash = payload.hash();
    let (encoding, pieces): (&str, Vec<String>) = match payload {
        ClipboardPayload::Text(s) => ("utf8", split_utf8(s, chunk).into_iter().map(String::from).collect()),
        ClipboardPayload::Png(bytes) => {
            let b64 = B64.encode(bytes);
            // base64 is pure ASCII, so any split point is a char boundary.
            let pieces = if b64.is_empty() {
                vec![String::new()]
            } else {
                b64.as_bytes()
                    .chunks(chunk)
                    .map(|c| String::from_utf8(c.to_vec()).expect("base64 is ascii"))
                    .collect()
            };
            ("base64", pieces)
        }
    };
    let count = pieces.len() as u32;
    pieces
        .into_iter()
        .enumerate()
        .map(|(i, data)| {
            *seq += 1;
            ClipboardMsg {
                t: "clipboard".into(),
                origin: origin.into(),
                seq: *seq,
                hash: hash.clone(),
                mime: payload.mime().into(),
                encoding: encoding.into(),
                chunk_index: i as u32,
                chunk_count: count,
                data,
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReassemblyError {
    BadMessage(String),
    HashMismatch { expected: String, actual: String },
}

impl std::fmt::Display for ReassemblyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReassemblyError::BadMessage(m) => write!(f, "bad clipboard message: {m}"),
            ReassemblyError::HashMismatch { expected, actual } => {
                write!(f, "clipboard hash mismatch (expected {expected}, got {actual})")
            }
        }
    }
}

impl std::error::Error for ReassemblyError {}

#[derive(Debug, Default)]
struct Partial {
    mime: String,
    encoding: String,
    count: u32,
    pieces: Vec<Option<String>>,
}

/// Reassembles chunked messages keyed by content hash and verifies the hash.
#[derive(Debug, Default)]
pub struct Reassembler {
    partial: HashMap<String, Partial>,
}

impl Reassembler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one message. Returns the full payload + hash when the last chunk arrived.
    pub fn push(&mut self, m: &ClipboardMsg) -> Result<Option<(String, ClipboardPayload)>, ReassemblyError> {
        if m.t != "clipboard" {
            return Err(ReassemblyError::BadMessage(format!("unexpected t '{}'", m.t)));
        }
        if m.chunk_count == 0 || m.chunk_index >= m.chunk_count {
            return Err(ReassemblyError::BadMessage("chunk index out of range".into()));
        }
        if m.mime != MIME_TEXT && m.mime != MIME_PNG {
            return Err(ReassemblyError::BadMessage(format!("unsupported mime '{}'", m.mime)));
        }
        let entry = self.partial.entry(m.hash.clone()).or_insert_with(|| Partial {
            mime: m.mime.clone(),
            encoding: m.encoding.clone(),
            count: m.chunk_count,
            pieces: vec![None; m.chunk_count as usize],
        });
        if entry.count != m.chunk_count || entry.mime != m.mime || entry.encoding != m.encoding {
            self.partial.remove(&m.hash);
            return Err(ReassemblyError::BadMessage("inconsistent chunk metadata".into()));
        }
        entry.pieces[m.chunk_index as usize] = Some(m.data.clone());
        if entry.pieces.iter().any(|p| p.is_none()) {
            return Ok(None);
        }
        let done = self.partial.remove(&m.hash).expect("present");
        let joined: String = done.pieces.into_iter().map(|p| p.unwrap_or_default()).collect();
        let payload = match done.mime.as_str() {
            MIME_TEXT => {
                if done.encoding != "utf8" {
                    return Err(ReassemblyError::BadMessage("text must use utf8 encoding".into()));
                }
                ClipboardPayload::Text(joined)
            }
            _ => {
                if done.encoding != "base64" {
                    return Err(ReassemblyError::BadMessage("png must use base64 encoding".into()));
                }
                let bytes = B64
                    .decode(joined.as_bytes())
                    .map_err(|e| ReassemblyError::BadMessage(format!("base64: {e}")))?;
                ClipboardPayload::Png(bytes)
            }
        };
        let actual = payload.hash();
        if !actual.eq_ignore_ascii_case(&m.hash) {
            return Err(ReassemblyError::HashMismatch { expected: m.hash.clone(), actual });
        }
        Ok(Some((m.hash.to_ascii_lowercase(), payload)))
    }

    /// Drop incomplete transfers (e.g. when the channel closes).
    pub fn clear(&mut self) {
        self.partial.clear();
    }
}

/// Echo-loop guard.
///
/// * Local change with hash == current hash -> not sent (covers echoes of what we just wrote, and
///   repeated `WM_CLIPBOARDUPDATE` notifications).
/// * Remote content with hash == current hash -> dropped.
/// * Remote content that is written locally records its hash first, so the listener notification
///   caused by that write is suppressed.
#[derive(Debug, Default)]
pub struct LoopGuard {
    current: Option<String>,
}

impl LoopGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// `true` = send this local clipboard content to the Host.
    pub fn on_local_change(&mut self, hash: &str) -> bool {
        if self.current.as_deref() == Some(hash) {
            return false;
        }
        self.current = Some(hash.to_string());
        true
    }

    /// `true` = write this remote content into the local clipboard.
    pub fn on_remote(&mut self, hash: &str) -> bool {
        if self.current.as_deref() == Some(hash) {
            return false;
        }
        self.current = Some(hash.to_string());
        true
    }

    /// Call when the local clipboard was cleared / has unsupported content.
    pub fn forget(&mut self) {
        self.current = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            sha256_hex(b"hello"),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn text_single_chunk_matches_protocol_example() {
        let mut seq = 0;
        let msgs = build_messages("client", &mut seq, &ClipboardPayload::Text("hello".into()));
        assert_eq!(msgs.len(), 1);
        let m = &msgs[0];
        assert_eq!(m.t, "clipboard");
        assert_eq!(m.origin, "client");
        assert_eq!(m.seq, 1);
        assert_eq!(m.mime, "text/plain");
        assert_eq!(m.encoding, "utf8");
        assert_eq!((m.chunk_index, m.chunk_count), (0, 1));
        assert_eq!(m.data, "hello");
        assert_eq!(m.hash, sha256_hex(b"hello"));
        let json = serde_json::to_value(m).unwrap();
        assert_eq!(json["chunk_count"], 1);
    }

    #[test]
    fn large_text_roundtrips_through_chunks_without_splitting_chars() {
        let text: String = "héllo wörld 你好🙂 ".repeat(5_000);
        let payload = ClipboardPayload::Text(text);
        let mut seq = 0;
        let msgs = build_messages_with_chunk("client", &mut seq, &payload, 1000);
        assert!(msgs.len() > 10);
        assert!(msgs.iter().all(|m| m.data.len() <= 1000));
        let mut r = Reassembler::new();
        let mut out = None;
        // deliver out of order
        for m in msgs.iter().rev() {
            out = r.push(m).unwrap().or(out);
        }
        let (hash, got) = out.expect("complete");
        assert_eq!(got, payload);
        assert_eq!(hash, payload.hash());
    }

    #[test]
    fn png_roundtrips_as_base64() {
        let png: Vec<u8> = (0..200_000u32).map(|i| (i * 31 % 251) as u8).collect();
        let payload = ClipboardPayload::Png(png);
        let mut seq = 10;
        let msgs = build_messages("host", &mut seq, &payload);
        assert!(msgs.len() > 1);
        assert_eq!(msgs[0].encoding, "base64");
        assert_eq!(msgs[0].mime, "image/png");
        assert_eq!(msgs[0].origin, "host");
        assert_eq!(msgs[0].seq, 11);
        let mut r = Reassembler::new();
        let mut out = None;
        for m in &msgs {
            out = r.push(m).unwrap().or(out);
        }
        assert_eq!(out.unwrap().1, payload);
    }

    #[test]
    fn corrupted_content_is_rejected() {
        let payload = ClipboardPayload::Text("secret".into());
        let mut seq = 0;
        let mut msgs = build_messages("host", &mut seq, &payload);
        msgs[0].data = "tampered".into();
        let mut r = Reassembler::new();
        assert!(matches!(r.push(&msgs[0]), Err(ReassemblyError::HashMismatch { .. })));
    }

    #[test]
    fn bad_metadata_rejected() {
        let mut r = Reassembler::new();
        let mut seq = 0;
        let mut m = build_messages("host", &mut seq, &ClipboardPayload::Text("x".into())).remove(0);
        m.chunk_index = 1;
        assert!(r.push(&m).is_err());
        m.chunk_index = 0;
        m.mime = "application/x-evil".into();
        assert!(r.push(&m).is_err());
    }

    #[test]
    fn loop_guard_prevents_echo_after_local_send() {
        let mut g = LoopGuard::new();
        let h = sha256_hex(b"copied on windows");
        assert!(g.on_local_change(&h), "first local copy is sent");
        // Host echoes the same content back (origin=host, same hash) -> dropped.
        assert!(!g.on_remote(&h));
        // Spurious duplicate WM_CLIPBOARDUPDATE -> not re-sent.
        assert!(!g.on_local_change(&h));
    }

    #[test]
    fn loop_guard_suppresses_listener_after_remote_write() {
        let mut g = LoopGuard::new();
        let h = sha256_hex(b"copied on mac");
        assert!(g.on_remote(&h), "new remote content is written");
        // our own write triggers the clipboard listener with the same hash -> not sent back
        assert!(!g.on_local_change(&h));
        // a genuinely new local copy is sent again
        let h2 = sha256_hex(b"new local text");
        assert!(g.on_local_change(&h2));
        // and copying the old content again later is a real change, so it is sent
        assert!(g.on_local_change(&h));
    }

    #[test]
    fn full_loop_simulation_terminates() {
        // Client copies text -> sends -> host echoes -> client ignores -> no further traffic.
        let mut g = LoopGuard::new();
        let payload = ClipboardPayload::Text("ping-pong".into());
        let mut sent = 0;
        if g.on_local_change(&payload.hash()) {
            sent += 1;
        }
        // echo arrives
        if g.on_remote(&payload.hash()) {
            // would write; the write would trigger the listener
            if g.on_local_change(&payload.hash()) {
                sent += 1;
            }
        }
        assert_eq!(sent, 1);
    }
}
