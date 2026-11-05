// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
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
//! # Every element gets a Device, a Sender and a Receiver
//!
//! Everything the DataBus carries traffic about is addressable on it and
//! observable through it, so every element registers the full set: a Device,
//! and under it a Source, a Flow, a Sender and a Receiver. A controller reading
//! this registry sees the bench as it is — one transmitter and one receiver per
//! thing — rather than a list of devices with nothing on them.
//!
//! **That is a claim about the BUS, not about the thing.** So the claim is
//! qualified where a controller will read it, on the endpoint itself:
//!
//! ```text
//!   apk.audio/endpoint-basis = observed   this element's own traffic moved
//!                                         this way — it emitted, or it was
//!                                         addressed.
//!   apk.audio/endpoint-basis = declared   nothing has moved this way yet. The
//!                                         endpoint is the DataBus's, offered
//!                                         on the element's behalf.
//! ```
//!
//! Until 2026-09-05 a declared element got a Device and nothing else, on the
//! argument that NMOS has no word for "declared" and the bridge would not
//! invent one. The argument was sound and the result was not: four of this
//! bench's five elements are retained `config` and no more, so the registry
//! showed four devices a controller could see and not one endpoint it could
//! act on. The tag above is the word NMOS lacked, and it is on the resource
//! rather than in a document beside it.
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
    // The inventory of record holds this device (netbox.rs).
    if let Some(id) = element.netbox_id {
        map.insert("apk.audio/netbox".into(), json!([id.to_string()]));
    }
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

/// An endpoint's tags: the element's, plus how THIS endpoint was arrived at.
///
/// Separate from `apk.audio/direction-basis`, which says how the element's
/// direction was decided (read off the bus, or matched from a class string).
/// This one says whether the endpoint in hand is backed by traffic that has
/// actually moved. Both can differ per resource of the same element: a probe
/// that has only ever emitted carries `observed` on its Sender and `declared`
/// on its Receiver, which is the true statement about each.
fn endpoint_tags(element: &Element, observed: bool) -> Value {
    let mut tags = tags(element);
    if let Some(map) = tags.as_object_mut() {
        map.insert(
            "apk.audio/endpoint-basis".into(),
            json!([if observed { "observed" } else { "declared" }]),
        );
    }
    tags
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
    resources_for_with_control(element, node_id, version, None)
}

/// Build every IS-04 resource for one element, advertising the node's IS-05 Connection API.
pub fn resources_for_node(element: &Element, identity: &NodeIdentity, version: &str) -> ElementResources {
    let base = format!("http://{}:{}/x-nmos", identity.host, identity.port);
    let mut resources = resources_for_with_control(element, &identity.id, version, Some(&format!("{base}/connection/v1.1/")));
    // IS-07: the Events API that serves this device's get sources and tally
    // (`events.rs`). Advertised on every Device; one that has answered no get
    // simply has no sources there yet.
    if let Some(controls) = resources.device["controls"].as_array_mut() {
        controls.push(json!({
            "type": format!("urn:x-nmos:control:events/{}", crate::events::EVENTS_API_VERSION),
            "href": format!("{base}/events/{}/", crate::events::EVENTS_API_VERSION),
        }));
    }
    resources
}

/// Build every IS-04 resource for one element, with optional IS-05 Connection API control href.
pub fn resources_for_with_control(
    element: &Element,
    node_id: &str,
    version: &str,
    connection_href: Option<&str>,
) -> ElementResources {
    let key = &element.key;
    let tags = tags(element);
    let description = describe(element);

    let device_id = resource_id("device", key);
    let controls = match connection_href {
        Some(href) => vec![json!({
            "type": "urn:x-nmos:control:sr-ctrl/v1.1",
            "href": href,
        })],
        None => vec![],
    };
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
        "controls": controls,
    });

    // Every element gets both endpoints — see the module header. What varies is
    // the CLAIM each carries, and it is written on the endpoint rather than
    // decided by its absence.
    //
    // `observed` needs the element to have both moved that way and been seen
    // doing it: a direction read off a topic the bus stopped carrying is a
    // memory, and `Evidence::Live` is what separates the two. `enable` is the
    // one leaf that sets a direction without proving liveness, deliberately —
    // see `element.rs` — so an element known only by a widget's setpoint
    // reports `declared` on both sides, which is what is true about it.
    let live = element.evidence == Evidence::Live;
    let out_tags = endpoint_tags(element, live && element.direction.source);
    let in_tags = endpoint_tags(element, live && element.direction.destination);

    let source_id = resource_id("source", key);
    let flow_id = resource_id("flow", key);
    let source = json!({
        "id": source_id,
        "version": version,
        "label": format!("{} out", element.label),
        "description": format!("What {} puts on the DataBus.", element.label),
        "tags": out_tags,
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
        "tags": out_tags,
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
        "tags": out_tags,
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
    let receiver = json!({
        "id": resource_id("receiver", key),
        "version": version,
        "label": format!("{} in", element.label),
        "description": description,
        "tags": in_tags,
        "device_id": device_id,
        "transport": TRANSPORT,
        "interface_bindings": [],
        "subscription": { "sender_id": null, "active": false },
        "format": FORMAT,
        "caps": { "media_types": [MEDIA_TYPE] },
    });

    ElementResources {
        device,
        source: Some(source),
        flow: Some(flow),
        sender: Some(sender),
        receiver: Some(receiver),
    }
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
    fn a_live_source_is_observed_out_and_declared_in() {
        // Both endpoints exist; only one of them is a claim about the element.
        let element = element_from(&["APK.audio/System/BareMetal/HAL_Fader/status"]);
        let r = resources_for(&element, &node().id, "1:0");
        assert!(r.source.is_some() && r.flow.is_some() && r.sender.is_some());
        let sender = r.sender.as_ref().expect("a sender");
        let receiver = r.receiver.as_ref().expect("a receiver");
        assert_eq!(sender["tags"]["apk.audio/endpoint-basis"], json!(["observed"]));
        assert_eq!(receiver["tags"]["apk.audio/endpoint-basis"], json!(["declared"]));
    }

    #[test]
    fn a_declared_element_gets_endpoints_that_say_they_are_declared() {
        // A retained config is still not a sighting, and NMOS is still not told
        // it is one — `apk.audio/evidence` says `config` and both endpoints say
        // `declared`. What changed on 2026-09-05 is that the element is now
        // routable-looking rather than invisible; see the module header.
        let element = element_from(&["APK.audio/System/BareMetal/ESP32_Beskar2d2/config"]);
        assert_eq!(element.evidence, Evidence::Declared);
        let r = resources_for(&element, &node().id, "1:0");
        assert_eq!(r.in_registration_order().len(), 5);
        assert_eq!(r.device["tags"]["apk.audio/evidence"], json!(["config"]));
        for (kind, value) in r.in_registration_order() {
            if kind == "device" {
                continue;
            }
            assert_eq!(
                value["tags"]["apk.audio/endpoint-basis"],
                json!(["declared"]),
                "{kind} claimed traffic that has never moved",
            );
        }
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

        let mut discovered = crate::discovered::Discovered::new();
        let presence = "APK.audio/Discovery/visa/visa:x";
        let prefix = "APK.audio/System/Protocols/visa/Device/Scope/x/Devx";
        discovered.ingest(&format!("{prefix}/device_type"), b"Oscilloscope");
        discovered.ingest(&format!("{prefix}/presence_topic"), presence.as_bytes());
        discovered.ingest(presence, br#"{"lastOnline":"2026-09-27T15:00:00.000Z","lastOffline":null,"lastDiscovered":null}"#);
        let sighting = discovered.sighting(presence).expect("a sighting");
        let inferred = fold(None, &crate::element::observe_sighting(&sighting), "APK:audio:");
        let r = resources_for(&inferred, &node().id, "1:0");
        assert_eq!(r.device["tags"]["apk.audio/direction-basis"], json!(["inferred"]));
        assert!(r.receiver.is_some(), "a scope is a destination");
        // The sender exists — every element gets one — but it does not pretend
        // the scope has ever put anything out.
        let sender = r.sender.as_ref().expect("a sender");
        assert_eq!(sender["tags"]["apk.audio/endpoint-basis"], json!(["declared"]));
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
