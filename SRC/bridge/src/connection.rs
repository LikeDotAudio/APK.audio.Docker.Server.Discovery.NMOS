// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! IS-05 staging and activation for the bridge's MQTT senders and receivers.
//!
//! Pure functions over `serde_json::Value`, so every rule here is tested
//! without a socket. `nodeapi.rs` routes to them and stores what they return.
//!
//! # What "patched" means here
//!
//! A receiver is patched when its ACTIVE endpoint names a `sender_id`, has
//! `master_enable: true`, and carries the `broker_topic` it now listens to.
//! The same fact is written into the IS-04 resource's `subscription` (with a
//! new `version`) and re-registered, so a controller reading the registry and
//! one reading `/active` see the same route. A route that only one of them can
//! see is the hardest kind of NMOS fault to find — both halves answer 200.
//!
//! # What is deliberately refused
//!
//! * While a scheduled activation is pending, `/staged` is locked (423)
//!   except to a PATCH whose activation mode is `null`, which cancels it.
//! * Unknown top-level keys and unknown transport parameters answer 400, as
//!   the IS-05 schemas require (`additionalProperties: false`).
//!
//! # Scheduled activations
//!
//! `activate_scheduled_absolute` (a `s:ns` instant) and `…_relative` (an
//! offset from now) answer 202 with the instant they will fire; `nodeapi.rs`
//! fires them on a thread of their own with [`fire`], the same transition an
//! immediate activation makes.
//!
//! # The transport parameters
//!
//! `urn:x-nmos:transport:mqtt`, one leg, the parameter names from the IS-05
//! v1.1 MQTT transport schemas. `auto` is resolved on activation to the broker
//! this bridge is itself connected to — the only broker it can vouch for.

use serde_json::{json, Map, Value};

/// IS-04 singular kind: `"sender"` or `"receiver"`.
pub type Kind = &'static str;

const RECEIVER_PARAMS: [&str; 6] = [
    "source_host",
    "source_port",
    "broker_protocol",
    "broker_authorization",
    "broker_topic",
    "connection_status_broker_topic",
];

const SENDER_PARAMS: [&str; 6] = [
    "destination_host",
    "destination_port",
    "broker_protocol",
    "broker_authorization",
    "broker_topic",
    "connection_status_broker_topic",
];

/// The broker `auto` resolves to.
#[derive(Debug, Clone)]
pub struct Broker {
    pub host: String,
    pub port: u16,
}

fn params_for(kind: Kind) -> &'static [&'static str; 6] {
    if kind == "sender" { &SENDER_PARAMS } else { &RECEIVER_PARAMS }
}

fn peer_key(kind: Kind) -> &'static str {
    if kind == "sender" { "receiver_id" } else { "sender_id" }
}

fn host_key(kind: Kind) -> &'static str {
    if kind == "sender" { "destination_host" } else { "source_host" }
}

fn port_key(kind: Kind) -> &'static str {
    if kind == "sender" { "destination_port" } else { "source_port" }
}

/// One leg of default transport parameters. `default_topic` is the sender's
/// own bus topic (its `apk.audio/bus-topic` tag); a receiver has none until a
/// controller gives it one.
pub fn default_leg(kind: Kind, default_topic: Option<&str>) -> Value {
    json!({
        host_key(kind): "auto",
        port_key(kind): "auto",
        "broker_protocol": "auto",
        "broker_authorization": "auto",
        "broker_topic": default_topic,
        "connection_status_broker_topic": null,
    })
}

/// What `/staged` answers before anything was ever PATCHed.
pub fn default_staged(kind: Kind, id: &str, default_topic: Option<&str>) -> Value {
    let mut v = json!({
        "master_enable": false,
        "activation": { "mode": null, "requested_time": null, "activation_time": null },
        "transport_params": [default_leg(kind, default_topic)],
    });
    let obj = v.as_object_mut().expect("object");
    obj.insert(peer_key(kind).into(), Value::Null);
    if kind == "receiver" {
        obj.insert("transport_file".into(), json!({ "data": null, "type": null }));
    }
    let _ = id;
    v
}

/// What `/active` answers before anything was ever activated: nothing routed,
/// and `auto` already resolved, because `/active` reports what is in use.
pub fn default_active(kind: Kind, id: &str, default_topic: Option<&str>, broker: &Broker) -> Value {
    let mut v = default_staged(kind, id, default_topic);
    resolve_auto(kind, &mut v, broker);
    v
}

/// `/constraints`: one object per leg, one key per parameter. An empty object
/// means "any value the schema allows"; the enums say what `auto` may become.
pub fn constraints(kind: Kind) -> Value {
    let mut leg = Map::new();
    for p in params_for(kind) {
        leg.insert((*p).into(), json!({}));
    }
    leg.insert("broker_protocol".into(), json!({ "enum": ["auto", "mqtt"] }));
    leg.insert("broker_authorization".into(), json!({ "enum": ["auto", false] }));
    Value::Array(vec![Value::Object(leg)])
}

/// The error body IS-05 asks for.
fn bad(msg: impl Into<String>) -> (u16, Value) {
    (400, json!({ "code": 400, "error": msg.into(), "debug": null }))
}

/// What a PATCH to `/staged` produced.
#[derive(Debug)]
pub struct Staged {
    /// The body to answer with — staged, including the activation that just ran.
    pub response: Value,
    /// What `/staged` holds afterwards (activation cleared after an immediate one).
    pub staged: Value,
    /// `Some` when the patch activated: the new `/active`.
    pub active: Option<Value>,
    /// `Some(TAI ns)` when a scheduled activation was accepted.
    pub scheduled: Option<u128>,
}

/// TAI − UTC. IS-05 activation times are TAI (`requested_time`,
/// `activation_time`); the host clock is UTC. A wire constant: 37 s since the
/// leap second of 2017-01-01, and the IERS has announced none since.
pub const TAI_MINUS_UTC_NS: u128 = 37_000_000_000;

/// Now, in TAI nanoseconds.
pub fn tai_now_ns() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
        + TAI_MINUS_UTC_NS
}

/// Now, as an IS-05 `s:ns` TAI timestamp.
pub fn tai_now() -> String {
    fmt_ts(tai_now_ns())
}

/// `s:ns` → nanoseconds.
pub fn parse_ts(t: &str) -> Option<u128> {
    let (s, ns) = t.split_once(':')?;
    let s: u128 = s.parse().ok()?;
    let ns: u128 = ns.parse().ok()?;
    (ns < 1_000_000_000).then_some(s * 1_000_000_000 + ns)
}

/// nanoseconds → `s:ns`.
pub fn fmt_ts(ns: u128) -> String {
    format!("{}:{}", ns / 1_000_000_000, ns % 1_000_000_000)
}

fn is_scheduled(endpoint: &Value) -> bool {
    endpoint["activation"]["mode"].as_str().is_some_and(|m| m.starts_with("activate_scheduled"))
}

/// A pending scheduled activation fires: `(active, staged afterwards)`.
pub fn fire(kind: Kind, staged: &Value, broker: &Broker) -> (Value, Value) {
    let mut active = staged.clone();
    resolve_auto(kind, &mut active, broker);
    let mut after = staged.clone();
    after["activation"] = json!({ "mode": null, "requested_time": null, "activation_time": null });
    (active, after)
}

/// Apply one PATCH to the current staged endpoint.
pub fn stage(kind: Kind, current: &Value, patch: &Value, broker: &Broker, now: &str) -> Result<Staged, (u16, Value)> {
    let Some(patch_obj) = patch.as_object() else {
        return Err(bad("the body must be a JSON object"));
    };
    let allowed = [peer_key(kind), "master_enable", "activation", "transport_params", "transport_file"];
    for key in patch_obj.keys() {
        if !allowed.contains(&key.as_str()) || (key == "transport_file" && kind == "sender") {
            return Err(bad(format!("unknown property {key:?}")));
        }
    }

    // A pending scheduled activation locks the endpoint, except to the one
    // PATCH that cancels it: an activation whose mode is null.
    let cancels = patch_obj.get("activation").is_some_and(|a| a.get("mode").is_some_and(Value::is_null));
    if is_scheduled(current) && !cancels {
        return Err((423, json!({ "code": 423, "error": "a scheduled activation is pending; PATCH activation.mode null to cancel it", "debug": null })));
    }

    let mut next = current.clone();
    let obj = next.as_object_mut().expect("staged is an object");

    if let Some(v) = patch_obj.get(peer_key(kind)) {
        if !(v.is_null() || v.is_string()) {
            return Err(bad(format!("{} must be a uuid string or null", peer_key(kind))));
        }
        obj.insert(peer_key(kind).into(), v.clone());
    }
    if let Some(v) = patch_obj.get("master_enable") {
        if !v.is_boolean() {
            return Err(bad("master_enable must be a boolean"));
        }
        obj.insert("master_enable".into(), v.clone());
    }
    if let Some(v) = patch_obj.get("transport_file") {
        obj.insert("transport_file".into(), v.clone());
    }
    if let Some(v) = patch_obj.get("transport_params") {
        let Some(legs) = v.as_array() else {
            return Err(bad("transport_params must be an array"));
        };
        if legs.len() != 1 {
            return Err(bad("this endpoint has exactly one leg"));
        }
        let Some(leg_patch) = legs[0].as_object() else {
            return Err(bad("each transport_params leg must be an object"));
        };
        let leg = obj
            .get_mut("transport_params")
            .and_then(|t| t.get_mut(0))
            .and_then(Value::as_object_mut)
            .expect("one leg");
        for (k, v) in leg_patch {
            if !params_for(kind).contains(&k.as_str()) {
                return Err(bad(format!("unknown transport parameter {k:?}")));
            }
            leg.insert(k.clone(), v.clone());
        }
    }

    let mode = match patch_obj.get("activation") {
        None => None,
        Some(a) => {
            let Some(a) = a.as_object() else {
                return Err(bad("activation must be an object"));
            };
            match a.get("mode") {
                None | Some(Value::Null) => None,
                Some(Value::String(m)) if m == "activate_immediate" => Some(m.clone()),
                Some(Value::String(m)) if m == "activate_scheduled_absolute" || m == "activate_scheduled_relative" => {
                    let Some(req) = a.get("requested_time").and_then(Value::as_str).and_then(parse_ts) else {
                        return Err(bad(format!("{m} needs requested_time as \"<seconds>:<nanoseconds>\"")));
                    };
                    let at = if m.ends_with("absolute") { req } else { parse_ts(now).unwrap_or(0) + req };
                    let requested = a["requested_time"].clone();
                    obj.insert("activation".into(), json!({ "mode": m, "requested_time": requested, "activation_time": fmt_ts(at) }));
                    return Ok(Staged { response: next.clone(), staged: next, active: None, scheduled: Some(at) });
                }
                Some(other) => return Err(bad(format!("unknown activation mode {other}"))),
            }
        }
    };

    let cleared = json!({ "mode": null, "requested_time": null, "activation_time": null });
    obj.insert("activation".into(), cleared);
    let Some(mode) = mode else {
        return Ok(Staged { response: next.clone(), staged: next, active: None, scheduled: None });
    };

    let fired = json!({ "mode": mode, "requested_time": null, "activation_time": now });
    let mut response = next.clone();
    response["activation"] = fired.clone();

    let mut active = next.clone();
    active["activation"] = fired;
    resolve_auto(kind, &mut active, broker);

    // After an immediate activation `/staged` goes back to "nothing pending",
    // which `next` already says.
    Ok(Staged { response, staged: next, active: Some(active), scheduled: None })
}

/// Replace `auto` with what is actually in use.
fn resolve_auto(kind: Kind, endpoint: &mut Value, broker: &Broker) {
    let Some(leg) = endpoint
        .get_mut("transport_params")
        .and_then(|t| t.get_mut(0))
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    let auto = |v: Option<&Value>| v.and_then(Value::as_str) == Some("auto");
    if auto(leg.get(host_key(kind))) {
        leg.insert(host_key(kind).into(), json!(broker.host));
    }
    if auto(leg.get(port_key(kind))) {
        leg.insert(port_key(kind).into(), json!(broker.port));
    }
    if auto(leg.get("broker_protocol")) {
        leg.insert("broker_protocol".into(), json!("mqtt"));
    }
    if auto(leg.get("broker_authorization")) {
        leg.insert("broker_authorization".into(), json!(false));
    }
}

/// The IS-04 `subscription` an active endpoint implies.
pub fn subscription(kind: Kind, active: &Value) -> Value {
    let enabled = active["master_enable"].as_bool().unwrap_or(false);
    json!({ peer_key(kind): active[peer_key(kind)].clone(), "active": enabled })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn broker() -> Broker {
        Broker { host: "10.0.0.5".into(), port: 1883 }
    }

    #[test]
    fn an_immediate_patch_routes_the_receiver() {
        let current = default_staged("receiver", "r1", None);
        let patch = json!({
            "sender_id": "s9",
            "master_enable": true,
            "activation": { "mode": "activate_immediate" },
            "transport_params": [{ "broker_topic": "APK.audio/x/Write" }],
        });
        let out = stage("receiver", &current, &patch, &broker(), "1:2").expect("staged");
        let active = out.active.expect("activated");
        assert_eq!(active["sender_id"], "s9");
        assert_eq!(active["master_enable"], true);
        assert_eq!(active["activation"]["activation_time"], "1:2");
        assert_eq!(active["transport_params"][0]["broker_topic"], "APK.audio/x/Write");
        assert_eq!(active["transport_params"][0]["source_host"], "10.0.0.5");
        assert_eq!(active["transport_params"][0]["source_port"], 1883);
        assert_eq!(out.response["activation"]["mode"], "activate_immediate");
        assert!(out.staged["activation"]["mode"].is_null(), "staged clears after an immediate activation");
        assert_eq!(subscription("receiver", &active), json!({ "sender_id": "s9", "active": true }));
    }

    #[test]
    fn staging_without_a_mode_does_not_activate() {
        let current = default_staged("receiver", "r1", None);
        let out = stage("receiver", &current, &json!({ "sender_id": "s9" }), &broker(), "1:2").unwrap();
        assert!(out.active.is_none());
        assert_eq!(out.staged["sender_id"], "s9");
    }

    #[test]
    fn a_scheduled_activation_is_accepted_locks_and_can_be_cancelled() {
        let current = default_staged("receiver", "r1", None);
        let patch = json!({ "sender_id": "s9", "master_enable": true,
                            "activation": { "mode": "activate_scheduled_relative", "requested_time": "2:500" } });
        let out = stage("receiver", &current, &patch, &broker(), "10:0").expect("accepted");
        assert_eq!(out.scheduled, Some(12_000_000_500));
        assert_eq!(out.response["activation"]["activation_time"], "12:500");
        assert!(out.active.is_none(), "nothing is active until it fires");

        // Locked while pending…
        let (code, _) = stage("receiver", &out.staged, &json!({ "master_enable": false }), &broker(), "11:0").unwrap_err();
        assert_eq!(code, 423);
        // …and it fires into /active.
        let (active, after) = fire("receiver", &out.staged, &broker());
        assert_eq!(active["sender_id"], "s9");
        assert_eq!(active["transport_params"][0]["source_host"], "10.0.0.5");
        assert!(after["activation"]["mode"].is_null());
        // A null mode cancels instead.
        let cancelled = stage("receiver", &out.staged, &json!({ "activation": { "mode": null } }), &broker(), "11:0").unwrap();
        assert!(cancelled.staged["activation"]["mode"].is_null());

        let absolute = json!({ "activation": { "mode": "activate_scheduled_absolute", "requested_time": "99:0" } });
        assert_eq!(stage("receiver", &current, &absolute, &broker(), "10:0").unwrap().scheduled, Some(99_000_000_000));
        let bad = json!({ "activation": { "mode": "activate_scheduled_absolute" } });
        assert_eq!(stage("receiver", &current, &bad, &broker(), "10:0").unwrap_err().0, 400);
    }

    #[test]
    fn unknown_keys_and_parameters_are_400() {
        let current = default_staged("receiver", "r1", None);
        assert_eq!(stage("receiver", &current, &json!({ "bogus": 1 }), &broker(), "0:0").unwrap_err().0, 400);
        let p = json!({ "transport_params": [{ "destination_host": "x" }] });
        assert_eq!(stage("receiver", &current, &p, &broker(), "0:0").unwrap_err().0, 400);
        let two = json!({ "transport_params": [{}, {}] });
        assert_eq!(stage("receiver", &current, &two, &broker(), "0:0").unwrap_err().0, 400);
    }

    #[test]
    fn a_sender_defaults_to_its_own_bus_topic() {
        let s = default_staged("sender", "s1", Some("APK.audio/Discovery/visa/x"));
        assert_eq!(s["transport_params"][0]["broker_topic"], "APK.audio/Discovery/visa/x");
        assert!(s["receiver_id"].is_null());
        assert!(s.get("transport_file").is_none(), "senders have no transport_file in staged");
    }

    #[test]
    fn constraints_name_every_parameter_on_one_leg() {
        let c = constraints("receiver");
        assert_eq!(c.as_array().unwrap().len(), 1);
        for p in RECEIVER_PARAMS {
            assert!(c[0].get(p).is_some(), "{p} missing");
        }
    }
}
