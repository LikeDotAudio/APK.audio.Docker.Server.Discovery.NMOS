// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The bench's STREAM PLAN, read as IS-05 connections to SUGGEST — never to make.
//!
//! # Where the plan is
//!
//! The site's planned media streams live once, in the BIM bench
//! (DATABASE.server.BIM `bim/network.py`, `GET /api/bim/bench/systems`), as
//! systems of kind `stream`. In the bench's IFC twin each is an
//! `IfcDistributionCircuit` (AUDIOVISUAL, `APK_MediaStream`) whose sender and
//! receiver ports are grouped (`IfcRelAssignsToGroup` `Senders` / `Receivers`):
//!
//! ```text
//!   {"id": "F1", "kind": "stream", "group": "239.69.10.2", "port": 5004,
//!    "members": [{"ref": "U3", "pin": "U3:O1", "role": "sender"},
//!                {"ref": "U7", "pin": "U7:I1", "role": "receiver"}]}
//! ```
//!
//! # What this does with it, and what it must not
//!
//! It joins each member's bench pin to the Sender or Receiver registered for
//! that pin (the `apk.audio/pin` tag `benchnmos.rs` writes), and for every
//! planned receiver says which sender the plan wants it on — with the IS-05
//! `PATCH /single/receivers/<id>/staged` body a controller would send. That is
//! the WHOLE of it. Nothing here stages, activates or PATCHes anything: IS-05
//! stays NMOS, the controller decides, and a plan is a design, not a route
//! (IFC-CORE-DELTAS network-discovery-4). A member the registry has no
//! resource for, or a stream with no sender or two, is reported `unresolved`
//! with its reason rather than guessed.
//!
//! The node API serves the answer at `/x-suggestions` (an APK extension, like
//! `/x-catalog`); `nmos-simulation --suggest` prints it.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// The document's schema word.
pub const SCHEMA: &str = "apk.audio/nmos-stream-suggestions@1";
/// The tag a pin-backed resource carries (`benchnmos.rs` pin_tags).
pub const PIN_TAG: &str = "apk.audio/pin";

/// pin → the ids of the resources tagged with it.
fn by_pin<'a>(resources: impl IntoIterator<Item = &'a Value>) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for r in resources {
        let Some(id) = r.get("id").and_then(Value::as_str) else { continue };
        for pin in r.pointer(&format!("/tags/{}", PIN_TAG.replace('/', "~1")))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            out.entry(pin.to_string()).or_default().push(id.to_string());
        }
    }
    out
}

fn text(v: &Value, key: &str) -> Value {
    v.get(key).cloned().unwrap_or(Value::Null)
}

/// The suggestions for every planned stream. `systems` is the bench's list (or the
/// `{total, items}` reply); `senders` / `receivers` are the IS-04 documents registered.
pub fn suggest<'a>(
    systems: &Value,
    senders: impl IntoIterator<Item = &'a Value>,
    receivers: impl IntoIterator<Item = &'a Value>,
    connection_api_version: &str,
) -> Value {
    let rows = systems.get("items").unwrap_or(systems).as_array().cloned().unwrap_or_default();
    let tx = by_pin(senders);
    let rx = by_pin(receivers);
    let mut suggestions = Vec::new();
    let mut unresolved = Vec::new();
    let mut streams = 0usize;
    for s in rows.iter().filter(|s| s.get("kind").and_then(Value::as_str) == Some("stream")) {
        streams += 1;
        let id = text(s, "id");
        let members = s.get("members").and_then(Value::as_array).cloned().unwrap_or_default();
        let role = |m: &Value, want: &str| m.get("role").and_then(Value::as_str) == Some(want);
        let pin_of = |m: &Value| m.get("pin").and_then(Value::as_str).unwrap_or("").to_string();
        let mut stream_note = |reason: String, pin: Option<String>| {
            let mut u = Map::new();
            u.insert("stream".into(), id.clone());
            if let Some(p) = pin {
                u.insert("pin".into(), json!(p));
            }
            u.insert("reason".into(), json!(reason));
            unresolved.push(Value::Object(u));
        };
        let planned_tx: Vec<String> = members.iter().filter(|m| role(m, "sender")).map(pin_of).collect();
        let found_tx: Vec<(String, String)> = planned_tx
            .iter()
            .flat_map(|p| tx.get(p).into_iter().flatten().map(move |id| (p.clone(), id.clone())))
            .collect();
        for p in planned_tx.iter().filter(|p| !tx.contains_key(*p)) {
            stream_note("the plan's sender pin has no registered NMOS sender".into(), Some(p.clone()));
        }
        let sender = match found_tx.as_slice() {
            [one] => Some(one.clone()),
            [] => {
                if planned_tx.is_empty() {
                    stream_note("the plan names no sender".into(), None);
                }
                None
            }
            _ => {
                stream_note(format!("{} senders registered for this stream; the plan must name one", found_tx.len()), None);
                None
            }
        };
        for m in members.iter().filter(|m| role(m, "receiver")) {
            let pin = pin_of(m);
            let Some(rids) = rx.get(&pin) else {
                stream_note("the plan's receiver pin has no registered NMOS receiver".into(), Some(pin));
                continue;
            };
            let Some((sender_pin, sender_id)) = &sender else { continue };
            for rid in rids {
                suggestions.push(json!({
                    "stream": id,
                    "name": text(s, "name"),
                    "group": text(s, "group"),
                    "port": text(s, "port"),
                    "transport": text(s, "transport"),
                    "sender_pin": sender_pin,
                    "sender_id": sender_id,
                    "receiver_pin": pin,
                    "receiver_id": rid,
                    "method": "PATCH",
                    "path": format!("/x-nmos/connection/{connection_api_version}/single/receivers/{rid}/staged"),
                    "body": {
                        "sender_id": sender_id,
                        "master_enable": true,
                        "activation": { "mode": "activate_immediate" }
                    }
                }));
            }
        }
    }
    json!({
        "schema": SCHEMA,
        "note": "SUGGESTIONS ONLY: the bench's planned streams (IfcDistributionCircuit), joined to registered senders and receivers by pin. Nothing here is staged or activated; IS-05 routing stays with the controller.",
        "streams": streams,
        "suggestions": suggestions,
        "unresolved": unresolved,
    })
}

/// The bench's systems, from the BIM API (`<api>/bench/systems`), read-only.
pub fn fetch_systems(api: &str) -> Result<Value, String> {
    let url = format!("{}/bench/systems", api.trim_end_matches('/'));
    ureq::get(&url)
        .timeout(std::time::Duration::from_secs(5))
        .call()
        .map_err(|e| format!("{url}: {e}"))?
        .into_json::<Value>()
        .map_err(|e| format!("{url}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resource(id: &str, pin: &str) -> Value {
        json!({ "id": id, "tags": { "apk.audio/pin": [pin] } })
    }

    fn plan() -> Value {
        json!({ "total": 2, "items": [
            { "id": "V10", "kind": "vlan", "vlan_id": 10 },
            { "id": "F1", "kind": "stream", "name": "MAIN", "group": "239.69.10.2", "port": 5004,
              "members": [ { "ref": "U3", "pin": "U3:O1", "role": "sender" },
                           { "ref": "U7", "pin": "U7:I1", "role": "receiver" },
                           { "ref": "U8", "pin": "U8:I1", "role": "receiver" } ] } ] })
    }

    #[test]
    fn a_planned_receiver_is_suggested_onto_its_planned_sender_with_the_is05_body() {
        let senders = [resource("s-1", "U3:O1")];
        let receivers = [resource("r-7", "U7:I1"), resource("r-8", "U8:I1")];
        let doc = suggest(&plan(), &senders, &receivers, "v1.1");
        assert_eq!(doc["schema"], SCHEMA);
        assert_eq!(doc["streams"], 1);
        let s = doc["suggestions"].as_array().unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0]["receiver_id"], "r-7");
        assert_eq!(s[0]["sender_id"], "s-1");
        assert_eq!(s[0]["group"], "239.69.10.2");
        assert_eq!(s[0]["path"], "/x-nmos/connection/v1.1/single/receivers/r-7/staged");
        assert_eq!(s[0]["body"], json!({ "sender_id": "s-1", "master_enable": true, "activation": { "mode": "activate_immediate" } }));
        assert!(doc["unresolved"].as_array().unwrap().is_empty());
    }

    #[test]
    fn a_member_with_no_registered_resource_is_reported_never_guessed() {
        let senders = [resource("s-1", "U3:O1")];
        let receivers = [resource("r-7", "U7:I1")];
        let doc = suggest(&plan(), &senders, &receivers, "v1.1");
        assert_eq!(doc["suggestions"].as_array().unwrap().len(), 1);
        let u = &doc["unresolved"][0];
        assert_eq!(u["pin"], "U8:I1");
        assert_eq!(u["stream"], "F1");
    }

    #[test]
    fn no_sender_means_no_suggestion_and_says_why() {
        let receivers = [resource("r-7", "U7:I1"), resource("r-8", "U8:I1")];
        let doc = suggest(&plan(), &[], &receivers, "v1.1");
        assert!(doc["suggestions"].as_array().unwrap().is_empty());
        assert_eq!(doc["unresolved"][0]["pin"], "U3:O1");
    }

    #[test]
    fn two_senders_for_one_stream_are_refused_rather_than_picked() {
        let mut p = plan();
        p["items"][1]["members"].as_array_mut().unwrap().push(json!({ "ref": "U4", "pin": "U4:O1", "role": "sender" }));
        let senders = [resource("s-1", "U3:O1"), resource("s-4", "U4:O1")];
        let receivers = [resource("r-7", "U7:I1"), resource("r-8", "U8:I1")];
        let doc = suggest(&p, &senders, &receivers, "v1.1");
        assert!(doc["suggestions"].as_array().unwrap().is_empty());
        assert!(doc["unresolved"][0]["reason"].as_str().unwrap().contains("2 senders"));
    }

    #[test]
    fn a_bare_list_reads_like_the_reply_and_non_streams_are_ignored() {
        let bare = plan()["items"].clone();
        let doc = suggest(&bare, &[resource("s-1", "U3:O1")], &[resource("r-7", "U7:I1"), resource("r-8", "U8:I1")], "v1.1");
        assert_eq!(doc["streams"], 1);
        assert_eq!(doc["suggestions"].as_array().unwrap().len(), 2);
        assert_eq!(suggest(&json!([]), &[], &[], "v1.1")["streams"], 0);
    }
}
