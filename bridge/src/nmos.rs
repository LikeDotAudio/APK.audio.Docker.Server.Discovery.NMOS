//! An element, written as IS-04 resources.
//!
//! This is the only module that knows the NMOS data model, and the only one
//! that knows what an element is; `element.rs` does not import it and must not.
//!
//! # The transport is MQTT, and that is the honest answer
//!
//! An NMOS resource has to name a transport. The temptation is
//! `urn:x-nmos:transport:rtp`, because that is what the specification's own
//! examples use — and it would be a lie. Nothing on this bench streams RTP to a
//! fader or an oscilloscope. What actually carries these elements is the
//! DataBus, and `urn:x-nmos:transport:mqtt` is a registered NMOS transport
//! (IS-07 uses it for events and tally) that says exactly that. The format is
//! `urn:x-nmos:format:data` with `application/json`, for the same reason: what
//! moves is a JSON document, not an essence.
//!
//! There is a second consequence and it is worth stating, because a later
//! session will otherwise "fix" the transport back to RTP. `nmos_rig.py`
//! step 4 picks its PATCH target as *the lowest-id receiver that is audio over
//! RTP* out of the whole registry. If this bridge registered RTP audio
//! receivers, one of them could win that draw, and the rig would stage a route
//! onto a device with no IS-05 Connection API — a red lane, with a cause four
//! files away from the change. Naming the transport truthfully avoids that
//! collision as a side effect rather than as a trick.
//!
//! # A declared element gets a Device and nothing else
//!
//! `Evidence::Declared` means a retained `config` and no sighting. NMOS has no
//! word for that, so the bridge does not invent one: the element gets a Device,
//! so the catalogue is complete, and no Sender and no Receiver, so there is
//! nothing a controller can route to something that may not be there. The
//! evidence is in the tags either way.
//!
//! # Every claim carries how it was arrived at
//!
//! `apk.audio/direction-basis` is `measured` or `inferred` on every resource.
//! A guess and a measurement rendered identically is the defect this repository
//! keeps re-finding in its own history — the DataBus window shows a bus
//! config's `source` for the same reason.

use crate::element::{Basis, Element, Evidence, Origin};
use crate::ids::resource_id;
use serde_json::{json, Map, Value};

/// The IS-04 version this bridge speaks, on both sides: what it registers as,
/// and what its own Node API serves.
pub const API_VERSION: &str = "v1.3";

/// What carries these elements. See the module header — this is not RTP, on
/// purpose, and changing it has consequences four files away.
pub const TRANSPORT: &str = "urn:x-nmos:transport:mqtt";
pub const FORMAT: &str = "urn:x-nmos:format:data";
pub const MEDIA_TYPE: &str = "application/json";

/// Who the bridge is to the registry.
#[derive(Debug, Clone)]
pub struct NodeIdentity {
    pub id: String,
    pub label: String,
    pub description: String,
    /// The host a controller should reach this node's own API on.
    pub host: String,
    pub port: u16,
    pub hostname: String,
}

impl NodeIdentity {
    /// The node id is derived from the address it serves on, not random and not
    /// a constant: two bridges on one bench, or one moved to another port, are
    /// two nodes and must not share a registration. See `ids.rs`.
    pub fn new(label: impl Into<String>, host: &str, port: u16, hostname: impl Into<String>) -> Self {
        let host = host.to_string();
        Self {
            id: resource_id("node", &format!("bridge@{host}:{port}")),
            label: label.into(),
            description: "The APK.audio DataBus, as an NMOS node. One device per \
                          element the bus carries traffic about."
                .to_string(),
            host,
            port,
            hostname: hostname.into(),
        }
    }

    pub fn href(&self) -> String {
        format!("http://{}:{}/", self.host, self.port)
    }
}

/// `<seconds>:<nanoseconds>` — the IS-04 version string.
///
/// A resource whose version does not move is a resource the registry may treat
/// as unchanged, so this is stamped fresh on every registration rather than
/// stored on the element.
pub fn version_now() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}:{}", now.as_secs(), now.subsec_nanos())
}

fn tags(element: &Element) -> Value {
    let mut map = Map::new();
    map.insert("apk.audio/element-key".into(), json!([element.key]));
    map.insert("apk.audio/direction".into(), json!([element.direction.label()]));
    map.insert("apk.audio/direction-basis".into(), json!([element.basis.label()]));
    map.insert("apk.audio/evidence".into(), json!([element.evidence.label()]));
    map.insert(
        "apk.audio/origin".into(),
        match &element.origin {
            Origin::BareMetal { .. } => json!(["baremetal"]),
            Origin::Discovery { protocol, .. } => json!([format!("discovery:{protocol}")]),
        },
    );
    map.insert(
        "apk.audio/bus-topic".into(),
        Value::Array(element.topics.iter().map(|t| json!(t)).collect()),
    );
    if !element.make.is_empty() {
        map.insert("apk.audio/make".into(), json!([element.make]));
    }
    if !element.model.is_empty() {
        map.insert("apk.audio/model".into(), json!([element.model]));
    }
    if !element.class.is_empty() {
        map.insert("apk.audio/class".into(), json!([element.class]));
    }
    // IS-04's own grouping tag: "{group name}:{role in group}". A controller
    // that knows nothing about `apk.audio/*` still draws the sender and the
    // receiver of one element side by side.
    map.insert(
        "urn:x-nmos:tag:grouphint/v1.0".into(),
        json!([format!("{}:{}", element.label, element.direction.label())]),
    );
    Value::Object(map)
}

fn describe(element: &Element) -> String {
    let what = match (&element.class.is_empty(), &element.model.is_empty()) {
        (false, _) => element.class.clone(),
        (true, false) => element.model.clone(),
        _ => match &element.origin {
            Origin::BareMetal { .. } => "bare-metal element".to_string(),
            Origin::Discovery { protocol, .. } => format!("{protocol} device"),
        },
    };
    let basis = match element.basis {
        Basis::Measured => "measured from its bus traffic",
        Basis::Inferred => "inferred from its class",
    };
    let seen = match element.evidence {
        Evidence::Live => "seen live",
        Evidence::Declared => "declared, not seen",
    };
    format!("{what} — {}, {basis}; {seen}.", element.direction.label())
}

/// The node this bridge registers as.
pub fn node_resource(identity: &NodeIdentity, version: &str) -> Value {
    json!({
        "id": identity.id,
        "version": version,
        "label": identity.label,
        "description": identity.description,
        "tags": {},
        // Deprecated in v1.3 and still required by the schema. It is the same
        // address `api.endpoints` names, which is the field a v1.3 client reads.
        "href": identity.href(),
        "hostname": identity.hostname,
        "api": {
            "versions": [API_VERSION],
            "endpoints": [{
                "host": identity.host,
                "port": identity.port,
                "protocol": "http",
            }],
        },
        "caps": {},
        "services": [],
        // Empty, and both are honest. This bridge has no PTP clock of its own to
        // advertise, and its "interface" is an MQTT connection rather than a NIC
        // it can name. A fabricated `eth0` here would be read by a controller as
        // a routable network attachment.
        "clocks": [],
        "interfaces": [],
    })
}

/// One element's resources, in the order they must be registered.
///
/// IS-04 registration is parent-first — a Device that names a Node the registry
/// has not got is rejected, and so is a Flow naming an absent Source. The order
/// of [`ElementResources::in_registration_order`] is that constraint, written
/// once, and deletion walks it backwards.
#[derive(Debug, Clone)]
pub struct ElementResources {
    pub device: Value,
    pub source: Option<Value>,
    pub flow: Option<Value>,
    pub sender: Option<Value>,
    pub receiver: Option<Value>,
}

impl ElementResources {
    /// `(type, resource)` pairs, parents first.
    pub fn in_registration_order(&self) -> Vec<(&'static str, &Value)> {
        let mut out: Vec<(&'static str, &Value)> = vec![("device", &self.device)];
        if let Some(v) = &self.source {
            out.push(("source", v));
        }
        if let Some(v) = &self.flow {
            out.push(("flow", v));
        }
        if let Some(v) = &self.sender {
            out.push(("sender", v));
        }
        if let Some(v) = &self.receiver {
            out.push(("receiver", v));
        }
        out
    }

    /// `(type, id)` pairs, children first — what a deletion has to walk.
    pub fn in_deletion_order(&self) -> Vec<(&'static str, String)> {
        let mut out = self.in_registration_order();
        out.reverse();
        out.into_iter()
            .map(|(kind, value)| (kind, value["id"].as_str().unwrap_or_default().to_string()))
            .collect()
    }
}

/// Build every IS-04 resource for one element.
pub fn resources_for(element: &Element, node_id: &str, version: &str) -> ElementResources {
    let key = &element.key;
    let tags = tags(element);
    let description = describe(element);

    let device_id = resource_id("device", key);
    let device = json!({
        "id": device_id,
        "version": version,
        "label": element.label,
        "description": description,
        "tags": tags,
        "node_id": node_id,
        "type": "urn:x-nmos:device:generic",
        // Deprecated in v1.3, and left empty deliberately rather than filled
        // in: a device naming a sender the registry has not seen yet is a
        // referential-integrity failure at registration time, and the Query API
        // answers "which senders belong to this device" from the senders
        // themselves. Nothing reads these two arrays that cannot read that.
        "senders": [],
        "receivers": [],
        // No IS-05 Connection API is offered, because this bridge does not
        // route anything — it publishes what the bus already carries. An empty
        // list says that; a fabricated control href would 404 on first use.
        "controls": [],
    });

    // Endpoints exist only where something has proved the element is running.
    // See the module header.
    let live = element.evidence == Evidence::Live;

    let (source, flow, sender) = if live && element.direction.source {
        let source_id = resource_id("source", key);
        let flow_id = resource_id("flow", key);
        let source = json!({
            "id": source_id,
            "version": version,
            "label": format!("{} out", element.label),
            "description": format!("What {} puts on the DataBus.", element.label),
            "tags": tags,
            "caps": {},
            "device_id": device_id,
            "parents": [],
            "clock_name": null,
            "format": FORMAT,
        });
        let flow = json!({
            "id": flow_id,
            "version": version,
            "label": format!("{} out", element.label),
            "description": format!("JSON documents from {}.", element.label),
            "tags": tags,
            "source_id": source_id,
            "device_id": device_id,
            "parents": [],
            "format": FORMAT,
            "media_type": MEDIA_TYPE,
        });
        let sender = json!({
            "id": resource_id("sender", key),
            "version": version,
            "label": format!("{} out", element.label),
            "description": description,
            "tags": tags,
            "flow_id": flow_id,
            "transport": TRANSPORT,
            "device_id": device_id,
            // An MQTT sender has no SDP. `null` is the schema's own way of
            // saying a transport file is not available, and it is the truth
            // here — the manifest for this stream is a topic name, which is in
            // the `apk.audio/bus-topic` tag above.
            "manifest_href": null,
            "interface_bindings": [],
            "subscription": { "receiver_id": null, "active": false },
        });
        (Some(source), Some(flow), Some(sender))
    } else {
        (None, None, None)
    };

    let receiver = (live && element.direction.destination).then(|| {
        json!({
            "id": resource_id("receiver", key),
            "version": version,
            "label": format!("{} in", element.label),
            "description": description,
            "tags": tags,
            "device_id": device_id,
            "transport": TRANSPORT,
            "interface_bindings": [],
            "subscription": { "sender_id": null, "active": false },
            "format": FORMAT,
            "caps": { "media_types": [MEDIA_TYPE] },
        })
    });

    ElementResources { device, source, flow, sender, receiver }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::{fold, observe, Direction};

    fn element_from(topics: &[&str]) -> Element {
        let mut element = None;
        for topic in topics {
            let o = observe(topic, b"{}").expect("an observation");
            element = Some(fold(element.as_ref(), &o, "APK:audio:"));
        }
        element.expect("an element")
    }

    fn node() -> NodeIdentity {
        NodeIdentity::new("APK:audio:DataBus", "127.0.0.1", 3218, "bench")
    }

    #[test]
    fn a_live_source_gets_a_source_a_flow_and_a_sender_and_no_receiver() {
        let element = element_from(&["APK.audio/System/BareMetal/HAL_Fader/status"]);
        let r = resources_for(&element, &node().id, "1:0");
        assert!(r.source.is_some() && r.flow.is_some() && r.sender.is_some());
        assert!(r.receiver.is_none());
    }

    #[test]
    fn a_declared_element_gets_a_device_and_nothing_to_route() {
        // The rule the module header states, asserted: a retained config is not
        // a sighting, and NMOS is not told it is one.
        let element = element_from(&["APK.audio/System/BareMetal/ESP32_Beskar2d2/config"]);
        assert_eq!(element.evidence, Evidence::Declared);
        let r = resources_for(&element, &node().id, "1:0");
        assert!(r.source.is_none() && r.flow.is_none() && r.sender.is_none());
        assert!(r.receiver.is_none());
        assert_eq!(r.in_registration_order().len(), 1);
        assert_eq!(r.device["tags"]["apk.audio/evidence"], json!(["config"]));
    }

    #[test]
    fn a_live_element_that_is_both_gets_a_sender_and_a_receiver() {
        let element = element_from(&[
            "APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/APK-Shop/telemetry",
            "APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/APK-Shop/control",
        ]);
        assert_eq!(element.direction, Direction::BOTH);
        let r = resources_for(&element, &node().id, "1:0");
        assert!(r.sender.is_some() && r.receiver.is_some());
        assert_eq!(r.in_registration_order().len(), 5);
    }

    #[test]
    fn nothing_this_bridge_registers_is_audio_over_rtp() {
        // The nmos_rig.py step-4 collision, asserted rather than remembered.
        // The rig picks the lowest-id RTP audio receiver in the WHOLE registry
        // and PATCHes it; a receiver of ours winning that draw is a red lane
        // whose cause is four files away.
        let element = element_from(&[
            "APK.audio/System/BareMetal/HAL_Fader/status",
            "APK.audio/System/BareMetal/HAL_Fader/command",
        ]);
        let r = resources_for(&element, &node().id, "1:0");
        for (kind, value) in r.in_registration_order() {
            if let Some(transport) = value["transport"].as_str() {
                assert_eq!(transport, TRANSPORT, "{kind} was not on the MQTT transport");
                assert!(!transport.starts_with("urn:x-nmos:transport:rtp"));
            }
            if let Some(format) = value["format"].as_str() {
                assert_ne!(format, "urn:x-nmos:format:audio", "{kind} claimed an audio essence");
            }
        }
    }

    #[test]
    fn registration_order_is_parents_first_and_deletion_is_its_reverse() {
        let element = element_from(&[
            "APK.audio/System/BareMetal/HAL_Fader/status",
            "APK.audio/System/BareMetal/HAL_Fader/command",
        ]);
        let r = resources_for(&element, &node().id, "1:0");
        let kinds: Vec<&str> = r.in_registration_order().iter().map(|(k, _)| *k).collect();
        assert_eq!(kinds, ["device", "source", "flow", "sender", "receiver"]);

        let deletion: Vec<&str> = r.in_deletion_order().iter().map(|(k, _)| *k).collect();
        assert_eq!(deletion, ["receiver", "sender", "flow", "source", "device"]);
        assert!(r.in_deletion_order().iter().all(|(_, id)| !id.is_empty()));
    }

    #[test]
    fn every_resource_is_stamped_with_how_its_direction_was_arrived_at() {
        let measured = element_from(&["APK.audio/System/BareMetal/HAL_Fader/status"]);
        let r = resources_for(&measured, &node().id, "1:0");
        for (kind, value) in r.in_registration_order() {
            assert_eq!(
                value["tags"]["apk.audio/direction-basis"],
                json!(["measured"]),
                "{kind} lost its basis",
            );
        }

        let record = r#"{"deviceId":"visa:x","deviceClass":"Oscilloscope","status":"identified"}"#;
        let o = observe("APK.audio/Discovery/visa/visa:x", record.as_bytes()).expect("an observation");
        let inferred = fold(None, &o, "APK:audio:");
        let r = resources_for(&inferred, &node().id, "1:0");
        assert_eq!(r.device["tags"]["apk.audio/direction-basis"], json!(["inferred"]));
        assert!(r.receiver.is_some(), "a scope is a destination");
        assert!(r.sender.is_none());
    }

    #[test]
    fn the_node_advertises_the_api_it_actually_serves() {
        let identity = node();
        let n = node_resource(&identity, "1:0");
        assert_eq!(n["api"]["versions"], json!([API_VERSION]));
        assert_eq!(n["api"]["endpoints"][0]["port"], json!(3218));
        assert_eq!(n["href"], json!("http://127.0.0.1:3218/"));
        // Empty and honest — a fabricated interface reads as a routable NIC.
        assert_eq!(n["interfaces"], json!([]));
        assert_eq!(n["clocks"], json!([]));
    }

    #[test]
    fn two_bridges_on_one_bench_are_two_nodes() {
        assert_ne!(
            NodeIdentity::new("a", "127.0.0.1", 3218, "bench").id,
            NodeIdentity::new("a", "127.0.0.1", 3219, "bench").id,
        );
    }

    #[test]
    fn every_label_a_controller_shows_is_an_apk_audio_name() {
        let element = element_from(&["APK.audio/System/BareMetal/HID/SpaceNavigator/status"]);
        let r = resources_for(&element, &node().id, "1:0");
        for (kind, value) in r.in_registration_order() {
            let label = value["label"].as_str().unwrap_or_default();
            assert!(label.starts_with("APK:audio:"), "{kind} was labelled {label:?}");
        }
    }
}
