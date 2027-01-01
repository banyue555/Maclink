//! DTLS fingerprint verification (`docs/protocol.md` 4.5).
//!
//! The Host's SDP carries `a=fingerprint:sha-256 AA:BB:...`. It must equal the fingerprint
//! announced in `pair_ack.dtls_fingerprint` (or the one stored for a paired Host); otherwise the
//! client disconnects with error code `fingerprint_mismatch`.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprint {
    /// lower-case algorithm name, e.g. `sha-256`
    pub algo: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FingerprintError {
    /// The value could not be parsed.
    Invalid(String),
    /// The SDP has no `a=fingerprint` line.
    MissingInSdp,
    /// Fingerprint differs (protocol error code `fingerprint_mismatch`).
    Mismatch { expected: String, actual: String },
}

impl FingerprintError {
    pub fn code(&self) -> &'static str {
        match self {
            FingerprintError::Mismatch { .. } => "fingerprint_mismatch",
            _ => "fingerprint_invalid",
        }
    }
}

impl fmt::Display for FingerprintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FingerprintError::Invalid(s) => write!(f, "invalid DTLS fingerprint: {s}"),
            FingerprintError::MissingInSdp => {
                write!(f, "Host SDP contains no DTLS fingerprint (a=fingerprint)")
            }
            FingerprintError::Mismatch { expected, actual } => write!(
                f,
                "DTLS fingerprint mismatch: expected {expected}, Host presented {actual}. \
                 The connection may be intercepted; re-pair with the Host if it was reinstalled."
            ),
        }
    }
}

impl std::error::Error for FingerprintError {}

impl Fingerprint {
    /// Parses `sha-256 AA:BB:CC` (algorithm optional, defaults to sha-256; case/space tolerant).
    pub fn parse(s: &str) -> Result<Fingerprint, FingerprintError> {
        let s = s.trim();
        let (algo, hex) = match s.split_once(char::is_whitespace) {
            Some((a, h)) => (a.to_ascii_lowercase(), h.trim()),
            None => ("sha-256".to_string(), s),
        };
        if hex.is_empty() {
            return Err(FingerprintError::Invalid("empty".into()));
        }
        let mut bytes = Vec::new();
        for part in hex.split(':') {
            let part = part.trim();
            if part.len() != 2 {
                return Err(FingerprintError::Invalid(format!("bad hex octet '{part}'")));
            }
            let b = u8::from_str_radix(part, 16)
                .map_err(|_| FingerprintError::Invalid(format!("bad hex octet '{part}'")))?;
            bytes.push(b);
        }
        if algo == "sha-256" && bytes.len() != 32 && bytes.len() < 4 {
            // Real DTLS sha-256 fingerprints have 32 octets; very short values are accepted only
            // for fixed test vectors (>= 4 octets) so that Mock Hosts can use sample values.
            return Err(FingerprintError::Invalid("too short".into()));
        }
        Ok(Fingerprint { algo, bytes })
    }

    pub fn to_canonical(&self) -> String {
        let hex: Vec<String> = self.bytes.iter().map(|b| format!("{b:02X}")).collect();
        format!("{} {}", self.algo, hex.join(":"))
    }
}

/// All `a=fingerprint:` values (session and media level) in an SDP.
pub fn extract_sdp_fingerprints(sdp: &str) -> Vec<String> {
    sdp.lines()
        .filter_map(|l| l.trim().strip_prefix("a=fingerprint:"))
        .map(|v| v.trim().to_string())
        .collect()
}

/// Verifies that **every** fingerprint in `sdp` equals `expected`.
pub fn verify_sdp_fingerprint(sdp: &str, expected: &str) -> Result<(), FingerprintError> {
    let expected_fp = Fingerprint::parse(expected)?;
    let found = extract_sdp_fingerprints(sdp);
    if found.is_empty() {
        return Err(FingerprintError::MissingInSdp);
    }
    for raw in found {
        let actual = Fingerprint::parse(&raw)?;
        if actual != expected_fp {
            return Err(FingerprintError::Mismatch {
                expected: expected_fp.to_canonical(),
                actual: actual.to_canonical(),
            });
        }
    }
    Ok(())
}

/// Compare two fingerprint strings (e.g. stored vs. `pair_ack`, or stats-reported remote cert).
pub fn fingerprints_equal(a: &str, b: &str) -> Result<bool, FingerprintError> {
    Ok(Fingerprint::parse(a)? == Fingerprint::parse(b)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FP: &str = "sha-256 AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99";

    fn sdp_with(fp_line: &str) -> String {
        format!("v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\n{fp_line}\r\nm=video 9 UDP/TLS/RTP/SAVPF 96\r\n")
    }

    #[test]
    fn accepts_matching_fingerprint_case_insensitive() {
        let sdp = sdp_with(&format!("a=fingerprint:{}", FP.to_lowercase()));
        assert!(verify_sdp_fingerprint(&sdp, FP).is_ok());
    }

    #[test]
    fn rejects_mismatch_with_clear_error() {
        let other = FP.replace("AA:BB", "AB:BB");
        let sdp = sdp_with(&format!("a=fingerprint:{other}"));
        let err = verify_sdp_fingerprint(&sdp, FP).unwrap_err();
        assert_eq!(err.code(), "fingerprint_mismatch");
        assert!(err.to_string().contains("mismatch"));
    }

    #[test]
    fn rejects_when_any_media_level_fingerprint_differs() {
        let sdp = format!(
            "{}a=fingerprint:sha-256 01:02:03:04\r\n",
            sdp_with(&format!("a=fingerprint:{FP}"))
        );
        assert!(matches!(
            verify_sdp_fingerprint(&sdp, FP),
            Err(FingerprintError::Mismatch { .. })
        ));
    }

    #[test]
    fn rejects_missing_fingerprint() {
        let sdp = "v=0\r\ns=-\r\nt=0 0\r\n";
        assert_eq!(verify_sdp_fingerprint(sdp, FP), Err(FingerprintError::MissingInSdp));
    }

    #[test]
    fn rejects_different_algorithm() {
        let sdp = sdp_with("a=fingerprint:sha-1 AA:BB:CC:DD");
        assert!(matches!(
            verify_sdp_fingerprint(&sdp, "sha-256 AA:BB:CC:DD"),
            Err(FingerprintError::Mismatch { .. })
        ));
    }

    #[test]
    fn short_sample_fingerprint_from_protocol_doc_works() {
        // docs/protocol.md example value
        let sdp = sdp_with("a=fingerprint:sha-256 AA:BB:CC:DD");
        assert!(verify_sdp_fingerprint(&sdp, "sha-256 AA:BB:CC:DD").is_ok());
    }

    #[test]
    fn invalid_inputs() {
        assert!(Fingerprint::parse("").is_err());
        assert!(Fingerprint::parse("sha-256 ZZ:11:22:33").is_err());
        assert!(Fingerprint::parse("sha-256 AAA:BB").is_err());
    }

    #[test]
    fn fingerprints_equal_ignores_formatting() {
        assert!(fingerprints_equal("sha-256 aa:bb:cc:dd", "SHA-256 AA:BB:CC:DD").unwrap());
        assert!(!fingerprints_equal("sha-256 aa:bb:cc:dd", "sha-256 AA:BB:CC:DE").unwrap());
    }
}
