// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! What is on the bus, read as a thing rather than as a topic.
//!
//! An **element** is one addressable thing the DataBus carries traffic about:
//! an ESP32 node, a fader, a desktop probe, a VISA instrument. This module owns
//! the whole of turning `(topic, payload)` into one, and nothing here knows
//! that NMOS exists — `nmos.rs` is the other side of that wall.
//!
//! # Two kinds of element, and why only two
//!
//! `contracts/src/topics/tree.ts` declares fourteen topic families. Two kinds
//! of thing on them are the bench:
//!
//! ```text
//! APK.audio/System/BareMetal/{target}/{...path}        the bench's own hardware
//! APK.audio/Discovery/{protocol}/{deviceId}            a found device's PRESENCE
//!   + APK.audio/System/Protocols/{proto}/Device/…      the same device's IDENTITY
//! ```
//!
//! A DISCOVERED DEVICE IS TWO DOCUMENTS. Since PLAN-3318.01 the Discovery topic
//! carries only `lastOnline` / `lastOffline` / `lastDiscovered`; make, model and
//! class moved to the hunter's own `Device/…` topics, tied back by a
//! `presence_topic` link. Reading the Discovery topic alone registered IS-04
//! Devices with no identity and a direction guessed from the id. The join is
//! `discovered.rs`, which is stateful and so is fed by `catalog.rs`; this file
//! turns what the join says into an [`Observation`] with [`observe_sighting`].
//! PLAN-3367.01.
//!
//! Everything else is not an element and is deliberately not read.
//! `System/Protocols/{proto}/config` is an AGENT — software this repository
//! runs — and registering one as an NMOS device would put `apk:audio:mqtt` in a
//! plant controller's device list beside a real oscilloscope. Only the
//! `Device/` subtree under a protocol is read, and only through its link. `Gui/…` is a
//! drawing of a thing, which `capturePoint`'s own note in that file already
//! separates from the thing. `System/Agents/…` is liveness about the same
//! software. An element is hardware, or it is a device some hunter found; it is
//! not a process.
//!
//! # Direction is MEASURED where it can be, and inferred where it cannot
//!
//! Nothing on the bus declares whether a thing is a source or a sink. So:
//!
//! **Bare metal — measured.** What an element does on the bus is a fact about
//! it. A `status` or `telemetry` leaf is the element EMITTING, which makes it a
//! sender. A `command`, `control` or `enable` leaf is the element being
//! ADDRESSED, which makes it a receiver. Most are both, and that is the true
//! answer rather than a hedge.
//!
//! **Discovered instruments — inferred.** A VISA row is a row; there is no bus
//! behaviour to read. So the class, model, name and the hunter's own filing
//! path (`Speaker/Basement_speaker`) are matched against the
//! table below: a scope, an analyzer or a meter takes signal in and is a
//! destination; a generator, an AWG or a supply puts signal out and is a
//! source; an SMU is both by construction. Every resource classified this way
//! carries `apk.audio/direction-basis: inferred` in its NMOS tags, because a
//! guess presented as a measurement is the thing this repository keeps finding
//! in its own history.
//!
//! # Declared is not alive
//!
//! `DataBus/check-in/bus-check-in.js` spends a page on this and it applies
//! unchanged one layer down: a retained `config` is a thing DECLARING itself,
//! and `mqtt_agent.py` published a retained `{"state":"ONLINE"}` for fourteen
//! managers while running none of them. So `config` alone sets
//! [`Evidence::Declared`], only `status` and `telemetry` set [`Evidence::Live`],
//! and `nmos.rs` stamps a declared element's Sender and Receiver
//! `apk.audio/endpoint-basis: declared`. NMOS has no third state; the bridge
//! writes the missing word into a tag rather than asserting the second state
//! or hiding the element behind an absence.
//!
//! A retained `enable` does NOT make an element live, and that is the subtle
//! one: `enable` is a sticky setpoint written by a WIDGET, so it is evidence
//! that a panel exists. It still proves the element is addressable, so it sets
//! the receiver direction while leaving the evidence alone.

use crate::discovered::{DISCOVERY_ROOT, PROTOCOLS_ROOT, Sighting};
use apkaudio_contracts::topics;
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// `APK.audio/System/BareMetal/` — the head of the contracts' bare-metal
/// family, read off its wildcard builder rather than spelled here.
pub static BAREMETAL_ROOT: LazyLock<String> = LazyLock::new(|| {
    topics::baremetal_wildcard(None).expect("the bare baremetal wildcard is always valid").trim_end_matches('#').to_string()
});

/// What the bridge subscribes to, for the reason in the header. The middle one
/// is the identity half of a discovered device; `Device/#` rather than `#` so
/// no agent's `config` or `status` is ever in hand to be mistaken for one.
/// Built on the contracts' roots (2026-10-30 audit): these three filters ARE
/// the bus topic families this crate reads — CONTRACTS.md lists them, and a
/// rename in Discovery is a breaking change here (bump the crate's MINOR).
pub static SUBSCRIPTIONS: LazyLock<[String; 3]> = LazyLock::new(|| {
    [
        format!("{}+/+", DISCOVERY_ROOT.as_str()),
        format!("{}+/Device/#", PROTOCOLS_ROOT.as_str()),
        topics::baremetal_wildcard(None).expect("the bare baremetal wildcard is always valid"),
    ]
});

/// How a subscription's replay must be delivered. A domain word, so this file
/// knows nothing of the MQTT client — `bus.rs` maps it to a QoS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// Fire and forget: a bulk retained replay that a broker queue would cap.
    Unqueued,
    /// Acknowledged: few topics, each of which must arrive.
    Acknowledged,
}

/// How each subscription is delivered.
///
/// THE IDENTITY SUBTREE IS QoS 0, AND THAT IS MEASURED, NOT TASTE. On this
/// bench `System/Protocols/+/Device/#` replays ~2,200 retained topics — every
/// VISA `Reading/…` included. At QoS 1 each one is queued for the client, and
/// mosquitto drops what passes `max_queued_messages` (1000 by default): on
/// 2026-09-27 the Dante and PlayStation leaves never arrived and neither device
/// registered, while `mosquitto_sub` (QoS 0) saw every one. A QoS 0 replay is
/// written straight to the socket and is not capped. Losing a leaf on a local
/// broker is not the risk; losing half the replay was.
pub fn subscription_delivery(filter: &str) -> Delivery {
    if filter.contains("/Device/") { Delivery::Unqueued } else { Delivery::Acknowledged }
}

/// Which way signal or control moves through an element.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Direction {
    /// The element puts something out — it earns a Sender.
    pub source: bool,
    /// The element takes something in — it earns a Receiver.
    pub destination: bool,
}

impl Direction {
    pub const NEITHER: Direction = Direction { source: false, destination: false };
    pub const SOURCE: Direction = Direction { source: true, destination: false };
    pub const DESTINATION: Direction = Direction { source: false, destination: true };
    pub const BOTH: Direction = Direction { source: true, destination: true };

    fn merge(self, other: Direction) -> Direction {
        Direction { source: self.source || other.source, destination: self.destination || other.destination }
    }

    pub fn label(self) -> &'static str {
        match (self.source, self.destination) {
            (true, true) => "source+destination",
            (true, false) => "source",
            (false, true) => "destination",
            (false, false) => "undirected",
        }
    }
}

/// How the direction above was arrived at. Carried onto every NMOS resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// Read off what the element does on the bus.
    Measured,
    /// Matched from a class or model string against [`KEYWORDS`].
    Inferred,
}

impl Basis {
    pub fn label(self) -> &'static str {
        match self {
            Basis::Measured => "measured",
            Basis::Inferred => "inferred",
        }
    }
}

/// Whether anything has proved this element is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Evidence {
    /// It declared itself and nothing has seen it since.
    Declared,
    /// It has reported state or telemetry.
    Live,
}

impl Evidence {
    pub fn label(self) -> &'static str {
        match self {
            Evidence::Declared => "config",
            Evidence::Live => "status",
        }
    }
}

/// Where an element came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// `APK.audio/Discovery/{protocol}/{deviceId}` — a hunter found it.
    Discovery { protocol: String, device_id: String },
    /// `APK.audio/System/BareMetal/{...path}` — it is on this bench.
    BareMetal { path: String },
}

/// One thing on the bus, as much as the bus has said about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    /// Stable identity. Every NMOS id for this element is derived from it, so
    /// it must not change while the element is the same element.
    pub key: String,
    /// `APK:audio:…` — what a controller shows a human.
    pub label: String,
    pub origin: Origin,
    pub direction: Direction,
    pub basis: Basis,
    pub evidence: Evidence,
    pub make: String,
    pub model: String,
    pub class: String,
    /// The topics this element has been seen on. Provenance, published as a tag
    /// so a reader of the registry can get back to the wire.
    pub topics: BTreeSet<String>,
    /// The NetBox device this element is, when the inventory holds it. Set by
    /// the catalog (`netbox.rs`), never by an observation.
    pub netbox_id: Option<u64>,
}

impl Element {
    /// The part of an element that changes what gets registered.
    ///
    /// Compared before every re-registration. `MonitorProbes/…/telemetry`
    /// arrives at rate and says nothing new about the SHAPE of the device, and
    /// a bridge that POSTed six resources per telemetry frame would be a
    /// registry flood dressed as discovery — the same defect `apkaudio-nmos`
    /// records against its own earlier self, one protocol over.
    pub fn fingerprint(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{:?}",
            self.label,
            self.direction.label(),
            self.basis.label(),
            self.evidence.label(),
            self.make,
            self.model,
            self.class,
            self.netbox_id,
        )
    }

    /// One line for the log, and for `--dry-run`.
    pub fn summary(&self) -> String {
        format!(
            "{:<44} {:<18} {:<8} {:<9} {}",
            self.label,
            self.direction.label(),
            self.basis.label(),
            self.evidence.label(),
            if self.class.is_empty() { "-" } else { &self.class },
        )
    }
}

/// What a topic's last segment says about the element above it.
///
/// A topic's last segment describes; everything above it names. This match IS
/// the closed set of segments known to be a statement rather than a name, and
/// it is the only copy — a `LEAVES` constant beside it would be a second list
/// to keep in step, which is the defect the `topic_listen` sweep in
/// `APK:PODS/APK:BareMetal/SRC/Cargo.toml` records at length.
///
/// An UNKNOWN last segment is still stripped: `PI/{host}/web/dashboard` yields
/// the element `PI/{host}/web`, which is imprecise and is the price of an OPEN
/// tail. `contracts/src/topics/tree.ts` explains why that tail cannot be
/// bounded — four of the six bare-metal targets are addressed by host and two
/// are single devices with no host segment at all.
/// [`leaf_meaning`] as the words the catalog document publishes, so a reader
/// renders the bridge's decision for a leaf instead of transcribing the match.
pub fn leaf_verdict(leaf: &str) -> (&'static str, &'static str) {
    let (direction, evidence) = leaf_meaning(leaf);
    (direction.label(), evidence.map(Evidence::label).unwrap_or("none"))
}

fn leaf_meaning(leaf: &str) -> (Direction, Option<Evidence>) {
    match leaf {
        // The element emitting. Proof it is running, and a sender.
        "status" | "telemetry" => (Direction::SOURCE, Some(Evidence::Live)),
        // The element being addressed. A receiver — but a widget wrote it, so
        // it proves nothing about whether anything is listening.
        "command" | "control" | "enable" => (Direction::DESTINATION, None),
        // A declaration and nothing more.
        "config" => (Direction::NEITHER, Some(Evidence::Declared)),
        // Something we do not have a rule for. It is traffic about the element,
        // so the element exists; it is not evidence of anything else.
        _ => (Direction::NEITHER, None),
    }
}

/// Class and model words that say which way an instrument faces.
///
/// Consulted ONLY for discovered instruments, where there is no bus behaviour
/// to measure. Ordered longest-match-first at use, and `both` is tested before
/// the other two because "sourcemeter" contains "source" and "meter" and is
/// neither.
pub const KEYWORDS: [(&str, Direction); 34] = [
    // Both, by construction. Tested first.
    ("sourcemeter", Direction::BOTH),
    ("source measure", Direction::BOTH),
    ("smu", Direction::BOTH),
    ("transceiver", Direction::BOTH),
    ("codec", Direction::BOTH),
    ("interface", Direction::BOTH),
    ("gateway", Direction::BOTH),
    // It takes signal in. "If it finds a scope it knows it is a destination."
    ("oscilloscope", Direction::DESTINATION),
    ("scope", Direction::DESTINATION),
    ("analyzer", Direction::DESTINATION),
    ("analyser", Direction::DESTINATION),
    ("spectrum", Direction::DESTINATION),
    ("multimeter", Direction::DESTINATION),
    ("dmm", Direction::DESTINATION),
    ("voltmeter", Direction::DESTINATION),
    ("meter", Direction::DESTINATION),
    ("counter", Direction::DESTINATION),
    ("logger", Direction::DESTINATION),
    ("recorder", Direction::DESTINATION),
    ("loudspeaker", Direction::DESTINATION),
    ("speaker", Direction::DESTINATION),
    ("load", Direction::DESTINATION),
    ("display", Direction::DESTINATION),
    // It puts signal out.
    ("generator", Direction::SOURCE),
    ("awg", Direction::SOURCE),
    ("arbitrary", Direction::SOURCE),
    ("oscillator", Direction::SOURCE),
    ("synthesizer", Direction::SOURCE),
    ("microphone", Direction::SOURCE),
    ("player", Direction::SOURCE),
    ("supply", Direction::SOURCE),
    ("psu", Direction::SOURCE),
    ("reference", Direction::SOURCE),
    ("clock", Direction::SOURCE),
];

/// Which way an instrument faces, by what it is called.
///
/// Returns [`Direction::NEITHER`] for a string that matches nothing, and that
/// is the honest answer rather than a default: `known_devices.rs` one directory
/// over answers an unrecognised model with `"Unknown Instrument"` for the same
/// reason. An undirected device is still registered — it is a box that is
/// there — and its endpoints say `declared` until something proves which way
/// it points.
pub fn infer_direction(text: &str) -> Direction {
    let haystack = text.to_ascii_lowercase();
    for (word, direction) in KEYWORDS {
        if haystack.contains(word) {
            return direction;
        }
    }
    Direction::NEITHER
}

/// `APK:audio:` plus the element's path, in the repository's own naming.
///
/// `APK:audio:WebPortal` and `APK:audio:komand` are directories in this tree;
/// this is the same name for the same reason, so a device in a plant controller
/// reads as one of ours at a glance. `/` becomes `:` because a topic path and a
/// name are the same nesting written two ways, and anything outside
/// `[A-Za-z0-9._:-]` becomes `-` so the label survives a JSON round trip and a
/// URL without quoting.
pub fn label_for(prefix: &str, path: &str) -> String {
    let mut out = String::with_capacity(prefix.len() + path.len());
    out.push_str(prefix);
    for ch in path.chars() {
        match ch {
            '/' => out.push(':'),
            c if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-') => out.push(c),
            _ => out.push('-'),
        }
    }
    out
}

/// What a single message says about one element, or nothing at all.
///
/// `None` is returned for a topic outside `BareMetal/` and for a topic that
/// names the root with nothing under it. A discovered device is never read
/// from one message — see [`observe_sighting`]. An EMPTY payload is not `None`: it is a
/// retained topic being cleared, which is how the bus says a thing is gone, and
/// [`Observation::cleared`] carries that up to the catalog rather than losing
/// it here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub key: String,
    pub topic: String,
    pub origin: Origin,
    pub direction: Direction,
    pub basis: Basis,
    pub evidence: Option<Evidence>,
    pub make: String,
    pub model: String,
    pub class: String,
    /// The retained topic was deleted — the publisher is withdrawing the claim.
    pub cleared: bool,
    /// The device is not registerable any more — its link, its identity or its
    /// presence document went. Distinct from `cleared`: one is the broker
    /// forgetting one topic, the other is the join saying the device is gone.
    pub removed: bool,
}

/// Read one message.
pub fn observe(topic: &str, payload: &[u8]) -> Option<Observation> {
    let rest = topic.strip_prefix(BAREMETAL_ROOT.as_str())?;
    observe_baremetal(topic, rest, payload)
}

/// What the join says about one discovered device.
///
/// KEYED ON THE PRESENCE TOPIC, as the element always was, so the NMOS ids
/// derived from the key do not move for a device registered before the join.
/// Evidence is the presence rule and nothing else: online is `Live`, offline
/// is `Declared` — the bridge does not second-guess a document written only
/// on a transition. A sighting that is not [`Sighting::registerable`] comes
/// out `removed`, which the catalog turns into a withdrawal if it had one.
pub fn observe_sighting(s: &Sighting) -> Observation {
    let identity = &s.identity;
    // The strings a class is read out of, most specific first. The class is
    // what the hunter resolved the box to; the rest is what is left when it
    // resolved nothing, and the filing path is often the hunter's own class.
    let text = format!(
        "{} {} {} {} {}",
        identity.class,
        identity.notes,
        identity.model,
        identity.name,
        s.filed_under().join(" "),
    );
    Observation {
        key: format!("Discovery/{}/{}", s.protocol, s.device_id),
        topic: s.presence_topic.clone(),
        origin: Origin::Discovery { protocol: s.protocol.clone(), device_id: s.device_id.clone() },
        direction: infer_direction(&text),
        basis: Basis::Inferred,
        evidence: s.online.map(|online| if online { Evidence::Live } else { Evidence::Declared }),
        make: identity.make.clone(),
        model: identity.model.clone(),
        class: identity.class.clone(),
        cleared: false,
        removed: !s.registerable(),
    }
}

fn observe_baremetal(topic: &str, rest: &str, payload: &[u8]) -> Option<Observation> {
    // The last segment describes; everything above it names. A single segment
    // with nothing above it is a leaf with no element — `BareMetal/config`
    // would be the bare-metal tree declaring itself, not a device.
    let (path, leaf) = rest.rsplit_once('/')?;
    if path.is_empty() {
        return None;
    }
    let (direction, evidence) = leaf_meaning(leaf);

    Some(Observation {
        key: format!("BareMetal/{path}"),
        topic: topic.to_string(),
        origin: Origin::BareMetal { path: path.to_string() },
        direction,
        basis: Basis::Measured,
        // A cleared retained topic withdraws the claim; it must not also be
        // read as fresh evidence for it.
        evidence: if payload.is_empty() { None } else { evidence },
        make: String::new(),
        model: String::new(),
        class: String::new(),
        cleared: payload.is_empty(),
        removed: false,
    })
}

/// Fold an observation into what is already known about an element.
///
/// Directions ACCUMULATE and never retract: an element that has been seen both
/// emitting and being addressed is both, and a `config` arriving afterwards
/// does not make it undirected again. Evidence accumulates the same way and
/// only upward — once something has proved a thing is running, a later
/// declaration does not un-prove it. Withdrawal is the catalog's job, not this
/// function's, because withdrawal is about a WHOLE element going away.
pub fn fold(existing: Option<&Element>, o: &Observation, prefix: &str) -> Element {
    let mut element = match existing {
        Some(e) => e.clone(),
        None => Element {
            key: o.key.clone(),
            label: label_for(prefix, element_path(&o.origin)),
            origin: o.origin.clone(),
            direction: Direction::NEITHER,
            basis: o.basis,
            evidence: Evidence::Declared,
            make: String::new(),
            model: String::new(),
            class: String::new(),
            topics: BTreeSet::new(),
            netbox_id: None,
        },
    };

    element.direction = element.direction.merge(o.direction);
    match (&o.origin, o.evidence) {
        // A DISCOVERED DEVICE'S EVIDENCE IS REPLACED, NEVER ACCUMULATED. Each
        // sighting carries the whole presence statement, and a device that
        // went offline must read offline — the upward-only rule below is for
        // bare metal, where every leaf is one more fact about the same moment.
        (Origin::Discovery { .. }, Some(evidence)) => element.evidence = evidence,
        (_, Some(evidence)) => element.evidence = element.evidence.max(evidence),
        (_, None) => {}
    }
    // A measurement outranks an inference, never the other way round.
    if o.basis == Basis::Measured {
        element.basis = Basis::Measured;
    }
    if !o.make.is_empty() {
        element.make = o.make.clone();
    }
    if !o.model.is_empty() {
        element.model = o.model.clone();
    }
    if !o.class.is_empty() {
        element.class = o.class.clone();
    }
    element.topics.insert(o.topic.clone());
    element
}

/// The naming path under an origin's root.
fn element_path(origin: &Origin) -> &str {
    match origin {
        Origin::BareMetal { path } => path,
        Origin::Discovery { device_id, .. } => device_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(topic: &str, payload: &str) -> Observation {
        observe(topic, payload.as_bytes()).expect("an observation")
    }

    // ---------------------------------------------------------------- roots

    #[test]
    fn a_topic_outside_the_two_roots_is_not_an_element() {
        // The whole of the "an agent is not a device" rule, asserted. If this
        // ever passes, `apk:audio:mqtt` shows up in a plant controller's
        // device list beside a real oscilloscope.
        assert!(observe("APK.audio/System/Protocols/mqtt/config", b"{}").is_none());
        assert!(observe("APK.audio/System/Agents/nmos", b"{}").is_none());
        assert!(observe("APK.audio/Gui/Mixer/Desk/Strip/_unrouted/Level", b"0").is_none());
        assert!(observe("APK.audio/System/Heartbeat", b"{}").is_none());
        // And a presence document alone is no longer an element at all: it
        // carries no identity, and the join in `discovered.rs` is the only way
        // a discovered device reaches the catalog.
        assert!(observe("APK.audio/Discovery/visa/visa:x", b"{}").is_none());
    }

    #[test]
    fn a_leaf_with_nothing_above_it_names_no_element() {
        assert!(observe("APK.audio/System/BareMetal/config", b"{}").is_none());
        assert!(observe("APK.audio/Discovery/visa", b"{}").is_none());
    }

    // ------------------------------------------------- bare metal, measured

    #[test]
    fn the_live_bench_topics_resolve_to_the_elements_a_human_would_name() {
        // Measured off this bench on 2026-09-05 with `mosquitto_sub -F '%t'`.
        // Not invented: these six are what is retained on the broker.
        let cases = [
            ("APK.audio/System/BareMetal/ESP32_Beskar2d2/config", "BareMetal/ESP32_Beskar2d2"),
            ("APK.audio/System/BareMetal/HAL_Fader/config", "BareMetal/HAL_Fader"),
            ("APK.audio/System/BareMetal/HID/SpaceNavigator/config", "BareMetal/HID/SpaceNavigator"),
            (
                "APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/APK-Shop/status",
                "BareMetal/MonitorProbes/LinuxDesktop/APK-Shop",
            ),
            (
                "APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/APK-Shop/telemetry",
                "BareMetal/MonitorProbes/LinuxDesktop/APK-Shop",
            ),
            (
                "APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/config",
                "BareMetal/MonitorProbes/LinuxDesktop",
            ),
        ];
        for (topic, key) in cases {
            assert_eq!(obs(topic, "{}").key, key, "topic {topic}");
        }
    }

    #[test]
    fn status_and_telemetry_make_a_source_and_prove_it_is_alive() {
        let o = obs("APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/APK-Shop/telemetry", "{}");
        assert_eq!(o.direction, Direction::SOURCE);
        assert_eq!(o.evidence, Some(Evidence::Live));
        assert_eq!(o.basis, Basis::Measured);
    }

    #[test]
    fn a_command_leaf_makes_a_destination_but_proves_nothing_about_liveness() {
        // The subtle one, and the reason `enable` is in this test beside
        // `command`: a widget wrote it. It says the element is addressable, not
        // that anything is listening.
        for leaf in ["command", "control", "enable"] {
            let o = obs(&format!("APK.audio/System/BareMetal/HAL_Fader/{leaf}"), "1");
            assert_eq!(o.direction, Direction::DESTINATION, "leaf {leaf}");
            assert_eq!(o.evidence, None, "leaf {leaf}");
        }
    }

    #[test]
    fn config_alone_is_a_declaration_and_not_a_sighting() {
        let o = obs("APK.audio/System/BareMetal/ESP32_Beskar2d2/config", "{}");
        assert_eq!(o.evidence, Some(Evidence::Declared));
        assert_eq!(o.direction, Direction::NEITHER);
    }

    #[test]
    fn a_probe_that_both_reports_and_is_polled_ends_up_both() {
        // The case a keyword table gets wrong: "MonitorProbes" reads as a
        // destination by name and is measurably a source of telemetry.
        let key = "BareMetal/MonitorProbes/LinuxDesktop/APK-Shop";
        let root = "APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/APK-Shop";
        let mut element = None;
        for leaf in ["config", "telemetry", "control"] {
            let o = obs(&format!("{root}/{leaf}"), "{}");
            element = Some(fold(element.as_ref(), &o, "APK:audio:"));
        }
        let element = element.expect("an element");
        assert_eq!(element.key, key);
        assert_eq!(element.direction, Direction::BOTH);
        assert_eq!(element.evidence, Evidence::Live);
        assert_eq!(element.basis, Basis::Measured);
        assert_eq!(element.label, "APK:audio:MonitorProbes:LinuxDesktop:APK-Shop");
    }

    #[test]
    fn evidence_never_walks_back_down() {
        let root = "APK.audio/System/BareMetal/HAL_Fader";
        let live = fold(None, &obs(&format!("{root}/status"), "{}"), "APK:audio:");
        assert_eq!(live.evidence, Evidence::Live);
        let after = fold(Some(&live), &obs(&format!("{root}/config"), "{}"), "APK:audio:");
        assert_eq!(after.evidence, Evidence::Live, "a later config un-proved a sighting");
    }

    // ------------------------------------------------- discovery, inferred

    /// A sighting as the join would hand it over.
    fn sighting(class: &str, online: Option<bool>) -> Sighting {
        Sighting {
            presence_topic: "APK.audio/Discovery/visa/visa:DS1104Z".into(),
            protocol: "visa".into(),
            device_id: "visa:DS1104Z".into(),
            identity: crate::discovered::Identity {
                class: class.into(),
                make: "Rigol".into(),
                model: "DS1104Z".into(),
                ..Default::default()
            },
            prefixes: vec!["APK.audio/System/Protocols/visa/Device/Scope/DS1104Z/DevDS1104Z".into()],
            online,
        }
    }

    #[test]
    fn a_scope_is_a_destination() {
        // The rule as it was asked for, in the words it was asked in.
        let o = observe_sighting(&sighting("Oscilloscope", Some(true)));
        assert_eq!(o.key, "Discovery/visa/visa:DS1104Z", "the key the NMOS ids hang off moved");
        assert_eq!(o.direction, Direction::DESTINATION);
        assert_eq!(o.basis, Basis::Inferred);
        assert_eq!(o.evidence, Some(Evidence::Live));
        assert_eq!(o.make, "Rigol");
        assert!(!o.removed);
    }

    #[test]
    fn the_hunters_filing_path_is_read_when_there_is_no_class() {
        // `chromecast/Device/Speaker/…` — the hunter filed it; that is a class.
        let mut s = sighting("", Some(true));
        s.identity.model = "Google Home Mini".into();
        s.prefixes = vec!["APK.audio/System/Protocols/chromecast/Device/Speaker/Garage_speaker".into()];
        assert_eq!(observe_sighting(&s).direction, Direction::DESTINATION);
    }

    #[test]
    fn a_signal_generator_is_a_source_and_a_sourcemeter_is_both() {
        assert_eq!(infer_direction("Arbitrary Waveform Generator"), Direction::SOURCE);
        assert_eq!(infer_direction("Function Generator"), Direction::SOURCE);
        // The ordering trap: "sourcemeter" contains both "source" and "meter".
        assert_eq!(infer_direction("SourceMeter"), Direction::BOTH);
        assert_eq!(infer_direction("SMU"), Direction::BOTH);
        assert_eq!(infer_direction("Spectrum Analyzer"), Direction::DESTINATION);
        assert_eq!(infer_direction("6.5 Digit Multimeter"), Direction::DESTINATION);
    }

    #[test]
    fn an_unrecognised_instrument_is_undirected_rather_than_guessed() {
        assert_eq!(infer_direction("Unknown Instrument"), Direction::NEITHER);
        assert_eq!(infer_direction(""), Direction::NEITHER);
    }

    #[test]
    fn an_offline_device_is_a_declaration_and_an_unregisterable_one_is_removed() {
        let o = observe_sighting(&sighting("Oscilloscope", Some(false)));
        assert_eq!(o.evidence, Some(Evidence::Declared));
        assert!(!o.removed, "offline is not gone — it is still a box on the bench");

        // No presence document read: not registerable, so it is a removal.
        assert!(observe_sighting(&sighting("Oscilloscope", None)).removed);
    }

    #[test]
    fn going_offline_walks_a_discovered_devices_evidence_down() {
        // The one place evidence may fall: presence is a statement, not a pile.
        let live = fold(None, &observe_sighting(&sighting("Oscilloscope", Some(true))), "APK:audio:");
        assert_eq!(live.evidence, Evidence::Live);
        let off = fold(Some(&live), &observe_sighting(&sighting("Oscilloscope", Some(false))), "APK:audio:");
        assert_eq!(off.evidence, Evidence::Declared, "lastOffline > lastOnline must read offline");
    }

    // ------------------------------------------------------------ clearing

    #[test]
    fn an_empty_payload_is_a_withdrawal_and_not_a_sighting() {
        let o = observe("APK.audio/System/BareMetal/HAL_Fader/status", b"").expect("an observation");
        assert!(o.cleared);
        assert_eq!(o.evidence, None, "a cleared topic was read as fresh evidence");
    }

    // -------------------------------------------------------------- labels

    #[test]
    fn every_label_is_an_apk_audio_name() {
        assert_eq!(label_for("APK:audio:", "HAL_Fader"), "APK:audio:HAL_Fader");
        assert_eq!(label_for("APK:audio:", "HID/SpaceNavigator"), "APK:audio:HID:SpaceNavigator");
        // Anything that would need quoting in a URL or a JSON string is folded
        // to `-` rather than passed through.
        assert_eq!(label_for("APK:audio:", "a b/c\"d"), "APK:audio:a-b:c-d");
    }

    #[test]
    fn the_subscriptions_are_the_three_contract_families() {
        // What CONTRACTS.md "Bus topic families read" promises, byte for byte.
        assert_eq!(
            SUBSCRIPTIONS.as_slice(),
            ["APK.audio/Discovery/+/+", "APK.audio/System/Protocols/+/Device/#", "APK.audio/System/BareMetal/#"]
        );
        assert_eq!(BAREMETAL_ROOT.as_str(), "APK.audio/System/BareMetal/");
        assert_eq!(subscription_delivery(&SUBSCRIPTIONS[1]), Delivery::Unqueued);
        assert_eq!(subscription_delivery(&SUBSCRIPTIONS[0]), Delivery::Acknowledged);
    }
}
