//! Constants and small helpers that mirror `docs/protocol.md` (proto = 1).

use serde::Serialize;

pub const PROTO_VERSION: u8 = 1;
pub const DEFAULT_PORT: u16 = 47820;
pub const SIGNAL_PATH: &str = "/maclink/v1/signal";
pub const MDNS_SERVICE_TYPE: &str = "_maclink._tcp.local.";

/// Section 12 timeouts (ms).
pub const MDNS_DISCOVERY_TIMEOUT_MS: u64 = 3_000;
pub const WS_CONNECT_TIMEOUT_MS: u64 = 5_000;
pub const SDP_ICE_TIMEOUT_MS: u64 = 10_000;
pub const HEARTBEAT_INTERVAL_MS: u64 = 2_000;
pub const HEARTBEAT_LOST_MS: u64 = 6_000;
pub const RECONNECT_TOTAL_MS: u64 = 30_000;
/// Immediate attempt first, then 1, 2, 4, 5 s, capped at 5 s.
pub const RECONNECT_BACKOFF_MS: [u64; 5] = [0, 1_000, 2_000, 4_000, 5_000];

/// Clipboard chunk size for the `data` field (protocol suggests <= 64 KiB per DataChannel message).
pub const CLIPBOARD_CHUNK_BYTES: usize = 48 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HostAddr {
    pub host: String,
    pub port: u16,
    /// `host:port` (IPv6 hosts bracketed) for display.
    pub display: String,
    /// `ws://host:port/maclink/v1/signal`
    pub ws_url: String,
}

/// Parses user input such as `192.168.1.5`, `192.168.1.5:47820`, `mac-mini.local:9000`,
/// `[fe80::1]:47820`. A missing port means the default `47820`.
pub fn parse_host_addr(input: &str) -> Result<HostAddr, String> {
    let s = input.trim();
    let s = s
        .strip_prefix("ws://")
        .or_else(|| s.strip_prefix("wss://"))
        .unwrap_or(s);
    // Drop any path the user pasted.
    let s = s.split('/').next().unwrap_or("").trim();
    if s.is_empty() {
        return Err("Host address is empty; enter IP:port (e.g. 192.168.1.5:47820)".into());
    }

    let (host, port_str): (String, Option<&str>) = if let Some(rest) = s.strip_prefix('[') {
        // [v6]:port
        let end = rest.find(']').ok_or("Unclosed '[' in IPv6 address")?;
        let host = &rest[..end];
        let tail = &rest[end + 1..];
        let port = if tail.is_empty() {
            None
        } else {
            Some(tail.strip_prefix(':').ok_or("Expected ':port' after IPv6 address")?)
        };
        (host.to_string(), port)
    } else if s.matches(':').count() > 1 {
        // Bare IPv6 without brackets: treat the whole thing as the host.
        (s.to_string(), None)
    } else if let Some((h, p)) = s.split_once(':') {
        (h.to_string(), Some(p))
    } else {
        (s.to_string(), None)
    };

    if host.is_empty() {
        return Err("Host part of the address is empty".into());
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_' | '%'))
    {
        return Err(format!("Host '{host}' contains invalid characters"));
    }
    let port = match port_str {
        None | Some("") => DEFAULT_PORT,
        Some(p) => {
            let n: u32 = p.parse().map_err(|_| format!("Port '{p}' is not a number"))?;
            if n == 0 || n > 65_535 {
                return Err(format!("Port {n} is out of range (1-65535)"));
            }
            n as u16
        }
    };
    let bracketed = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.clone()
    };
    Ok(HostAddr {
        display: format!("{bracketed}:{port}"),
        ws_url: format!("ws://{bracketed}:{port}{SIGNAL_PATH}"),
        host,
        port,
    })
}

/// Pairing codes are exactly 6 ASCII digits.
pub fn validate_pair_code(code: &str) -> Result<(), String> {
    let c = code.trim();
    if c.len() == 6 && c.bytes().all(|b| b.is_ascii_digit()) {
        Ok(())
    } else {
        Err("Pairing code must be exactly 6 digits".into())
    }
}

/// Reconnect schedule: attempt 0 is immediate, then 1, 2, 4, 5, 5, ... seconds.
/// Returns `None` once the total 30 s budget (`elapsed_ms`) is used up.
pub fn reconnect_delay_ms(attempt: u32, elapsed_ms: u64) -> Option<u64> {
    if elapsed_ms >= RECONNECT_TOTAL_MS {
        return None;
    }
    let idx = (attempt as usize).min(RECONNECT_BACKOFF_MS.len() - 1);
    let delay = RECONNECT_BACKOFF_MS[idx];
    // Do not schedule an attempt that would start after the deadline.
    if elapsed_ms + delay >= RECONNECT_TOTAL_MS {
        return None;
    }
    Some(delay)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_and_explicit_ports() {
        let a = parse_host_addr("127.0.0.1").unwrap();
        assert_eq!(a.port, 47820);
        assert_eq!(a.ws_url, "ws://127.0.0.1:47820/maclink/v1/signal");
        let b = parse_host_addr("  10.10.0.1:9000 ").unwrap();
        assert_eq!((b.host.as_str(), b.port), ("10.10.0.1", 9000));
        let c = parse_host_addr("[fe80::1]:47821").unwrap();
        assert_eq!(c.ws_url, "ws://[fe80::1]:47821/maclink/v1/signal");
        let d = parse_host_addr("ws://mac-mini.local/maclink/v1/signal").unwrap();
        assert_eq!(d.display, "mac-mini.local:47820");
    }

    #[test]
    fn rejects_bad_addresses() {
        assert!(parse_host_addr("").is_err());
        assert!(parse_host_addr("1.2.3.4:abc").is_err());
        assert!(parse_host_addr("1.2.3.4:0").is_err());
        assert!(parse_host_addr("1.2.3.4:70000").is_err());
        assert!(parse_host_addr("bad host").is_err());
    }

    #[test]
    fn pair_code_validation() {
        assert!(validate_pair_code("123456").is_ok());
        assert!(validate_pair_code("12345").is_err());
        assert!(validate_pair_code("12345a").is_err());
        assert!(validate_pair_code("1234567").is_err());
    }

    #[test]
    fn reconnect_schedule_matches_protocol() {
        assert_eq!(reconnect_delay_ms(0, 0), Some(0));
        assert_eq!(reconnect_delay_ms(1, 0), Some(1_000));
        assert_eq!(reconnect_delay_ms(2, 1_000), Some(2_000));
        assert_eq!(reconnect_delay_ms(3, 3_000), Some(4_000));
        assert_eq!(reconnect_delay_ms(4, 7_000), Some(5_000));
        assert_eq!(reconnect_delay_ms(9, 12_000), Some(5_000));
        assert_eq!(reconnect_delay_ms(9, 26_000), None);
        assert_eq!(reconnect_delay_ms(1, 30_000), None);
    }
}
