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

use crate::element::{fold, observe, Element, Evidence};
use std::collections::BTreeMap;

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
    label_prefix: String,
    stale_after: u64,
    forget_after: u64,
}

impl Catalog {
    pub fn new(label_prefix: impl Into<String>, stale_after: u64, forget_after: u64) -> Self {
        Self {
            entries: BTreeMap::new(),
            label_prefix: label_prefix.into(),
            stale_after,
            forget_after,
        }
    }

    /// Everything known right now, in a stable order.
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.entries.values().map(|e| &e.element)
    }

    /// Fold one bus message in. `now` is unix seconds.
    pub fn apply(&mut self, topic: &str, payload: &[u8], now: u64) -> Option<Change> {
        let observation = observe(topic, payload)?;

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
        let element = fold(existing, &observation, &self.label_prefix);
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
        match change {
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
        assert!(c.apply(topic, br#"{"cpu":1}"#, 1_000).is_some(), "the first frame must register");
        for tick in 1..50 {
            assert!(
                c.apply(topic, br#"{"cpu":2}"#, 1_000 + tick).is_none(),
                "frame {tick} re-registered an unchanged element",
            );
        }
    }

    #[test]
    fn a_new_direction_does_re_register() {
        let mut c = catalog();
        c.apply("APK.audio/System/BareMetal/HAL_Fader/status", b"{}", 1_000);
        let change = c.apply("APK.audio/System/BareMetal/HAL_Fader/command", b"1", 1_001);
        match change {
            Some(Change::Upsert(e)) => assert_eq!(e.direction, Direction::BOTH),
            other => panic!("a new direction must re-register, got {other:?}"),
        }
    }

    #[test]
    fn clearing_the_last_retained_topic_removes_the_element() {
        let mut c = catalog();
        c.apply("APK.audio/System/BareMetal/HAL_Fader/config", b"{}", 1_000);
        let change = c.apply("APK.audio/System/BareMetal/HAL_Fader/config", b"", 1_010);
        assert!(matches!(change, Some(Change::Remove(_))));
        assert_eq!(c.elements().count(), 0);
    }

    #[test]
    fn clearing_one_of_two_topics_leaves_the_element_standing() {
        let mut c = catalog();
        c.apply("APK.audio/System/BareMetal/HAL_Fader/config", b"{}", 1_000);
        c.apply("APK.audio/System/BareMetal/HAL_Fader/status", b"{}", 1_001);
        assert!(c.apply("APK.audio/System/BareMetal/HAL_Fader/status", b"", 1_002).is_none());
        assert_eq!(c.elements().count(), 1);
    }

    #[test]
    fn a_removed_device_record_deletes_the_element() {
        let mut c = catalog();
        let topic = "APK.audio/Discovery/visa/visa:x";
        c.apply(topic, br#"{"deviceId":"visa:x","status":"identified"}"#, 1_000);
        let change = c.apply(topic, br#"{"deviceId":"visa:x","status":"removed"}"#, 1_100);
        assert!(matches!(change, Some(Change::Remove(_))));
        assert_eq!(c.elements().count(), 0);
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
        assert!(matches!(change, Some(Change::Remove(_))));
        assert_eq!(c.elements().count(), 0);
    }

    #[test]
    fn clearing_a_topic_the_catalog_never_had_is_not_an_event() {
        let mut c = catalog();
        assert!(c.apply("APK.audio/System/BareMetal/Nothing/config", b"", 1_000).is_none());
        assert_eq!(c.elements().count(), 0);
    }
}
