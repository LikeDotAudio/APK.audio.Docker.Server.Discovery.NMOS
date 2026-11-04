// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! A discovered device, read from the TWO documents that now describe it.
//!
//! WHAT THIS OWNS. The join between a hunter's identity and its presence. Since
//! PLAN-3318.01 the retained `APK.audio/Discovery/{protocol}/{deviceId}` holds
//! exactly `lastOnline`, `lastOffline` and `lastDiscovered` — no make, no model,
//! no address. Identity lives on the hunter's own retained
//! `APK.audio/System/Protocols/{proto}/Device/…` topics, and the two are tied by
//! one link the plugin runner writes: `{device prefix}/presence_topic` = the
//! Discovery topic. PLAN-3367.01. Must not: know anything about NMOS, or name a
//! device, a make or a model anywhere in source — the join is the wire's own
//! link, and nothing here recognises a box by what it is called.
//!
//! ```text
//!   System/Protocols/dante/Device/Metro16-DANTE2AVB/manufacturer   PreSonus
//!   System/Protocols/dante/Device/Metro16-DANTE2AVB/model          Audinate DCM
//!   System/Protocols/dante/Device/Metro16-DANTE2AVB/presence_topic APK.audio/Discovery/dante/dante:00:0a:…
//!   Discovery/dante/dante:00:0a:…    {"lastOnline":…,"lastOffline":…,"lastDiscovered":…}
//! ```
//!
//! TWO SHAPES OF IDENTITY, BOTH MEASURED ON THIS BENCH 2026-09-27. Most hunters
//! write one scalar LEAF per field under the device prefix, as above. VISA
//! writes ONE JSON DOCUMENT at the prefix with `presence_topic` as a key inside
//! it (`…/visa/Device/LCR/4263A/Dev711 {"manufacturer":…,"presence_topic":…}`).
//! Both are read; neither is preferred, because both are the hunter speaking.
//!
//! IDENTITY IS KNOWN, OR THE DEVICE IS NOT REGISTERED. A link with nothing
//! beside it — `chromecast/Device/Speaker/Garage_speaker/presence_topic` and no
//! other retained leaf — says a device exists and nothing about what it is.
//! Registering it is the defect this file replaces: an IS-04 Device with no
//! identity and a direction guessed from its id. So [`Sighting::registerable`]
//! wants a make, a model, a class or a name, AND a presence document to say
//! whether it is there. Either missing, and the answer is "not yet".
//!
//! ONLINE IS THE PRESENCE RULE, NOT A TIMER. `lastOnline` later than
//! `lastOffline` is online; anything else is offline. The document is written
//! only on a transition, so it must never be aged — a device that came online
//! an hour ago and has said nothing since is still online, because nothing has
//! said otherwise. That is `apkaudio_contracts::discovery_presence::is_online`,
//! called, not restated (the crate takes contracts from the SDK tag).
//!
//! THE FIELD NAMES BELOW ARE THE WIRE'S, NOT A DEVICE LIST. `manufacturer`,
//! `model`, `serial` are what the hunters call their leaves; which hunter
//! writes which is not recorded here, and a hunter written next year that uses
//! the same words lands with no change. Twin: `PLUGIN.NETBOX/…/src/discovered.rs`.

use apkaudio_contracts::{discovery_presence, topics};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

/// `APK.audio/Discovery/` — the head of the contracts' discovery family, read
/// off its own wildcard builder rather than spelled here.
pub static DISCOVERY_ROOT: LazyLock<String> = LazyLock::new(|| {
    topics::discovery_wildcard(None).expect("the bare discovery wildcard is always valid").trim_end_matches('#').to_string()
});
/// `APK.audio/System/Protocols/` — the head of the contracts' protocol tree.
pub static PROTOCOLS_ROOT: LazyLock<String> =
    LazyLock::new(|| topics::protocols_wildcard().trim_end_matches('#').to_string());
/// The leaf the plugin runner writes under a hunter's `Device/…` prefix — the
/// runner's own constant, from the same SDK tag (was a hand-kept twin).
pub use apk_plugin_runner::presence::LINK_LEAF;

/// Which wire leaves say which identity field, most specific first. The first
/// one present wins, so a hunter that writes both `manufacturer` and `vendor`
/// is read by the one that names the maker of the box rather than of its NIC.
const MAKE: [&str; 3] = ["make", "manufacturer", "vendor"];
const MODEL: [&str; 1] = ["model"];
const CLASS: [&str; 4] = ["deviceClass", "device_class", "device_type", "host_type"];
const NAME: [&str; 3] = ["name", "device", "service"];
const SERIAL: [&str; 1] = ["serial"];
const ADDRESS: [&str; 5] = ["address", "addresses", "resource", "hostname", "host"];
const NOTES: [&str; 1] = ["notes"];

/// Every leaf worth holding. Anything else under a prefix — `Reading/…`,
/// `Channel/…`, `rtt_ms` — is state, and holding it would grow this table at
/// the rate of an instrument's readings.
fn is_identity_leaf(leaf: &str) -> bool {
    [&MAKE[..], &MODEL, &CLASS, &NAME, &SERIAL, &ADDRESS, &NOTES]
        .iter()
        .any(|set| set.contains(&leaf))
}

/// What the hunters say a device is. Empty string = not said.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    pub make: String,
    pub model: String,
    pub class: String,
    pub name: String,
    pub serial: String,
    pub address: String,
    pub notes: String,
}

impl Identity {
    /// Something that says what the box IS. Serial and address alone do not:
    /// they locate a thing without describing it.
    pub fn is_known(&self) -> bool {
        !(self.make.is_empty() && self.model.is_empty() && self.class.is_empty() && self.name.is_empty())
    }

    fn from_fields(fields: &BTreeMap<String, String>) -> Identity {
        let pick = |keys: &[&str]| {
            keys.iter()
                .find_map(|k| fields.get(*k).filter(|v| !v.is_empty()).cloned())
                .unwrap_or_default()
        };
        Identity {
            make: pick(&MAKE),
            model: pick(&MODEL),
            class: pick(&CLASS),
            name: pick(&NAME),
            serial: pick(&SERIAL),
            address: pick(&ADDRESS),
            notes: pick(&NOTES),
        }
    }

    /// Fill what this one has not said from another prefix linked to the same
    /// device. Two dnssd service rows for one box are one box.
    fn fill_from(&mut self, other: &Identity) {
        for (mine, theirs) in [
            (&mut self.make, &other.make),
            (&mut self.model, &other.model),
            (&mut self.class, &other.class),
            (&mut self.name, &other.name),
            (&mut self.serial, &other.serial),
            (&mut self.address, &other.address),
            (&mut self.notes, &other.notes),
        ] {
            if mine.is_empty() {
                mine.clone_from(theirs);
            }
        }
    }
}

/// A leaf value as text. A JSON string is unwrapped; anything else is kept as
/// written — a serial that happens to parse as a number is still a serial, and
/// re-printing it through `f64` would change it. The hunters' own "I do not
/// know" marks (`-`, `?`) are read as not said — `vendor -` on a Dante box is
/// not a manufacturer called "-".
fn scalar(raw: &str) -> String {
    let raw = raw.trim();
    let text = match serde_json::from_str::<Value>(raw) {
        Ok(Value::String(s)) => s,
        _ => raw.to_string(),
    };
    let text = text.trim();
    if matches!(text, "-" | "?" | "null") { String::new() } else { text.to_string() }
}

/// Read a presence document as online / offline. `None` for anything that is
/// not one — `Discovery/_engine/status`, a v1 record, bytes nobody can parse —
/// so a stray document never reads as a device going offline.
///
/// THE CONTRACT'S RULE, NOT A COPY OF IT (2026-10-30 audit): this crate takes
/// `apkaudio-contracts` from the SDK tag, so the parse (exactly the three keys)
/// and the rule (`lastOnline` later than `lastOffline`, compared as time) are
/// `apkaudio_contracts::discovery_presence`'s own.
pub fn presence_online(payload: &[u8]) -> Option<bool> {
    discovery_presence::parse(payload).map(|doc| discovery_presence::is_online(&doc))
}

/// One device as the join sees it right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sighting {
    /// `APK.audio/Discovery/{protocol}/{deviceId}` — the device's one key.
    pub presence_topic: String,
    pub protocol: String,
    pub device_id: String,
    /// Merged over every prefix that links here, in prefix order.
    pub identity: Identity,
    /// Every `System/Protocols/…/Device/…` prefix that links here. Provenance.
    pub prefixes: Vec<String>,
    /// `None` until a presence document has been read.
    pub online: Option<bool>,
}

impl Sighting {
    /// Why this device is or is not registered, in the words the bridge page
    /// renders — the bridge's own verdict, so no reader re-derives it.
    pub fn verdict(&self) -> &'static str {
        if self.registerable() {
            "registered"
        } else if self.prefixes.is_empty() {
            "not registerable — no presence_topic link points here"
        } else if !self.identity.is_known() {
            "not registerable — the link has no make, model, class or name beside it"
        } else {
            "not registerable — no presence document"
        }
    }

    /// Identity known AND a presence document read. See the header.
    pub fn registerable(&self) -> bool {
        self.identity.is_known() && self.online.is_some() && !self.prefixes.is_empty()
    }

    /// Where under `Device/` each linking prefix sits — `LCR/4263A/Dev711`,
    /// `Speaker/Basement_speaker`. The hunter's own filing, which is often the
    /// only class a device has.
    pub fn filed_under(&self) -> Vec<&str> {
        self.prefixes
            .iter()
            .filter_map(|p| p.split_once("/Device/").map(|(_, tail)| tail))
            .collect()
    }
}

/// The join's whole state: the links, the identity fields under each prefix,
/// and the presence of each Discovery topic.
#[derive(Debug, Default)]
pub struct Discovered {
    /// prefix → presence topic.
    links: BTreeMap<String, String>,
    /// prefix → identity leaf → value. A JSON document's prefix is its topic.
    fields: BTreeMap<String, BTreeMap<String, String>>,
    /// presence topic → online.
    presence: BTreeMap<String, bool>,
    /// presence topic → every prefix linking to it: `links` inverted, kept in
    /// step by [`Discovered::relink`] alone. ROAD-3471: `sighting` used to scan
    /// every link for each touched topic, and with ~11.8k linked devices the
    /// bridge spent a whole core on that scan.
    targets: BTreeMap<String, BTreeSet<String>>,
}

impl Discovered {
    pub fn new() -> Self {
        Self::default()
    }

    /// Fold one message in. Returns the presence topics whose [`Sighting`] may
    /// have changed — empty for a message this join does not read.
    pub fn ingest(&mut self, topic: &str, payload: &[u8]) -> Vec<String> {
        if topic.starts_with(DISCOVERY_ROOT.as_str()) {
            return self.ingest_presence(topic, payload);
        }
        if device_prefix_ok(topic) {
            return self.ingest_identity(topic, payload);
        }
        Vec::new()
    }

    fn ingest_presence(&mut self, topic: &str, payload: &[u8]) -> Vec<String> {
        if split_presence(topic).is_none() {
            return Vec::new();
        }
        let before = self.presence.get(topic).copied();
        // An empty payload is the tracker retracting the document — the id was
        // never a device, or its row is gone. Either way: no presence.
        match if payload.is_empty() { None } else { presence_online(payload) } {
            Some(online) => {
                self.presence.insert(topic.to_string(), online);
            }
            None => {
                self.presence.remove(topic);
            }
        }
        if self.presence.get(topic).copied() == before { Vec::new() } else { vec![topic.to_string()] }
    }

    fn ingest_identity(&mut self, topic: &str, payload: &[u8]) -> Vec<String> {
        let mut touched = BTreeSet::new();
        let text = String::from_utf8_lossy(payload);

        // SHAPE TWO: one JSON document at the prefix, the link inside it. Read
        // as the whole identity of that prefix, replacing what was there.
        if text.trim_start().starts_with('{')
            && let Ok(Value::Object(doc)) = serde_json::from_str::<Value>(&text)
        {
            let link = doc.get(LINK_LEAF).and_then(Value::as_str).map(scalar).unwrap_or_default();
            if !link.is_empty() || self.links.contains_key(topic) {
                let fields: BTreeMap<String, String> = doc
                    .iter()
                    .filter(|(k, _)| is_identity_leaf(k))
                    .map(|(k, v)| (k.clone(), scalar(&v.to_string())))
                    .filter(|(_, v)| !v.is_empty())
                    .collect();
                self.fields.insert(topic.to_string(), fields);
                self.relink(topic, &link, &mut touched);
                return touched.into_iter().collect();
            }
            // A JSON object with no link that is not a known document is a
            // reading (`…/Reading/Get_Opc {"value":…}`) — fall through to the
            // leaf rule, which drops it by name.
        }

        let Some((prefix, leaf)) = topic.rsplit_once('/') else { return Vec::new() };
        // An empty payload at a known document's topic retracts the document.
        if payload.is_empty() && self.links.contains_key(topic) {
            self.fields.remove(topic);
            self.relink(topic, "", &mut touched);
        }
        if !device_prefix_ok(prefix) {
            return touched.into_iter().collect();
        }
        if leaf == LINK_LEAF {
            let link = if payload.is_empty() { String::new() } else { scalar(&text) };
            self.relink(prefix, &link, &mut touched);
        } else if is_identity_leaf(leaf) {
            let value = if payload.is_empty() { String::new() } else { scalar(&text) };
            let fields = self.fields.entry(prefix.to_string()).or_default();
            let changed = if value.is_empty() {
                fields.remove(leaf).is_some()
            } else {
                fields.insert(leaf.to_string(), value.clone()).as_deref() != Some(value.as_str())
            };
            if fields.is_empty() {
                self.fields.remove(prefix);
            }
            if changed && let Some(target) = self.links.get(prefix) {
                touched.insert(target.clone());
            }
        }
        touched.into_iter().collect()
    }

    /// Point `prefix` at `link` (empty = unlink), marking both ends touched.
    fn relink(&mut self, prefix: &str, link: &str, touched: &mut BTreeSet<String>) {
        let old = if link.is_empty() {
            self.links.remove(prefix)
        } else {
            self.links.insert(prefix.to_string(), link.to_string())
        };
        if let Some(old) = old {
            if let Some(set) = self.targets.get_mut(&old) {
                set.remove(prefix);
                if set.is_empty() {
                    self.targets.remove(&old);
                }
            }
            touched.insert(old);
        }
        if !link.is_empty() {
            self.targets.entry(link.to_string()).or_default().insert(prefix.to_string());
            touched.insert(link.to_string());
        }
    }

    /// Every presence topic the join knows of: those with a presence document
    /// and those a link points at. In topic order.
    pub fn presence_topics(&self) -> BTreeSet<String> {
        self.presence.keys().chain(self.targets.keys()).cloned().collect()
    }

    /// The device at a presence topic, as both documents currently say.
    /// `None` for a topic that is not a presence topic at all.
    /// The presence topic a `System/Protocols/…/Device/…` prefix links to.
    pub fn presence_of(&self, prefix: &str) -> Option<&str> {
        self.links.get(prefix).map(String::as_str)
    }

    pub fn sighting(&self, presence_topic: &str) -> Option<Sighting> {
        let (protocol, device_id) = split_presence(presence_topic)?;
        // In prefix order, as the link scan this replaced returned them.
        let prefixes: Vec<String> =
            self.targets.get(presence_topic).map(|set| set.iter().cloned().collect()).unwrap_or_default();
        let mut identity = Identity::default();
        for prefix in &prefixes {
            if let Some(fields) = self.fields.get(prefix) {
                identity.fill_from(&Identity::from_fields(fields));
            }
        }
        Some(Sighting {
            presence_topic: presence_topic.to_string(),
            protocol: protocol.to_string(),
            device_id: device_id.to_string(),
            identity,
            prefixes,
            online: self.presence.get(presence_topic).copied(),
        })
    }
}

/// `APK.audio/Discovery/{protocol}/{deviceId}` → its two names. Exactly two
/// segments, and neither empty.
pub(crate) fn split_presence(topic: &str) -> Option<(&str, &str)> {
    let rest = topic.strip_prefix(DISCOVERY_ROOT.as_str())?;
    let (protocol, device_id) = rest.split_once('/')?;
    if protocol.is_empty() || device_id.is_empty() || device_id.contains('/') {
        return None;
    }
    Some((protocol, device_id))
}

/// `System/Protocols/{proto}/Device/{at least one more}`. Only the `Device`
/// subtree names hardware: `{proto}/config` is an AGENT, which `element.rs`'s
/// header refuses for the same reason.
fn device_prefix_ok(path: &str) -> bool {
    let Some(rest) = path.strip_prefix(PROTOCOLS_ROOT.as_str()) else { return false };
    let mut parts = rest.splitn(3, '/');
    matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(p), Some("Device"), Some(tail)) if !p.is_empty() && !tail.is_empty()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const DANTE: &str = "APK.audio/System/Protocols/dante/Device/Metro16-DANTE2AVB";
    const DANTE_PRESENCE: &str = "APK.audio/Discovery/dante/dante:00:0a:92:02:77:5b";
    const ON: &[u8] =
        br#"{"lastDiscovered":"2026-09-27T15:26:33.000Z","lastOffline":null,"lastOnline":"2026-09-27T15:26:33.000Z"}"#;
    const OFF: &[u8] = br#"{"lastDiscovered":"2026-09-27T05:31:57.000Z","lastOffline":"2026-09-27T05:53:05.000Z","lastOnline":"2026-09-27T05:31:57.000Z"}"#;

    fn leaf(d: &mut Discovered, prefix: &str, leaf: &str, value: &str) -> Vec<String> {
        d.ingest(&format!("{prefix}/{leaf}"), value.as_bytes())
    }

    #[test]
    fn leaves_and_a_link_and_a_presence_make_a_registerable_device() {
        // Measured off this bench 2026-09-27, in the order the broker replayed.
        let mut d = Discovered::new();
        leaf(&mut d, DANTE, "manufacturer", "PreSonus");
        leaf(&mut d, DANTE, "model", "Audinate DCM");
        leaf(&mut d, DANTE, "vendor", "-");
        leaf(&mut d, DANTE, "addresses", "44.44.44.184");
        leaf(&mut d, DANTE, "routing", "Ch1←01@Y001");
        assert_eq!(leaf(&mut d, DANTE, "presence_topic", DANTE_PRESENCE), vec![DANTE_PRESENCE.to_string()]);
        assert!(!d.sighting(DANTE_PRESENCE).unwrap().registerable(), "no presence read yet");

        assert_eq!(d.ingest(DANTE_PRESENCE, ON), vec![DANTE_PRESENCE.to_string()]);
        let s = d.sighting(DANTE_PRESENCE).unwrap();
        assert!(s.registerable());
        assert_eq!(s.online, Some(true));
        assert_eq!(s.protocol, "dante");
        assert_eq!(s.device_id, "dante:00:0a:92:02:77:5b");
        assert_eq!(s.identity.make, "PreSonus", "`vendor -` must not outrank a real manufacturer");
        assert_eq!(s.identity.model, "Audinate DCM");
        assert_eq!(s.identity.address, "44.44.44.184");
    }

    #[test]
    fn a_visa_document_carries_its_link_inside_it() {
        let mut d = Discovered::new();
        let topic = "APK.audio/System/Protocols/visa/Device/LCR/4263A/Dev711";
        let presence = "APK.audio/Discovery/visa/visa:3145J01840";
        let doc = r#"{"connected":1,"device_type":"LCR","firmware":"02.00","manufacturer":"HEWLETT-PACKARD",
            "model":"4263A","notes":"LCR Meter (100 Hz - 100 kHz test signal)","online_since":1790524283,
            "presence_topic":"APK.audio/Discovery/visa/visa:3145J01840","reachable":1,
            "resource":"TCPIP::44.44.44.222::gpib7,11::INSTR","serial":"3145J01840","status":"identified"}"#;
        assert_eq!(d.ingest(topic, doc.as_bytes()), vec![presence.to_string()]);
        d.ingest(presence, OFF);
        let s = d.sighting(presence).unwrap();
        assert!(s.registerable());
        assert_eq!(s.online, Some(false), "lastOffline after lastOnline is offline");
        assert_eq!(s.identity.class, "LCR");
        assert_eq!(s.identity.serial, "3145J01840");
        assert_eq!(s.identity.address, "TCPIP::44.44.44.222::gpib7,11::INSTR");
        assert_eq!(s.filed_under(), vec!["LCR/4263A/Dev711"]);

        // Clearing the document retracts the link with it.
        assert_eq!(d.ingest(topic, b""), vec![presence.to_string()]);
        assert!(!d.sighting(presence).unwrap().registerable());
    }

    #[test]
    fn a_link_with_nothing_beside_it_is_not_identity() {
        // `chromecast/Device/Speaker/Garage_speaker` on this bench: the link is
        // retained and nothing else is. That is not enough to register.
        let mut d = Discovered::new();
        let presence = "APK.audio/Discovery/chromecast/chromecast:0bb426e5069e6ecc0866a8a9f387e649";
        leaf(&mut d, "APK.audio/System/Protocols/chromecast/Device/Speaker/Garage_speaker", "presence_topic", presence);
        d.ingest(presence, ON);
        let s = d.sighting(presence).unwrap();
        assert!(!s.identity.is_known());
        assert!(!s.registerable());
    }

    #[test]
    fn readings_and_agent_topics_are_not_read() {
        let mut d = Discovered::new();
        let reading = "APK.audio/System/Protocols/visa/Device/Power/66104A/Dev730-4/Reading/Read_IDN";
        assert!(d.ingest(reading, br#"{"schemaVersion":1,"value":"HP","origin":"visa:66104A"}"#).is_empty());
        assert!(d.ingest("APK.audio/System/Protocols/visa/config", br#"{"model":"x"}"#).is_empty());
        assert!(d.ingest("APK.audio/Discovery/_engine/status", br#"{"status":"online"}"#).is_empty());
        assert!(d.fields.is_empty(), "a reading was held as identity");
    }

    #[test]
    fn a_value_that_did_not_move_touches_nothing() {
        let mut d = Discovered::new();
        leaf(&mut d, DANTE, "presence_topic", DANTE_PRESENCE);
        assert_eq!(leaf(&mut d, DANTE, "model", "Audinate DCM").len(), 1);
        assert!(leaf(&mut d, DANTE, "model", "Audinate DCM").is_empty());
        d.ingest(DANTE_PRESENCE, ON);
        assert!(d.ingest(DANTE_PRESENCE, ON).is_empty(), "a replayed document is not a change");
    }

    #[test]
    fn two_prefixes_for_one_box_are_one_device() {
        let mut d = Discovered::new();
        let p = "APK.audio/Discovery/dnssd/dnssd:Living-Room.local";
        let a = "APK.audio/System/Protocols/dnssd/Device/_airplay__tcp/Living_Room";
        let b = "APK.audio/System/Protocols/dnssd/Device/_companion-link__tcp/Living_Room";
        leaf(&mut d, a, "presence_topic", p);
        leaf(&mut d, b, "presence_topic", p);
        leaf(&mut d, a, "model", "AppleTV14,1");
        leaf(&mut d, b, "name", "Living Room");
        let s = d.sighting(p).unwrap();
        assert_eq!(s.prefixes.len(), 2);
        assert_eq!(s.identity.model, "AppleTV14,1");
        assert_eq!(s.identity.name, "Living Room");
    }

    #[test]
    fn a_retracted_presence_is_no_presence() {
        let mut d = Discovered::new();
        leaf(&mut d, DANTE, "model", "Audinate DCM");
        leaf(&mut d, DANTE, "presence_topic", DANTE_PRESENCE);
        d.ingest(DANTE_PRESENCE, ON);
        assert!(d.sighting(DANTE_PRESENCE).unwrap().registerable());
        assert_eq!(d.ingest(DANTE_PRESENCE, b"").len(), 1);
        assert!(!d.sighting(DANTE_PRESENCE).unwrap().registerable());
    }

    #[test]
    fn the_roots_are_the_contracts_and_the_link_is_the_runners() {
        assert_eq!(DISCOVERY_ROOT.as_str(), "APK.audio/Discovery/");
        assert_eq!(PROTOCOLS_ROOT.as_str(), "APK.audio/System/Protocols/");
        assert_eq!(LINK_LEAF, "presence_topic");
    }

    #[test]
    fn stamps_compare_as_time_not_as_text() {
        // `…57Z` sorts after `…57.500Z` as text and before it as time. The
        // stamps are the contract's shape (millisecond fraction or none).
        let doc = br#"{"lastOnline":"2026-09-27T05:31:57.500Z","lastOffline":"2026-09-27T05:31:57Z","lastDiscovered":null}"#;
        assert_eq!(presence_online(doc), Some(true));
        assert_eq!(presence_online(br#"{"lastOnline":null,"lastOffline":null,"lastDiscovered":null}"#), Some(false));
    }

    #[test]
    fn a_document_that_is_not_exactly_presence_is_not_read_as_presence() {
        // The contract's parse: the three keys and only them. A v1 record or
        // identity leaking into Discovery/ must never read as "offline".
        assert_eq!(presence_online(br#"{"lastOnline":"2026-09-27T05:31:57.000Z","lastOffline":null}"#), None);
        assert_eq!(presence_online(br#"{"status":"online"}"#), None);
        assert_eq!(
            presence_online(br#"{"lastOnline":"2026-09-27T05:31:57.000Z","lastOffline":null,"lastDiscovered":null,"make":"x"}"#),
            None
        );
    }
}
