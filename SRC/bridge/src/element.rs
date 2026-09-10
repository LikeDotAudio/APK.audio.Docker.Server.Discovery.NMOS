// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! What is on the bus, read as a thing rather than as a topic.
//!
//! An **element** is one addressable thing the DataBus carries traffic about:
//! an ESP32 node, a fader, a desktop probe, a VISA instrument. This module owns
//! the whole of turning `(topic, payload)` into one, and nothing here knows
//! that NMOS exists — `nmos.rs` is the other side of that wall.
//!
//! # Two roots, and why only two
//!
//! `contracts/src/topics/tree.ts` declares fourteen topic families. Two of them
//! name things on the bench:
//!
//! ```text
//! APK.audio/Discovery/{protocol}/{deviceId}        one DeviceRecord per device
//! APK.audio/System/BareMetal/{target}/{...path}    the bench's own hardware
//! ```
//!
//! The other twelve are not elements and are deliberately not read.
//! `System/Protocols/{proto}/config` is an AGENT — software this repository
//! runs — and registering one as an NMOS device would put `apk:audio:mqtt` in a
//! plant controller's device list beside a real oscilloscope. `Gui/…` is a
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
//! behaviour to read. So the class and model strings are matched against the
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

use serde::Deserialize;
use std::collections::BTreeSet;

pub const DISCOVERY_ROOT: &str = "APK.audio/Discovery/";
pub const BAREMETAL_ROOT: &str = "APK.audio/System/BareMetal/";

/// What the bridge subscribes to. Two roots, for the reason in the header.
pub const SUBSCRIPTIONS: [&str; 2] = ["APK.audio/Discovery/+/+", "APK.audio/System/BareMetal/#"];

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
            "{}|{}|{}|{}|{}|{}|{}",
            self.label,
            self.direction.label(),
            self.basis.label(),
            self.evidence.label(),
            self.make,
            self.model,
            self.class,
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

/// The DeviceRecord fields this bridge reads.
///
/// A PERMISSIVE MIRROR of `contracts/rust/src/gen/device_record.rs`, and every
/// field is optional on purpose. The generated type is a validator: it refuses
/// a document whose `deviceId` does not match a regex, and refusing is right
/// for the agent that WRITES the record. This one reads records other agents
/// wrote, and a bridge that goes dark because somebody added a field, or shipped
/// a serial number with a space in it, has turned a cosmetic defect into an
/// outage. So: read what is there, name the element after what identifies it,
/// and let the rest through.
///
/// Twin, and therefore a fork — see this crate's `Cargo.toml` for why the real
/// type could not be imported.
#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct DeviceRecordView {
    pub protocol: String,
    #[serde(rename = "deviceId")]
    pub device_id: String,
    #[serde(rename = "deviceClass")]
    pub device_class: String,
    pub make: String,
    pub model: String,
    pub serial: String,
    pub address: String,
    /// `discovered` | `identified` | `unresponsive` | `stale` | `removed`
    pub status: String,
}

/// What a topic's last segment says about the element above it.
///
/// A topic's last segment describes; everything above it names. This match IS
/// the closed set of segments known to be a statement rather than a name, and
/// it is the only copy — a `LEAVES` constant beside it would be a second list
/// to keep in step, which is the defect the `topic_listen` sweep in
/// `APK:DOCKERS/APK:BareMetal/SRC/Cargo.toml` records at length.
///
/// An UNKNOWN last segment is still stripped: `PI/{host}/web/dashboard` yields
/// the element `PI/{host}/web`, which is imprecise and is the price of an OPEN
/// tail. `contracts/src/topics/tree.ts` explains why that tail cannot be
/// bounded — four of the six bare-metal targets are addressed by host and two
/// are single devices with no host segment at all.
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
/// `None` is returned for a topic outside the two roots and for a topic that
/// names a root with nothing under it. An EMPTY payload is not `None`: it is a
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
    /// The record said the device is gone. Distinct from `cleared`: one is the
    /// broker forgetting, the other is a hunter reporting.
    pub removed: bool,
}

/// Read one message.
pub fn observe(topic: &str, payload: &[u8]) -> Option<Observation> {
    if let Some(rest) = topic.strip_prefix(DISCOVERY_ROOT) {
        return observe_discovery(topic, rest, payload);
    }
    if let Some(rest) = topic.strip_prefix(BAREMETAL_ROOT) {
        return observe_baremetal(topic, rest, payload);
    }
    None
}

fn observe_discovery(topic: &str, rest: &str, payload: &[u8]) -> Option<Observation> {
    let (protocol, device_id) = rest.split_once('/')?;
    if protocol.is_empty() || device_id.is_empty() {
        return None;
    }
    let key = format!("Discovery/{protocol}/{device_id}");
    let cleared = payload.is_empty();

    let record: DeviceRecordView = if cleared {
        DeviceRecordView::default()
    } else {
        serde_json::from_slice(payload).unwrap_or_default()
    };

    // The strings a class is read out of, most specific first. `deviceClass` is
    // what `known_devices.rs` resolved the model to and is the intended answer;
    // model and the device id are what is left when nothing resolved it.
    let text = format!("{} {} {}", record.device_class, record.model, device_id);

    Some(Observation {
        key,
        topic: topic.to_string(),
        origin: Origin::Discovery {
            protocol: protocol.to_string(),
            device_id: device_id.to_string(),
        },
        direction: infer_direction(&text),
        basis: Basis::Inferred,
        // `discovered` and `identified` are a hunter saying it can see the box
        // NOW. `unresponsive` and `stale` are it saying the row is all that is
        // left, which is a declaration and not a sighting.
        evidence: match record.status.as_str() {
            "discovered" | "identified" => Some(Evidence::Live),
            "" => None,
            _ => Some(Evidence::Declared),
        },
        make: record.make,
        model: record.model,
        class: record.device_class,
        cleared,
        removed: record.status == "removed",
    })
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
        },
    };

    element.direction = element.direction.merge(o.direction);
    if let Some(evidence) = o.evidence {
        element.evidence = element.evidence.max(evidence);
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

    #[test]
    fn a_scope_is_a_destination() {
        // The rule as it was asked for, in the words it was asked in.
        let record = r#"{"protocol":"visa","deviceId":"visa:DS1104Z","deviceClass":"Oscilloscope",
                         "make":"Rigol","model":"DS1104Z","status":"identified"}"#;
        let o = obs("APK.audio/Discovery/visa/visa:DS1104Z", record);
        assert_eq!(o.direction, Direction::DESTINATION);
        assert_eq!(o.basis, Basis::Inferred);
        assert_eq!(o.evidence, Some(Evidence::Live));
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
    fn a_stale_record_is_a_declaration_and_a_removed_one_says_so() {
        let stale = r#"{"protocol":"visa","deviceId":"visa:x","status":"stale"}"#;
        assert_eq!(obs("APK.audio/Discovery/visa/visa:x", stale).evidence, Some(Evidence::Declared));

        let removed = r#"{"protocol":"visa","deviceId":"visa:x","status":"removed"}"#;
        let o = obs("APK.audio/Discovery/visa/visa:x", removed);
        assert!(o.removed);
    }

    #[test]
    fn a_malformed_record_is_read_as_far_as_it_goes_rather_than_dropped() {
        // The permissive-mirror claim in `DeviceRecordView`, asserted. A device
        // that is on the bus with a broken document is still a device that is
        // there, and the bridge must not go dark over somebody else's edit.
        let o = obs("APK.audio/Discovery/visa/visa:x", "not json at all");
        assert_eq!(o.key, "Discovery/visa/visa:x");
        assert_eq!(o.evidence, None);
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
}
