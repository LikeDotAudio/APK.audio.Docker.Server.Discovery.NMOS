// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! IS-07 — every instrument GET, as an NMOS event source, plus one tally.
//!
//! ```text
//!   System/Protocols/visa/Device/DMM/34401A/DevttyUSB3/Reading/Get_Func  {"value":"VOLT","ts":…}
//!     → IS-07 source  "APK:audio:visa:… Get_Func"      event_type string
//!   …/Reading/Measure_DC_Voltage  {"value":"+1.204E+01",…}
//!     → IS-07 source  "APK:audio:visa:… Measure_DC_Voltage"   event_type number
//!   every get of the device, together
//!     → IS-07 source  "APK:audio:visa:… tally"          event_type boolean
//! ```
//!
//! # A get exists when it has answered
//!
//! Nothing here reads an instrument's `*.api.json`: a source is made for a get
//! the moment its first `Reading/<command>` arrives, and not before. The bus
//! is the evidence; a list of the 72 gets a 34401A *could* answer is a
//! declaration, and registering it would put 72 sources in the registry for a
//! meter nobody has asked anything. Same rule as `element.rs`: measured.
//!
//! # The type is read off the value
//!
//! JSON `true`/`false` → `boolean`. A number, or a string that parses as one
//! (`+1.204E+01`, SCPI NR1/NR2/NR3) → `number`. Anything else → `string`. A
//! SCPI BOOL answers `0`/`1` and so reads as `number` — the value is right,
//! the type is the honest one the wire supports. Once a get has a type it
//! keeps it (IS-07 forbids a source changing type); a later value of another
//! type goes to a NEW sibling source named for that type, never coerced. KOMAND
//! publishes a declared SCPI `BOOL` as a JSON boolean, so those are `boolean`.
//!
//! # The tally: the status of all the gets
//!
//! `true` exactly when the element is online AND every get it has answered
//! answered within `fresh_for` seconds (config `forget_after`, 300 — "nothing
//! unverified for five minutes is trusted"). A get read two days ago is not a
//! status, it is a memory, and the tally says so. Re-evaluated on every
//! reading and on the bridge's sweep, so a meter that falls silent turns the
//! tally false without anyone having to notice.
//!
//! # On the wire
//!
//! IS-07 over MQTT: each source's sender publishes its state message, retained,
//! at `APK.audio/System/Protocols/nmos-bridge/Events/<source_id>` — inside the
//! contracts' `System/Protocols/{proto}/{...path}` family, outside anything
//! the bridge itself reads, so it cannot hear its own events. The same message
//! is served at `/x-nmos/events/v1.0/sources/<id>/state`.

use crate::element::{Element, Evidence};
use crate::ids::resource_id;
use crate::nmos::{FORMAT, MEDIA_TYPE, TRANSPORT};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The topic head every event is published under.
pub const EVENTS_ROOT: &str = "APK.audio/System/Protocols/nmos-bridge/Events/";
/// The leaf a hunter files a get's answer under.
const READING: &str = "/Reading/";
/// The IS-07 Events API version served beside the Node API.
pub const EVENTS_API_VERSION: &str = "v1.0";

/// `(device prefix, get)` for `…/Device/…/Reading/<command>` or, when one
/// reply carries several values, `…/Reading/<command>/<field>` — each field is
/// its own get (`Get_Bw/time`), because each is its own value and type.
pub fn parse_reading(topic: &str) -> Option<(&str, &str)> {
    let (prefix, command) = topic.split_once(READING)?;
    if command.is_empty() || command.split('/').count() > 2 || command.split('/').any(str::is_empty) || !prefix.contains("/Device/") {
        return None;
    }
    Some((prefix, command))
}

/// The IS-07 event type a value supports. See the header.
pub fn event_type_of(value: &Value) -> &'static str {
    match value {
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(s) if s.trim().parse::<f64>().is_ok() => "number",
        _ => "string",
    }
}

/// SCPI's own ±infinity (IEEE 488.2 / SCPI-99: 9.9E37). IS-07 makes `min`
/// and `max` mandatory on a `number` type; an instrument that has not said
/// its range is unbounded, and this is how its own wire spells unbounded.
pub const SCPI_INFINITY: f64 = 9.9e37;

/// The IS-07 `/type` document. `unit` is the reading envelope's own (KOMAND
/// copies it from the command table), never guessed.
pub fn type_doc(event_type: &str, unit: Option<&str>) -> Value {
    match event_type {
        "number" => {
            let mut t = json!({ "type": "number", "min": { "value": -SCPI_INFINITY }, "max": { "value": SCPI_INFINITY } });
            if let Some(u) = unit.filter(|u| !u.is_empty()) {
                t["unit"] = json!(u);
            }
            t
        }
        other => json!({ "type": other }),
    }
}

/// The IS-07 `payload` for a value of a known type.
fn payload_for(event_type: &str, value: &Value) -> Value {
    match event_type {
        "boolean" => json!({ "value": value.as_bool().unwrap_or(false) }),
        "number" => {
            let n = value.as_f64().or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()));
            json!({ "value": n, "scale": 1 })
        }
        _ => json!({ "value": match value { Value::String(s) => s.clone(), other => other.to_string() } }),
    }
}

/// `s:ns` from unix milliseconds.
fn tai_ish(ms: i64) -> String {
    format!("{}:{}", ms.div_euclid(1000), ms.rem_euclid(1000) * 1_000_000)
}

/// One answered get.
#[derive(Debug, Clone)]
pub struct Get {
    pub command: String,
    pub event_type: &'static str,
    pub unit: Option<String>,
    pub value: Value,
    /// When the instrument answered (the reading's own `ts`), unix ms.
    pub answered_ms: i64,
}

/// The ids one get (or the tally) is registered under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ids {
    pub source: String,
    pub flow: String,
    pub sender: String,
}

impl Ids {
    pub fn for_key(element_key: &str, command: &str) -> Ids {
        let k = format!("{element_key}#is07/{command}");
        Ids { source: resource_id("source", &k), flow: resource_id("flow", &k), sender: resource_id("sender", &k) }
    }

    pub fn topic(&self) -> String {
        format!("{EVENTS_ROOT}{}", self.source)
    }
}

/// The command name the tally is registered under. Not a SCPI word, and the
/// `#is07/` namespace keeps it from colliding with one.
pub const TALLY: &str = "tally";

/// The IS-07 state message.
pub fn state_message(ids: &Ids, event_type: &str, value: &Value, origin_ms: i64, now_ms: i64) -> Value {
    json!({
        "identity": { "source_id": ids.source, "flow_id": ids.flow },
        "event_type": event_type,
        "timing": { "creation_timestamp": tai_ish(now_ms), "origin_timestamp": tai_ish(origin_ms) },
        "payload": payload_for(event_type, value),
        "message_type": "state",
    })
}

/// Source, flow and sender for one get, under the element's existing Device.
pub fn resources(element: &Element, command: &str, event_type: &str, version: &str) -> [(&'static str, Value); 3] {
    let ids = Ids::for_key(&element.key, command);
    let device_id = resource_id("device", &element.key);
    let label = format!("{} {command}", element.label);
    let tags = json!({
        "apk.audio/element-key": [element.key],
        "apk.audio/bus-topic": [ids.topic()],
        "apk.audio/is07-get": [command],
    });
    let description = if command == TALLY {
        format!("true while {} is online and every get it has answered is fresh.", element.label)
    } else {
        format!("The last answer {} gave to {command}.", element.label)
    };
    let source = json!({
        "id": ids.source, "version": version, "label": label, "description": description,
        "tags": tags, "caps": {}, "device_id": device_id, "parents": [], "clock_name": null,
        "format": FORMAT, "event_type": event_type,
    });
    let flow = json!({
        "id": ids.flow, "version": version, "label": label, "description": description,
        "tags": tags, "source_id": ids.source, "device_id": device_id, "parents": [],
        "format": FORMAT, "media_type": MEDIA_TYPE, "event_type": event_type,
    });
    let sender = json!({
        "id": ids.sender, "version": version, "label": label, "description": description,
        "tags": tags, "flow_id": ids.flow, "transport": TRANSPORT, "device_id": device_id,
        "manifest_href": null, "interface_bindings": [],
        "subscription": { "receiver_id": null, "active": false },
    });
    [("source", source), ("flow", flow), ("sender", sender)]
}

/// What a reading or a sweep asks the bridge to do.
#[derive(Debug, Default)]
pub struct Effects {
    /// Resources to register, parents first.
    pub register: Vec<(&'static str, Value)>,
    /// `(ids, event_type, state message)` to serve and publish.
    pub states: Vec<(Ids, &'static str, Value)>,
    /// `(source id, /type document)` for every state above.
    pub types: Vec<(String, Value)>,
}

/// Every element's answered gets and its last tally.
#[derive(Debug, Default)]
pub struct Events {
    gets: BTreeMap<String, BTreeMap<String, Get>>,
    tally: BTreeMap<String, bool>,
    fresh_for_ms: i64,
}

impl Events {
    pub fn new(fresh_for_secs: u64) -> Self {
        Events { fresh_for_ms: fresh_for_secs as i64 * 1000, ..Default::default() }
    }

    /// Fold one reading of a registered element in.
    pub fn reading(&mut self, element: &Element, command: &str, payload: &[u8], now_ms: i64, version: &str) -> Effects {
        let mut fx = Effects::default();
        if payload.is_empty() {
            return fx;
        }
        let doc: Value = serde_json::from_slice(payload).unwrap_or_else(|_| json!({ "value": String::from_utf8_lossy(payload) }));
        let value = doc.get("value").cloned().unwrap_or(doc.clone());
        let answered_ms = doc
            .get("ts")
            .and_then(Value::as_str)
            .and_then(apkaudio_contracts::time::unix_ms_from_iso)
            .unwrap_or(now_ms);

        let gets = self.gets.entry(element.key.clone()).or_default();
        let fresh_type = event_type_of(&value);
        // A source never changes type; a misfit goes to a sibling source.
        // A source never changes type: an answer of another type goes to a
        // sibling source named for it (`Read_Next.string`, `Get_Beeper_State.boolean`).
        let command = match gets.get(command) {
            Some(g) if g.event_type != fresh_type => format!("{command}.{fresh_type}"),
            _ => command.to_string(),
        };
        let first_tally = gets.is_empty();
        let is_new = !gets.contains_key(&command);
        let event_type = gets.get(&command).map(|g| g.event_type).unwrap_or(fresh_type);
        let unit = doc.get("unit").and_then(Value::as_str).map(str::to_string);
        gets.insert(command.clone(), Get { command: command.clone(), event_type, unit: unit.clone(), value: value.clone(), answered_ms });

        if first_tally {
            fx.register.extend(resources(element, TALLY, "boolean", version));
        }
        if is_new {
            fx.register.extend(resources(element, &command, event_type, version));
        }
        let ids = Ids::for_key(&element.key, &command);
        let msg = state_message(&ids, event_type, &value, answered_ms, now_ms);
        fx.types.push((ids.source.clone(), type_doc(event_type, unit.as_deref())));
        fx.states.push((ids, event_type, msg));
        self.retally(element, now_ms, first_tally, &mut fx);
        fx
    }

    /// Re-evaluate one element's tally (on a sweep, or after its presence moved).
    pub fn sweep(&mut self, element: &Element, now_ms: i64) -> Effects {
        let mut fx = Effects::default();
        self.retally(element, now_ms, false, &mut fx);
        fx
    }

    fn retally(&mut self, element: &Element, now_ms: i64, force: bool, fx: &mut Effects) {
        let Some(gets) = self.gets.get(&element.key) else { return };
        let online = element.evidence == Evidence::Live;
        let all_fresh = gets.values().all(|g| now_ms - g.answered_ms <= self.fresh_for_ms && !g.value.is_null());
        let tally = online && all_fresh;
        if !force && self.tally.get(&element.key) == Some(&tally) {
            return;
        }
        self.tally.insert(element.key.clone(), tally);
        let ids = Ids::for_key(&element.key, TALLY);
        let msg = state_message(&ids, "boolean", &json!(tally), now_ms, now_ms);
        fx.types.push((ids.source.clone(), type_doc("boolean", None)));
        fx.states.push((ids, "boolean", msg));
    }

    /// Forget an element. Returns every get's ids (tally included) so the
    /// caller can withdraw the resources and clear the retained topics.
    pub fn forget(&mut self, key: &str) -> Vec<Ids> {
        self.tally.remove(key);
        let Some(gets) = self.gets.remove(key) else { return Vec::new() };
        let mut out: Vec<Ids> = gets.keys().map(|c| Ids::for_key(key, c)).collect();
        out.push(Ids::for_key(key, TALLY));
        out
    }

    /// Every element key that has answered at least one get.
    pub fn keys(&self) -> Vec<String> {
        self.gets.keys().cloned().collect()
    }

    /// Every resource this module has registered for one element, parents first
    /// — what a registry that forgot the node has to be told again.
    pub fn all_resources(&self, element: &Element, version: &str) -> Vec<(&'static str, Value)> {
        let Some(gets) = self.gets.get(&element.key) else { return Vec::new() };
        let mut out: Vec<(&'static str, Value)> = resources(element, TALLY, "boolean", version).into();
        for g in gets.values() {
            out.extend(resources(element, &g.command, g.event_type, version));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::{Basis, Direction, Origin};

    fn dmm(evidence: Evidence) -> Element {
        Element {
            key: "Discovery/visa/visa:ASRL-dev-ttyUSB3::INSTR".into(),
            label: "APK:audio:visa:ASRL-dev-ttyUSB3::INSTR".into(),
            origin: Origin::Discovery { protocol: "visa".into(), device_id: "visa:ASRL-dev-ttyUSB3::INSTR".into() },
            direction: Direction { source: false, destination: true },
            basis: Basis::Inferred,
            evidence,
            make: "HEWLETT-PACKARD".into(),
            model: "34401A".into(),
            class: "DMM".into(),
            topics: Default::default(),
            netbox_id: None,
        }
    }

    const T0: i64 = 1_793_835_000_000; // 2026-11-04

    #[test]
    fn a_reading_topic_names_its_device_and_command() {
        let t = "APK.audio/System/Protocols/visa/Device/DMM/34401A/DevttyUSB3/Reading/Get_Func";
        assert_eq!(parse_reading(t), Some(("APK.audio/System/Protocols/visa/Device/DMM/34401A/DevttyUSB3", "Get_Func")));
        assert_eq!(parse_reading("APK.audio/System/Protocols/visa/Device/DMM/34401A/DevttyUSB3"), None);
        assert_eq!(
            parse_reading("APK.audio/System/Protocols/visa/Device/SA/N9320B/Dev1/Reading/Get_Bw/time"),
            Some(("APK.audio/System/Protocols/visa/Device/SA/N9320B/Dev1", "Get_Bw/time"))
        );
        assert_eq!(parse_reading("APK.audio/System/Protocols/visa/Device/SA/N9320B/Dev1/Reading/a/b/c"), None);
        assert_eq!(parse_reading("APK.audio/Gui/Reading/x"), None);
    }

    #[test]
    fn types_are_read_off_the_value() {
        assert_eq!(event_type_of(&json!("+1.204E+01")), "number");
        assert_eq!(event_type_of(&json!("VOLT")), "string");
        assert_eq!(event_type_of(&json!(true)), "boolean");
        assert_eq!(event_type_of(&json!(3)), "number");
    }

    #[test]
    fn the_first_get_registers_itself_and_the_tally() {
        let mut ev = Events::new(300);
        let fx = ev.reading(&dmm(Evidence::Live), "Get_Func", br#"{"value":"VOLT","ts":"2026-11-04T20:00:00.000Z"}"#, T0, "1:0");
        let kinds: Vec<&str> = fx.register.iter().map(|(k, _)| *k).collect();
        assert_eq!(kinds, ["source", "flow", "sender", "source", "flow", "sender"]);
        assert_eq!(fx.register[3].1["event_type"], "string");
        assert_eq!(fx.states[0].2["payload"]["value"], "VOLT");
        assert_eq!(fx.states[0].2["message_type"], "state");

        // A second reading of the same get registers nothing new.
        let fx = ev.reading(&dmm(Evidence::Live), "Get_Func", br#"{"value":"RES"}"#, T0, "1:1");
        assert!(fx.register.is_empty());
    }

    #[test]
    fn the_tally_is_true_only_while_every_get_is_fresh_and_the_device_online() {
        let mut ev = Events::new(300);
        let live = dmm(Evidence::Live);
        let fx = ev.reading(&live, "Measure_DC_Voltage", br#"{"value":"+1.2E+01"}"#, T0, "1:0");
        let tally = fx.states.iter().find(|(_, t, _)| *t == "boolean").expect("a tally state");
        assert_eq!(tally.2["payload"]["value"], true);
        assert_eq!(fx.states[0].2["payload"]["value"], 12.0);
        let t = &fx.types.iter().find(|(id, _)| *id == fx.states[0].0.source).unwrap().1;
        assert_eq!(t["min"]["value"], -SCPI_INFINITY);
        assert!(t.get("unit").is_none(), "no unit in the envelope, none invented");

        // Six minutes of silence: stale, and the tally says so once.
        let fx = ev.sweep(&live, T0 + 360_000);
        assert_eq!(fx.states.len(), 1);
        assert_eq!(fx.states[0].2["payload"]["value"], false);
        assert!(ev.sweep(&live, T0 + 400_000).states.is_empty(), "an unchanged tally is not re-sent");

        // Fresh again, but offline: still false.
        let mut ev = Events::new(300);
        let fx = ev.reading(&dmm(Evidence::Declared), "Get_Func", br#"{"value":"VOLT"}"#, T0, "1:0");
        assert_eq!(fx.states.last().unwrap().2["payload"]["value"], false);
    }

    #[test]
    fn a_reading_with_a_unit_types_its_source_with_it() {
        let mut ev = Events::new(300);
        let fx = ev.reading(&dmm(Evidence::Live), "Get_Period_Aperture", br#"{"value":"+1.0E-01","unit":"s"}"#, T0, "1:0");
        let t = &fx.types.iter().find(|(id, _)| *id == fx.states[0].0.source).unwrap().1;
        assert_eq!(t["type"], "number");
        assert_eq!(t["unit"], "s");
        assert_eq!(t["max"]["value"], SCPI_INFINITY);
    }

    #[test]
    fn an_old_retained_reading_is_not_fresh() {
        let mut ev = Events::new(300);
        let fx = ev.reading(&dmm(Evidence::Live), "Get_Func", br#"{"value":"VOLT","ts":"2026-11-02T01:19:54.445Z"}"#, T0, "1:0");
        assert_eq!(fx.states.last().unwrap().2["payload"]["value"], false, "two days old is a memory");
    }

    #[test]
    fn a_source_never_changes_type() {
        let mut ev = Events::new(300);
        let el = dmm(Evidence::Live);
        ev.reading(&el, "Read_Next", br#"{"value":"+1.0E+00"}"#, T0, "1:0");
        let fx = ev.reading(&el, "Read_Next", br#"{"value":"OVLD"}"#, T0, "1:1");
        assert_eq!(fx.register[0].1["label"], format!("{} Read_Next.string", el.label));
    }

    #[test]
    fn a_json_boolean_reading_is_a_boolean_source_even_after_a_number() {
        let mut ev = Events::new(300);
        let el = dmm(Evidence::Live);
        ev.reading(&el, "Get_Beeper_State", br#"{"value":"1"}"#, T0, "1:0");
        let fx = ev.reading(&el, "Get_Beeper_State", br#"{"value":true}"#, T0, "1:1");
        assert_eq!(fx.register[0].1["label"], format!("{} Get_Beeper_State.boolean", el.label));
        assert_eq!(fx.register[0].1["event_type"], "boolean");
        assert_eq!(fx.states[0].2["payload"]["value"], true);
    }

    #[test]
    fn forgetting_returns_every_id_including_the_tally() {
        let mut ev = Events::new(300);
        let el = dmm(Evidence::Live);
        ev.reading(&el, "Get_Func", br#"{"value":"VOLT"}"#, T0, "1:0");
        let ids = ev.forget(&el.key);
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&Ids::for_key(&el.key, TALLY)));
        assert!(ev.keys().is_empty());
    }
}
