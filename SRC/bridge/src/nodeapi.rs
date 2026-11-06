// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The IS-04 Node API — read-only, and the reason the registration is not a lie.
//!
//! # Why this exists at all
//!
//! Registering a Node into IS-04 tells every controller on the network that
//! there is a node at `href` answering `/x-nmos/node/v1.3/`. A bridge that
//! registers and serves nothing has published an address that refuses
//! connections — the same class of claim as a retained `{"state":"ONLINE"}` for
//! a manager that was never started, which `DataBus/check-in/bus-check-in.js`
//! records as the defect this whole design is arranged against. So the node is
//! answerable, and the AMWA testing tool three containers away can grade it.
//!
//! # IS-04 read-only, IS-05 writable
//!
//! The Node API is read-only. Beside it, `/x-nmos/connection/v1.1/` is the
//! IS-05 Connection API every registered Device names in `controls`: PATCH
//! `/staged`, immediate activation, MQTT transport parameters. The rules are in
//! `connection.rs`. A write surface with no authentication is exactly why
//! `docker-compose.yml` publishes this port on loopback only — keep it there.
//!
//! # No HTTP dependency
//!
//! Roughly a hundred lines of `TcpListener` against `tiny_http` or `hyper`.
//! The deciding argument is not size: the Dockerfile beside this crate builds
//! with `context: .` and every dependency has to be fetchable at image-build
//! time, and this server answers exactly six GET shapes. HTTP/1.1, one request
//! per connection, `Connection: close` — a Query API client and `curl` are both
//! happy with that, and keep-alive would buy nothing a node polled every few
//! seconds can measure.
//!
//! Two representations of those six shapes, chosen on `Accept` the way every
//! nmos-cpp API on this bench chooses: JSON for anything without an opinion,
//! and for a browser the same document with its child paths and its id
//! references as anchors. `browse.rs` renders that; nothing here routes on it,
//! so the two representations cannot disagree about what exists.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, RwLock};

use crate::connection::{self, Broker, Kind};

/// Everything this node currently says about itself.
///
/// Held as the same `Value`s that were posted to the registry, so the node API
/// and the registry cannot disagree about a resource — one document, two
/// readers. `main.rs` rebuilds this from the catalog whenever it registers.
#[derive(Default)]
pub struct Snapshot {
    pub node: Value,
    pub devices: BTreeMap<String, Value>,
    pub sources: BTreeMap<String, Value>,
    pub flows: BTreeMap<String, Value>,
    pub senders: BTreeMap<String, Value>,
    pub receivers: BTreeMap<String, Value>,
    pub bus_connected: bool,
    /// `Catalog::decisions()`, refreshed by `main.rs` (at most once a second
    /// on the message path, and on every sweep). `Null` until the first.
    pub catalog: Value,
    /// IS-05 `/staged` and `/active`, keyed by sender/receiver id. Kept apart
    /// from the IS-04 maps on purpose: `main.rs` rebuilds those on every
    /// registration, and a route must survive that. See `connection.rs`.
    pub staged_receivers: BTreeMap<String, Value>,
    pub active_receivers: BTreeMap<String, Value>,
    pub staged_senders: BTreeMap<String, Value>,
    pub active_senders: BTreeMap<String, Value>,
    /// The broker `auto` resolves to. `None` until `main.rs` sets it.
    pub broker: Option<Broker>,
    /// IS-07: source id → `(/type document, last state message)`. See `events.rs`.
    pub events: BTreeMap<String, (Value, Value)>,
    /// Where the four IS-05 maps are saved after every change. `None` = memory only.
    pub routes_file: Option<std::path::PathBuf>,
    /// `streamplan::suggest()` over the bench's planned streams: the IS-05 connections the
    /// plan SUGGESTS, served at `/x-suggestions`. Never applied here. `Null` = no plan read.
    pub suggestions: Value,
}

pub const CONNECTION_API_VERSION: &str = "v1.1";

impl Snapshot {
    fn broker(&self) -> Broker {
        self.broker.clone().unwrap_or(Broker { host: "127.0.0.1".into(), port: 1883 })
    }

    /// The IS-04 sender or receiver document by id.
    pub fn resource_of(&self, kind: &str, id: &str) -> Option<&Value> {
        match kind {
            "sender" => self.senders.get(id),
            "receiver" => self.receivers.get(id),
            _ => None,
        }
    }

    fn resource(&self, kind: Kind, id: &str) -> Option<&Value> {
        if kind == "sender" { self.senders.get(id) } else { self.receivers.get(id) }
    }

    /// A sender's default topic is the bus topic it already carries.
    fn default_topic(&self, kind: Kind, id: &str) -> Option<String> {
        if kind != "sender" {
            return None;
        }
        let tag = self.senders.get(id)?.get("tags")?.get("apk.audio/bus-topic")?.get(0)?;
        tag.as_str().map(str::to_string)
    }

    pub fn staged(&self, kind: Kind, id: &str) -> Value {
        let map = if kind == "sender" { &self.staged_senders } else { &self.staged_receivers };
        map.get(id).cloned().unwrap_or_else(|| {
            connection::default_staged(kind, id, self.default_topic(kind, id).as_deref())
        })
    }

    pub fn active(&self, kind: Kind, id: &str) -> Value {
        let map = if kind == "sender" { &self.active_senders } else { &self.active_receivers };
        map.get(id).cloned().unwrap_or_else(|| {
            connection::default_active(kind, id, self.default_topic(kind, id).as_deref(), &self.broker())
        })
    }

    /// Write the active route into an IS-04 sender/receiver document, so a
    /// re-registration carries the route instead of reverting it.
    pub fn overlay_subscription(&self, kind: &str, resource: &mut Value) {
        let kind: Kind = match kind {
            "sender" => "sender",
            "receiver" => "receiver",
            _ => return,
        };
        let id = resource["id"].as_str().unwrap_or_default().to_string();
        let map = if kind == "sender" { &self.active_senders } else { &self.active_receivers };
        if let Some(active) = map.get(&id) {
            resource["subscription"] = connection::subscription(kind, active);
        }
    }

    /// The four IS-05 maps as one document — what `routes_file` holds.
    pub fn routes(&self) -> Value {
        json!({
            "staged_senders": self.staged_senders,
            "active_senders": self.active_senders,
            "staged_receivers": self.staged_receivers,
            "active_receivers": self.active_receivers,
        })
    }

    /// Put back what [`Snapshot::routes`] wrote. Unknown or malformed parts are
    /// skipped, never half-applied as something else.
    pub fn load_routes(&mut self, doc: &Value) -> usize {
        let take = |key: &str| -> BTreeMap<String, Value> {
            doc.get(key).and_then(Value::as_object).map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default()
        };
        self.staged_senders = take("staged_senders");
        self.active_senders = take("active_senders");
        self.staged_receivers = take("staged_receivers");
        self.active_receivers = take("active_receivers");
        self.active_senders.len() + self.active_receivers.len()
    }

    /// Save the routes, atomically (write beside, then rename), so a crash
    /// mid-write leaves the previous file rather than half of one.
    pub fn persist_routes(&self) {
        let Some(path) = &self.routes_file else { return };
        let tmp = path.with_extension("tmp");
        let body = serde_json::to_vec_pretty(&self.routes()).unwrap_or_default();
        if let Err(e) = std::fs::write(&tmp, body).and_then(|_| std::fs::rename(&tmp, path)) {
            eprintln!("   ⚠️  [bridge] IS-05 routes not saved to {} — {e}", path.display());
        }
    }

    /// Drop IS-05 state for an endpoint that no longer exists.
    pub fn forget_connection(&mut self, kind: &str, id: &str) {
        let had = self.staged_senders.contains_key(id)
            || self.active_senders.contains_key(id)
            || self.staged_receivers.contains_key(id)
            || self.active_receivers.contains_key(id);
        self.forget_connection_quietly(kind, id);
        if had {
            self.persist_routes();
        }
    }

    fn forget_connection_quietly(&mut self, kind: &str, id: &str) {
        match kind {
            "sender" => {
                self.staged_senders.remove(id);
                self.active_senders.remove(id);
            }
            "receiver" => {
                self.staged_receivers.remove(id);
                self.active_receivers.remove(id);
            }
            _ => {}
        }
    }

    fn collection(&self, name: &str) -> Option<&BTreeMap<String, Value>> {
        match name {
            "devices" => Some(&self.devices),
            "sources" => Some(&self.sources),
            "flows" => Some(&self.flows),
            "senders" => Some(&self.senders),
            "receivers" => Some(&self.receivers),
            _ => None,
        }
    }

    /// Put one resource in by its IS-04 singular type.
    pub fn insert(&mut self, kind: &str, resource: &Value) {
        let id = resource["id"].as_str().unwrap_or_default().to_string();
        let target = match kind {
            "device" => &mut self.devices,
            "source" => &mut self.sources,
            "flow" => &mut self.flows,
            "sender" => &mut self.senders,
            "receiver" => &mut self.receivers,
            _ => return,
        };
        target.insert(id, resource.clone());
    }

    /// Take one resource out.
    pub fn remove(&mut self, kind: &str, id: &str) {
        let target = match kind {
            "device" => &mut self.devices,
            "source" => &mut self.sources,
            "flow" => &mut self.flows,
            "sender" => &mut self.senders,
            "receiver" => &mut self.receivers,
            _ => return,
        };
        target.remove(id);
    }
}

pub type Shared = Arc<RwLock<Snapshot>>;

pub const COLLECTIONS: [&str; 5] = ["devices", "sources", "flows", "senders", "receivers"];

/// The whole routing table, as a pure function so it can be tested without a
/// socket. Returns `(status, body)`.
pub fn route(path: &str, snapshot: &Snapshot) -> (u16, Value) {
    let base = format!("/x-nmos/node/{}", crate::nmos::API_VERSION);
    let trimmed = path.trim_end_matches('/');

    // THE CATALOG'S DECISIONS (2026-10-30 audit) — beside the IS-04 tree, not
    // in it: an APK extension, like x-manifest. NMOS.Server bridge.html reads it.
    if trimmed == "/x-catalog" || trimmed == format!("{base}/x-catalog") {
        return if snapshot.catalog.is_null() {
            (503, json!({ "code": 503, "error": "the catalog has not been published yet" }))
        } else {
            (200, snapshot.catalog.clone())
        };
    }

    // The bench's planned streams as IS-05 connections to SUGGEST (streamplan.rs): read-only,
    // nothing here stages or activates them.
    if trimmed == "/x-suggestions" || trimmed == format!("{base}/x-suggestions") {
        return if snapshot.suggestions.is_null() {
            (503, json!({ "code": 503, "error": "no stream plan has been read (bim_api in config.ini, or APK_BIM_API)" }))
        } else {
            (200, snapshot.suggestions.clone())
        };
    }

    if trimmed == "/x-manifest" {
        return (
            if snapshot.bus_connected { 200 } else { 503 },
            json!({
                "bus": {
                    "connected": snapshot.bus_connected
                }
            })
        );
    }

    // The API-discovery ladder. A controller that was handed `href` walks down
    // it rather than being told the version out of band, so each rung has to
    // answer even though none of them carries data.
    match trimmed {
        "" => return (200, json!(["x-nmos/"])),
        "/x-nmos" => return (200, json!(["node/", "connection/", "events/"])),
        "/x-nmos/events" => return (200, json!([format!("{}/", crate::events::EVENTS_API_VERSION)])),
        "/x-nmos/node" => return (200, json!([format!("{}/", crate::nmos::API_VERSION)])),
        "/x-nmos/connection" => return (200, json!([format!("{}/", CONNECTION_API_VERSION)])),
        _ => {}
    }

    // IS-07 Event & Tally API v1.0 — sources, their type, their last state.
    let events_base = format!("/x-nmos/events/{}", crate::events::EVENTS_API_VERSION);
    if let Some(rest) = trimmed.strip_prefix(&events_base) {
        let rest = rest.trim_start_matches('/');
        if rest.is_empty() {
            return (200, json!(["sources/"]));
        }
        if rest == "sources" {
            let listing: Vec<Value> = snapshot.events.keys().map(|id| json!(format!("{id}/"))).collect();
            return (200, Value::Array(listing));
        }
        if let Some(item) = rest.strip_prefix("sources/") {
            let (id, leaf) = match item.split_once('/') {
                Some((id, leaf)) => (id, Some(leaf)),
                None => (item, None),
            };
            let Some((type_doc, state)) = snapshot.events.get(id) else { return not_found(path) };
            return match leaf {
                None => (200, json!(["state/", "type/"])),
                Some("type") => (200, type_doc.clone()),
                // The REST state is the SOURCE's: IS-07 forbids a flow_id in
                // its identity (that belongs to the messages a flow carries on
                // MQTT, which keep it).
                Some("state") => {
                    let mut state = state.clone();
                    if let Some(identity) = state.get_mut("identity").and_then(Value::as_object_mut) {
                        identity.remove("flow_id");
                    }
                    (200, state)
                }
                _ => not_found(path),
            };
        }
        return not_found(path);
    }

    // IS-05 Connection Management API v1.1
    let conn_base = format!("/x-nmos/connection/{CONNECTION_API_VERSION}");
    if let Some(rest) = trimmed.strip_prefix(&conn_base) {
        let rest = rest.trim_start_matches('/');
        if rest.is_empty() {
            return (200, json!(["bulk/", "single/"]));
        }
        if rest == "bulk" {
            return (200, json!(["senders/", "receivers/"]));
        }
        if rest == "bulk/senders" || rest == "bulk/receivers" {
            return (405, json!({ "code": 405, "error": "bulk endpoints take POST only", "debug": null }));
        }
        if rest == "single" {
            return (200, json!(["senders/", "receivers/"]));
        }
        if rest == "single/receivers" {
            let listing: Vec<Value> = snapshot.receivers.keys().map(|id| json!(format!("{id}/"))).collect();
            return (200, Value::Array(listing));
        }
        if rest == "single/senders" {
            let listing: Vec<Value> = snapshot.senders.keys().map(|id| json!(format!("{id}/"))).collect();
            return (200, Value::Array(listing));
        }
        for (prefix, kind) in [("single/receivers/", "receiver"), ("single/senders/", "sender")] {
            let Some(item) = rest.strip_prefix(prefix) else { continue };
            let (id, leaf) = match item.split_once('/') {
                Some((id, leaf)) => (id, Some(leaf)),
                None => (item, None),
            };
            if snapshot.resource(kind, id).is_none() {
                return not_found(path);
            }
            return match leaf {
                None => {
                    let mut children = vec![json!("constraints/"), json!("staged/"), json!("active/")];
                    if kind == "sender" {
                        children.push(json!("transportfile/"));
                        children.push(json!("transporttype/"));
                    } else {
                        children.push(json!("transporttype/"));
                    }
                    (200, Value::Array(children))
                }
                Some("constraints") => (200, connection::constraints(kind)),
                Some("staged") => (200, snapshot.staged(kind, id)),
                Some("active") => (200, snapshot.active(kind, id)),
                Some("transporttype") => (200, json!(crate::nmos::TRANSPORT)),
                // An MQTT sender has no transport file; IS-05 says 404 for that.
                Some("transportfile") if kind == "sender" => {
                    (404, json!({ "code": 404, "error": "MQTT senders have no transport file", "debug": path }))
                }
                _ => not_found(path),
            };
        }
        return not_found(path);
    }

    let Some(rest) = trimmed.strip_prefix(&base) else {
        return not_found(path);
    };
    let rest = rest.trim_start_matches('/');

    if rest.is_empty() {
        let mut listing = vec![json!("self/")];
        listing.extend(COLLECTIONS.iter().map(|c| json!(format!("{c}/"))));
        return (200, Value::Array(listing));
    }
    if rest == "self" {
        return (200, snapshot.node.clone());
    }
    if rest == "x-manifest" {
        return (
            if snapshot.bus_connected { 200 } else { 503 },
            json!({
                "bus": {
                    "connected": snapshot.bus_connected
                }
            })
        );
    }

    let (name, id) = match rest.split_once('/') {
        Some((name, id)) => (name, Some(id)),
        None => (rest, None),
    };
    let Some(collection) = snapshot.collection(name) else {
        return not_found(path);
    };
    match id {
        None => (200, Value::Array(collection.values().cloned().collect())),
        Some(id) => match collection.get(id) {
            Some(resource) => (200, resource.clone()),
            None => not_found(path),
        },
    }
}

fn not_found(path: &str) -> (u16, Value) {
    // A body, not a bare status. An operator staring at a 404 from a node they
    // just registered needs to see which path was actually asked for.
    (404, json!({ "code": 404, "error": "not found", "debug": path }))
}

/// Start serving, on a thread of its own. Returns the address actually bound,
/// which is not always the one asked for — port 0 means "any", and a caller
/// that assumed otherwise would advertise the wrong `href`.
pub fn serve(host: &str, port: u16, shared: Shared) -> std::io::Result<u16> {
    serve_with(host, port, shared, None)
}

/// Every IS-05 activation, as `(kind, id)`, for the thread that re-registers.
pub type Activations = std::sync::mpsc::Sender<(Kind, String)>;

/// [`serve`], telling `notify` about every activation.
pub fn serve_with(host: &str, port: u16, shared: Shared, notify: Option<Activations>) -> std::io::Result<u16> {
    let listener = TcpListener::bind((host, port))?;
    let bound = listener.local_addr()?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let shared = Arc::clone(&shared);
                    let notify = notify.clone();
                    // A thread per connection. A node polled by a handful of
                    // controllers does not need a pool, and a single-threaded
                    // accept loop would let one slow reader stall the API.
                    std::thread::spawn(move || {
                        let _ = handle(stream, &shared, notify.as_ref());
                    });
                }
                Err(e) => eprintln!("   ⚠️  [node-api] accept failed: {e}"),
            }
        }
    });
    Ok(bound)
}

/// What a staging did beyond answering: activate now, or later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Activation {
    /// Activated in the call: re-register this endpoint.
    Now(Kind, String),
    /// Accepted for this TAI instant (ns): fire then (see `fire_scheduled`).
    At(Kind, String, u128),
}

impl Snapshot {
    /// The one transition into `/active`, immediate or scheduled: maps, the
    /// IS-04 `subscription` with a new version, and the routes file.
    fn activate(&mut self, kind: Kind, id: &str, staged_after: Value, active: Value) {
        if kind == "sender" {
            self.staged_senders.insert(id.to_string(), staged_after);
            self.active_senders.insert(id.to_string(), active);
        } else {
            self.staged_receivers.insert(id.to_string(), staged_after);
            self.active_receivers.insert(id.to_string(), active);
        }
        let mut resource = self.resource(kind, id).cloned().unwrap_or(Value::Null);
        self.overlay_subscription(kind, &mut resource);
        resource["version"] = json!(crate::nmos::version_now());
        self.insert(kind, &resource);
        self.persist_routes();
    }
}

/// Stage one endpoint — the body of a single PATCH and of each bulk item.
fn stage_one(kind: Kind, id: &str, params: &Value, snapshot: &mut Snapshot) -> (u16, Value, Option<Activation>) {
    let current = snapshot.staged(kind, id);
    let out = match connection::stage(kind, &current, params, &snapshot.broker(), &connection::tai_now()) {
        Ok(out) => out,
        Err((c, b)) => return (c, b, None),
    };
    let id = id.to_string();
    if let Some(active) = out.active {
        snapshot.activate(kind, &id, out.staged, active);
        return (200, out.response, Some(Activation::Now(kind, id)));
    }
    if kind == "sender" {
        snapshot.staged_senders.insert(id.clone(), out.staged);
    } else {
        snapshot.staged_receivers.insert(id.clone(), out.staged);
    }
    snapshot.persist_routes();
    match out.scheduled {
        Some(at) => (202, out.response, Some(Activation::At(kind, id, at))),
        None => (200, out.response, None),
    }
}

/// Route a PATCH request to IS-05 Connection API endpoints.
pub fn route_patch(path: &str, patch: &Value, snapshot: &mut Snapshot) -> (u16, Value, Option<Activation>) {
    let trimmed = path.trim_end_matches('/');
    let conn_base = format!("/x-nmos/connection/{CONNECTION_API_VERSION}");
    let Some(rest) = trimmed.strip_prefix(&conn_base) else {
        return (405, json!({ "code": 405, "error": "PATCH only supported on IS-05 Connection API endpoints" }), None);
    };
    let rest = rest.trim_start_matches('/');
    for (prefix, kind) in [("single/receivers/", "receiver"), ("single/senders/", "sender")] {
        let Some(item) = rest.strip_prefix(prefix) else { continue };
        let Some((id, leaf)) = item.split_once('/') else {
            return (405, json!({ "code": 405, "error": "can only PATCH /staged" }), None);
        };
        if snapshot.resource(kind, id).is_none() {
            let (c, b) = not_found(path);
            return (c, b, None);
        }
        if leaf != "staged" {
            return (405, json!({ "code": 405, "error": "can only PATCH /staged" }), None);
        }
        return stage_one(kind, id, patch, snapshot);
    }
    let (c, b) = not_found(path);
    (c, b, None)
}

/// `POST /bulk/{senders|receivers}`: `[{id, params}]` → `[{id, code, error?}]`.
pub fn route_post(path: &str, body: &Value, snapshot: &mut Snapshot) -> (u16, Value, Vec<Activation>) {
    let trimmed = path.trim_end_matches('/');
    let kind: Kind = if trimmed == format!("/x-nmos/connection/{CONNECTION_API_VERSION}/bulk/senders") {
        "sender"
    } else if trimmed == format!("/x-nmos/connection/{CONNECTION_API_VERSION}/bulk/receivers") {
        "receiver"
    } else {
        return (405, json!({ "code": 405, "error": "POST only on /bulk/senders and /bulk/receivers", "debug": null }), Vec::new());
    };
    let Some(items) = body.as_array() else {
        return (400, json!({ "code": 400, "error": "the body must be an array of {id, params}", "debug": null }), Vec::new());
    };
    let mut results = Vec::new();
    let mut fired = Vec::new();
    for item in items {
        let id = item["id"].as_str().unwrap_or_default();
        let (code, out, act) = if snapshot.resource(kind, id).is_none() {
            (404, json!({ "error": "no such endpoint" }), None)
        } else {
            stage_one(kind, id, &item["params"], snapshot)
        };
        let mut r = json!({ "id": id, "code": code });
        if code >= 400 {
            r["error"] = out.get("error").cloned().unwrap_or(json!("refused"));
        }
        results.push(r);
        fired.extend(act);
    }
    (200, Value::Array(results), fired)
}

/// Fire a scheduled activation at `at` unless it was cancelled or replaced.
fn fire_scheduled(shared: Shared, kind: Kind, id: String, at: u128, notify: Option<Activations>) {
    std::thread::spawn(move || {
        // `at` is TAI, like every IS-05 activation time.
        let now = connection::tai_now_ns();
        if at > now {
            std::thread::sleep(std::time::Duration::from_nanos((at - now).min(u64::MAX as u128) as u64));
        }
        let Ok(mut snapshot) = shared.write() else { return };
        let staged = snapshot.staged(kind, &id);
        // Still the same pending activation? A cancel or a new schedule wins.
        if staged["activation"]["activation_time"].as_str() != Some(connection::fmt_ts(at).as_str()) {
            return;
        }
        let (active, after) = connection::fire(kind, &staged, &snapshot.broker());
        snapshot.activate(kind, &id, after, active);
        drop(snapshot);
        if let Some(tx) = notify {
            let _ = tx.send((kind, id));
        }
    });
}

/// Re-arm every scheduled activation the routes file restored: its timer died
/// with the last process, and without one `/staged` would stay locked (423)
/// for ever. One already due fires at once.
pub fn rearm_scheduled(shared: &Shared, notify: Option<Activations>) -> usize {
    let pending: Vec<(Kind, String, u128)> = match shared.read() {
        Ok(s) => s
            .staged_senders
            .iter()
            .map(|(id, v)| ("sender", id, v))
            .chain(s.staged_receivers.iter().map(|(id, v)| ("receiver", id, v)))
            .filter_map(|(k, id, v)| {
                let at = v["activation"]["activation_time"].as_str().and_then(connection::parse_ts)?;
                v["activation"]["mode"].as_str().filter(|m| m.starts_with("activate_scheduled"))?;
                Some((k as Kind, id.clone(), at))
            })
            .collect(),
        Err(_) => return 0,
    };
    for (kind, id, at) in &pending {
        fire_scheduled(Arc::clone(shared), kind, id.clone(), *at, notify.clone());
    }
    pending.len()
}

/// After a PATCH or POST: tell the registry now, or arrange to fire later.
fn after_staging(shared: &Shared, notify: Option<&Activations>, act: Activation) {
    match act {
        Activation::Now(kind, id) => {
            if let Some(tx) = notify {
                let _ = tx.send((kind, id));
            }
        }
        Activation::At(kind, id, at) => fire_scheduled(Arc::clone(shared), kind, id, at, notify.cloned()),
    }
}

fn handle(mut stream: TcpStream, shared: &Shared, notify: Option<&Activations>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;

    // The headers have to come off the socket before the response goes back, or
    // a client that sent a body sees its own request echoed into the next read.
    // Exactly one of them is read on the way past: `Accept` chooses between the
    // document and the page — see `browse.rs` for why the page exists.
    let mut accept = String::new();
    let mut content_length: usize = 0;
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("accept") {
                accept = value.trim().to_string();
            } else if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse::<usize>().unwrap_or(0);
            }
        }
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let target = parts.next().unwrap_or("/");
    // Query strings are accepted and ignored: `?paging.limit=…` is a Query API
    // parameter that a client may send here out of habit, and 404ing on it
    // would be a worse answer than serving the collection.
    let path = target.split('?').next().unwrap_or("/");

    let (status, body) = match method {
        "GET" => match shared.read() {
            Ok(snapshot) => route(path, &snapshot),
            // A poisoned lock means a writer panicked. 503 is the truth —
            // the node is there and cannot currently answer — and it is a very
            // different fact from a 404.
            Err(_) => (503, json!({ "code": 503, "error": "snapshot unavailable" })),
        },
        "PATCH" | "POST" => {
            let mut body_bytes = vec![0u8; content_length];
            if content_length > 0 {
                reader.read_exact(&mut body_bytes)?;
            }
            match serde_json::from_slice::<Value>(&body_bytes) {
                Err(e) => (400, json!({ "code": 400, "error": format!("the body is not JSON — {e}"), "debug": null })),
                Ok(doc) => match shared.write() {
                    Ok(mut snapshot) => {
                        let (code, body, acts) = if method == "PATCH" {
                            let (c, b, a) = route_patch(path, &doc, &mut snapshot);
                            (c, b, a.into_iter().collect::<Vec<_>>())
                        } else {
                            route_post(path, &doc, &mut snapshot)
                        };
                        drop(snapshot);
                        for act in acts {
                            after_staging(shared, notify, act);
                        }
                        (code, body)
                    }
                    Err(_) => (503, json!({ "code": 503, "error": "snapshot unavailable" })),
                },
            }
        },
        "OPTIONS" => (200, json!({})),
        _ => (405, json!({ "code": 405, "error": "Method Not Allowed" })),
    };

    // One document, two representations, and the JSON is what an unopinionated
    // client gets. `Vary: Accept` is not decoration: a shared cache that stored
    // the browser's page and served it to the AMWA testing tool would fail the
    // node on content type alone.
    let html = crate::browse::wants_html(&accept);
    let (content_type, payload) = if html {
        ("text/html; charset=utf-8", crate::browse::render(path, status, &body).into_bytes())
    } else {
        ("application/json", serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec()))
    };
    write!(
        stream,
        "HTTP/1.1 {status} {}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, PUT, POST, PATCH, HEAD, OPTIONS, DELETE\r\n\
         Access-Control-Allow-Headers: Content-Type, Accept\r\n\
         Vary: Accept\r\n\
         Connection: close\r\n\r\n",
        reason(status),
        payload.len(),
    )?;
    stream.write_all(&payload)?;
    stream.flush()
}

pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        404 => "Not Found",
        423 => "Locked",
        405 => "Method Not Allowed",
        503 => "Service Unavailable",
        _ => "OK",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Snapshot {
        let mut s = Snapshot { node: json!({ "id": "node-1", "label": "APK:audio:DataBus" }), ..Default::default() };
        s.insert("device", &json!({ "id": "dev-1", "label": "APK:audio:HAL_Fader" }));
        s.insert("sender", &json!({ "id": "snd-1", "label": "APK:audio:HAL_Fader out" }));
        s
    }

    #[test]
    fn the_discovery_ladder_answers_every_rung() {
        // A controller handed only `href` walks down these rungs. A missing
        // rung is a node that cannot be found from its own address.
        let s = snapshot();
        assert_eq!(route("/", &s).1, json!(["x-nmos/"]));
        assert_eq!(route("/x-nmos/", &s).1, json!(["node/", "connection/", "events/"]));
        assert_eq!(route("/x-nmos/node/", &s).1, json!(["v1.3/"]));
        assert_eq!(route("/x-nmos/connection/", &s).1, json!(["v1.1/"]));
        let (status, body) = route("/x-nmos/node/v1.3/", &s);
        assert_eq!(status, 200);
        assert_eq!(body[0], json!("self/"));
        assert_eq!(body.as_array().expect("a list").len(), 6);
    }

    #[test]
    fn is05_receiver_constraints_and_routing() {
        let mut s = snapshot();
        s.insert("receiver", &json!({ "id": "rcv-1", "label": "APK:audio:HAL_Fader in" }));

        // constraints
        let (status, constraints) = route("/x-nmos/connection/v1.1/single/receivers/rcv-1/constraints", &s);
        assert_eq!(status, 200);
        assert!(constraints.as_array().is_some());

        // initial staged and active
        let (status, staged) = route("/x-nmos/connection/v1.1/single/receivers/rcv-1/staged", &s);
        assert_eq!(status, 200);
        assert_eq!(staged["master_enable"], json!(false));

        // patch staged with activation
        let patch = json!({
            "sender_id": "snd-1",
            "master_enable": true,
            "activation": { "mode": "activate_immediate" }
        });
        let (patch_status, patch_res, activated) = route_patch("/x-nmos/connection/v1.1/single/receivers/rcv-1/staged", &patch, &mut s);
        assert_eq!(patch_status, 200);
        assert_eq!(activated, Some(Activation::Now("receiver", "rcv-1".to_string())));
        assert_eq!(patch_res["sender_id"], json!("snd-1"));
        assert_eq!(patch_res["master_enable"], json!(true));

        // active reflects the patched route
        let (active_status, active) = route("/x-nmos/connection/v1.1/single/receivers/rcv-1/active", &s);
        assert_eq!(active_status, 200);
        assert_eq!(active["sender_id"], json!("snd-1"));
        assert_eq!(active["master_enable"], json!(true));

        // and so does the IS-04 receiver a controller reads from the registry
        let (_, receiver) = route("/x-nmos/node/v1.3/receivers/rcv-1", &s);
        assert_eq!(receiver["subscription"], json!({ "sender_id": "snd-1", "active": true }));

        // a rebuilt resource (what main.rs registers again) keeps the route
        let mut rebuilt = json!({ "id": "rcv-1", "subscription": { "sender_id": null, "active": false } });
        s.overlay_subscription("receiver", &mut rebuilt);
        assert_eq!(rebuilt["subscription"]["sender_id"], json!("snd-1"));

        // staged-only patches do not activate; withdrawn endpoints forget
        let (_, _, again) = route_patch("/x-nmos/connection/v1.1/single/receivers/rcv-1/staged", &json!({ "master_enable": false }), &mut s);
        assert!(again.is_none());
        assert_eq!(route("/x-nmos/connection/v1.1/single/receivers/rcv-1/active", &s).1["master_enable"], json!(true));
        s.forget_connection("receiver", "rcv-1");
        assert_eq!(route("/x-nmos/connection/v1.1/single/receivers/rcv-1/active", &s).1["sender_id"], json!(null));
        assert_eq!(route_patch("/x-nmos/connection/v1.1/single/receivers/nope/staged", &patch, &mut s).0, 404);
    }

    #[test]
    fn bulk_stages_every_item_and_reports_each() {
        let mut s = snapshot();
        s.insert("receiver", &json!({ "id": "rcv-1" }));
        let body = json!([
            { "id": "rcv-1", "params": { "sender_id": "snd-1", "master_enable": true, "activation": { "mode": "activate_immediate" } } },
            { "id": "nope", "params": {} },
            { "id": "rcv-1", "params": { "bogus": 1 } },
        ]);
        let (code, out, fired) = route_post("/x-nmos/connection/v1.1/bulk/receivers", &body, &mut s);
        assert_eq!(code, 200);
        let codes: Vec<u64> = out.as_array().unwrap().iter().map(|r| r["code"].as_u64().unwrap()).collect();
        assert_eq!(codes, [200, 404, 400]);
        assert_eq!(fired, vec![Activation::Now("receiver", "rcv-1".to_string())]);
        assert_eq!(route("/x-nmos/connection/v1.1/bulk/receivers", &s).0, 405);
        assert_eq!(route("/x-nmos/connection/v1.1/", &s).1, json!(["bulk/", "single/"]));
    }

    #[test]
    fn a_scheduled_patch_answers_202_and_leaves_active_alone() {
        let mut s = snapshot();
        s.insert("receiver", &json!({ "id": "rcv-1" }));
        let patch = json!({ "master_enable": true, "activation": { "mode": "activate_scheduled_relative", "requested_time": "5:0" } });
        let (code, body, act) = route_patch("/x-nmos/connection/v1.1/single/receivers/rcv-1/staged", &patch, &mut s);
        assert_eq!(code, 202);
        assert!(matches!(act, Some(Activation::At("receiver", _, _))));
        assert_eq!(body["activation"]["mode"], "activate_scheduled_relative");
        assert_eq!(route("/x-nmos/connection/v1.1/single/receivers/rcv-1/active", &s).1["master_enable"], false);
    }

    #[test]
    fn routes_survive_a_restart_through_the_file() {
        let dir = std::env::temp_dir().join(format!("nmos-routes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("routes.json");
        let mut s = snapshot();
        s.routes_file = Some(file.clone());
        s.insert("receiver", &json!({ "id": "rcv-1" }));
        let patch = json!({ "sender_id": "snd-1", "master_enable": true, "activation": { "mode": "activate_immediate" } });
        assert_eq!(route_patch("/x-nmos/connection/v1.1/single/receivers/rcv-1/staged", &patch, &mut s).0, 200);

        // A new process: empty snapshot, file read back, resource rebuilt.
        let mut fresh = snapshot();
        let doc: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(fresh.load_routes(&doc), 1);
        let mut rebuilt = json!({ "id": "rcv-1", "subscription": { "sender_id": null, "active": false } });
        fresh.overlay_subscription("receiver", &mut rebuilt);
        assert_eq!(rebuilt["subscription"], json!({ "sender_id": "snd-1", "active": true }));

        // Forgetting saves too.
        s.forget_connection("receiver", "rcv-1");
        let doc: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(doc["active_receivers"], json!({}));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn is07_sources_answer_type_and_state() {
        let mut s = snapshot();
        assert_eq!(route("/x-nmos/events/v1.0/sources/", &s).1, json!([]));
        let state = json!({ "identity": { "source_id": "src-9" }, "event_type": "boolean", "payload": { "value": true } });
        let mut on_the_wire = state.clone();
        on_the_wire["identity"]["flow_id"] = json!("flow-9");
        s.events.insert("src-9".into(), (json!({ "type": "boolean" }), on_the_wire));
        assert_eq!(route("/x-nmos/events/", &s).1, json!(["v1.0/"]));
        assert_eq!(route("/x-nmos/events/v1.0/", &s).1, json!(["sources/"]));
        assert_eq!(route("/x-nmos/events/v1.0/sources/", &s).1, json!(["src-9/"]));
        assert_eq!(route("/x-nmos/events/v1.0/sources/src-9/type", &s).1, json!({ "type": "boolean" }));
        assert_eq!(route("/x-nmos/events/v1.0/sources/src-9/state", &s).1, state);
        assert_eq!(route("/x-nmos/events/v1.0/sources/nope/state", &s).0, 404);
    }

    #[test]
    fn self_is_the_node_that_was_registered() {
        let (status, body) = route("/x-nmos/node/v1.3/self", &snapshot());
        assert_eq!(status, 200);
        assert_eq!(body["id"], json!("node-1"));
    }

    #[test]
    fn a_collection_lists_and_an_id_selects() {
        let s = snapshot();
        assert_eq!(route("/x-nmos/node/v1.3/devices", &s).1.as_array().expect("a list").len(), 1);
        assert_eq!(route("/x-nmos/node/v1.3/devices/dev-1", &s).1["id"], json!("dev-1"));
        assert_eq!(route("/x-nmos/node/v1.3/devices/nope", &s).0, 404);
    }

    #[test]
    fn an_empty_collection_is_an_empty_list_and_not_a_404() {
        // The distinction a controller depends on: "this node has no receivers"
        // and "this node does not implement receivers" are different answers.
        assert_eq!(route("/x-nmos/node/v1.3/receivers", &snapshot()).1, json!([]));
    }

    #[test]
    fn trailing_slashes_and_query_strings_do_not_change_the_answer() {
        let s = snapshot();
        assert_eq!(route("/x-nmos/node/v1.3/devices/", &s).0, 200);
        assert_eq!(route("/x-nmos/node/v1.3/self/", &s).1["id"], json!("node-1"));
    }

    #[test]
    fn an_unknown_path_says_which_path_it_did_not_find() {
        let (status, body) = route("/x-nmos/node/v1.3/widgets", &snapshot());
        assert_eq!(status, 404);
        assert_eq!(body["debug"], json!("/x-nmos/node/v1.3/widgets"));
    }

    #[test]
    fn x_catalog_serves_the_published_decisions_or_says_it_has_none() {
        let mut s = snapshot();
        assert_eq!(route("/x-catalog", &s).0, 503);
        s.catalog = json!({ "schema": "apk.audio/nmos-bridge-catalog@1", "elements": [] });
        assert_eq!(route("/x-catalog", &s), (200, s.catalog.clone()));
        assert_eq!(route("/x-nmos/node/v1.3/x-catalog/", &s).0, 200);
    }

    #[test]
    fn x_suggestions_is_503_until_a_plan_is_read_then_the_document() {
        let mut s = snapshot();
        assert_eq!(route("/x-suggestions", &s).0, 503);
        s.suggestions = json!({ "schema": crate::streamplan::SCHEMA, "suggestions": [] });
        assert_eq!(route("/x-suggestions", &s), (200, s.suggestions.clone()));
        assert_eq!(route("/x-nmos/node/v1.3/x-suggestions", &s).0, 200);
    }

    #[test]
    fn x_manifest_answers_bus_connectivity() {
        let mut s = snapshot();
        s.bus_connected = true;
        let (status, body) = route("/x-manifest", &s);
        assert_eq!(status, 200);
        assert_eq!(body["bus"]["connected"], json!(true));

        s.bus_connected = false;
        let (status, body) = route("/x-manifest", &s);
        assert_eq!(status, 503);
        assert_eq!(body["bus"]["connected"], json!(false));
    }

    #[test]
    fn removing_a_resource_takes_it_out_of_the_collection() {
        let mut s = snapshot();
        s.remove("device", "dev-1");
        assert_eq!(route("/x-nmos/node/v1.3/devices", &s).1, json!([]));
    }
}
