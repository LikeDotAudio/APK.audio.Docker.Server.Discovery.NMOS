// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! What the bridge currently believes is on the bus, and when that belief changed.
//!
//! One `BTreeMap` and three rules. The rules are the whole of it:
//!
//! 1. **A message folds in.** Direction and evidence accumulate; see
//!    `element::fold`. What comes out is a [`Change::Upsert`] only if the
//!    element's *registerable* shape moved — telemetry arriving at rate says
//!    nothing new, and a bridge that POSTed six resources per frame would be a
//!    flood dressed as discovery.
//! 2. **A cleared retained topic is a withdrawal.** The topic leaves the
//!    element's set; an element with no topics left is gone. This is the only
//!    removal the *bus* asks for, and it is exact.
//! 3. **Liveness decays; identity outlives it.** An element whose live
//!    evidence has not been refreshed inside `stale_after` drops back to
//!    `Declared`, and its endpoints stop claiming to be observed — it is still
//!    in the catalogue, there is just nothing on it that has moved lately. One
//!    that HAS been live and then says nothing at all inside `forget_after` is
//!    dropped.
//!
//! # A timer must not forget a declaration, and this is why
//!
//! `forget_after` applies only to an element that has been LIVE at least once,
//! and the exception is load-bearing rather than a nicety. A retained `config`
//! is replayed by the broker exactly once — on subscribe — and never again,
//! however present the thing that wrote it is. So `last_seen` for a
//! declaration-only element is frozen at the moment this process connected, and
//! a timer measured against it counts down to zero on every element that has
//! not started talking.
//!
//! It did. Four of this bench's five elements — `ESP32_Beskar2d2`, `HAL_Fader`,
//! `HID:SpaceNavigator`, `MonitorProbes:LinuxDesktop` — were registered at
//! start-up and withdrawn from the registry five minutes later, every time,
//! leaving one device standing out of five and a controller looking at a bench
//! that appeared to be emptying itself.
//!
//! There is no timer to replace it with, because there does not need to be one:
//! rule 2 is the removal signal for a declaration and it is EXACT. The broker
//! holds the retained message; clearing it delivers a zero-length payload to
//! this process, which is a withdrawal. Nothing is guessed and nothing expires.
//!
//! # Where the two timeouts come from
//!
//! Not from taste. `contracts/src/device-record.ts` already writes the rule for
//! the document this bridge reads: *"the registry marks `stale` after 3 missed
//! refresh windows, `removed` after 10"*. The default 90 s / 300 s pair below
//! is that same 3:10 ratio against a 30-second window, and `config.ini` says so
//! beside the keys. Inventing a second liveness policy for the same devices,
//! one layer up, is how two parts of a system come to disagree about whether a
//! box is there.
//!
//! # Why decay is not deletion
//!
//! A retained `config` is still on the broker after its device has gone quiet.
//! Deleting the element would mean re-creating it from that same retained
//! message a second later, forever. Decaying it to `Declared` says the true
//! thing — *this was declared, nothing has proved it lately* — and `nmos.rs`
//! renders that as endpoints tagged `apk.audio/endpoint-basis: declared`.
//!
//! # A discovered device is never aged, and is fed through the join
//!
//! Rule 3 is for bare metal. A discovered device's liveness is its presence
//! document, which is written ONLY on a transition — so `last_live` for an
//! online device is frozen at the moment the document arrived, and a timer
//! would decay every quiet-and-present box on the bench to `Declared` in
//! ninety seconds and forget it in three hundred. The presence rule already
//! says online or offline exactly; the sweep leaves those elements alone.
//!
//! And one message is not enough to read one. Identity and presence are two
//! documents joined by a link (`discovered.rs`), so the catalog owns that
//! join's state and a message may change the device on the OTHER end of it —
//! a `model` leaf re-registers the device its prefix links to. PLAN-3367.01.
//!
//! # A registry record is never registered again
//!
//! PLUGIN.NMOS_CONTROL reads the registry and says every Device in it on the
//! bus as `Discovery/nmos_device/…`. Registering those as devices of the
//! DataBus node made a loop: each poll turned every bridge Device into a
//! sighting, every sighting into a new bridge Device, and the registry grew by
//! a generation every 15 s — 11,722 of its 11,844 Devices on 2026-10-31 were
//! echoes with `make: APK:audio:DataBus`, and NMOS-Dev held a core (ROAD-3471).
//! So presence under a `mirror_protocols` token is dropped before the join
//! (never online ⇒ never registerable), and a sighting whose make is this
//! node's own label is refused whatever token it came under.

use crate::discovered::{Discovered, Sighting, DISCOVERY_ROOT};
use crate::element::{fold, leaf_verdict, observe, observe_sighting, Element, Evidence, Observation, Origin};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The schema word of [`Catalog::decisions`]. Bumped when a field changes
/// meaning; readers (NMOS.Server bridge.html) check it.
pub const DECISIONS_SCHEMA: &str = "apk.audio/nmos-bridge-catalog@1";

/// What the registry has to be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Register or re-register this element's resources.
    Upsert(Element),
    /// Delete this element's resources. Carries the element as it last was,
    /// because a `DELETE` has to name the resources that existed.
    Remove(Element),
}

struct Entry {
    element: Element,
    fingerprint: String,
    /// Unix seconds when live evidence last arrived. `0` = never.
    last_live: u64,
    /// Unix seconds when anything at all last arrived.
    last_seen: u64,
}

pub struct Catalog {
    entries: BTreeMap<String, Entry>,
    /// The identity ⋈ presence join for discovered devices.
    discovered: Discovered,
    label_prefix: String,
    stale_after: u64,
    forget_after: u64,
    /// Presence topic heads (`APK.audio/Discovery/{protocol}/`) never read.
    mirrors: Vec<String>,
    /// This node's own label; a device that names it as its make is our echo.
    own_label: Option<String>,
    /// NetBox's devices, as `netbox-agent` publishes them (netbox.rs).
    netbox: crate::netbox::NetboxIndex,
    /// Register only discovered devices NetBox holds (once its inventory is complete).
    require_netbox: bool,
}

impl Catalog {
    pub fn new(label_prefix: impl Into<String>, stale_after: u64, forget_after: u64) -> Self {
        Self {
            entries: BTreeMap::new(),
            discovered: Discovered::new(),
            label_prefix: label_prefix.into(),
            stale_after,
            forget_after,
            mirrors: Vec::new(),
            own_label: None,
            netbox: Default::default(),
            require_netbox: false,
        }
    }

    /// `config.ini [nmos-bridge] require_netbox`. See netbox.rs.
    pub fn with_require_netbox(mut self, on: bool) -> Self {
        self.require_netbox = on;
        self
    }

    /// The NetBox gate is closed: on, and an inventory that is known and whole.
    fn netbox_gate(&self) -> bool {
        self.require_netbox && self.netbox.complete()
    }

    /// The NetBox device a discovered element is, by its presence id.
    fn netbox_id_for(&self, origin: &Origin) -> Option<u64> {
        match origin {
            Origin::Discovery { device_id, .. } => self.netbox.id_for(device_id),
            Origin::BareMetal { .. } => None,
        }
    }

    /// Re-read one presence topic's sighting through the whole decision.
    fn reobserve(&mut self, presence_topic: &str, now: u64, changes: &mut Vec<Change>) {
        let Some(sighting) = self.discovered.sighting(presence_topic) else { return };
        if self.is_own_echo(&sighting) {
            // Withdraw it if an earlier identity let it in.
            let key = observe_sighting(&sighting).key;
            changes.extend(self.entries.remove(&key).map(|e| Change::Remove(e.element)));
            return;
        }
        changes.extend(self.apply_observation(observe_sighting(&sighting), now));
    }

    /// Protocols whose sightings are registry records already. See the header.
    pub fn with_mirror_protocols<I, S>(mut self, protocols: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.mirrors =
            protocols.into_iter().map(|p| format!("{}{}/", DISCOVERY_ROOT.as_str(), p.as_ref())).collect();
        self
    }

    /// The label this node registers under. See the header.
    pub fn with_own_label(mut self, label: impl Into<String>) -> Self {
        self.own_label = Some(label.into());
        self
    }

    fn is_mirror_topic(&self, topic: &str) -> bool {
        self.mirrors.iter().any(|head| topic.starts_with(head.as_str()))
    }

    fn is_own_echo(&self, sighting: &Sighting) -> bool {
        self.own_label.as_deref().is_some_and(|own| sighting.identity.make == own)
    }

    /// Everything known right now, in a stable order.
    /// One registered element by key.
    pub fn element(&self, key: &str) -> Option<&Element> {
        self.entries.get(key).map(|e| &e.element)
    }

    /// The registered element a hunter's `Device/…` prefix belongs to — the
    /// wire's own `presence_topic` link, followed. `events.rs` uses it to file
    /// a `Reading/…` under the Device that is already in the registry.
    pub fn element_for_prefix(&self, prefix: &str) -> Option<&Element> {
        let presence = self.discovered.presence_of(prefix)?;
        let (protocol, device_id) = crate::discovered::split_presence(presence)?;
        self.element(&format!("Discovery/{protocol}/{device_id}"))
    }

    /// Where a device takes input: `<its VISA Device prefix>/Write` for every
    /// `presence_topic` link it has under the VISA tree. The contract's own
    /// wildcard says where that tree is. Empty for anything else — see routes.rs.
    pub fn inputs_for(&self, key: &str) -> Vec<String> {
        let Some(rest) = key.strip_prefix("Discovery/") else { return Vec::new() };
        let presence = format!("{}{rest}", crate::discovered::DISCOVERY_ROOT.as_str());
        let Some(sighting) = self.discovered.sighting(&presence) else { return Vec::new() };
        let write = apkaudio_contracts::topics::visa_write_wildcard();
        let visa_root = write.split('+').next().unwrap_or_default();
        sighting
            .prefixes
            .iter()
            .filter(|p| !visa_root.is_empty() && p.starts_with(visa_root))
            .map(|p| format!("{p}/{}", apkaudio_contracts::topics::DEVICE_WRITE_LEAF))
            .collect()
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.entries.values().map(|e| &e.element)
    }

    /// THE CATALOG'S DECISIONS, PUBLISHED (2026-10-30 audit). What the bridge
    /// holds and why, served on its Node API at `/x-catalog`, so a reader
    /// (NMOS.Server `bridge.html`) renders the bridge's own verdicts instead of
    /// carrying a JavaScript copy of `element.rs` / `discovered.rs`.
    ///
    /// `elements`: every element held, with the topics it stands on.
    /// `discovery`: every presence topic the join knows, registered or not, and
    /// the reason. `leaves`: the meaning of each last segment the bridge has
    /// seen under BareMetal, plus `*` (any other leaf).
    pub fn decisions(&self) -> Value {
        let mut leaves: BTreeSet<String> = BTreeSet::new();
        let elements: Vec<Value> = self
            .elements()
            .map(|e| {
                let origin = match &e.origin {
                    Origin::Discovery { .. } => "discovery",
                    Origin::BareMetal { .. } => "baremetal",
                };
                if origin == "baremetal" {
                    for topic in &e.topics {
                        if let Some((_, leaf)) = topic.rsplit_once('/') {
                            leaves.insert(leaf.to_string());
                        }
                    }
                }
                json!({
                    "key": e.key,
                    "label": e.label,
                    "origin": origin,
                    "direction": e.direction.label(),
                    "basis": e.basis.label(),
                    "evidence": e.evidence.label(),
                    "topics": e.topics,
                    "netbox": e.netbox_id,
                })
            })
            .collect();
        let discovery: Vec<Value> = self
            .discovered
            .presence_topics()
            .iter()
            .filter(|t| !self.is_mirror_topic(t))
            .filter_map(|t| self.discovered.sighting(t))
            .map(|s| {
                let echo = self.is_own_echo(&s);
                let what = [&s.identity.class, &s.identity.model, &s.identity.name, &s.identity.make]
                    .into_iter()
                    .find(|v| !v.is_empty())
                    .cloned()
                    .unwrap_or_default();
                let gated = !echo
                    && s.registerable()
                    && self.netbox_gate()
                    && self.netbox.id_for(&s.device_id).is_none();
                json!({
                    "presence_topic": s.presence_topic,
                    "registerable": s.registerable() && !echo && !gated,
                    "verdict": if echo {
                        "not registered — this node's own Device, read back"
                    } else if gated {
                        "not registered — NetBox does not hold it (require_netbox)"
                    } else {
                        s.verdict()
                    },
                    "netbox": self.netbox.id_for(&s.device_id),
                    "online": s.online,
                    "what": what,
                    "prefixes": s.prefixes,
                })
            })
            .collect();
        let mut leaf_rules: Vec<Value> = leaves
            .iter()
            .map(|leaf| {
                let (direction, evidence) = leaf_verdict(leaf);
                json!({ "leaf": leaf, "direction": direction, "evidence": evidence })
            })
            .collect();
        let (direction, evidence) = leaf_verdict("");
        leaf_rules.push(json!({ "leaf": "*", "direction": direction, "evidence": evidence }));
        json!({
            "schema": DECISIONS_SCHEMA,
            "bridge_version": env!("CARGO_PKG_VERSION"),
            "api_version": crate::nmos::API_VERSION,
            "subscriptions": crate::element::SUBSCRIPTIONS.as_slice(),
            "elements": elements,
            "discovery": discovery,
            "leaves": leaf_rules,
            "netbox": {
                "require": self.require_netbox,
                "known": self.netbox.known(),
                "complete": self.netbox.complete(),
                "devices": self.netbox.device_count(),
                "gate_closed": self.netbox_gate(),
            },
        })
    }

    /// Fold one bus message in. `now` is unix seconds.
    ///
    /// Several changes can come out of one message: a link that moves from
    /// one presence topic to another withdraws one device and registers the
    /// other.
    pub fn apply(&mut self, topic: &str, payload: &[u8], now: u64) -> Vec<Change> {
        if let Some(observation) = observe(topic, payload) {
            return self.apply_observation(observation, now).into_iter().collect();
        }
        if self.is_mirror_topic(topic) {
            return Vec::new();
        }
        // NetBox's inventory moved: every discovered device is decided again —
        // its tag, and (with require_netbox) whether it is registered at all.
        if crate::netbox::is_devices_topic(topic) {
            let mut changes = Vec::new();
            if self.netbox.ingest(topic, payload) {
                let topics: Vec<String> = self
                    .discovered
                    .presence_topics()
                    .iter()
                    .filter(|t| !self.is_mirror_topic(t))
                    .cloned()
                    .collect();
                for t in topics {
                    self.reobserve(&t, now, &mut changes);
                }
            }
            return changes;
        }
        let touched = self.discovered.ingest(topic, payload);
        let mut changes = Vec::new();
        for presence_topic in touched {
            self.reobserve(&presence_topic, now, &mut changes);
        }
        changes
    }

    fn apply_observation(&mut self, observation: Observation, now: u64) -> Option<Change> {
        // Rule 2. A hunter reporting `removed` and the broker forgetting a
        // retained topic are different facts with the same consequence, and
        // both are handled here rather than being folded into an element that
        // is on its way out.
        if observation.removed {
            return self.entries.remove(&observation.key).map(|e| Change::Remove(e.element));
        }
        if observation.cleared {
            let entry = self.entries.get_mut(&observation.key)?;
            entry.element.topics.remove(&observation.topic);
            if entry.element.topics.is_empty() {
                let entry = self.entries.remove(&observation.key)?;
                return Some(Change::Remove(entry.element));
            }
            // Still standing on another topic. Nothing registerable moved.
            return None;
        }

        let existing = self.entries.get(&observation.key).map(|e| &e.element);
        let mut element = fold(existing, &observation, &self.label_prefix);
        element.netbox_id = self.netbox_id_for(&element.origin);
        // THE NETBOX GATE (netbox.rs): with require_netbox on and a complete
        // inventory, a discovered device NetBox does not hold is not registered.
        if self.netbox_gate() && matches!(element.origin, Origin::Discovery { .. }) && element.netbox_id.is_none() {
            return self.entries.remove(&observation.key).map(|e| Change::Remove(e.element));
        }
        let fingerprint = element.fingerprint();

        let changed = match self.entries.get(&observation.key) {
            Some(entry) => entry.fingerprint != fingerprint,
            None => true,
        };

        let last_live = if observation.evidence == Some(Evidence::Live) {
            now
        } else {
            self.entries.get(&observation.key).map(|e| e.last_live).unwrap_or(0)
        };

        self.entries.insert(
            observation.key.clone(),
            Entry { element: element.clone(), fingerprint, last_live, last_seen: now },
        );

        // Rule 1. A telemetry frame that moved nothing writes nothing.
        changed.then_some(Change::Upsert(element))
    }

    /// Rule 3, run on a timer. Returns what the registry now has to be told.
    pub fn sweep(&mut self, now: u64) -> Vec<Change> {
        let mut changes = Vec::new();
        let mut forgotten = Vec::new();

        for (key, entry) in self.entries.iter_mut() {
            // See the header: presence is exact and never aged here.
            if matches!(entry.element.origin, Origin::Discovery { .. }) {
                continue;
            }
            // `last_live == 0` is "has never been live", which for a retained
            // declaration is a permanent state rather than a stage — see the
            // header. Such an element leaves the catalogue when the broker says
            // so and at no other time.
            let has_ever_been_live = entry.last_live > 0;
            if has_ever_been_live && now.saturating_sub(entry.last_seen) > self.forget_after {
                forgotten.push(key.clone());
                continue;
            }
            let decayed = entry.element.evidence == Evidence::Live
                && now.saturating_sub(entry.last_live) > self.stale_after;
            if decayed {
                entry.element.evidence = Evidence::Declared;
                entry.fingerprint = entry.element.fingerprint();
                changes.push(Change::Upsert(entry.element.clone()));
            }
        }

        for key in forgotten {
            if let Some(entry) = self.entries.remove(&key) {
                changes.push(Change::Remove(entry.element));
            }
        }
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::Direction;

    fn catalog() -> Catalog {
        Catalog::new("APK:audio:", 90, 300)
    }

    #[test]
    fn a_first_sighting_is_an_upsert() {
        let mut c = catalog();
        let change = c.apply("APK.audio/System/BareMetal/HAL_Fader/config", b"{}", 1_000);
        match change.into_iter().next() {
            Some(Change::Upsert(e)) => assert_eq!(e.label, "APK:audio:HAL_Fader"),
            other => panic!("expected an upsert, got {other:?}"),
        }
        assert_eq!(c.elements().count(), 1);
    }

    #[test]
    fn telemetry_at_rate_registers_once_and_then_says_nothing() {
        // The flood guard. Six resources per frame, forever, is the failure
        // this asserts against.
        let mut c = catalog();
        let topic = "APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/APK-Shop/telemetry";
        assert!(!c.apply(topic, br#"{"cpu":1}"#, 1_000).is_empty(), "the first frame must register");
        for tick in 1..50 {
            assert!(
                c.apply(topic, br#"{"cpu":2}"#, 1_000 + tick).is_empty(),
                "frame {tick} re-registered an unchanged element",
            );
        }
    }

    #[test]
    fn a_new_direction_does_re_register() {
        let mut c = catalog();
        c.apply("APK.audio/System/BareMetal/HAL_Fader/status", b"{}", 1_000);
        let change = c.apply("APK.audio/System/BareMetal/HAL_Fader/command", b"1", 1_001);
        match change.into_iter().next() {
            Some(Change::Upsert(e)) => assert_eq!(e.direction, Direction::BOTH),
            other => panic!("a new direction must re-register, got {other:?}"),
        }
    }

    #[test]
    fn clearing_the_last_retained_topic_removes_the_element() {
        let mut c = catalog();
        c.apply("APK.audio/System/BareMetal/HAL_Fader/config", b"{}", 1_000);
        let change = c.apply("APK.audio/System/BareMetal/HAL_Fader/config", b"", 1_010);
        assert!(matches!(change.as_slice(), [Change::Remove(_)]));
        assert_eq!(c.elements().count(), 0);
    }

    #[test]
    fn clearing_one_of_two_topics_leaves_the_element_standing() {
        let mut c = catalog();
        c.apply("APK.audio/System/BareMetal/HAL_Fader/config", b"{}", 1_000);
        c.apply("APK.audio/System/BareMetal/HAL_Fader/status", b"{}", 1_001);
        assert!(c.apply("APK.audio/System/BareMetal/HAL_Fader/status", b"", 1_002).is_empty());
        assert_eq!(c.elements().count(), 1);
    }

    const LINK: &str = "APK.audio/System/Protocols/dante/Device/Metro16-DANTE2AVB/presence_topic";
    const MODEL: &str = "APK.audio/System/Protocols/dante/Device/Metro16-DANTE2AVB/model";
    const PRESENCE: &str = "APK.audio/Discovery/dante/dante:00:0a:92:02:77:5b";
    const ON: &[u8] = br#"{"lastOnline":"2026-09-27T15:00:00.000Z","lastOffline":null,"lastDiscovered":"2026-09-27T15:00:00.000Z"}"#;
    const OFF: &[u8] = br#"{"lastOnline":"2026-09-27T15:00:00.000Z","lastOffline":"2026-09-27T16:00:00.000Z","lastDiscovered":"2026-09-27T15:00:00.000Z"}"#;

    const NETBOX: &str = "APK.audio/System/Protocols/netbox/Device/Netbox-App_8080/index";

    fn dante_registered(c: &mut Catalog) {
        c.apply(MODEL, b"Audinate DCM", 1_000);
        c.apply(LINK, PRESENCE.as_bytes(), 1_000);
        c.apply(PRESENCE, ON, 1_000);
    }

    #[test]
    fn a_device_netbox_holds_is_tagged_with_its_id() {
        let mut c = catalog();
        dante_registered(&mut c);
        let doc = br#"{"leaf":"index","data":{"count":1,"returned":1,"index":[[42,"dante:00:0a:92:02:77:5b"]]}}"#;
        match c.apply(NETBOX, doc, 1_001).as_slice() {
            [Change::Upsert(e)] => assert_eq!(e.netbox_id, Some(42)),
            other => panic!("expected the tag to re-register, got {other:?}"),
        }
        assert!(c.apply(NETBOX, doc, 1_002).is_empty(), "the same inventory changes nothing");
        assert_eq!(c.decisions()["netbox"]["devices"], 1);
    }

    #[test]
    fn require_netbox_withholds_only_on_a_complete_inventory() {
        let mut c = catalog().with_require_netbox(true);
        dante_registered(&mut c);
        assert_eq!(c.elements().count(), 1, "no inventory read yet: the gate stays open");

        // A partial page cannot prove absence: still open.
        c.apply(NETBOX, br#"{"leaf":"index","data":{"count":500,"returned":1,"index":[[1,"other"]]}}"#, 1_001);
        assert_eq!(c.elements().count(), 1);

        // Complete, and it does not hold this device: withdrawn, and said why.
        match c.apply(NETBOX, br#"{"leaf":"index","data":{"count":1,"returned":1,"index":[[1,"other"]]}}"#, 1_002).as_slice() {
            [Change::Remove(e)] => assert_eq!(e.key, "Discovery/dante/dante:00:0a:92:02:77:5b"),
            other => panic!("expected a withdrawal, got {other:?}"),
        }
        let verdict = c.decisions()["discovery"][0]["verdict"].as_str().unwrap().to_string();
        assert!(verdict.contains("NetBox does not hold it"), "{verdict}");

        // NetBox gains it: registered again, tagged.
        match c.apply(NETBOX, br#"{"leaf":"index","data":{"count":2,"returned":2,"index":[[1,"other"],[5,"dante:00:0a:92:02:77:5b"]]}}"#, 1_003).as_slice() {
            [Change::Upsert(e)] => assert_eq!(e.netbox_id, Some(5)),
            other => panic!("expected a registration, got {other:?}"),
        }
    }

    #[test]
    fn a_presence_document_alone_registers_nothing() {
        // The defect this plan closed: a Device with no identity, from a
        // document that has none.
        let mut c = catalog();
        assert!(c.apply(PRESENCE, ON, 1_000).is_empty());
        assert!(c.apply(LINK, PRESENCE.as_bytes(), 1_000).is_empty(), "a bare link is not identity");
        assert_eq!(c.elements().count(), 0);
    }

    #[test]
    fn identity_joined_to_presence_registers_once_whatever_the_order() {
        let mut c = catalog();
        assert!(c.apply(MODEL, b"Audinate DCM", 1_000).is_empty(), "no link yet");
        assert!(c.apply(LINK, PRESENCE.as_bytes(), 1_000).is_empty(), "no presence yet");
        match c.apply(PRESENCE, ON, 1_000).as_slice() {
            [Change::Upsert(e)] => {
                assert_eq!(e.model, "Audinate DCM");
                assert_eq!(e.evidence, Evidence::Live);
                assert_eq!(e.key, "Discovery/dante/dante:00:0a:92:02:77:5b");
            }
            other => panic!("expected one upsert, got {other:?}"),
        }
    }

    #[test]
    fn going_offline_re_registers_as_declared_and_clearing_withdraws() {
        let mut c = catalog();
        c.apply(MODEL, b"Audinate DCM", 1_000);
        c.apply(LINK, PRESENCE.as_bytes(), 1_000);
        c.apply(PRESENCE, ON, 1_000);
        match c.apply(PRESENCE, OFF, 1_100).as_slice() {
            [Change::Upsert(e)] => assert_eq!(e.evidence, Evidence::Declared),
            other => panic!("offline must re-register as declared, got {other:?}"),
        }
        assert!(matches!(c.apply(PRESENCE, b"", 1_200).as_slice(), [Change::Remove(_)]));
        assert_eq!(c.elements().count(), 0);
    }

    // ROAD-3471, as the bench had it: PLUGIN.NMOS mirrors each registry Device
    // as System/Protocols/nmos/Device/<host_port_id> linked to NMOS_CONTROL's
    // Discovery/nmos_device/<id> presence.
    const NMOS_PREFIX: &str = "APK.audio/System/Protocols/nmos/Device/172_22_0_8_3212_d1";
    const NMOS_PRESENCE: &str = "APK.audio/Discovery/nmos_device/nmos_device:d1";

    fn guarded() -> Catalog {
        catalog().with_mirror_protocols(["nmos_device"]).with_own_label("APK:audio:DataBus")
    }

    #[test]
    fn a_device_the_registry_already_holds_is_not_registered_again() {
        let mut c = guarded();
        c.apply(&format!("{NMOS_PREFIX}/manufacturer"), b"f20d4d7e32cb-node", 1_000);
        c.apply(&format!("{NMOS_PREFIX}/presence_topic"), NMOS_PRESENCE.as_bytes(), 1_000);
        assert!(c.apply(NMOS_PRESENCE, ON, 1_000).is_empty(), "a registry record is not a new device");
        assert_eq!(c.elements().count(), 0);
        let d = c.decisions();
        assert!(d["discovery"].as_array().unwrap().is_empty(), "the mirror is not even listed");

        // Unguarded, the same three messages register it: that was the loop.
        let mut open = catalog();
        open.apply(&format!("{NMOS_PREFIX}/manufacturer"), b"f20d4d7e32cb-node", 1_000);
        open.apply(&format!("{NMOS_PREFIX}/presence_topic"), NMOS_PRESENCE.as_bytes(), 1_000);
        assert_eq!(open.apply(NMOS_PRESENCE, ON, 1_000).len(), 1);
    }

    #[test]
    fn this_nodes_own_device_read_back_under_any_token_is_refused() {
        let mut c = guarded();
        let prefix = "APK.audio/System/Protocols/elsewhere/Device/echo";
        let presence = "APK.audio/Discovery/elsewhere/elsewhere:echo";
        c.apply(&format!("{prefix}/model"), b"generic", 1_000);
        c.apply(&format!("{prefix}/presence_topic"), presence.as_bytes(), 1_000);
        assert_eq!(c.apply(presence, ON, 1_000).len(), 1, "an unknown make registers");
        match c.apply(&format!("{prefix}/manufacturer"), b"APK:audio:DataBus", 1_100).as_slice() {
            [Change::Remove(e)] => assert_eq!(e.key, "Discovery/elsewhere/elsewhere:echo"),
            other => panic!("learning it is our own echo must withdraw it, got {other:?}"),
        }
        assert_eq!(c.elements().count(), 0);
    }

    #[test]
    fn a_sighting_costs_the_same_with_twelve_thousand_devices_linked() {
        // ROAD-3471: the join scanned every link per touched topic. 12k linked
        // devices, then 12k presence re-sightings: linear, not quadratic.
        let mut c = catalog();
        let n = 12_000;
        for i in 0..n {
            let prefix = format!("APK.audio/System/Protocols/visa/Device/D{i}");
            c.apply(&format!("{prefix}/model"), b"34401A", 1_000);
            c.apply(&format!("{prefix}/presence_topic"), format!("APK.audio/Discovery/visa/visa:{i}").as_bytes(), 1_000);
        }
        let started = std::time::Instant::now();
        for i in 0..n {
            c.apply(&format!("APK.audio/Discovery/visa/visa:{i}"), ON, 1_000);
        }
        let took = started.elapsed();
        assert_eq!(c.elements().count(), n);
        // Measured in debug 2026-10-31: the old link scan took 11.1 s for these
        // 12k sightings (~1 ms each — 780/s on the bench is most of a core).
        assert!(took < std::time::Duration::from_secs(5), "12k sightings took {took:?}");
    }

    #[test]
    fn a_discovered_device_is_not_aged_by_the_sweep() {
        // The presence document speaks only on a transition. An online box
        // that has said nothing for an hour is still online.
        let mut c = catalog();
        c.apply(MODEL, b"Audinate DCM", 1_000);
        c.apply(LINK, PRESENCE.as_bytes(), 1_000);
        c.apply(PRESENCE, ON, 1_000);
        assert!(c.sweep(1_000 + 3_600).is_empty());
        assert_eq!(c.elements().next().map(|e| e.evidence), Some(Evidence::Live));
    }

    #[test]
    fn liveness_decays_to_declared_without_losing_the_element() {
        // The rule that keeps a retained config from being re-created a second
        // after it was deleted.
        let mut c = catalog();
        c.apply("APK.audio/System/BareMetal/HAL_Fader/config", b"{}", 1_000);
        c.apply("APK.audio/System/BareMetal/HAL_Fader/status", b"{}", 1_000);

        assert!(c.sweep(1_050).is_empty(), "decayed inside the window");

        let changes = c.sweep(1_200);
        match changes.as_slice() {
            [Change::Upsert(e)] => assert_eq!(e.evidence, Evidence::Declared),
            other => panic!("expected one decay upsert, got {other:?}"),
        }
        assert_eq!(c.elements().count(), 1, "decay must not delete the element");
        assert!(c.sweep(1_250).is_empty(), "a decayed element decays only once");
    }

    #[test]
    fn an_element_that_went_live_and_then_silent_is_forgotten() {
        let mut c = catalog();
        c.apply("APK.audio/System/BareMetal/HAL_Fader/status", b"{}", 1_000);
        let changes = c.sweep(1_400);
        assert!(changes.iter().any(|ch| matches!(ch, Change::Remove(_))));
        assert_eq!(c.elements().count(), 0);
    }

    #[test]
    fn a_declaration_is_never_forgotten_on_a_timer() {
        // The four-of-five withdrawal, asserted. A retained `config` replays
        // once and never again, so no amount of elapsed time is evidence that
        // the thing that wrote it has gone.
        let mut c = catalog();
        c.apply("APK.audio/System/BareMetal/ESP32_Beskar2d2/config", b"{}", 1_000);
        assert!(c.sweep(9_999).is_empty(), "a declaration expired on a timer");
        assert_eq!(c.elements().count(), 1);

        // And the broker's own withdrawal still removes it, immediately.
        let change = c.apply("APK.audio/System/BareMetal/ESP32_Beskar2d2/config", b"", 10_000);
        assert!(matches!(change.as_slice(), [Change::Remove(_)]));
        assert_eq!(c.elements().count(), 0);
    }

    #[test]
    fn clearing_a_topic_the_catalog_never_had_is_not_an_event() {
        let mut c = catalog();
        assert!(c.apply("APK.audio/System/BareMetal/Nothing/config", b"", 1_000).is_empty());
        assert_eq!(c.elements().count(), 0);
    }

    #[test]
    fn the_decisions_say_what_is_held_and_why_the_rest_is_not() {
        let mut c = catalog();
        c.apply("APK.audio/System/BareMetal/HAL_Fader/status", b"{}", 1_000);
        c.apply("APK.audio/System/BareMetal/HAL_Fader/config", b"{}", 1_000);
        // A presence document with no link: known to the join, not registerable.
        c.apply(PRESENCE, br#"{"lastOnline":"2026-09-27T05:31:57.000Z","lastOffline":null,"lastDiscovered":null}"#, 1_000);
        let d = c.decisions();
        assert_eq!(d["schema"], DECISIONS_SCHEMA);
        assert_eq!(d["subscriptions"].as_array().unwrap().len(), 3);
        let el = &d["elements"][0];
        assert_eq!(el["key"], "BareMetal/HAL_Fader");
        assert_eq!(el["origin"], "baremetal");
        assert_eq!(el["evidence"], "status");
        let seen = &d["discovery"][0];
        assert_eq!(seen["presence_topic"], PRESENCE);
        assert_eq!(seen["registerable"], false);
        assert_eq!(seen["verdict"], "not registerable — no presence_topic link points here");
        let leaves: Vec<&str> = d["leaves"].as_array().unwrap().iter().map(|l| l["leaf"].as_str().unwrap()).collect();
        assert_eq!(leaves, ["config", "status", "*"]);
        assert_eq!(d["leaves"][1]["direction"], "source");
        assert_eq!(d["leaves"][2]["direction"], "undirected");
    }
}
