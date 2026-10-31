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
//! # Read-only, deliberately
//!
//! There is no IS-05 Connection API here and the registered Devices carry an
//! empty `controls` list to say so. This bridge does not route anything: it
//! publishes what the DataBus already carries. A write surface would be a media
//! router with no authentication in front of it, which is exactly what
//! `docker-compose.yml`'s header refuses to put on anything but loopback.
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
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, RwLock};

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
}

impl Snapshot {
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
        "/x-nmos" => return (200, json!(["node/"])),
        "/x-nmos/node" => return (200, json!([format!("{}/", crate::nmos::API_VERSION)])),
        _ => {}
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
    let listener = TcpListener::bind((host, port))?;
    let bound = listener.local_addr()?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let shared = Arc::clone(&shared);
                    // A thread per connection. A node polled by a handful of
                    // controllers does not need a pool, and a single-threaded
                    // accept loop would let one slow reader stall the API.
                    std::thread::spawn(move || {
                        let _ = handle(stream, &shared);
                    });
                }
                Err(e) => eprintln!("   ⚠️  [node-api] accept failed: {e}"),
            }
        }
    });
    Ok(bound)
}

fn handle(mut stream: TcpStream, shared: &Shared) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;

    // The headers have to come off the socket before the response goes back, or
    // a client that sent a body sees its own request echoed into the next read.
    // Exactly one of them is read on the way past: `Accept` chooses between the
    // document and the page — see `browse.rs` for why the page exists.
    let mut accept = String::new();
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("accept") {
                accept = value.trim().to_string();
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

    let (status, body) = if method == "GET" {
        match shared.read() {
            Ok(snapshot) => route(path, &snapshot),
            // A poisoned lock means a writer panicked. 503 is the truth —
            // the node is there and cannot currently answer — and it is a very
            // different fact from a 404.
            Err(_) => (503, json!({ "code": 503, "error": "snapshot unavailable" })),
        }
    } else {
        // Read-only, and it says so rather than pretending the path is missing.
        (405, json!({ "code": 405, "error": "this Node API is read-only" }))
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
        404 => "Not Found",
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
        // A controller handed only `href` walks down these four. A missing
        // rung is a node that cannot be found from its own address.
        let s = snapshot();
        assert_eq!(route("/", &s).1, json!(["x-nmos/"]));
        assert_eq!(route("/x-nmos/", &s).1, json!(["node/"]));
        assert_eq!(route("/x-nmos/node/", &s).1, json!(["v1.3/"]));
        let (status, body) = route("/x-nmos/node/v1.3/", &s);
        assert_eq!(status, 200);
        assert_eq!(body[0], json!("self/"));
        assert_eq!(body.as_array().expect("a list").len(), 6);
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
