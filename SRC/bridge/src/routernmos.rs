// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The HP 3235's ports, written as IS-04 resources.
//!
//! `benchnmos.rs` turns a drawn BOX into resources; this turns a routed PORT
//! into them, and it is the same shape one level down: Node → Device → Source /
//! Flow / Sender for what leaves, Receiver for what arrives.
//!
//! ```text
//!   the frame   one node          the mainframe
//!   a card      one device        the thing you pull out of a slot
//!   a bank      the group hint    where the jack sits on that card
//!   a port      sender OR receiver
//! ```
//!
//! # What must never be registered, and why it is not a filter here
//!
//! **A backplane trunk announced as a port is a lie a controller will act on.**
//! It would route onto `AB0` and believe it had patched something. So the four
//! analog buses, the bank ties and the bank commons are dropped in
//! [`crate::router::load`] — before this file ever sees them — rather than
//! filtered at the point of registration. A filter can be forgotten at one call
//! site; a type that never carried them cannot be.
//!
//! `withheld()` on the frame is what says so out loud: 135 relay positions
//! across the mux cards, **107** announced, 28 with no jack behind them.
//!
//! # This node IS the bench, and that is the difference from the simulation
//!
//! `benchnmos.rs` says `simulated: true` in three places because it announces 94
//! boxes that do not exist. These 107 ports DO exist — they are jacks on a frame
//! in the room — so nothing here claims otherwise. What it does carry is
//! `apk.audio/direction-basis`, the same tag with a third and fourth value:
//! `stated` where the sheet said which way the port faces, `derived` where the
//! shape of the card settled it. `benchnmos.rs` writes `drawn` and `nmos.rs`
//! writes `measured`/`inferred`; a controller reading all three nodes sorts four
//! values without knowing there are three producers.
//!
//! # No IS-05
//!
//! `controls` is empty and every `subscription` is `{ receiver_id: null, active:
//! false }`. The frame is switched over SCPI on a GPIB gateway, not over IS-05,
//! and a control href here would 404 on first use. Announcing the ports is
//! saying what is there; it is not offering to patch them.

use crate::ids::resource_id;
use crate::nmos::NodeIdentity;
use crate::nmos::{API_VERSION, FORMAT, MEDIA_TYPE, TRANSPORT};
use crate::router::{Card, Frame, Port};
use serde_json::{json, Map, Value};

/// How every id under this node is keyed. One string, one place: an id derived
/// two ways is two rows in the registry for one jack.
fn key(model: &str, what: &str) -> String {
    format!("Router/{model}/{what}")
}

pub fn node_identity(
    label_prefix: &str,
    frame: &Frame,
    host: &str,
    port: u16,
    hostname: impl Into<String>,
) -> NodeIdentity {
    let model = if frame.model.is_empty() { "3235" } else { &frame.model };
    NodeIdentity {
        // Keyed on the model and the address it is served from, so two frames
        // on one bench are two nodes rather than one that overwrites the other.
        id: resource_id("node", &format!("router:{model}@{host}:{port}")),
        label: format!("{label_prefix}Router:{model}"),
        description: format!(
            "{} — every port of the frame, one device per card. \
             Switched over SCPI, not IS-05.",
            if frame.description.is_empty() { model } else { &frame.description }
        ),
        host: host.to_string(),
        port,
        hostname: hostname.into(),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Announcement<'a> {
    pub node_id: &'a str,
    pub model: &'a str,
    /// The workbook the map was built from, verbatim.
    pub source: &'a str,
    pub label_prefix: &'a str,
}

impl<'a> Announcement<'a> {
    pub fn card_label(&self, card: &Card) -> String {
        // The SLOT first, because that is what the instrument answers to and
        // what a person types into a channel address. The sheet's label
        // follows, because `card 4` alone tells nobody which snake it is.
        let slot = card
            .slot
            .map(|s| s.to_string())
            .unwrap_or_else(|| "-".to_string());
        format!("{}Router:{}:card{slot} · {}", self.label_prefix, self.model, card.label)
    }
}

fn frame_tags(announcement: &Announcement) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("apk.audio/origin".into(), json!(["router"]));
    map.insert("apk.audio/model".into(), json!([announcement.model]));
    map.insert("apk.audio/source".into(), json!([announcement.source]));
    map
}

fn card_tags(announcement: &Announcement, card: &Card) -> Map<String, Value> {
    let mut map = frame_tags(announcement);
    if let Some(slot) = card.slot {
        map.insert("apk.audio/card-slot".into(), json!([slot.to_string()]));
    }
    // The sheet's own `Card` column, carried BESIDE the slot and never as the
    // identity. They disagree on two of the three labelled cards, and the
    // disagreement is evidence worth publishing rather than a discrepancy to
    // resolve silently. PLAN-355.01.
    if let Some(number) = card.card_number {
        map.insert("apk.audio/card-sheet-number".into(), json!([number.to_string()]));
    }
    if !card.kind.is_empty() {
        map.insert("apk.audio/card-kind".into(), json!([card.kind]));
    }
    if !card.module.is_empty() {
        map.insert("apk.audio/card-module".into(), json!([card.module]));
    }
    if !card.sheet.is_empty() {
        map.insert("apk.audio/card-sheet".into(), json!([card.sheet]));
    }
    map
}

fn port_tags(announcement: &Announcement, card: &Card, port: &Port, role: &str) -> Value {
    let mut map = card_tags(announcement, card);
    map.insert("apk.audio/direction".into(), json!([port.facing.label()]));
    map.insert("apk.audio/direction-basis".into(), json!([port.direction_basis]));
    map.insert("apk.audio/domain".into(), json!([port.domain]));
    map.insert("apk.audio/channel".into(), json!([port.channel]));
    if let Some(bank) = port.bank {
        map.insert("apk.audio/bank".into(), json!([bank.to_string()]));
    }
    if let Some(relay) = port.relay {
        map.insert("apk.audio/relay".into(), json!([relay.to_string()]));
    }
    if let Some(address) = port.address {
        // What you send the frame to close this relay. The one field that makes
        // the resource actionable by anything that speaks to the instrument.
        map.insert("apk.audio/channel-address".into(), json!([address.to_string()]));
    }
    if !port.bus.is_empty() {
        // The trunk this jack can reach — NOT a resource of its own, for the
        // reason the module header gives.
        map.insert("apk.audio/bus".into(), json!([port.bus]));
    }
    if !port.connected.is_empty() {
        map.insert("apk.audio/connected".into(), json!([port.connected]));
    }
    // The BANK is the bracket, because that is the grouping a person sees on
    // the card and the one two ports share a common connector across.
    let bracket = match port.bank {
        Some(bank) => format!("{}:bank{bank}", announcement.card_label(card)),
        None => announcement.card_label(card),
    };
    map.insert(
        "urn:x-nmos:tag:grouphint/v1.0".into(),
        json!([format!("{bracket}:{role}")]),
    );
    Value::Object(map)
}

pub fn node_resource(identity: &NodeIdentity, announcement: &Announcement, version: &str) -> Value {
    json!({
        "id": identity.id,
        "version": version,
        "label": identity.label,
        "description": identity.description,
        "tags": Value::Object(frame_tags(announcement)),
        "href": identity.href(),
        "hostname": identity.hostname,
        "api": {
            "versions": [API_VERSION],
            "endpoints": [{ "host": identity.host, "port": identity.port, "protocol": "http" }],
        },
        "caps": {},
        "services": [],
        // Empty for the reason nmos.rs gives: there is no PTP clock here and no
        // NIC this node can name. The frame is reached over a GPIB gateway.
        "clocks": [],
        "interfaces": [],
    })
}

/// One card's resources, parents first.
#[derive(Debug, Clone)]
pub struct CardResources {
    pub device: Value,
    pub children: Vec<(&'static str, Value)>,
}

impl CardResources {
    pub fn in_registration_order(&self) -> Vec<(&'static str, &Value)> {
        let mut out: Vec<(&'static str, &Value)> = vec![("device", &self.device)];
        out.extend(self.children.iter().map(|(kind, value)| (*kind, value)));
        out
    }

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

pub fn resources_for(announcement: &Announcement, card: &Card, version: &str) -> CardResources {
    let card_key = key(announcement.model, &card.id);
    let device_id = resource_id("device", &card_key);
    let label = announcement.card_label(card);

    let mut tags = card_tags(announcement, card);
    tags.insert(
        "urn:x-nmos:tag:grouphint/v1.0".into(),
        json!([format!("{label}:device")]),
    );

    let device = json!({
        "id": device_id,
        "version": version,
        "label": label,
        "description": format!(
            "{} — {} port(s) with a connector behind them.",
            if card.module.is_empty() { card.kind.as_str() } else { card.module.as_str() },
            card.ports.len()
        ),
        "tags": Value::Object(tags),
        "node_id": announcement.node_id,
        "type": "urn:x-nmos:device:generic",
        // Left empty for the reason nmos.rs gives: a device naming a sender the
        // registry has not seen yet fails referential integrity at
        // registration time, and the Query API answers it from the senders.
        "senders": [],
        "receivers": [],
        "controls": [],
    });

    let mut children: Vec<(&'static str, Value)> = Vec::new();
    for port in &card.ports {
        let port_key = key(announcement.model, &port.key);
        let port_label = format!("{label} · {}", port.label);

        if port.facing.sends() {
            let source_id = resource_id("source", &port_key);
            let flow_id = resource_id("flow", &port_key);
            let tags = port_tags(announcement, card, port, "source");
            children.push((
                "source",
                json!({
                    "id": source_id,
                    "version": version,
                    "label": port_label,
                    "description": describe(port),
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
                    "label": port_label,
                    "description": describe(port),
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
                    "id": resource_id("sender", &port_key),
                    "version": version,
                    "label": port_label,
                    "description": describe(port),
                    "tags": tags,
                    "flow_id": flow_id,
                    "transport": TRANSPORT,
                    "device_id": device_id,
                    // No SDP: this is a jack on a frame, not an RTP stream.
                    "manifest_href": null,
                    "interface_bindings": [],
                    "subscription": { "receiver_id": null, "active": false },
                }),
            ));
        }

        if port.facing.receives() {
            children.push((
                "receiver",
                json!({
                    "id": resource_id("receiver", &port_key),
                    "version": version,
                    "label": port_label,
                    "description": describe(port),
                    "tags": port_tags(announcement, card, port, "receiver"),
                    "device_id": device_id,
                    "transport": TRANSPORT,
                    "interface_bindings": [],
                    "format": FORMAT,
                    "caps": { "media_types": [MEDIA_TYPE] },
                    "subscription": { "sender_id": null, "active": false },
                }),
            ));
        }
        // A port whose direction the sheet did not state gets NEITHER. It is
        // counted and reported, and it is not guessed into a half of the
        // registry it may not belong in -- the same refusal `Facing::Unstated`
        // exists for.
    }

    CardResources { device, children }
}

fn describe(port: &Port) -> String {
    let mut text = format!("{} — {}", port.channel, port.card_label);
    if let (Some(bank), Some(relay)) = (port.bank, port.relay) {
        text.push_str(&format!(", bank {bank} relay {relay}"));
    }
    if let Some(address) = port.address {
        text.push_str(&format!(", channel {address}"));
    }
    if !port.bus.is_empty() {
        text.push_str(&format!(", bus {}", port.bus));
    }
    text.push_str(&format!(" (direction {})", port.direction_basis));
    text
}

/// Every card's resources, in the order they must be registered.
///
/// A card that yields no routable resource is NOT registered. The GP relay card
/// is the case: 12 real closures — bench switching and mains — that the sheet
/// gives no direction, so none of them becomes a sender or a receiver, and what
/// is left is a device with nothing under it. An empty device is a claim that
/// there is something to route here and there is not.
///
/// It is dropped rather than hidden: [`withheld_cards`] counts it, `--dry-run`
/// prints it, and the checker asserts the number. The closures are still filed
/// as capture points by `build_capture_points.py`, which is where a switch
/// closure belongs — you measure whether it closed, you do not route it.
pub fn plan(announcement: &Announcement, frame: &Frame, version: &str) -> Vec<CardResources> {
    frame
        .cards
        .iter()
        .filter(|card| !card.ports.is_empty())
        .map(|card| resources_for(announcement, card, version))
        .filter(|resources| !resources.children.is_empty())
        .collect()
}

/// Cards the plan leaves out, and why there is a number for it at all: a card
/// silently absent from a registry reads as a card that is not in the frame.
pub fn withheld_cards(announcement: &Announcement, frame: &Frame) -> Vec<String> {
    frame
        .cards
        .iter()
        .filter(|card| {
            card.ports.is_empty()
                || resources_for(announcement, card, "0:0").children.is_empty()
        })
        .map(|card| {
            format!(
                "{} — {} port(s), none with a stated direction",
                if card.label.is_empty() { &card.id } else { &card.label },
                card.ports.len()
            )
        })
        .collect()
}
