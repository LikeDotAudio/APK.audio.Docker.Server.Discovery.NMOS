// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `nmos-bridge` — the APK.audio DataBus, published as an NMOS node.
//!
//! ```text
//!   cargo run --manifest-path 'PODS/POD.protocols/PROTOCOL.discovery.NMOS/SRC/bridge/Cargo.toml'
//!   cargo run --manifest-path '…/bridge/Cargo.toml' -- --dry-run --for 10
//! ```
//!
//! # What this owns
//!
//! One job, stated as a sentence because it is the contract: **everything the
//! DataBus carries traffic about, except this process, becomes one NMOS Device
//! named `APK:audio:…` in the registry, with a Sender and a Receiver.** What
//! varies is not whether the endpoints exist but what they claim: a scope is a
//! destination, a generator is a source, and a thing that has only ever
//! declared itself carries `apk.audio/endpoint-basis: declared` on both. See
//! `nmos.rs` for why that is a tag rather than an absence.
//!
//! # What it must not do
//!
//! * **It routes only by IS-05.** Every Device advertises the bridge's IS-05
//!   Connection API (`urn:x-nmos:control:sr-ctrl/v1.1`); a controller PATCHes
//!   `/staged`, an immediate activation sets `/active` and the IS-04
//!   `subscription`, and the resource is re-registered. The API is published
//!   on loopback only (`docker-compose.yml`). See `connection.rs`.
//! * **It must not register itself.** `element.rs` reads two topic roots and
//!   neither of them can name this process — an agent is not a device. The
//!   exclusion is structural rather than a name filter, which is why there is no
//!   list of names to keep in step.
//! * **It writes three things to the bus, and nothing else.** IS-07 state at
//!   `…/nmos-bridge/Events/<source_id>` and each route's document at
//!   `…/nmos-bridge/Routes/<receiver_id>` (both retained, in a tree nothing it
//!   reads can match), and — only for an active IS-05 route — the routed
//!   sender's live messages, into the device's own input (`routes.rs`, with
//!   its guards: no retained replay, only plain SCPI into a `/Write`, no chains).
//!
//! # The three threads, and why the work is split that way
//!
//! ```text
//!   main        one blocking loop over the bus. Folds messages into the catalog.
//!   heartbeat   renews the node's 12-second lease, and sweeps stale elements.
//!   node API    accepts, one thread per connection. See nodeapi.rs.
//! ```
//!
//! The heartbeat is NOT on the bus loop, and that is the load-bearing part: a
//! burst of telemetry would otherwise be able to let the lease expire, and the
//! registry garbage-collects a late node together with every resource under it.
//! The catalog lock is taken to fold a message and dropped before any HTTP, so
//! a registry that has stopped answering slows registration and never the bus.

use apkaudio_nmos_bridge::bus;
use apkaudio_nmos_bridge::catalog::{Catalog, Change};
use apkaudio_nmos_bridge::config::Config;
use apkaudio_nmos_bridge::connection::Broker;
use apkaudio_nmos_bridge::element::{self, Element};
use apkaudio_nmos_bridge::events::{self, Effects, Events};
use apkaudio_nmos_bridge::routes::{self, Route};
use std::collections::{BTreeMap, BTreeSet};
use apkaudio_nmos_bridge::nmos::{self, ElementResources, NodeIdentity};
use apkaudio_nmos_bridge::nodeapi::{self, Shared, Snapshot};
use apkaudio_nmos_bridge::registry::{self, Heartbeat, RegistryClient};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

const USAGE: &str = "\
nmos-bridge — the APK.audio DataBus, published as an NMOS node.

    --dry-run          watch the bus and print what would be registered.
                       Touches neither the registry nor a listening socket.
    --for <seconds>    with --dry-run, how long to watch. Default 10.
    --config <path>    a config.ini to read instead of the one found by
                       walking up from the working directory.
    --help
";

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Everything the three threads share.
struct Bridge {
    identity: NodeIdentity,
    /// When the catalog's decisions were last copied into the snapshot (ms).
    catalog_published: std::sync::atomic::AtomicU64,
    /// `None` in `--dry-run`: nothing is registered and nothing is deleted.
    registry: Option<RegistryClient>,
    catalog: Mutex<Catalog>,
    snapshot: Shared,
    /// False when the registry has never had this node, or has forgotten it.
    /// The heartbeat thread reads this and re-registers everything.
    node_live: AtomicBool,
    /// IS-07: every element's answered gets and tally. See `events.rs`.
    events: Mutex<Events>,
    /// The bus client, for IS-07 state messages only. `None` in `--dry-run`
    /// and until connected: a dry run writes nothing anywhere.
    bus: Mutex<Option<bus::Client>>,
    /// IS-05 routes as they forward: the plan, the source → targets table, and
    /// the source topics already subscribed. See `routes.rs`.
    routes: Mutex<(Vec<Route>, BTreeMap<String, Vec<String>>, BTreeSet<String>)>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl Bridge {
    /// Copy `Catalog::decisions()` into the Node API snapshot (`/x-catalog`).
    /// `force` = always (the sweep); otherwise at most once a second, so a
    /// telemetry burst or the retained replay does not rebuild it per message.
    fn publish_catalog(&self, force: bool) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let last = self.catalog_published.load(Ordering::Relaxed);
        if !force && now.saturating_sub(last) < 1_000 {
            return;
        }
        self.catalog_published.store(now, Ordering::Relaxed);
        let decisions = match self.catalog.lock() {
            Ok(catalog) => catalog.decisions(),
            Err(_) => return,
        };
        if let Ok(mut snapshot) = self.snapshot.write() {
            snapshot.catalog = decisions;
        }
    }

    /// Put the node into the registry. Everything else depends on it existing.
    fn register_node(&self) -> bool {
        let Some(registry) = &self.registry else { return true };
        let node = nmos::node_resource(&self.identity, &nmos::version_now());
        match registry.register("node", &node) {
            Ok(status) => {
                if let Ok(mut snapshot) = self.snapshot.write() {
                    snapshot.node = node;
                }
                println!("   ✅ [bridge] node {} registered ({status})", self.identity.id);
                self.node_live.store(true, Ordering::SeqCst);
                true
            }
            Err(e) => {
                eprintln!("   ⚠️  [bridge] node not registered — {e}");
                self.node_live.store(false, Ordering::SeqCst);
                false
            }
        }
    }

    /// Register one element's resources, parents first.
    ///
    /// A failure part-way through is left as it is rather than rolled back: a
    /// Device with no Sender is a device that offers nothing, which is a state
    /// this bridge writes on purpose elsewhere and a controller already knows
    /// how to read. Unwinding it would replace a partial truth with a missing
    /// device, and the next successful registration completes it anyway.
    fn register_element(&self, element: &Element) {
        let mut resources = nmos::resources_for_node(element, &self.identity, &nmos::version_now());
        // An IS-05 route outlives a rebuild: what the registry is told again
        // must carry the subscription a controller activated, not revert it.
        if let Ok(snapshot) = self.snapshot.read() {
            if let Some(v) = resources.sender.as_mut() {
                snapshot.overlay_subscription("sender", v);
            }
            if let Some(v) = resources.receiver.as_mut() {
                snapshot.overlay_subscription("receiver", v);
            }
        }
        self.remember(element, &resources);

        let Some(registry) = &self.registry else { return };
        for (kind, resource) in resources.in_registration_order() {
            if let Err(e) = registry.register(kind, resource) {
                eprintln!("   ⚠️  [bridge] {} {kind} not registered — {e}", element.label);
                // A rejection is about this resource; a transport failure means
                // the registry is gone and the lease is next to fail. The
                // heartbeat thread is what notices and re-registers, so this
                // stops here rather than hammering a dead socket five times.
                if matches!(e, registry::RegistryError::Transport(_)) {
                    self.node_live.store(false, Ordering::SeqCst);
                    return;
                }
            }
        }
        println!("   📎 [bridge] {}", element.summary());
    }

    /// Withdraw one element's resources, children first.
    fn withdraw_element(&self, element: &Element) {
        let resources = nmos::resources_for_node(element, &self.identity, &nmos::version_now());
        if let Ok(mut snapshot) = self.snapshot.write() {
            for (kind, id) in resources.in_deletion_order() {
                snapshot.remove(kind, &id);
                // Unreachable is dead: a withdrawn endpoint keeps no route.
                snapshot.forget_connection(kind, &id);
            }
        }
        let Some(registry) = &self.registry else { return };
        for (kind, id) in resources.in_deletion_order() {
            if let Err(e) = registry.delete(kind, &id) {
                eprintln!("   ⚠️  [bridge] {} {kind} not withdrawn — {e}", element.label);
            }
        }
        println!("   🗑️  [bridge] {} withdrawn", element.label);
    }

    /// Keep the Node API's answer identical to what the registry was told.
    ///
    /// One document, two readers — a node whose own API disagrees with its
    /// registration is the hardest kind of NMOS fault to see, because both
    /// halves answer 200.
    fn remember(&self, element: &Element, resources: &ElementResources) {
        let Ok(mut snapshot) = self.snapshot.write() else { return };
        // Withdraw first: an element that has just lost its endpoints (liveness
        // decayed) must not keep serving yesterday's sender.
        for (kind, id) in resources.in_deletion_order() {
            snapshot.remove(kind, &id);
        }
        let _ = element;
        for (kind, resource) in resources.in_registration_order() {
            snapshot.insert(kind, resource);
        }
    }

    fn apply(&self, change: Change) {
        match change {
            Change::Upsert(element) => {
                self.register_element(&element);
                // Presence may have moved, and the tally reads presence.
                self.sweep_events(&element);
            }
            Change::Remove(element) => {
                // Event senders are children of the Device: they go first.
                self.forget_events(&element);
                self.withdraw_element(&element);
            }
        }
    }

    /// IS-07: one `…/Reading/<command>` of a registered element.
    fn on_reading(&self, topic: &str, payload: &[u8]) {
        let Some((prefix, command)) = events::parse_reading(topic) else { return };
        let element = match self.catalog.lock() {
            Ok(catalog) => catalog.element_for_prefix(prefix).cloned(),
            Err(_) => None,
        };
        // A reading of something not registered is not an event of anything.
        let Some(element) = element else { return };
        let fx = match self.events.lock() {
            Ok(mut ev) => ev.reading(&element, command, payload, now_ms(), &nmos::version_now()),
            Err(_) => return,
        };
        self.apply_effects(fx);
    }

    fn sweep_events(&self, element: &Element) {
        let fx = match self.events.lock() {
            Ok(mut ev) => ev.sweep(element, now_ms()),
            Err(_) => return,
        };
        self.apply_effects(fx);
    }

    /// Serve, register and publish what `events.rs` asked for.
    fn apply_effects(&self, fx: Effects) {
        if fx.register.is_empty() && fx.states.is_empty() && fx.types.is_empty() {
            return;
        }
        if let Ok(mut snapshot) = self.snapshot.write() {
            for (kind, resource) in &fx.register {
                snapshot.insert(kind, resource);
            }
            let types: BTreeMap<&String, &serde_json::Value> = fx.types.iter().map(|(id, t)| (id, t)).collect();
            for (ids, event_type, msg) in &fx.states {
                let t = types.get(&ids.source).map(|t| (*t).clone()).unwrap_or_else(|| events::type_doc(event_type, None));
                snapshot.events.insert(ids.source.clone(), (t, msg.clone()));
            }
        }
        if let Some(registry) = &self.registry {
            for (kind, resource) in &fx.register {
                if let Err(e) = registry.register(kind, resource) {
                    eprintln!("   ⚠️  [bridge] IS-07 {kind} {} not registered — {e}", resource["label"]);
                    if matches!(e, registry::RegistryError::Transport(_)) {
                        self.node_live.store(false, Ordering::SeqCst);
                        break;
                    }
                }
            }
            for (_, resource) in fx.register.iter().filter(|(k, _)| *k == "source") {
                println!("   📡 [bridge] IS-07 source {} ({})", resource["label"].as_str().unwrap_or("?"), resource["event_type"]);
            }
        }
        for (ids, _, msg) in &fx.states {
            self.publish_retained(&ids.topic(), msg.to_string().into_bytes());
        }
    }

    /// Withdraw every IS-07 resource of an element and clear its retained states.
    fn forget_events(&self, element: &Element) {
        let ids = match self.events.lock() {
            Ok(mut ev) => ev.forget(&element.key),
            Err(_) => return,
        };
        if ids.is_empty() {
            return;
        }
        if let Ok(mut snapshot) = self.snapshot.write() {
            for i in &ids {
                snapshot.remove("sender", &i.sender);
                snapshot.forget_connection("sender", &i.sender);
                snapshot.remove("flow", &i.flow);
                snapshot.remove("source", &i.source);
                snapshot.events.remove(&i.source);
            }
        }
        if let Some(registry) = &self.registry {
            for i in &ids {
                for (kind, id) in [("sender", &i.sender), ("flow", &i.flow), ("source", &i.source)] {
                    let _ = registry.delete(kind, id);
                }
            }
        }
        for i in &ids {
            // An empty retained payload is how the broker forgets a topic.
            self.publish_retained(&i.topic(), Vec::new());
        }
    }

    /// Re-plan every active route; publish what changed; subscribe new sources.
    fn replan_routes(&self) {
        let (active, receivers, senders, active_senders) = match self.snapshot.read() {
            Ok(s) => (s.active_receivers.clone(), s.receivers.clone(), s.senders.clone(), s.active_senders.clone()),
            Err(_) => return,
        };
        let plan = {
            let Ok(catalog) = self.catalog.lock() else { return };
            let inputs = |key: &str| catalog.inputs_for(key);
            routes::plan(&active, &receivers, &senders, &active_senders, &inputs)
        };
        let Ok(mut state) = self.routes.lock() else { return };
        if state.0 == plan {
            return;
        }
        let now: BTreeSet<&String> = plan.iter().map(|r| &r.receiver_id).collect();
        for gone in state.0.iter().filter(|r| !now.contains(&r.receiver_id)) {
            self.publish_retained(&gone.topic(), Vec::new());
        }
        for r in plan.iter().filter(|r| !state.0.contains(r)) {
            match &r.idle {
                None => println!("   🔀 [bridge] route {}: {} → {}", r.label, r.source.as_deref().unwrap_or("?"), r.targets.join(", ")),
                Some(why) => println!("   ⏸️  [bridge] route {} not forwarding — {why}", r.label),
            }
            self.publish_retained(&r.topic(), r.document().to_string().into_bytes());
        }
        let table = routes::table(&plan);
        if let Ok(guard) = self.bus.lock() {
            if let Some(client) = guard.as_ref() {
                let new: Vec<String> = table.keys().filter(|s| !state.2.contains(*s)).cloned().collect();
                for source in &new {
                    match client.try_subscribe(source.as_str(), bus::qos(element::Delivery::Acknowledged)) {
                        Ok(()) => {
                            state.2.insert(source.clone());
                        }
                        Err(e) => eprintln!("   ⚠️  [bridge] cannot listen to route source {source} — {e}"),
                    }
                }
            }
        }
        state.0 = plan;
        state.1 = table;
    }

    /// A route document on the bus that is not a current route is cleared. A
    /// route whose device has not replayed yet is cleared too and published
    /// again by the next replan — harmless, and it heals every stale one.
    /// True when the topic was a route document (consumed here).
    fn prune_route_doc(&self, topic: &str, payload: &[u8]) -> bool {
        let Some(receiver_id) = topic.strip_prefix(routes::ROUTES_ROOT) else { return false };
        if payload.is_empty() {
            return true;
        }
        let current = self.routes.lock().map(|s| s.0.iter().any(|r| r.receiver_id == receiver_id)).unwrap_or(true);
        if !current {
            self.publish_retained(topic, Vec::new());
        }
        true
    }

    /// Carry one live message along every route that listens to its topic.
    fn forward(&self, topic: &str, payload: &[u8], retained: bool) {
        // A retained replay is history, not a command: it never fires a device.
        if retained {
            return;
        }
        let targets = match self.routes.lock() {
            Ok(state) => state.1.get(topic).cloned().unwrap_or_default(),
            Err(_) => return,
        };
        let write_leaf = format!("/{}", apkaudio_contracts::topics::DEVICE_WRITE_LEAF);
        for target in targets {
            if target.ends_with(&write_leaf) && !routes::scpi_safe(payload) {
                eprintln!("   🛑 [bridge] not forwarded to {target}: not one line of plain SCPI");
                continue;
            }
            let Ok(guard) = self.bus.lock() else { return };
            if let Some(client) = guard.as_ref() {
                if let Err(e) = client.try_publish(&target, bus::qos(element::Delivery::Acknowledged), false, payload.to_vec()) {
                    eprintln!("   ⚠️  [bridge] not forwarded to {target} — {e}");
                }
            }
        }
    }

    fn publish_retained(&self, topic: &str, payload: Vec<u8>) {
        let Ok(guard) = self.bus.lock() else { return };
        let Some(client) = guard.as_ref() else { return };
        // try_, never the blocking call: this runs ON the thread that drives
        // the connection, and a full request queue would deadlock it.
        if let Err(e) = client.try_publish(topic, bus::qos(element::Delivery::Acknowledged), true, payload) {
            eprintln!("   ⚠️  [bridge] IS-07 state not published to {topic} — {e}");
        }
    }

    /// Put the whole catalog back into a registry that lost it.
    fn resync(&self) {
        if !self.register_node() {
            return;
        }
        let elements: Vec<Element> = match self.catalog.lock() {
            Ok(catalog) => catalog.elements().cloned().collect(),
            Err(_) => return,
        };
        println!("   🔁 [bridge] re-registering {} element(s)", elements.len());
        for element in &elements {
            self.register_element(element);
        }
        // The IS-07 sources went with the node. Put them back, routes kept.
        let Some(registry) = &self.registry else { return };
        for element in &elements {
            let resources = match self.events.lock() {
                Ok(ev) => ev.all_resources(element, &nmos::version_now()),
                Err(_) => return,
            };
            for (kind, mut resource) in resources {
                if let Ok(snapshot) = self.snapshot.read() {
                    snapshot.overlay_subscription(kind, &mut resource);
                }
                if let Err(e) = registry.register(kind, &resource) {
                    eprintln!("   ⚠️  [bridge] IS-07 {kind} not re-registered — {e}");
                }
            }
        }
    }
}

fn main() {
    let mut dry_run = false;
    let mut watch_for = 10u64;
    let mut ini: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            "--for" => watch_for = args.next().and_then(|v| v.parse().ok()).unwrap_or(watch_for),
            "--config" => ini = args.next().map(PathBuf::from),
            "--help" | "-h" => {
                print!("{USAGE}");
                return;
            }
            other => {
                eprintln!("nmos-bridge: unknown argument {other:?}\n\n{USAGE}");
                std::process::exit(2);
            }
        }
    }

    let config = Config::load(ini.as_deref());
    if !config.enabled {
        println!("   ⏸️  [bridge] disabled in config.ini; nothing to do");
        return;
    }

    let hostname = std::env::var("HOSTNAME")
        .ok()
        .filter(|h| !h.trim().is_empty())
        .unwrap_or_else(|| "apk-nmos-bridge".to_string());
    let mut identity = NodeIdentity::new(
        format!("{}DataBus", config.label_prefix),
        &config.node_advertise_host,
        config.node_port,
        hostname,
    );

    let mut initial = Snapshot {
        broker: Some(Broker { host: config.broker_host.clone(), port: config.broker_port }),
        routes_file: if dry_run { None } else { config.state_file.clone() },
        ..Snapshot::default()
    };
    // IS-05 routes from the last run. They attach to their endpoints as the
    // retained replay re-registers them (`overlay_subscription`).
    match initial.routes_file.clone() {
        None => println!("   💭 [bridge] IS-05 routes are kept in memory only (no state_file)"),
        Some(path) => match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(doc) => {
                    let n = initial.load_routes(&doc);
                    println!("   💾 [bridge] {n} active IS-05 route(s) restored from {}", path.display());
                }
                Err(e) => eprintln!("   ⚠️  [bridge] {} is not a routes file — {e}; starting with none", path.display()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                println!("   💾 [bridge] no IS-05 routes saved yet at {}", path.display())
            }
            Err(e) => eprintln!("   ⚠️  [bridge] {} unreadable — {e}; starting with none", path.display()),
        },
    }
    let snapshot: Shared = Arc::new(RwLock::new(initial));
    let (activations_tx, activations) = std::sync::mpsc::channel::<(&'static str, String)>();

    // The Node API first, and the registration after it. A node registered
    // before its API answers is an address that refuses connections for as long
    // as it takes to bind — a small window, and the one a controller polling
    // the registry lands in.
    if !dry_run {
        let rearmed = nodeapi::rearm_scheduled(&snapshot, Some(activations_tx.clone()));
        if rearmed > 0 {
            println!("   ⏰ [bridge] {rearmed} scheduled IS-05 activation(s) re-armed from the routes file");
        }
        match nodeapi::serve_with(&config.node_bind_host, config.node_port, Arc::clone(&snapshot), Some(activations_tx)) {
            Ok(bound) => {
                // Bound, not requested. `port = 0` means "any", and advertising
                // the number that was asked for would send controllers nowhere.
                identity = NodeIdentity::new(
                    identity.label.clone(),
                    &config.node_advertise_host,
                    bound,
                    identity.hostname.clone(),
                );
                println!(
                    "   🌐 [bridge] Node API on http://{}:{bound}/x-nmos/node/{}/",
                    config.node_bind_host,
                    nmos::API_VERSION
                );
            }
            Err(e) => {
                // A hard failure, not a degraded start. CLAUDE.md section 5: a
                // missing prerequisite is never a skip. Registering a node whose
                // API could not bind publishes an address that does not answer.
                eprintln!(
                    "❌ [bridge] the Node API could not bind {}:{} — {e}\n\
                     \x20  Something else holds the port, or the host is not on this machine.",
                    config.node_bind_host, config.node_port
                );
                std::process::exit(1);
            }
        }
    }

    let own_label = identity.label.clone();
    let bridge = Arc::new(Bridge {
        identity,
        registry: (!dry_run).then(|| RegistryClient::new(&config.registry_host, config.registry_port)),
        catalog: Mutex::new(
            Catalog::new(config.label_prefix.clone(), config.stale_after, config.forget_after)
                .with_mirror_protocols(&config.mirror_protocols)
                .with_require_netbox(config.require_netbox)
                .with_own_label(own_label),
        ),
        snapshot,
        node_live: AtomicBool::new(false),
        catalog_published: std::sync::atomic::AtomicU64::new(0),
        events: Mutex::new(Events::new(config.forget_after)),
        bus: Mutex::new(None),
        routes: Mutex::new((Vec::new(), BTreeMap::new(), BTreeSet::new())),
    });

    println!("\x1b[1mnmos-bridge\x1b[0m — the DataBus, as an NMOS node");
    println!(
        "   bus mqtt://{}:{} {}  ·  registry http://{}:{}",
        config.broker_host,
        config.broker_port,
        config.describe_credentials(),
        config.registry_host,
        config.registry_port,
    );
    if dry_run {
        println!("   🔍 [bridge] dry run — watching for {watch_for}s, registering nothing");
    } else {
        bridge.register_node();
    }

    // The bus.
    let (client, mut connection) = bus::connect(&config);
    if !dry_run && let Ok(mut slot) = bridge.bus.lock() {
        *slot = Some(client.clone());
    }

    if dry_run {
        let deadline = Arc::clone(&bridge);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(watch_for));
            print_dry_run(&deadline);
            std::process::exit(0);
        });
    } else {
        let beat = Arc::clone(&bridge);
        let interval = config.heartbeat_seconds.max(1);
        let sweep_every = config.stale_after.max(5) / 3;
        std::thread::spawn(move || heartbeat_loop(beat, interval, sweep_every.max(1)));

        // IS-05 activations → IS-04. The Node API already holds the new
        // subscription; this tells the registry, off the HTTP thread.
        let patched = Arc::clone(&bridge);
        std::thread::spawn(move || {
            for (kind, id) in activations {
                let resource = match patched.snapshot.read() {
                    Ok(s) => s.resource_of(kind, &id).cloned(),
                    Err(_) => None,
                };
                let (Some(resource), Some(registry)) = (resource, patched.registry.as_ref()) else { continue };
                match registry.register(kind, &resource) {
                    Ok(_) => println!(
                        "   🔀 [bridge] {kind} {} patched → {}",
                        resource["label"].as_str().unwrap_or(&id),
                        resource["subscription"]
                    ),
                    Err(e) => eprintln!("   ⚠️  [bridge] {kind} {id} activation not registered — {e}"),
                }
                patched.replan_routes();
            }
        });
    }

    for notification in connection.iter() {
        match notification {
            Ok(bus::Event::Incoming(bus::Packet::ConnAck(_))) => {
                if let Ok(mut snapshot) = bridge.snapshot.write() {
                    snapshot.bus_connected = true;
                }
                // Subscriptions do not survive a reconnect, so they are made
                // HERE rather than once at start-up. A bridge that subscribed
                // only on the first connect goes silent after the broker
                // restarts and looks exactly like a bus with nothing on it.
                bus::subscribe_all(&client);
                // Its own route documents, so stale ones (a route that ended
                // while this process was down) can be cleared. See `prune_route_doc`.
                if let Err(e) = client.subscribe(format!("{}#", routes::ROUTES_ROOT), bus::qos(element::Delivery::Acknowledged)) {
                    eprintln!("   ⚠️  [bridge] cannot watch {}# — {e}", routes::ROUTES_ROOT);
                }
                // Route sources were subscribed on the old session; ask again.
                if let Ok(mut state) = bridge.routes.lock() {
                    state.2.clear();
                    state.0.clear();
                }
                println!("   🚀 [bridge] on the bus; watching {}", element::SUBSCRIPTIONS.join(" and "));
            }
            Ok(bus::Event::Incoming(bus::Packet::Publish(publish))) => {
                if bridge.prune_route_doc(&publish.topic, &publish.payload) {
                    continue;
                }
                bridge.forward(&publish.topic, &publish.payload, publish.retain);
                let changes = match bridge.catalog.lock() {
                    // The lock is dropped HERE, before any HTTP. A registry
                    // that has stopped answering must slow registration and
                    // never the bus.
                    Ok(mut catalog) => catalog.apply(&publish.topic, &publish.payload, now_secs()),
                    Err(e) => {
                        eprintln!("❌ [bridge] the catalog lock is poisoned — {e}");
                        std::process::exit(1);
                    }
                };
                for change in changes {
                    bridge.apply(change);
                }
                bridge.on_reading(&publish.topic, &publish.payload);
                bridge.publish_catalog(false);
            }
            Ok(_) => {}
            Err(e) => {
                if let Ok(mut snapshot) = bridge.snapshot.write() {
                    snapshot.bus_connected = false;
                }
                // rumqttc's own loop reconnects; this is the report, and it is
                // rate-limited by the client's backoff rather than by a sleep
                // here. A refused connection on a bench with no broker is the
                // ordinary case and must not be fatal — the Node API stays up
                // and answers with what it has.
                eprintln!("   ⚠️  [bridge] bus: {e}");
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    }
}

/// Renew the lease, and age the catalog.
///
/// Both on this thread because both are clocks, and neither may be behind the
/// bus loop. See the module header.
fn heartbeat_loop(bridge: Arc<Bridge>, interval: u64, sweep_every: u64) {
    let mut since_sweep = 0u64;
    loop {
        std::thread::sleep(Duration::from_secs(interval));

        if !bridge.node_live.load(Ordering::SeqCst) {
            bridge.resync();
        } else {
            match bridge
                .registry
                .as_ref()
                .map(|r| r.heartbeat(&bridge.identity.id))
            {
                Some(Ok(Heartbeat::Held)) | None => {}
                Some(Ok(Heartbeat::Expired)) => {
                    // The registry garbage-collected this node, and everything
                    // under it went with it. Not a log line — a fact to act on.
                    eprintln!("   ⚠️  [bridge] the registry has forgotten this node; re-registering");
                    bridge.node_live.store(false, Ordering::SeqCst);
                    bridge.resync();
                }
                Some(Err(e)) => {
                    eprintln!("   ⚠️  [bridge] heartbeat failed — {e}");
                    bridge.node_live.store(false, Ordering::SeqCst);
                }
            }
        }

        since_sweep += interval;
        if since_sweep >= sweep_every {
            since_sweep = 0;
            let changes = match bridge.catalog.lock() {
                Ok(mut catalog) => catalog.sweep(now_secs()),
                Err(_) => continue,
            };
            for change in changes {
                bridge.apply(change);
            }
            // A get that stopped answering turns its device's tally false here.
            let keys = bridge.events.lock().map(|ev| ev.keys()).unwrap_or_default();
            for key in keys {
                let element = bridge.catalog.lock().ok().and_then(|c| c.element(&key).cloned());
                if let Some(element) = element {
                    bridge.sweep_events(&element);
                }
            }
        }
        // Routes follow devices appearing and leaving (a restored route waits
        // for its device's replay). Publishes only what changed.
        bridge.replan_routes();
        // Every heartbeat, so the last messages of a burst the rate limit
        // skipped reach /x-catalog within one interval.
        bridge.publish_catalog(true);
    }
}

/// What `--dry-run` prints: the elements, and the resources each would make.
///
/// A table rather than JSON, because the question it answers is "did the bridge
/// see my bench, and did it get the directions right" — and that is read by a
/// person. The JSON is one `--dry-run`-less run away.
fn print_dry_run(bridge: &Bridge) {
    let elements: Vec<Element> = match bridge.catalog.lock() {
        Ok(catalog) => catalog.elements().cloned().collect(),
        Err(_) => return,
    };
    println!("\n\x1b[1m{} element(s) on the bus\x1b[0m", elements.len());
    println!(
        "   {:<44} {:<18} {:<8} {:<9} {}",
        "LABEL", "DIRECTION", "BASIS", "EVIDENCE", "CLASS"
    );
    for element in &elements {
        println!("   {}", element.summary());
        let resources = nmos::resources_for_node(element, &bridge.identity, "0:0");
        let kinds: Vec<&str> = resources.in_registration_order().iter().map(|(k, _)| *k).collect();
        println!("      → {}", kinds.join(", "));
    }
    if elements.is_empty() {
        println!(
            "   Nothing under {}.\n   \
             That is an answer, not a failure: it means no element has announced itself.",
            element::SUBSCRIPTIONS.join(" or "),
        );
    }
}
