// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `nmos-simulation` — the drawn bench, published as an NMOS node.
//!
//! ```text
//!   cargo run --bin nmos-simulation -- --dry-run
//!   cargo run --bin nmos-simulation -- --plan > plan.json
//!   cargo run --bin nmos-simulation -- --for 30
//!   cargo run --bin nmos-simulation -- --withdraw
//! ```
//!
//! # What this owns
//!
//! One job: **every box drawn on `Simulation/Bench.json` becomes one NMOS
//! Device, with a Sender for every pin that puts something out and a Receiver
//! for every pin that takes something in.** The sheet is the plan of the bench,
//! and this is that plan announced — under a node of its own, with
//! `apk.audio/simulated` on every resource, so nothing here can be read as the
//! bench itself.
//!
//! # What it must not do
//!
//! * **It must not register into the DataBus node.** That node is what IS on
//!   the bench. `lib.rs` says why the two are separate and `benchnmos.rs`
//!   asserts the ids cannot collide.
//! * **It must not route anything.** No IS-05; the Devices carry an empty
//!   `controls` list, and this node's own API is read-only.
//! * **It must not touch the bus.** It reads a file and talks to the registry.
//!   There is no MQTT client in this binary at all.
//!
//! # The three threads
//!
//! ```text
//!   main        registers the sheet, then sleeps or counts down `--for`
//!   heartbeat   renews the 12-second lease, and re-reads the sheet
//!   node API    accepts, one thread per connection. See nodeapi.rs.
//! ```
//!
//! The sheet is re-read on the heartbeat thread because a rebuild is the only
//! thing that changes what this node should be saying, and nothing announces
//! one: `build_simulation_model.py` writes a file. Polling its modified time is
//! the whole of the change detection, and it is stated here rather than left to
//! be discovered — a sheet rebuilt while this is running is in the registry
//! within `reload_seconds`, and not before.

use apkaudio_nmos_bridge::bench::{self, Bench};
use apkaudio_nmos_bridge::benchnmos::{self, Announcement, DeviceResources};
use apkaudio_nmos_bridge::nmos::{self, NodeIdentity};
use apkaudio_nmos_bridge::nodeapi::{self, Shared, Snapshot};
use apkaudio_nmos_bridge::registry::{Heartbeat, RegistryClient};
use apkaudio_nmos_bridge::simconfig::SimulationConfig;
use apkaudio_nmos_bridge::streamplan;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};

const USAGE: &str = "\
nmos-simulation — the drawn bench, published as an NMOS node.

    --dry-run          read the sheet and print what would be registered.
                       Touches neither the registry nor a listening socket.
    --plan             the same answer as JSON on stdout, for a checker.
    --for <seconds>    register, hold the lease for this long, then withdraw
                       and exit. Without it the node runs until it is stopped.
    --withdraw         delete everything this sheet registers, and exit.
    --model <path>     a sheet to announce instead of the committed one.
    --suggest          print the IS-05 connections the bench's stream plan
                       SUGGESTS for this sheet's senders and receivers (JSON),
                       and exit. Registers nothing, routes nothing.
    --systems <path>   the bench systems (GET /api/bim/bench/systems, saved)
                       to suggest from instead of asking bim_api.
    --config <path>    a config.ini to read instead of the one found by
                       walking up from the working directory.
    --help
";

/// Everything the three threads share.
struct Announcer {
    identity: NodeIdentity,
    /// `None` in `--dry-run` and `--plan`: nothing is registered.
    registry: Option<RegistryClient>,
    snapshot: Shared,
    label_prefix: String,
    /// The sheet as last read, and what is currently in the registry because of
    /// it. Held together because a reload has to withdraw what the previous
    /// read put there and nothing else.
    state: Mutex<State>,
    /// False when the registry has never had this node, or has forgotten it.
    node_live: AtomicBool,
    /// The BIM API whose stream plan the node suggests connections from (streamplan.rs).
    bim_api: Option<String>,
}

struct State {
    path: PathBuf,
    bench: Bench,
    /// When the file was last modified, as this process last saw it.
    stamp: Option<SystemTime>,
    /// `(kind, id)` for everything registered from the current sheet.
    registered: BTreeSet<(String, String)>,
}

impl Announcer {
    fn announcement<'a>(&'a self, bench: &'a Bench) -> Announcement<'a> {
        Announcement {
            node_id: &self.identity.id,
            sheet: &bench.sheet,
            source: &bench.source,
            label_prefix: &self.label_prefix,
        }
    }

    /// Put the node into the registry. Everything else depends on it existing.
    fn register_node(&self, bench: &Bench) -> bool {
        let Some(registry) = &self.registry else { return true };
        let node = benchnmos::node_resource(
            &self.identity,
            &bench.sheet,
            &bench.source,
            &nmos::version_now(),
        );
        match registry.register("node", &node) {
            Ok(status) => {
                if let Ok(mut snapshot) = self.snapshot.write() {
                    snapshot.node = node;
                }
                println!("   ✅ [simulation] node {} registered ({status})", self.identity.id);
                self.node_live.store(true, Ordering::SeqCst);
                true
            }
            Err(e) => {
                eprintln!("   ⚠️  [simulation] node not registered — {e}");
                self.node_live.store(false, Ordering::SeqCst);
                false
            }
        }
    }

    /// Register every box on the sheet, and withdraw whatever the previous
    /// sheet left behind that this one does not have.
    ///
    /// The withdrawal is by DIFFERENCE rather than by a rebuild-and-clear: a
    /// sheet that gained one pin must not take 657 resources out of the
    /// registry and put them back, because for the seconds that takes a
    /// controller sees a bench dismantling itself.
    /// Re-read the bench's stream plan and say which IS-05 connections it suggests for what
    /// this node has registered (`/x-suggestions`). Read-only: nothing is staged or activated.
    fn refresh_suggestions(&self) {
        let Some(api) = &self.bim_api else { return };
        match streamplan::fetch_systems(api) {
            Ok(systems) => {
                if let Ok(mut snapshot) = self.snapshot.write() {
                    let doc = streamplan::suggest(
                        &systems,
                        snapshot.senders.values(),
                        snapshot.receivers.values(),
                        nodeapi::CONNECTION_API_VERSION,
                    );
                    snapshot.suggestions = doc;
                }
            }
            Err(e) => eprintln!("   ⚠️  [simulation] the stream plan was not read — {e}"),
        }
    }

    fn register_sheet(&self, bench: &Bench) -> (usize, usize) {
        if !self.register_node(bench) {
            return (0, 0);
        }
        let announcement = self.announcement(bench);
        let plan = benchnmos::plan(&announcement, &bench.devices);

        let mut wanted: BTreeSet<(String, String)> = BTreeSet::new();
        for device in &plan {
            for (kind, resource) in device.in_registration_order() {
                let id = resource["id"].as_str().unwrap_or_default().to_string();
                wanted.insert((kind.to_string(), id));
            }
        }

        let stale: Vec<(String, String)> = match self.state.lock() {
            Ok(state) => state.registered.difference(&wanted).cloned().collect(),
            Err(_) => Vec::new(),
        };
        for (kind, id) in &stale {
            self.withdraw_one(kind, id);
        }
        if !stale.is_empty() {
            println!("   🗑️  [simulation] {} resource(s) the sheet no longer draws, withdrawn", stale.len());
        }

        let mut registered = 0usize;
        let mut refused = 0usize;
        for (index, device) in plan.iter().enumerate() {
            let ok = self.register_device(device);
            if ok {
                registered += device.count();
            } else {
                refused += 1;
            }
            // A line every twenty boxes rather than 94 lines. The question this
            // output answers is "is it getting through", and the answer to that
            // is a moving number.
            if (index + 1) % 20 == 0 || index + 1 == plan.len() {
                println!(
                    "   📎 [simulation] {}/{} box(es) · {registered} resource(s)",
                    index + 1,
                    plan.len(),
                );
            }
        }

        if let Ok(mut state) = self.state.lock() {
            state.registered = wanted;
        }
        (registered, refused)
    }

    /// One box, parents first.
    ///
    /// A failure part-way through is left standing rather than rolled back, the
    /// same choice `main.rs` makes and for the same reason: a Device with half
    /// its pins is a partial truth a controller can already read, and the next
    /// successful pass completes it.
    fn register_device(&self, resources: &DeviceResources) -> bool {
        self.remember(resources);
        let Some(registry) = &self.registry else { return true };
        for (kind, resource) in resources.in_registration_order() {
            if let Err(e) = registry.register(kind, resource) {
                eprintln!(
                    "   ⚠️  [simulation] {} {kind} not registered — {e}",
                    resource["label"].as_str().unwrap_or_default(),
                );
                if matches!(e, apkaudio_nmos_bridge::registry::RegistryError::Transport(_)) {
                    // The registry is gone and the lease is next to fail. The
                    // heartbeat thread notices and re-registers; hammering a
                    // dead socket 657 more times would take minutes.
                    self.node_live.store(false, Ordering::SeqCst);
                    return false;
                }
            }
        }
        true
    }

    /// Keep the Node API's answer identical to what the registry was told.
    fn remember(&self, resources: &DeviceResources) {
        let Ok(mut snapshot) = self.snapshot.write() else { return };
        for (kind, resource) in resources.in_registration_order() {
            snapshot.insert(kind, resource);
        }
    }

    fn withdraw_one(&self, kind: &str, id: &str) {
        if let Ok(mut snapshot) = self.snapshot.write() {
            snapshot.remove(kind, id);
        }
        let Some(registry) = &self.registry else { return };
        if let Err(e) = registry.delete(kind, id) {
            eprintln!("   ⚠️  [simulation] {kind} {id} not withdrawn — {e}");
        }
    }

    /// Take the whole sheet, and then the node, out of the registry.
    ///
    /// Children first, and the node last. Deleting the node first would work —
    /// the registry garbage-collects what is under it — but it would leave the
    /// resources to be swept on a timer rather than removed, and a controller
    /// watching the Query API would see them outlive the node that owned them.
    fn withdraw_everything(&self) {
        let ids: Vec<(String, String)> = match self.state.lock() {
            Ok(state) => state.registered.iter().rev().cloned().collect(),
            Err(_) => Vec::new(),
        };
        for (kind, id) in &ids {
            self.withdraw_one(kind, id);
        }
        if let Some(registry) = &self.registry {
            if let Err(e) = registry.delete("node", &self.identity.id) {
                eprintln!("   ⚠️  [simulation] node not withdrawn — {e}");
            }
        }
        if let Ok(mut state) = self.state.lock() {
            state.registered.clear();
        }
        println!("   🗑️  [simulation] {} resource(s) and the node withdrawn", ids.len());
    }

    /// Re-read the sheet if it has moved. Returns the new sheet if it did.
    fn reread(&self) -> Option<Bench> {
        let (path, stamp) = match self.state.lock() {
            Ok(state) => (state.path.clone(), state.stamp),
            Err(_) => return None,
        };
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if modified == stamp {
            return None;
        }
        match bench::read(&path) {
            Ok(fresh) => {
                println!(
                    "   🔁 [simulation] {} changed — {} box(es), {} pin(s)",
                    path.display(),
                    fresh.devices.len(),
                    fresh.pin_count(),
                );
                if let Ok(mut state) = self.state.lock() {
                    state.bench = fresh.clone();
                    state.stamp = modified;
                }
                Some(fresh)
            }
            Err(e) => {
                // A half-written file during a rebuild parses as nothing. The
                // stamp is NOT advanced, so the next pass tries again — which
                // is what makes a rebuild that takes two seconds harmless.
                eprintln!("   ⚠️  [simulation] the sheet did not re-read — {e}");
                None
            }
        }
    }

    /// Put the whole sheet back into a registry that lost it.
    fn resync(&self) {
        let bench = match self.state.lock() {
            Ok(state) => state.bench.clone(),
            Err(_) => return,
        };
        // Everything this process thought was registered is gone with the node,
        // so the difference must be computed against nothing rather than
        // against a memory of a registry that no longer holds it.
        if let Ok(mut state) = self.state.lock() {
            state.registered.clear();
        }
        println!("   🔁 [simulation] re-registering {} box(es)", bench.devices.len());
        let (registered, _) = self.register_sheet(&bench);
        println!("   ✅ [simulation] {registered} resource(s) back in the registry");
    }
}

fn main() {
    let mut dry_run = false;
    let mut as_plan = false;
    let mut withdraw_only = false;
    let mut run_for: Option<u64> = None;
    let mut ini: Option<PathBuf> = None;
    let mut model: Option<PathBuf> = None;
    let mut suggest_only = false;
    let mut systems_file: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            "--plan" => as_plan = true,
            "--withdraw" => withdraw_only = true,
            "--suggest" => suggest_only = true,
            "--systems" => systems_file = args.next().map(PathBuf::from),
            "--for" => run_for = args.next().and_then(|v| v.parse().ok()),
            "--config" => ini = args.next().map(PathBuf::from),
            "--model" => model = args.next().map(PathBuf::from),
            "--help" | "-h" => {
                print!("{USAGE}");
                return;
            }
            other => {
                eprintln!("nmos-simulation: unknown argument {other:?}\n\n{USAGE}");
                std::process::exit(2);
            }
        }
    }

    let mut config = SimulationConfig::load(ini.as_deref());
    if let Some(path) = model {
        config.model = Some(path);
    }
    if !config.enabled && !dry_run && !as_plan && !suggest_only {
        println!("   ⏸️  [simulation] disabled in config.ini; nothing to do");
        return;
    }

    // The sheet, before anything else. A node registered from a sheet that
    // could not be read would be an empty catalogue published as a bench.
    let path = match config.model.clone().or_else(|| {
        std::env::current_dir().ok().and_then(|cwd| bench::find_model(&cwd))
    }) {
        Some(path) => path,
        None => {
            eprintln!(
                "❌ [simulation] no sheet found.\n\
                 \x20  Looked for {} by walking up from the working directory.\n\
                 \x20  Pass --model, or run from inside the checkout.",
                bench::MODEL_RELATIVE_PATH,
            );
            std::process::exit(1);
        }
    };
    let sheet = match bench::read(&path) {
        Ok(sheet) => sheet,
        Err(e) => {
            // A hard failure. CLAUDE.md section 5: a missing path is never a
            // skip, and a sheet that will not parse is the same fault.
            eprintln!("❌ [simulation] {e}");
            std::process::exit(1);
        }
    };
    let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();

    let hostname = std::env::var("HOSTNAME")
        .ok()
        .filter(|h| !h.trim().is_empty())
        .unwrap_or_else(|| "apk-nmos-simulation".to_string());

    let quiet = as_plan;
    let mut identity = benchnmos::node_identity(
        &config.label_prefix,
        &sheet.sheet,
        &config.node_advertise_host,
        config.node_port,
        hostname.clone(),
    );

    if as_plan {
        print_plan(&identity, &sheet, &config.label_prefix);
        return;
    }
    if suggest_only {
        print_suggestions(&identity, &sheet, &config, systems_file.as_deref());
        return;
    }
    if dry_run {
        print_dry_run(&identity, &sheet);
        return;
    }

    let snapshot: Shared = Arc::new(RwLock::new(Snapshot::default()));

    // The Node API first, and the registration after it — a node registered
    // before its API answers publishes an address that refuses connections for
    // as long as it takes to bind.
    if !withdraw_only {
        match nodeapi::serve(&config.node_bind_host, config.node_port, Arc::clone(&snapshot)) {
            Ok(bound) => {
                identity = benchnmos::node_identity(
                    &config.label_prefix,
                    &sheet.sheet,
                    &config.node_advertise_host,
                    bound,
                    hostname,
                );
                println!(
                    "   🌐 [simulation] Node API on http://{}:{bound}/x-nmos/node/{}/",
                    config.node_bind_host,
                    nmos::API_VERSION,
                );
            }
            Err(e) => {
                eprintln!(
                    "❌ [simulation] the Node API could not bind {}:{} — {e}\n\
                     \x20  Something else holds the port. 3218 is the bridge's; this one is 3219.",
                    config.node_bind_host, config.node_port,
                );
                std::process::exit(1);
            }
        }
    }

    let announcer = Arc::new(Announcer {
        identity,
        registry: Some(RegistryClient::new(&config.registry_host, config.registry_port)),
        snapshot,
        label_prefix: config.label_prefix.clone(),
        state: Mutex::new(State {
            path: path.clone(),
            bench: sheet.clone(),
            stamp,
            registered: BTreeSet::new(),
        }),
        node_live: AtomicBool::new(false),
        bim_api: config.bim_api.clone(),
    });

    if !quiet {
        println!("\x1b[1mnmos-simulation\x1b[0m — the drawn bench, as an NMOS node");
        println!(
            "   sheet {} · {} box(es), {} pin(s)  ·  registry http://{}:{}",
            path.display(),
            sheet.devices.len(),
            sheet.pin_count(),
            config.registry_host,
            config.registry_port,
        );
    }

    if withdraw_only {
        // Nothing was registered by THIS process, so the ids to delete are the
        // ones the sheet derives — which is the whole point of `ids.rs`: a
        // deletion can name resources this process never created.
        let announcement = announcer.announcement(&sheet);
        let plan = benchnmos::plan(&announcement, &sheet.devices);
        if let Ok(mut state) = announcer.state.lock() {
            for device in &plan {
                for (kind, id) in device.in_deletion_order() {
                    state.registered.insert((kind.to_string(), id));
                }
            }
        }
        announcer.withdraw_everything();
        return;
    }

    let started = std::time::Instant::now();
    let (registered, refused) = announcer.register_sheet(&sheet);
    println!(
        "   ✅ [simulation] {registered} resource(s) registered in {:.1}s{}",
        started.elapsed().as_secs_f64(),
        if refused == 0 { String::new() } else { format!(" · {refused} box(es) refused") },
    );

    announcer.refresh_suggestions();

    let beat = Arc::clone(&announcer);
    let interval = config.heartbeat_seconds.max(1);
    let reload_every = config.reload_seconds.max(interval);
    std::thread::spawn(move || heartbeat_loop(beat, interval, reload_every));

    match run_for {
        Some(seconds) => {
            std::thread::sleep(Duration::from_secs(seconds));
            announcer.withdraw_everything();
        }
        None => loop {
            std::thread::sleep(Duration::from_secs(3600));
        },
    }
}

/// Renew the lease, and watch the file.
///
/// Both on this thread because both are clocks. There is no bus loop here for
/// them to fall behind, but the registration of 658 resources takes seconds and
/// the lease is twelve — so a reload must not be able to run on the same thread
/// as the beat that keeps the node alive.
fn heartbeat_loop(announcer: Arc<Announcer>, interval: u64, reload_every: u64) {
    let mut since_reload = 0u64;
    loop {
        std::thread::sleep(Duration::from_secs(interval));

        if !announcer.node_live.load(Ordering::SeqCst) {
            announcer.resync();
        } else {
            match announcer.registry.as_ref().map(|r| r.heartbeat(&announcer.identity.id)) {
                Some(Ok(Heartbeat::Held)) | None => {}
                Some(Ok(Heartbeat::Expired)) => {
                    eprintln!("   ⚠️  [simulation] the registry has forgotten this node; re-registering");
                    announcer.node_live.store(false, Ordering::SeqCst);
                    announcer.resync();
                }
                Some(Err(e)) => {
                    eprintln!("   ⚠️  [simulation] heartbeat failed — {e}");
                    announcer.node_live.store(false, Ordering::SeqCst);
                }
            }
        }

        since_reload += interval;
        if since_reload >= reload_every {
            since_reload = 0;
            if let Some(fresh) = announcer.reread() {
                let (registered, _) = announcer.register_sheet(&fresh);
                println!("   ✅ [simulation] {registered} resource(s) after the rebuild");
            }
            // The plan changes on its own clock (an editor's To bench), not the sheet's.
            announcer.refresh_suggestions();
        }
    }
}

/// What `--dry-run` prints: the sheet, and what each box would register.
///
/// A table, because the question it answers — "did it read my sheet, and did it
/// get the pins the right way round" — is read by a person.
fn print_dry_run(identity: &NodeIdentity, sheet: &Bench) {
    println!("\x1b[1mnmos-simulation\x1b[0m — dry run, registering nothing");
    println!("   node {} · {}", identity.label, identity.id);
    println!("   sheet {}", sheet.source);
    println!(
        "\n\x1b[1m{} box(es), {} pin(s) → {} sender(s), {} receiver(s)\x1b[0m",
        sheet.devices.len(),
        sheet.pin_count(),
        sheet.sender_count(),
        sheet.receiver_count(),
    );
    println!("   {:<6} {:<44} {:>5} {:>5} {:>5}", "REF", "NAME", "OUT", "IN", "PINS");
    for device in &sheet.devices {
        let mut name = device.name.clone();
        if name.chars().count() > 43 {
            name = format!("{}…", name.chars().take(42).collect::<String>());
        }
        println!(
            "   {:<6} {:<44} {:>5} {:>5} {:>5}",
            device.reference,
            name,
            device.senders().count(),
            device.receivers().count(),
            device.pins.len(),
        );
    }
    let resources: usize = {
        let announcement = Announcement {
            node_id: &identity.id,
            sheet: &sheet.sheet,
            source: &sheet.source,
            label_prefix: "APK:audio:",
        };
        benchnmos::plan(&announcement, &sheet.devices).iter().map(|d| d.count()).sum()
    };
    println!("\n   {resources} resource(s) under one node, every one of them tagged apk.audio/simulated.");
}

/// What `--plan` prints: the same answer as JSON, for `check_nmos_simulation.py`.
///
/// The checker derives the same ids independently, from the same sheet, in
/// Python. Printing them here is what lets it prove the two derivations agree —
/// a UUIDv5 namespace that drifted between the announcer and the verifier would
/// otherwise be a checker that passes while measuring nothing.
fn print_plan(identity: &NodeIdentity, sheet: &Bench, label_prefix: &str) {
    let announcement = Announcement {
        node_id: &identity.id,
        sheet: &sheet.sheet,
        source: &sheet.source,
        label_prefix,
    };
    let node = benchnmos::node_resource(identity, &sheet.sheet, &sheet.source, "0:0");
    let mut resources: Vec<Value> = vec![json!({
        "kind": "node",
        "id": identity.id,
        "label": identity.label,
        "tags": node["tags"],
    })];
    for device in benchnmos::plan(&announcement, &sheet.devices) {
        for (kind, resource) in device.in_registration_order() {
            resources.push(json!({
                "kind": kind,
                "id": resource["id"],
                "label": resource["label"],
                "transport": resource.get("transport").cloned().unwrap_or(Value::Null),
                "format": resource.get("format").cloned().unwrap_or(Value::Null),
                "tags": resource["tags"],
            }));
        }
    }
    let document = json!({
        "sheet": sheet.sheet,
        "source": sheet.source,
        "node_id": identity.id,
        "devices": sheet.devices.len(),
        "pins": sheet.pin_count(),
        "senders": sheet.sender_count(),
        "receivers": sheet.receiver_count(),
        "resources": resources,
    });
    println!("{}", serde_json::to_string_pretty(&document).unwrap_or_default());
}

/// What `--suggest` prints: the bench's planned streams joined to this sheet's senders
/// and receivers by pin — the IS-05 PATCHes a controller could send. Sends none of them.
fn print_suggestions(identity: &NodeIdentity, sheet: &Bench, config: &SimulationConfig, systems_file: Option<&std::path::Path>) {
    let systems = match systems_file {
        Some(path) => std::fs::read_to_string(path)
            .map_err(|e| format!("{}: {e}", path.display()))
            .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| format!("{}: {e}", path.display()))),
        None => match &config.bim_api {
            Some(api) => streamplan::fetch_systems(api),
            None => Err("no stream plan: pass --systems <file>, or set bim_api in config.ini / APK_BIM_API".into()),
        },
    };
    let systems = match systems {
        Ok(v) => v,
        Err(e) => {
            eprintln!("❌ [simulation] {e}");
            std::process::exit(1);
        }
    };
    let announcement = Announcement {
        node_id: &identity.id,
        sheet: &sheet.sheet,
        source: &sheet.source,
        label_prefix: &config.label_prefix,
    };
    let plan = benchnmos::plan(&announcement, &sheet.devices);
    let mut senders = Vec::new();
    let mut receivers = Vec::new();
    for device in &plan {
        for (kind, resource) in device.in_registration_order() {
            match kind {
                "sender" => senders.push(resource.clone()),
                "receiver" => receivers.push(resource.clone()),
                _ => {}
            }
        }
    }
    let doc = streamplan::suggest(&systems, &senders, &receivers, nodeapi::CONNECTION_API_VERSION);
    println!("{}", serde_json::to_string_pretty(&doc).unwrap_or_default());
}
