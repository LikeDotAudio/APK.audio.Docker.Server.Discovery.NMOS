// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `nmos-router` — the HP 3235's ports, as an IS-04 node.
//!
//!     cargo run --bin nmos-router -- --plan > plan.json
//!     cargo run --bin nmos-router -- --dry-run
//!
//! PLAN-355.01 built the port map and committed it beside its builder, and
//! nothing downstream read it. `build_capture_points.py` is the other half —
//! it files the 107 jacks as capture points. This is the registry half: **one
//! device per card, one sender or receiver per jack, and nothing at all for the
//! twenty-eight positions that look like ports and have no connector behind
//! them.**
//!
//! # It does not register anything yet, and that is deliberate
//!
//! `--plan` and `--dry-run` are the only modes. Registering into a live
//! registry mints ids that cannot be taken back — a UUIDv5 hashed off a key the
//! registry has already seen is not something a later rename can fix — so the
//! derivation is proved offline first, by `check_nmos_router.py`, which derives
//! the same ids independently in Python. A namespace that drifted between the
//! two would otherwise be a checker that passes while measuring nothing.
//!
//! Wiring this to `registry.rs` is a decision about what goes on the bench's
//! register, not about whether the derivation is right, and the second has to
//! come first.

use apkaudio_nmos_bridge::ids::resource_id;
use apkaudio_nmos_bridge::nmos::NodeIdentity;
use apkaudio_nmos_bridge::router::{self, Facing};
use apkaudio_nmos_bridge::routernmos::{self, Announcement};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
nmos-router — the HP 3235's ports as IS-04 resources

    --plan             the derivation as JSON on stdout, for the checker
    --dry-run          a human-readable summary of what would be registered
    --cards PATH       the port map (default: the committed Cards.json)
    --label-prefix S   what every label opens with (default: APK:audio:)
    --host H           the host a controller would reach this node on
    --port N           and the port
";

/// Where the map lives, relative to this crate. Committed beside its builder,
/// because a builder whose input lives in a download folder cannot be re-run.
/// The instrument library is `PODS/POD.THICK/INSTRUMENTS`, and the Router
/// family's GUI files are in its `INSTRUMENT.Router/gui/`.
const DEFAULT_CARDS: &str =
    "../../../../POD.THICK/INSTRUMENTS/INSTRUMENT.Router/gui/Cards.json";

fn main() -> ExitCode {
    let mut cards_path: Option<PathBuf> = None;
    let mut label_prefix = "APK:audio:".to_string();
    let mut host = "127.0.0.1".to_string();
    let mut port: u16 = 3215;
    let mut as_plan = false;
    let mut dry_run = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--plan" => as_plan = true,
            "--dry-run" => dry_run = true,
            "--cards" => cards_path = args.next().map(PathBuf::from),
            "--label-prefix" => {
                if let Some(value) = args.next() {
                    label_prefix = value;
                }
            }
            "--host" => {
                if let Some(value) = args.next() {
                    host = value;
                }
            }
            "--port" => {
                if let Some(value) = args.next().and_then(|v| v.parse().ok()) {
                    port = value;
                }
            }
            "--help" | "-h" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("nmos-router: unknown argument {other}\n\n{USAGE}");
                return ExitCode::FAILURE;
            }
        }
    }

    if !as_plan && !dry_run {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }

    // A missing map is a hard failure, never a skip: a checker that reports a
    // smaller number because it could not find its input is the fault this
    // repository has had three outages from.
    let path = cards_path.unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(DEFAULT_CARDS)
    });
    let frame = match router::load(&path) {
        Ok(frame) => frame,
        Err(error) => {
            eprintln!("nmos-router: {error}");
            return ExitCode::FAILURE;
        }
    };

    let identity = routernmos::node_identity(&label_prefix, &frame, &host, port, "router.local");
    let model = if frame.model.is_empty() { "3235" } else { &frame.model };
    let announcement = Announcement {
        node_id: &identity.id,
        model,
        source: &frame.source,
        label_prefix: &label_prefix,
    };

    if dry_run {
        print_dry_run(&identity, &frame, &announcement);
    } else {
        print_plan(&identity, &frame, &announcement);
    }
    ExitCode::SUCCESS
}

fn print_dry_run(
    identity: &NodeIdentity,
    frame: &router::Frame,
    announcement: &Announcement,
) {
    println!("node   {}  {}", identity.id, identity.label);
    println!(
        "frame  {} positions, {} with a connector, {} withheld (bus, bank tie or bank common)",
        frame.positions,
        frame.announceable(),
        frame.withheld()
    );
    println!(
        "faces  {} sender(s), {} receiver(s), {} with no stated direction",
        frame.senders(),
        frame.receivers(),
        frame
            .walk()
            .filter(|p| p.facing == Facing::Unstated)
            .count()
    );
    let plan = routernmos::plan(announcement, frame, "0:0");
    for card in &plan {
        println!(
            "  device {}  {}",
            card.device["id"].as_str().unwrap_or_default(),
            card.device["label"].as_str().unwrap_or_default()
        );
        println!("     {} child resource(s)", card.children.len());
    }
    for note in routernmos::withheld_cards(announcement, frame) {
        println!("  NOT registered  {note}");
    }
    for note in &frame.collisions {
        println!("  COLLISION       {note}");
    }
    let total: usize = plan.iter().map(|c| c.count()).sum();
    println!("total  {} resource(s) plus the node", total);
}

/// What `--plan` prints. The checker derives the same ids independently from
/// the same `Cards.json`, so printing them here is what lets it prove the two
/// derivations agree.
fn print_plan(identity: &NodeIdentity, frame: &router::Frame, announcement: &Announcement) {
    let node = routernmos::node_resource(identity, announcement, "0:0");
    let mut resources: Vec<Value> = vec![json!({
        "kind": "node",
        "id": identity.id,
        "label": identity.label,
        "tags": node["tags"],
    })];
    for card in routernmos::plan(announcement, frame, "0:0") {
        for (kind, resource) in card.in_registration_order() {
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
        "model": announcement.model,
        "source": frame.source,
        "node_id": identity.id,
        "node_key": format!("router:{}@{}:{}", announcement.model, identity.host, identity.port),
        "cards": frame.cards.len(),
        "positions": frame.positions,
        "announceable": frame.announceable(),
        "withheld": frame.withheld(),
        "senders": frame.senders(),
        "receivers": frame.receivers(),
        "unstated": frame.walk().filter(|p| p.facing == Facing::Unstated).count(),
        "withheld_cards": routernmos::withheld_cards(announcement, frame),
        "collisions": frame.collisions,
        // The id namespace, proved rather than assumed: the checker rebuilds
        // this one from its own Python and refuses if it differs.
        "namespace_probe": resource_id("device", "Router/probe"),
        "resources": resources,
    });
    println!("{}", serde_json::to_string_pretty(&document).unwrap_or_default());
}
