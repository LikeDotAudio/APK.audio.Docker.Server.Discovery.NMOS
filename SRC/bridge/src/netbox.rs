// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! NetBox, the inventory of record, as the bridge reads it off the bus.
//!
//! Owner, 2026-11-04: "if something is discovered it should be registered; if
//! it's in netbox it should be nmos registered". `netbox-agent`
//! (PLUGIN.NETBOX) publishes each NetBox's devices retained at
//! `APK.audio/System/Protocols/netbox/Device/<host>/index`, in the agent's
//! envelope (`publish::envelope`): `{host, leaf, at, …, data: {count,
//! returned, index: [[id, name], …]}}` — EVERY device's identity, ~50 bytes
//! each. Not the `devices` leaf: that is a 50-row page of full rows for
//! displays, and a page can never prove a device absent.
//!
//! # The join key is NetBox's own, already
//!
//! `netbox-sync` names every device it creates after the discovery presence id
//! (`sync.rs`: "`name` is the identity, and it is the presence id"), so a
//! discovered element `Discovery/<protocol>/<deviceId>` IS the NetBox device
//! named `<deviceId>`. Nothing here invents a second key; an IP is never one.
//!
//! # What it changes
//!
//! * A matched element's NMOS Device carries `apk.audio/netbox: [<id>]`.
//! * With `require_netbox` on, a discovered element NetBox does not hold is
//!   not registered, and `/x-catalog` says why. The gate only closes on a
//!   COMPLETE inventory: no NetBox seen (no token on this bench yet), or a
//!   page that returned fewer devices than NetBox counts, leaves it open —
//!   withholding the whole bench because the inventory could not be read
//!   would be the bridge going dark for a credential.

use serde_json::Value;
use std::collections::BTreeMap;

/// One NetBox's devices, by name.
#[derive(Debug, Default, Clone, PartialEq)]
struct Server {
    by_name: BTreeMap<String, u64>,
    complete: bool,
}

/// Every NetBox the bus has published, merged.
#[derive(Debug, Default)]
pub struct NetboxIndex {
    servers: BTreeMap<String, Server>,
}

/// `(prefix, suffix)` of the index leaf: `…/netbox/Device/` and `/index`.
fn devices_topic_parts() -> (String, &'static str) {
    (format!("{}netbox/Device/", crate::discovered::PROTOCOLS_ROOT.as_str()), "/index")
}

/// True for `APK.audio/System/Protocols/netbox/Device/<host>/index`.
pub fn is_devices_topic(topic: &str) -> bool {
    let (head, tail) = devices_topic_parts();
    topic
        .strip_prefix(head.as_str())
        .and_then(|rest| rest.strip_suffix(tail))
        .is_some_and(|host| !host.is_empty() && !host.contains('/'))
}

impl NetboxIndex {
    /// Fold one retained `devices` document in. True when what it says changed.
    pub fn ingest(&mut self, topic: &str, payload: &[u8]) -> bool {
        let before = self.servers.get(topic).cloned();
        let parsed: Option<Value> = (!payload.is_empty()).then(|| serde_json::from_slice(payload).ok()).flatten();
        match parsed {
            None => {
                self.servers.remove(topic);
            }
            Some(envelope) => {
                // The agent wraps every leaf; the rows are under `data`.
                let doc = envelope.get("data").cloned().unwrap_or(envelope);
                let rows = doc["index"].as_array().cloned().unwrap_or_default();
                let by_name: BTreeMap<String, u64> = rows
                    .iter()
                    .filter_map(|d| Some((d[1].as_str()?.to_string(), d[0].as_u64()?)))
                    .collect();
                let count = doc["count"].as_u64();
                let returned = doc["returned"].as_u64().unwrap_or(rows.len() as u64);
                let complete = count.is_some_and(|c| c == returned);
                self.servers.insert(topic.to_string(), Server { by_name, complete });
            }
        }
        self.servers.get(topic) != before.as_ref()
    }

    /// The NetBox id of the device named `device_id`, if any NetBox holds it.
    pub fn id_for(&self, device_id: &str) -> Option<u64> {
        self.servers.values().find_map(|s| s.by_name.get(device_id).copied())
    }

    /// At least one NetBox has published its devices.
    pub fn known(&self) -> bool {
        !self.servers.is_empty()
    }

    /// Every NetBox published every device it counts.
    pub fn complete(&self) -> bool {
        self.known() && self.servers.values().all(|s| s.complete)
    }

    pub fn device_count(&self) -> usize {
        self.servers.values().map(|s| s.by_name.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "APK.audio/System/Protocols/netbox/Device/Netbox-App_8080/index";

    #[test]
    fn only_the_devices_leaf_is_read() {
        assert!(is_devices_topic(T));
        assert!(!is_devices_topic("APK.audio/System/Protocols/netbox/Device/Netbox-App_8080/state"));
        assert!(!is_devices_topic("APK.audio/System/Protocols/netbox/Device/Netbox-App_8080/devices"), "a display page is not the index");
        assert!(!is_devices_topic("APK.audio/System/Protocols/visa/Device/x/devices"));
    }

    #[test]
    fn devices_are_found_by_their_presence_id_name() {
        let mut ix = NetboxIndex::default();
        assert!(!ix.known());
        let doc = br#"{"host":"http://Netbox-App:8080","leaf":"index","data":{"count":2,"returned":2,"index":[[7,"visa:ASRL-dev-ttyUSB3::INSTR"],[9,"nic:00:0a"]]}}"#;
        assert!(ix.ingest(T, doc));
        assert!(!ix.ingest(T, doc), "the same document changes nothing");
        assert_eq!(ix.id_for("visa:ASRL-dev-ttyUSB3::INSTR"), Some(7));
        assert_eq!(ix.id_for("nic:ff"), None);
        assert!(ix.complete());
        assert!(ix.ingest(T, b""), "an empty retained payload retracts it");
        assert!(!ix.known());
    }

    #[test]
    fn a_partial_page_is_not_complete() {
        let mut ix = NetboxIndex::default();
        ix.ingest(T, br#"{"leaf":"index","data":{"count":5000,"returned":1000,"index":[[1,"a"]]}}"#);
        assert!(ix.known() && !ix.complete());
    }
}
