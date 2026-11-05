// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! What an active IS-05 route DOES: carry the sender's messages into the device.
//!
//! ```text
//!   receiver /active  {sender_id, master_enable: true,
//!                      transport_params: [{broker_topic: <what it listens to>}]}
//!       │  messages on broker_topic
//!       ▼
//!   the device's own input     …/visa/Device/DMM/34401A/DevttyUSB3/Write   (SCPI)
//! ```
//!
//! # broker_topic is where the receiver LISTENS
//!
//! IS-05's MQTT receiver parameters say so: `broker_topic` is the topic
//! messages are received from — normally the routed sender's own topic. When a
//! controller leaves it `null` and the sender is one of this bridge's, the
//! sender's topic is used (its active `broker_topic`, else its
//! `apk.audio/bus-topic` tag). A route with no topic to listen to forwards
//! nothing and says why.
//!
//! # The device's input is the wire's, not a list
//!
//! A VISA instrument takes SCPI on `<its Device prefix>/Write`
//! (`apkaudio_contracts::topics::DEVICE_WRITE_LEAF`), found through the same
//! `presence_topic` link that registered it. A device with no known input is
//! routed (the registry says so) but forwards nothing, and its route document
//! says that rather than pretending.
//!
//! # Guards — an instrument is on the other end
//!
//! * Retained replays never fire: only messages that arrive live are forwarded.
//! * Into a `/Write`, only one line of plain SCPI text — never JSON, never
//!   control characters. A JSON presence document sent to a meter is an
//!   unknown header, and an unknown header makes a 34401A beep.
//! * A route whose source is its own target, or is another route's target, is
//!   refused: forwarding must not be able to chase its own tail.
//!
//! Every route, forwarding or not, is published retained at
//! `APK.audio/System/Protocols/nmos-bridge/Routes/<receiver_id>`, so a plugin
//! that would rather follow its own route can.

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const ROUTES_ROOT: &str = "APK.audio/System/Protocols/nmos-bridge/Routes/";

/// One active receiver, as it forwards (or why it does not).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub receiver_id: String,
    pub label: String,
    pub sender_id: Option<String>,
    pub source: Option<String>,
    pub targets: Vec<String>,
    /// `None` = forwarding. `Some(why)` = recorded, not forwarding.
    pub idle: Option<String>,
}

impl Route {
    pub fn topic(&self) -> String {
        format!("{ROUTES_ROOT}{}", self.receiver_id)
    }

    pub fn document(&self) -> Value {
        json!({
            "receiver_id": self.receiver_id,
            "label": self.label,
            "sender_id": self.sender_id,
            "listens_to": self.source,
            "forwards_to": self.targets,
            "forwarding": self.idle.is_none(),
            "why_not": self.idle,
        })
    }
}

/// The topic a sender of this bridge publishes on.
fn sender_topic(active_sender: Option<&Value>, sender: Option<&Value>) -> Option<String> {
    let from_active = active_sender
        .and_then(|a| a["transport_params"][0]["broker_topic"].as_str())
        .filter(|t| !t.is_empty());
    let from_tag = sender.and_then(|s| s["tags"]["apk.audio/bus-topic"][0].as_str());
    from_active.or(from_tag).map(str::to_string)
}

/// Every active receiver's route. `inputs(element_key)` names the device's
/// input topics (see the header).
pub fn plan(
    active_receivers: &BTreeMap<String, Value>,
    receivers: &BTreeMap<String, Value>,
    senders: &BTreeMap<String, Value>,
    active_senders: &BTreeMap<String, Value>,
    inputs: &dyn Fn(&str) -> Vec<String>,
) -> Vec<Route> {
    let mut routes: Vec<Route> = active_receivers
        .iter()
        .filter_map(|(id, active)| {
            let resource = receivers.get(id)?;
            let label = resource["label"].as_str().unwrap_or(id).to_string();
            let sender_id = active["sender_id"].as_str().map(str::to_string);
            let enabled = active["master_enable"].as_bool().unwrap_or(false);
            let source = active["transport_params"][0]["broker_topic"]
                .as_str()
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    let sid = sender_id.as_deref()?;
                    sender_topic(active_senders.get(sid), senders.get(sid))
                });
            let key = resource["tags"]["apk.audio/element-key"][0].as_str().unwrap_or_default();
            let targets = inputs(key);
            let idle = if !enabled {
                Some("master_enable is false".to_string())
            } else if sender_id.is_none() {
                Some("no sender_id".to_string())
            } else if source.is_none() {
                Some("no broker_topic, and the sender is not one whose topic this bridge knows".to_string())
            } else if targets.is_empty() {
                Some("no input topic is known for this device".to_string())
            } else if targets.iter().any(|t| Some(t) == source.as_ref()) {
                Some("broker_topic is this device's own input — a route cannot listen to where it writes".to_string())
            } else {
                None
            };
            Some(Route { receiver_id: id.clone(), label, sender_id, source, targets, idle })
        })
        .collect();

    // A source that is another forwarding route's target would chain, and a
    // chain can close into a loop. Refuse both ends' share of it.
    let targets: BTreeSet<String> =
        routes.iter().filter(|r| r.idle.is_none()).flat_map(|r| r.targets.clone()).collect();
    for r in routes.iter_mut().filter(|r| r.idle.is_none()) {
        if r.source.as_ref().is_some_and(|s| targets.contains(s)) {
            r.idle = Some("broker_topic is another route's target — chains are refused".to_string());
        }
    }
    routes
}

/// source topic → targets, for the forwarding routes only.
pub fn table(routes: &[Route]) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for r in routes.iter().filter(|r| r.idle.is_none()) {
        if let Some(s) = &r.source {
            out.entry(s.clone()).or_default().extend(r.targets.iter().cloned());
        }
    }
    out
}

/// One line of plain SCPI: printable ASCII, no JSON, not empty.
pub fn scpi_safe(payload: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(payload) else { return false };
    let t = text.trim();
    !t.is_empty()
        && t.len() <= 512
        && !t.starts_with('{')
        && !t.starts_with('[')
        && t.bytes().all(|b| (0x20..0x7f).contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DMM: &str = "APK.audio/System/Protocols/visa/Device/DMM/34401A/DevttyUSB3/Write";
    const SEQ: &str = "APK.audio/Gui/Sequencer/out";

    fn world(broker_topic: Value, enabled: bool) -> Vec<Route> {
        let receivers = BTreeMap::from([(
            "r1".to_string(),
            json!({ "id": "r1", "label": "DMM in", "tags": { "apk.audio/element-key": ["Discovery/visa/dmm"] } }),
        )]);
        let senders = BTreeMap::from([(
            "s1".to_string(),
            json!({ "id": "s1", "tags": { "apk.audio/bus-topic": [SEQ] } }),
        )]);
        let active = BTreeMap::from([(
            "r1".to_string(),
            json!({ "sender_id": "s1", "master_enable": enabled, "transport_params": [{ "broker_topic": broker_topic }] }),
        )]);
        let inputs = |key: &str| if key == "Discovery/visa/dmm" { vec![DMM.to_string()] } else { vec![] };
        plan(&active, &receivers, &senders, &BTreeMap::new(), &inputs)
    }

    #[test]
    fn a_null_broker_topic_listens_to_the_senders_own_topic() {
        let r = &world(Value::Null, true)[0];
        assert_eq!(r.idle, None);
        assert_eq!(r.source.as_deref(), Some(SEQ));
        assert_eq!(table(&world(Value::Null, true)), BTreeMap::from([(SEQ.to_string(), vec![DMM.to_string()])]));
    }

    #[test]
    fn listening_to_its_own_input_is_refused() {
        let r = &world(json!(DMM), true)[0];
        assert!(r.idle.as_deref().unwrap().contains("own input"));
        assert!(table(&world(json!(DMM), true)).is_empty());
    }

    #[test]
    fn a_disabled_route_is_recorded_and_idle() {
        let r = &world(Value::Null, false)[0];
        assert_eq!(r.idle.as_deref(), Some("master_enable is false"));
        assert_eq!(r.document()["forwarding"], false);
    }

    #[test]
    fn only_plain_scpi_reaches_an_instrument() {
        assert!(scpi_safe(b"FUNC?"));
        assert!(scpi_safe(b":CONF:VOLT:DC 10,0.001"));
        assert!(!scpi_safe(br#"{"lastOnline":"2026"}"#));
        assert!(!scpi_safe(b"FUNC?\nREAD?"));
        assert!(!scpi_safe(b""));
        assert!(!scpi_safe(&[0xff, 0x00]));
    }

    #[test]
    fn chains_are_refused() {
        let receivers = BTreeMap::from([
            ("a".to_string(), json!({ "label": "A", "tags": { "apk.audio/element-key": ["ka"] } })),
            ("b".to_string(), json!({ "label": "B", "tags": { "apk.audio/element-key": ["kb"] } })),
        ]);
        let active = BTreeMap::from([
            ("a".to_string(), json!({ "sender_id": "x", "master_enable": true, "transport_params": [{ "broker_topic": "t/src" }] })),
            ("b".to_string(), json!({ "sender_id": "y", "master_enable": true, "transport_params": [{ "broker_topic": "t/a-in" }] })),
        ]);
        let inputs = |k: &str| vec![format!("t/{}-in", &k[1..])];
        let routes = plan(&active, &receivers, &BTreeMap::new(), &BTreeMap::new(), &inputs);
        let b = routes.iter().find(|r| r.receiver_id == "b").unwrap();
        assert!(b.idle.as_deref().unwrap().contains("chains"));
        assert!(routes.iter().find(|r| r.receiver_id == "a").unwrap().idle.is_none());
    }
}
