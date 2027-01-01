//! mDNS / DNS-SD discovery of `_maclink._tcp.local` (`docs/protocol.md` section 2).
//!
//! Discovery is best effort: if the mDNS daemon cannot start (no multicast, firewall, VPN), the
//! error is reported to the UI as a *status*, and manual `IP:port` entry keeps working.

use std::net::IpAddr;
use std::sync::Mutex;

use mdns_sd::{ServiceDaemon, ServiceEvent};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::protocol::MDNS_SERVICE_TYPE;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiscoveredHost {
    /// Full DNS-SD instance name, used as key.
    pub fullname: String,
    /// Display name (TXT `name`, else the instance label).
    pub name: String,
    pub host_id: Option<String>,
    /// IPv4 addresses first, then IPv6.
    pub addresses: Vec<String>,
    pub port: u16,
    pub proto: Option<String>,
    pub fingerprint: Option<String>,
    pub pair: Option<String>,
    /// Convenience `ip:port` for the UI (first address).
    pub addr: String,
}

/// Build a [`DiscoveredHost`] from raw mDNS data (pure, unit-tested).
pub fn build_host(
    fullname: &str,
    addrs: &[IpAddr],
    port: u16,
    txt: &dyn Fn(&str) -> Option<String>,
) -> Option<DiscoveredHost> {
    let mut v4: Vec<String> = addrs.iter().filter(|a| a.is_ipv4()).map(|a| a.to_string()).collect();
    let mut v6: Vec<String> = addrs
        .iter()
        .filter(|a| a.is_ipv6())
        .map(|a| a.to_string())
        .collect();
    v4.sort();
    v6.sort();
    let mut addresses = v4;
    addresses.append(&mut v6);
    let first = addresses.first()?.clone();
    let label = fullname
        .strip_suffix(&format!(".{MDNS_SERVICE_TYPE}"))
        .unwrap_or(fullname)
        .to_string();
    let addr = if first.contains(':') {
        format!("[{first}]:{port}")
    } else {
        format!("{first}:{port}")
    };
    Some(DiscoveredHost {
        fullname: fullname.to_string(),
        name: txt("name").filter(|s| !s.is_empty()).unwrap_or(label),
        host_id: txt("id"),
        addresses,
        port,
        proto: txt("proto"),
        fingerprint: txt("fp"),
        pair: txt("pair"),
        addr,
    })
}

#[derive(Default)]
pub struct Discovery {
    daemon: Mutex<Option<ServiceDaemon>>,
}

impl Discovery {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts browsing (idempotent). Emits `host-discovered` / `host-removed` /
    /// `mdns-status` events to the frontend.
    pub fn start(&self, app: &AppHandle) -> Result<(), String> {
        let mut guard = self.daemon.lock().map_err(|_| "discovery lock poisoned".to_string())?;
        if guard.is_some() {
            return Ok(());
        }
        let daemon = ServiceDaemon::new().map_err(|e| format!("mDNS unavailable: {e}"))?;
        let receiver = daemon
            .browse(MDNS_SERVICE_TYPE)
            .map_err(|e| format!("mDNS browse failed: {e}"))?;
        let app = app.clone();
        std::thread::Builder::new()
            .name("maclink-mdns".into())
            .spawn(move || {
                let _ = app.emit("mdns-status", "browsing");
                while let Ok(event) = receiver.recv() {
                    match event {
                        ServiceEvent::ServiceResolved(info) => {
                            let addrs: Vec<IpAddr> = info.get_addresses().iter().copied().collect();
                            let txt = |k: &str| info.get_property_val_str(k).map(|s| s.to_string());
                            if let Some(h) = build_host(info.get_fullname(), &addrs, info.get_port(), &txt) {
                                log::info!("mDNS host resolved: {} at {}", h.name, h.addr);
                                let _ = app.emit("host-discovered", h);
                            }
                        }
                        ServiceEvent::ServiceRemoved(_ty, fullname) => {
                            let _ = app.emit("host-removed", fullname);
                        }
                        ServiceEvent::SearchStopped(_) => break,
                        _ => {}
                    }
                }
                let _ = app.emit("mdns-status", "stopped");
            })
            .map_err(|e| format!("cannot spawn mDNS thread: {e}"))?;
        *guard = Some(daemon);
        Ok(())
    }

    pub fn stop(&self) {
        if let Ok(mut g) = self.daemon.lock() {
            if let Some(d) = g.take() {
                let _ = d.shutdown();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn txt_map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn builds_host_from_protocol_txt_record() {
        let t = txt_map(&[
            ("proto", "1"),
            ("name", "Mac mini"),
            ("id", "host-uuid"),
            ("fp", "sha-256 AA:BB"),
            ("pair", "required"),
        ]);
        let addrs: Vec<IpAddr> = vec!["fe80::1".parse().unwrap(), "192.168.1.20".parse().unwrap()];
        let h = build_host(
            "Mac mini._maclink._tcp.local.",
            &addrs,
            47820,
            &|k| t.get(k).cloned(),
        )
        .unwrap();
        assert_eq!(h.name, "Mac mini");
        assert_eq!(h.addr, "192.168.1.20:47820");
        assert_eq!(h.addresses[1], "fe80::1");
        assert_eq!(h.host_id.as_deref(), Some("host-uuid"));
        assert_eq!(h.fingerprint.as_deref(), Some("sha-256 AA:BB"));
        assert_eq!(h.pair.as_deref(), Some("required"));
    }

    #[test]
    fn falls_back_to_instance_label_and_needs_an_address() {
        let none = |_: &str| None;
        assert!(build_host("x._maclink._tcp.local.", &[], 1, &none).is_none());
        let h = build_host(
            "Mock Host._maclink._tcp.local.",
            &["10.0.0.5".parse().unwrap()],
            9000,
            &none,
        )
        .unwrap();
        assert_eq!(h.name, "Mock Host");
        assert_eq!(h.addr, "10.0.0.5:9000");
    }

    #[test]
    fn ipv6_only_host_is_bracketed() {
        let none = |_: &str| None;
        let h = build_host("a._maclink._tcp.local.", &["fe80::2".parse().unwrap()], 47820, &none).unwrap();
        assert_eq!(h.addr, "[fe80::2]:47820");
    }
}
