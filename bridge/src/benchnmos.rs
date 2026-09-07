// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The drawn bench, written as IS-04 resources.
//!
//! `nmos.rs` is the same wall one sheet over: it turns an ELEMENT into
//! resources and knows nothing about the bus. This turns a BOX into resources
//! and knows nothing about the file it came from. Both write the same transport
//! and format, and for the same reason.
//!
//! # Every resource says it is a simulation, in three places
//!
//! ```text
//!   the tag     apk.audio/simulated = ["true"]   on the node and on every
//!                                                resource under it
//!   the label   APK:audio:Simulation:Bench:U1 …  the word is in the name a
//!                                                controller renders
//!   the node    a node of its own, never the DataBus node
//! ```
//!
//! One would do for a reader who is looking. Three are here because they fail
//! differently: a tag survives a label being reworded, a label survives a
//! controller that does not read tags, and the separate node survives both —
//! it is the one a person deletes when they want the simulation gone. This is
//! the largest thing ever put into this registry, and it is 94 boxes that do
//! not exist; the cost of it being mistaken for the bench is the whole of the
//! risk in announcing it at all.
//!
//! # Direction is DRAWN
//!
//! Not measured, not inferred — `bench.rs` argues that out. Every resource
//! carries `apk.audio/direction-basis: drawn`, which is a third value in the
//! same tag `nmos.rs` writes `measured` and `inferred` into, so a controller
//! reading both nodes sorts all three without knowing there are two producers.
//!
//! # Nothing here is audio over RTP, and that is checked
//!
//! `nmos_rig.py` step 4 picks its PATCH target as the lowest-id audio-over-RTP
//! receiver in the whole registry. This node registers up to 161 receivers —
//! twenty-five times what is on the bench — so if any of them were RTP audio,
//! the rig would almost certainly stage its route onto a drawing. The transport
//! is MQTT and the format is data, which is true, and
//! `nothing_this_node_registers_is_audio_over_rtp` asserts it rather than
//! leaving it to be remembered.

use crate::bench::{Device, Pin, Side};
use crate::ids::resource_id;
use crate::nmos::{version_now, API_VERSION, FORMAT, MEDIA_TYPE, TRANSPORT};
use crate::nmos::NodeIdentity;
use serde_json::{json, Map, Value};

/// The tag every resource under this node carries, and the value it carries.
pub const SIMULATED_TAG: &str = "apk.audio/simulated";
pub const SIMULATED_VALUE: &str = "true";

/// How a pin's direction was arrived at. Not `measured`, not `inferred`.
pub const DIRECTION_BASIS: &str = "drawn";

/// Who this announcer is to the registry.
///
/// A node of its own — see the module header — so its id is derived from a key
/// that cannot collide with the bridge's `bridge@host:port`.
pub fn node_identity(
    label_prefix: &str,
    sheet: &str,
    host: &str,
    port: u16,
    hostname: impl Into<String>,
) -> NodeIdentity {
    NodeIdentity {
        id: resource_id("node", &format!("simulation:{sheet}@{host}:{port}")),
        label: format!("{label_prefix}Simulation:{sheet}"),
        description: format!(
            "The {sheet} simulation sheet, as an NMOS node. One device per box drawn on it. \
             Nothing under this node exists on the bench."
        ),
        host: host.to_string(),
        port,
        hostname: hostname.into(),
    }
}

/// The key every id for this sheet is derived from. One string, one place: an
/// id derived two ways is two rows in the registry for one box.
fn key(sheet: &str, what: &str) -> String {
    format!("Simulation/{sheet}/{what}")
}

/// What is being announced, and by whom. Passed rather than threaded through
/// six parameters, because every function below needs all four.
#[derive(Debug, Clone, Copy)]
pub struct Announcement<'a> {
    pub node_id: &'a str,
    /// The sheet name — `Bench`.
    pub sheet: &'a str,
    /// The file it was read from, verbatim.
    pub source: &'a str,
    /// `APK:audio:` — what every label opens with.
    pub label_prefix: &'a str,
}

impl<'a> Announcement<'a> {
    pub fn device_label(&self, device: &Device) -> String {
        // The reference designator FIRST, because it is what the Simulation
        // window prints on the box and the only thing a person can match by
        // eye between the two screens. The name follows it: 52 of this sheet's
        // boxes are mDNS services whose names are the only thing telling them
        // apart, and a device list of U1..U94 would be useless.
        let mut label = format!("{}Simulation:{}:{}", self.label_prefix, self.sheet, device.reference);
        if !device.name.trim().is_empty() {
            label.push_str(" · ");
            label.push_str(device.name.trim());
        }
        label
    }
}

fn device_tags(announcement: &Announcement, device: &Device) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(SIMULATED_TAG.into(), json!([SIMULATED_VALUE]));
    map.insert("apk.audio/origin".into(), json!(["simulation"]));
    map.insert("apk.audio/sheet".into(), json!([announcement.sheet]));
    map.insert("apk.audio/model".into(), json!([announcement.source]));
    map.insert("apk.audio/device-ref".into(), json!([device.reference]));
    map.insert("apk.audio/direction-basis".into(), json!([DIRECTION_BASIS]));
    if !device.name.is_empty() {
        map.insert("apk.audio/device-name".into(), json!([device.name]));
    }
    if !device.family.is_empty() {
        map.insert("apk.audio/family".into(), json!([device.family]));
    }
    if !device.make.is_empty() {
        map.insert("apk.audio/make".into(), json!([device.make]));
    }
    if !device.brand.is_empty() {
        map.insert("apk.audio/brand".into(), json!([device.brand]));
    }
    map
}

/// A pin's tags: the box's, plus what the sheet says about this terminal.
fn pin_tags(announcement: &Announcement, device: &Device, pin: &Pin, role: &str) -> Value {
    let mut map = device_tags(announcement, device);
    map.insert("apk.audio/pin".into(), json!([pin.id]));
    map.insert("apk.audio/pin-side".into(), json!([pin.side.label()]));
    if !pin.terminal.is_empty() {
        map.insert("apk.audio/terminal".into(), json!([pin.terminal]));
    }
    if !pin.domain.is_empty() {
        map.insert("apk.audio/domain".into(), json!([pin.domain]));
    }
    if !pin.signal.is_empty() {
        map.insert("apk.audio/signal".into(), json!([pin.signal]));
    }
    if !pin.connector.is_empty() {
        map.insert("apk.audio/connector".into(), json!([pin.connector]));
    }
    if !pin.node.is_empty() {
        map.insert("apk.audio/spice-node".into(), json!([pin.node]));
    }
    if !pin.topic.is_empty() {
        // What this pin STANDS FOR on the bus. Not what it publishes — nothing
        // here publishes anything — so a reader can join a drawn pin to the
        // capture point it was drawn from, and to the real element the bridge
        // registered from the same bench if there is one.
        map.insert("apk.audio/capture-topic".into(), json!([pin.topic]));
    }
    if !pin.status.is_empty() {
        // The capture sweep's word, carried verbatim and never turned into an
        // NMOS state. 173 of this sheet's 198 pins are `offline`, and a
        // simulation that withheld those would be a drawing of a different
        // bench from the one on screen.
        map.insert("apk.audio/capture-status".into(), json!([pin.status]));
    }
    map.insert(
        "urn:x-nmos:tag:grouphint/v1.0".into(),
        json!([format!("{}:{}", announcement.device_label(device), role)]),
    );
    Value::Object(map)
}

/// The node this announcer registers as.
pub fn node_resource(identity: &NodeIdentity, sheet: &str, source: &str, version: &str) -> Value {
    json!({
        "id": identity.id,
        "version": version,
        "label": identity.label,
        "description": identity.description,
        "tags": {
            SIMULATED_TAG: [SIMULATED_VALUE],
            "apk.audio/origin": ["simulation"],
            "apk.audio/sheet": [sheet],
            "apk.audio/model": [source],
        },
        "href": identity.href(),
        "hostname": identity.hostname,
        "api": {
            "versions": [API_VERSION],
            "endpoints": [{ "host": identity.host, "port": identity.port, "protocol": "http" }],
        },
        "caps": {},
        "services": [],
        // Empty for the same reason `nmos.rs` leaves them empty: there is no
        // PTP clock here and no NIC this node can name. A fabricated interface
        // would be read as a routable network attachment to a drawing.
        "clocks": [],
        "interfaces": [],
    })
}

/// One box's resources, in the order they must be registered.
#[derive(Debug, Clone)]
pub struct DeviceResources {
    pub device: Value,
    /// Everything under it, already in dependency order — a Flow after its
    /// Source, a Sender after its Flow.
    pub children: Vec<(&'static str, Value)>,
}

impl DeviceResources {
    /// `(type, resource)` pairs, parents first.
    pub fn in_registration_order(&self) -> Vec<(&'static str, &Value)> {
        let mut out: Vec<(&'static str, &Value)> = vec![("device", &self.device)];
        out.extend(self.children.iter().map(|(kind, value)| (*kind, value)));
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

    pub fn count(&self) -> usize {
        1 + self.children.len()
    }
}

/// Build every IS-04 resource for one box on the sheet.
pub fn resources_for(announcement: &Announcement, device: &Device, version: &str) -> DeviceResources {
    let device_key = key(announcement.sheet, &device.reference);
    let device_id = resource_id("device", &device_key);
    let label = announcement.device_label(device);

    let mut tags = device_tags(announcement, device);
    tags.insert(
        "urn:x-nmos:tag:grouphint/v1.0".into(),
        json!([format!("{label}:device")]),
    );

    let device_resource = json!({
        "id": device_id,
        "version": version,
        "label": label,
        "description": describe(device),
        "tags": Value::Object(tags),
        "node_id": announcement.node_id,
        "type": "urn:x-nmos:device:generic",
        // Left empty for the reason `nmos.rs` gives: a device naming a sender
        // the registry has not seen yet fails referential integrity at
        // registration time, and the Query API answers the question from the
        // senders themselves.
        "senders": [],
        "receivers": [],
        // No IS-05. This is a drawing; there is nothing here to route, and a
        // control href would 404 on first use.
        "controls": [],
    });

    let mut children: Vec<(&'static str, Value)> = Vec::new();
    for pin in &device.pins {
        if pin.side.sends() {
            let pin_key = key(announcement.sheet, &pin.id);
            let source_id = resource_id("source", &pin_key);
            let flow_id = resource_id("flow", &pin_key);
            let tags = pin_tags(announcement, device, pin, "source");
            let pin_label = format!("{label} · {} out", pin.id);
            children.push((
                "source",
                json!({
                    "id": source_id,
                    "version": version,
                    "label": pin_label,
                    "description": describe_pin(pin, Facing::Out),
                    "tags": tags,
                    "caps": {},
                    "device_id": device_id,
                    "parents": [],
                    "clock_name": null,
                    "format": FORMAT,
                }),
            ));
            children.push((
                "flow",
                json!({
                    "id": flow_id,
                    "version": version,
                    "label": pin_label,
                    "description": describe_pin(pin, Facing::Out),
                    "tags": tags,
                    "source_id": source_id,
                    "device_id": device_id,
                    "parents": [],
                    "format": FORMAT,
                    "media_type": MEDIA_TYPE,
                }),
            ));
            children.push((
                "sender",
                json!({
                    "id": resource_id("sender", &pin_key),
                    "version": version,
                    "label": pin_label,
                    "description": describe_pin(pin, Facing::Out),
                    "tags": tags,
                    "flow_id": flow_id,
                    "transport": TRANSPORT,
                    "device_id": device_id,
                    // No SDP. `null` is the schema's way of saying there is no
                    // transport file, and there is not one: this sender is a
                    // pin on a drawing.
                    "manifest_href": null,
                    "interface_bindings": [],
                    "subscription": { "receiver_id": null, "active": false },
                }),
            ));
        }
        if pin.side.receives() {
            let pin_key = key(announcement.sheet, &pin.id);
            children.push((
                "receiver",
                json!({
                    "id": resource_id("receiver", &pin_key),
                    "version": version,
                    "label": format!("{label} · {} in", pin.id),
                    "description": describe_pin(pin, Facing::In),
                    "tags": pin_tags(announcement, device, pin, "destination"),
                    "device_id": device_id,
                    "transport": TRANSPORT,
                    "interface_bindings": [],
                    "format": FORMAT,
                    "caps": { "media_types": [MEDIA_TYPE] },
                    "subscription": { "sender_id": null, "active": false },
                }),
            ));
        }
    }

    DeviceResources { device: device_resource, children }
}

#[derive(Clone, Copy)]
enum Facing {
    In,
    Out,
}

fn describe(device: &Device) -> String {
    let family = if device.family.is_empty() { "box" } else { device.family.as_str() };
    let sends = device.senders().count();
    let receives = device.receivers().count();
    format!(
        "Simulated — {family}, {} pin(s): {sends} out, {receives} in. Drawn on the sheet; not on the bench.",
        device.pins.len(),
    )
}

fn describe_pin(pin: &Pin, facing: Facing) -> String {
    let what = if pin.signal.is_empty() { pin.terminal.clone() } else { pin.signal.clone() };
    let edge = match (pin.side, facing) {
        (Side::Connection, Facing::Out) => "a connection point, read from",
        (Side::Connection, Facing::In) => "a connection point, written to",
        (_, Facing::Out) => "an output pin",
        (_, Facing::In) => "an input pin",
    };
    format!("Simulated {} — {edge} on {}, drawn.", if what.is_empty() { "pin".into() } else { what }, pin.id)
}

/// Everything on the sheet, ready to register. Node first, then each box.
pub fn plan(announcement: &Announcement, devices: &[Device]) -> Vec<DeviceResources> {
    let version = version_now();
    devices.iter().map(|d| resources_for(announcement, d, &version)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::parse;

    const SHEET: &str = r#"{
      "Bench": { "blocks": {
        "Devices": { "data": [
          { "ref": "U1", "name": "a talker", "family": "Audio Over IP" },
          { "ref": "U2", "name": "a service", "family": "Other" } ]},
        "Pins": { "data": [
          { "pin": "U1:I1", "ref": "U1", "side": "input",  "terminal": "LISTENER 0", "domain": "audio", "topic": "t/in", "status": "identified" },
          { "pin": "U1:O1", "ref": "U1", "side": "output", "terminal": "TALKER 0",   "domain": "audio", "topic": "t/out", "status": "identified" },
          { "pin": "U2:C1", "ref": "U2", "side": "connection", "terminal": "eth0",   "domain": "network", "topic": "t/net", "status": "offline" } ]}
      } }
    }"#;

    fn announced() -> (Vec<DeviceResources>, Vec<crate::bench::Device>) {
        let bench = parse(SHEET, "Bench.json").expect("the fixture parses");
        let announcement = Announcement {
            node_id: "node-1",
            sheet: &bench.sheet,
            source: &bench.source,
            label_prefix: "APK:audio:",
        };
        (plan(&announcement, &bench.devices), bench.devices)
    }

    fn every_resource(plan: &[DeviceResources]) -> Vec<(&'static str, Value)> {
        plan.iter()
            .flat_map(|d| d.in_registration_order().into_iter().map(|(k, v)| (k, v.clone())).collect::<Vec<_>>())
            .collect()
    }

    #[test]
    fn every_resource_says_it_is_a_simulation() {
        // The claim the module header opens with. If this fails, 658 resources
        // that do not exist are in a registry with nothing marking them.
        let (plan, _) = announced();
        for (kind, resource) in every_resource(&plan) {
            assert_eq!(
                resource["tags"][SIMULATED_TAG],
                json!([SIMULATED_VALUE]),
                "a {kind} carries no simulated tag: {}",
                resource["label"],
            );
        }
    }

    #[test]
    fn every_label_carries_the_word_simulation() {
        // The second of the three, and the one a controller that reads no tags
        // still shows a person.
        let (plan, _) = announced();
        for (kind, resource) in every_resource(&plan) {
            let label = resource["label"].as_str().unwrap_or_default();
            assert!(label.contains("Simulation:"), "a {kind} is labelled {label:?}");
        }
    }

    #[test]
    fn nothing_this_node_registers_is_audio_over_rtp() {
        // nmos_rig.py step 4 picks the lowest-id audio-over-RTP receiver in the
        // WHOLE registry as its PATCH target. This node outnumbers the bench
        // twenty-five to one, so an RTP audio receiver here would take that
        // draw and stage a route onto a drawing.
        let (plan, _) = announced();
        for (kind, resource) in every_resource(&plan) {
            if let Some(transport) = resource["transport"].as_str() {
                assert_eq!(transport, TRANSPORT, "a {kind} claims transport {transport}");
            }
            if let Some(format) = resource["format"].as_str() {
                assert_ne!(format, "urn:x-nmos:format:audio", "a {kind} claims to be audio");
            }
        }
    }

    #[test]
    fn a_box_yields_a_device_and_one_endpoint_per_pin_side() {
        let (plan, devices) = announced();
        // U1: device + (source, flow, sender) for O1 + receiver for I1 = 5.
        assert_eq!(plan[0].count(), 5);
        // U2: device + (source, flow, sender) + receiver for its one
        // connection point = 5. A connection point faces both ways.
        assert_eq!(plan[1].count(), 5);
        assert_eq!(devices[1].pins.len(), 1);
    }

    #[test]
    fn a_device_is_registered_before_what_hangs_off_it_and_deleted_after() {
        let (plan, _) = announced();
        assert_eq!(plan[0].in_registration_order()[0].0, "device");
        assert_eq!(plan[0].in_deletion_order().last().expect("a device").0, "device");
        // A Flow names a Source and a Sender names a Flow; both have to exist
        // first or the registry rejects the document.
        let order: Vec<&str> = plan[0].in_registration_order().iter().map(|(k, _)| *k).collect();
        let source = order.iter().position(|k| *k == "source").expect("a source");
        let flow = order.iter().position(|k| *k == "flow").expect("a flow");
        let sender = order.iter().position(|k| *k == "sender").expect("a sender");
        assert!(source < flow && flow < sender, "{order:?}");
    }

    #[test]
    fn the_same_sheet_yields_the_same_ids_twice() {
        // The property `ids.rs` exists for, at this level: a restart must
        // re-register the same 658 resources rather than a second copy of them.
        let (first, _) = announced();
        let (second, _) = announced();
        let ids = |p: &[DeviceResources]| -> Vec<String> {
            every_resource(p).iter().map(|(_, r)| r["id"].as_str().unwrap_or_default().to_string()).collect()
        };
        assert_eq!(ids(&first), ids(&second));
    }

    #[test]
    fn no_two_resources_on_the_sheet_share_an_id() {
        let (plan, _) = announced();
        let mut ids: Vec<String> = every_resource(&plan)
            .iter()
            .map(|(_, r)| r["id"].as_str().unwrap_or_default().to_string())
            .collect();
        let total = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), total, "two resources share an id");
    }

    #[test]
    fn the_simulation_node_is_not_the_bridge_node() {
        // Both derive from `ids.rs`; if the keys ever collided, the simulation
        // would overwrite the DataBus node's registration and take the real
        // bench off the registry with it.
        let simulation = node_identity("APK:audio:", "Bench", "127.0.0.1", 3219, "host");
        let bridge = NodeIdentity::new("APK:audio:DataBus", "127.0.0.1", 3218, "host");
        assert_ne!(simulation.id, bridge.id);
        assert!(simulation.label.contains("Simulation"));
    }

    #[test]
    fn a_pin_carries_the_capture_point_it_was_drawn_from() {
        let (plan, _) = announced();
        let (_, receiver) = every_resource(&plan)
            .into_iter()
            .find(|(kind, r)| *kind == "receiver" && r["tags"]["apk.audio/pin"] == json!(["U1:I1"]))
            .expect("U1:I1 has a receiver");
        assert_eq!(receiver["tags"]["apk.audio/capture-topic"], json!(["t/in"]));
        assert_eq!(receiver["tags"]["apk.audio/capture-status"], json!(["identified"]));
        assert_eq!(receiver["tags"]["apk.audio/direction-basis"], json!(["drawn"]));
    }
}
