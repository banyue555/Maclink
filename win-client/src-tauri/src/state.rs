//! Connection state machine, `docs/protocol.md` section 12.
//!
//! ```text
//! Idle -> Discovering -> Pairing -> Signaling -> Connected -> Reconnecting -> Disconnected
//! ```
//!
//! The pure transition function lives here; side effects (releasing the keyboard hook, reconnect
//! deadline timer, UI events) are attached in `core.rs`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnState {
    Idle,
    Discovering,
    Pairing,
    Signaling,
    Connected,
    Reconnecting,
    Disconnected,
}

impl ConnState {
    /// Human-readable description shown in the UI.
    pub fn describe(self) -> &'static str {
        match self {
            ConnState::Idle => "Not connected. Enter the Host address and pairing code.",
            ConnState::Discovering => "Discovering: looking for the Host / opening the connection...",
            ConnState::Pairing => "Pairing: connected to the Host, verifying the pairing code...",
            ConnState::Signaling => "Signaling: negotiating video and data channels (SDP/ICE/DTLS)...",
            ConnState::Connected => "Connected: streaming from the Host.",
            ConnState::Reconnecting => "Reconnecting: connection lost, trying to restore it...",
            ConnState::Disconnected => "Disconnected.",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorInfo {
    /// Protocol error code where one exists (`bad_code`, `fingerprint_mismatch`, `timeout`, ...).
    pub code: String,
    pub message: String,
}

impl ErrorInfo {
    pub fn new(code: &str, message: &str) -> Self {
        Self { code: code.into(), message: message.into() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum ConnEvent {
    /// User pressed Connect / auto-connect. `manual` = an explicit IP:port was supplied.
    Start { manual: bool },
    /// Idle/Disconnected -> Discovering gave up: no mDNS host found and no manual address.
    DiscoveryTimeout,
    /// WebSocket connected and `hello` exchanged.
    HelloDone,
    /// `pair_ack.ok = true`, or the stored `session_token` is still valid.
    Paired,
    /// ICE + DTLS succeeded and the fingerprint matched.
    LinkUp,
    /// Non-user-initiated loss (signaling timeout, ICE failed, DataChannel closed...).
    LinkLost,
    /// Connection restored while `Reconnecting`.
    Recovered,
    /// Reconnect deadline (30 s) elapsed.
    ReconnectTimeout,
    /// User disconnected explicitly.
    UserDisconnect,
    /// Fatal failure with a readable reason.
    Fail { code: String, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidTransition {
    pub from: ConnState,
    pub event: String,
}

impl std::fmt::Display for InvalidTransition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid connection event {} in state {:?}", self.event, self.from)
    }
}

impl std::error::Error for InvalidTransition {}

/// Pure transition table.
pub fn next_state(cur: ConnState, ev: &ConnEvent) -> Result<ConnState, InvalidTransition> {
    use ConnEvent as E;
    use ConnState as S;
    let next = match (cur, ev) {
        (S::Idle | S::Disconnected, E::Start { .. }) => S::Discovering,
        (S::Discovering, E::DiscoveryTimeout) => S::Disconnected,
        (S::Discovering, E::HelloDone) => S::Pairing,
        (S::Pairing, E::Paired) => S::Signaling,
        (S::Signaling, E::LinkUp) => S::Connected,
        (S::Connected, E::LinkLost) => S::Reconnecting,
        (S::Reconnecting, E::Recovered) => S::Connected,
        (S::Reconnecting, E::ReconnectTimeout) => S::Disconnected,
        (S::Discovering | S::Pairing | S::Signaling | S::Connected | S::Reconnecting, E::UserDisconnect) => {
            S::Disconnected
        }
        (S::Discovering | S::Pairing | S::Signaling | S::Connected | S::Reconnecting, E::Fail { .. }) => {
            S::Disconnected
        }
        _ => {
            return Err(InvalidTransition { from: cur, event: format!("{ev:?}") });
        }
    };
    Ok(next)
}

/// Snapshot sent to the UI on every change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StateSnapshot {
    pub state: ConnState,
    pub description: &'static str,
    pub error: Option<ErrorInfo>,
    /// Increments on every transition.
    pub generation: u64,
}

#[derive(Debug)]
pub struct Machine {
    state: ConnState,
    error: Option<ErrorInfo>,
    generation: u64,
}

impl Default for Machine {
    fn default() -> Self {
        Self::new()
    }
}

impl Machine {
    pub fn new() -> Self {
        Self { state: ConnState::Idle, error: None, generation: 0 }
    }

    pub fn state(&self) -> ConnState {
        self.state
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn snapshot(&self) -> StateSnapshot {
        StateSnapshot {
            state: self.state,
            description: self.state.describe(),
            error: self.error.clone(),
            generation: self.generation,
        }
    }

    /// Applies an event. On success returns the new snapshot.
    pub fn apply(&mut self, ev: &ConnEvent) -> Result<StateSnapshot, InvalidTransition> {
        let next = next_state(self.state, ev)?;
        self.error = match ev {
            ConnEvent::Fail { code, message } => Some(ErrorInfo::new(code, message)),
            ConnEvent::DiscoveryTimeout => Some(ErrorInfo::new(
                "discovery_timeout",
                "No Host found via mDNS within 3 seconds. Enter the Host IP:port manually.",
            )),
            ConnEvent::ReconnectTimeout => Some(ErrorInfo::new(
                "timeout",
                "Lost connection to the Host and could not reconnect within 30 seconds.",
            )),
            ConnEvent::UserDisconnect => None,
            // A fresh attempt or a successful step clears the previous error.
            _ => None,
        };
        self.state = next;
        self.generation += 1;
        Ok(self.snapshot())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ConnEvent as E;
    use ConnState as S;

    fn fail() -> E {
        E::Fail { code: "bad_code".into(), message: "pairing code rejected".into() }
    }

    #[test]
    fn happy_path_follows_protocol_order() {
        let mut m = Machine::new();
        assert_eq!(m.state(), S::Idle);
        for (ev, want) in [
            (E::Start { manual: true }, S::Discovering),
            (E::HelloDone, S::Pairing),
            (E::Paired, S::Signaling),
            (E::LinkUp, S::Connected),
            (E::LinkLost, S::Reconnecting),
            (E::Recovered, S::Connected),
            (E::UserDisconnect, S::Disconnected),
        ] {
            assert_eq!(m.apply(&ev).unwrap().state, want, "after {ev:?}");
        }
        // Disconnected -> Discovering on next connect
        assert_eq!(m.apply(&E::Start { manual: false }).unwrap().state, S::Discovering);
    }

    #[test]
    fn reconnect_timeout_disconnects_with_readable_error() {
        let mut m = Machine::new();
        for ev in [E::Start { manual: true }, E::HelloDone, E::Paired, E::LinkUp, E::LinkLost] {
            m.apply(&ev).unwrap();
        }
        let snap = m.apply(&E::ReconnectTimeout).unwrap();
        assert_eq!(snap.state, S::Disconnected);
        let err = snap.error.expect("error message required");
        assert_eq!(err.code, "timeout");
        assert!(err.message.contains("30 seconds"));
    }

    #[test]
    fn discovery_timeout_without_manual_ip_disconnects_with_hint() {
        let mut m = Machine::new();
        m.apply(&E::Start { manual: false }).unwrap();
        let snap = m.apply(&E::DiscoveryTimeout).unwrap();
        assert_eq!(snap.state, S::Disconnected);
        assert!(snap.error.unwrap().message.contains("manually"));
    }

    #[test]
    fn failures_from_every_active_state_go_to_disconnected() {
        let paths: Vec<Vec<E>> = vec![
            vec![E::Start { manual: true }],
            vec![E::Start { manual: true }, E::HelloDone],
            vec![E::Start { manual: true }, E::HelloDone, E::Paired],
            vec![E::Start { manual: true }, E::HelloDone, E::Paired, E::LinkUp],
            vec![E::Start { manual: true }, E::HelloDone, E::Paired, E::LinkUp, E::LinkLost],
        ];
        for path in paths {
            let mut m = Machine::new();
            for ev in &path {
                m.apply(ev).unwrap();
            }
            let snap = m.apply(&fail()).unwrap();
            assert_eq!(snap.state, S::Disconnected, "path {path:?}");
            assert_eq!(snap.error.unwrap().code, "bad_code");
        }
    }

    #[test]
    fn error_cleared_on_new_attempt() {
        let mut m = Machine::new();
        m.apply(&E::Start { manual: true }).unwrap();
        m.apply(&fail()).unwrap();
        let snap = m.apply(&E::Start { manual: true }).unwrap();
        assert!(snap.error.is_none());
    }

    #[test]
    fn invalid_transitions_are_rejected_and_state_is_unchanged() {
        let mut m = Machine::new();
        assert!(m.apply(&E::LinkUp).is_err());
        assert!(m.apply(&E::Paired).is_err());
        assert!(m.apply(&E::UserDisconnect).is_err()); // Idle -> nothing to disconnect
        assert!(m.apply(&E::Recovered).is_err());
        assert_eq!(m.state(), S::Idle);
        assert_eq!(m.generation(), 0);
        m.apply(&E::Start { manual: true }).unwrap();
        assert!(m.apply(&E::Paired).is_err()); // must go through HelloDone -> Pairing
        assert!(m.apply(&E::LinkLost).is_err()); // not connected yet
        assert_eq!(m.state(), S::Discovering);
    }

    #[test]
    fn events_deserialize_from_frontend_json() {
        let ev: ConnEvent = serde_json::from_str(r#"{"kind":"Start","manual":true}"#).unwrap();
        assert_eq!(ev, E::Start { manual: true });
        let ev: ConnEvent =
            serde_json::from_str(r#"{"kind":"Fail","code":"timeout","message":"x"}"#).unwrap();
        assert!(matches!(ev, E::Fail { .. }));
        let ev: ConnEvent = serde_json::from_str(r#"{"kind":"LinkLost"}"#).unwrap();
        assert_eq!(ev, E::LinkLost);
    }

    #[test]
    fn state_names_serialize_as_protocol_names() {
        assert_eq!(serde_json::to_string(&S::Reconnecting).unwrap(), "\"Reconnecting\"");
        assert_eq!(serde_json::to_string(&S::Disconnected).unwrap(), "\"Disconnected\"");
    }
}
