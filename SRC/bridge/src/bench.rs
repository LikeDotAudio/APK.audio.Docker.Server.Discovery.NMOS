// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The drawn bench, read as devices and pins.
//!
//! `Simulation/Bench.json` is written by `.apk.scripts/build_simulation_model.py`
//! and read by the Simulation window. This module is the third reader, and it
//! reads the same two tables the window draws — `Devices` and `Pins` — so what
//! is announced to NMOS is what is on the screen rather than a second opinion
//! about it.
//!
//! # The model is a FILE, and that is not an oversight
//!
//! Nothing is retained under `APK.audio/Gui/Simulation/#`: the sheet's tables
//! carry a `topic` field because they are OcaTables and every OcaTable names
//! one, but no agent publishes them. So this reads the file. The consequence
//! is stated here rather than discovered later — the announcer has to be told
//! when the file changes, because the bus will not tell it.
//!
//! # A pin's side is DRAWN, and that is a third kind of evidence
//!
//! `element.rs` has two: `measured` (read off bus traffic) and `inferred`
//! (matched from a class string). A pin has neither. Its side is a fact about
//! the sheet — the builder put it on the left edge, the right edge or the
//! bottom — and the sheet is a hypothesis. `benchnmos.rs` writes that as
//! `apk.audio/direction-basis: drawn`, because a drawn direction rendered
//! identically to a measured one is the defect this repository keeps finding in
//! its own history, and adding a simulation to the registry is the largest
//! opportunity it has ever had to commit it.
//!
//! # A connection point faces both ways
//!
//! 97 of this sheet's 198 pins are `connection` — the points along a box's
//! bottom edge, every one of them `network` or `control`. They are not a signal
//! input or a signal output; they are the attachment through which a thing is
//! both addressable and observable. So they yield a Sender AND a Receiver,
//! tagged `apk.audio/pin-side: connection` so the claim can be read. Giving
//! them neither would leave 55 of the 94 boxes on this sheet with a Device and
//! nothing on it — every mDNS service, every serial port — which is a catalogue
//! of things a controller can see and cannot act on.

use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Where the sheet is, relative to the repository root. It moved with the pods
/// (POD.THIN/OS is the one OS tree); the pre-pod `APK:PODS/POD:APK_THIN/…`
/// spelling found nothing, so `nmos-simulation` without `--model` always failed.
pub const MODEL_RELATIVE_PATH: &str = "PODS/POD.THIN/OS/Simulation/Bench.json";

/// Which edge of the box a pin is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    /// Left edge — the box takes something in.
    Input,
    /// Right edge — the box puts something out.
    Output,
    /// Bottom edge — a network or control attachment, which faces both ways.
    Connection,
}

impl Side {
    pub fn parse(raw: &str) -> Option<Side> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "input" => Some(Side::Input),
            "output" => Some(Side::Output),
            "connection" => Some(Side::Connection),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Side::Input => "input",
            Side::Output => "output",
            Side::Connection => "connection",
        }
    }

    /// Does a pin on this edge earn a Sender?
    pub fn sends(self) -> bool {
        matches!(self, Side::Output | Side::Connection)
    }

    /// Does a pin on this edge earn a Receiver?
    pub fn receives(self) -> bool {
        matches!(self, Side::Input | Side::Connection)
    }
}

/// One pin, as the sheet draws it.
#[derive(Debug, Clone)]
pub struct Pin {
    /// `U1:I1` — unique across the sheet, and the key every id is derived from.
    pub id: String,
    pub side: Side,
    /// What the builder called this terminal: `LISTENER 0`, `enp5s0f0`.
    pub terminal: String,
    /// `audio`, `network`, `power`, `control`, `signal`, `midi`, `video`, …
    pub domain: String,
    pub signal: String,
    pub connector: String,
    /// The SPICE node this pin is in the netlist emitted beside the sheet.
    pub node: String,
    /// The capture-point topic this pin stands for on the DataBus.
    pub topic: String,
    /// What the capture-point sweep last said about it: `online`, `offline`,
    /// `identified`, `unknown`. Carried onto the resource as a tag and never
    /// turned into an NMOS state — see `benchnmos.rs`.
    pub status: String,
}

/// One box on the sheet.
#[derive(Debug, Clone)]
pub struct Device {
    /// `U1` — the reference designator, unique across the sheet.
    pub reference: String,
    pub name: String,
    pub family: String,
    pub make: String,
    pub brand: String,
    pub pins: Vec<Pin>,
}

impl Device {
    pub fn senders(&self) -> impl Iterator<Item = &Pin> {
        self.pins.iter().filter(|p| p.side.sends())
    }

    pub fn receivers(&self) -> impl Iterator<Item = &Pin> {
        self.pins.iter().filter(|p| p.side.receives())
    }
}

/// One sheet.
#[derive(Debug, Clone)]
pub struct Bench {
    /// `Bench` — the sheet name, which is the top-level key of the file.
    pub sheet: String,
    /// Where it was read from, verbatim, so every resource can say so.
    pub source: String,
    pub devices: Vec<Device>,
}

impl Bench {
    pub fn pin_count(&self) -> usize {
        self.devices.iter().map(|d| d.pins.len()).sum()
    }

    pub fn sender_count(&self) -> usize {
        self.devices.iter().map(|d| d.senders().count()).sum()
    }

    pub fn receiver_count(&self) -> usize {
        self.devices.iter().map(|d| d.receivers().count()).sum()
    }
}

/// Everything that can be wrong with a sheet, kept apart because they call for
/// different actions. A file that is not there and a file that is there and
/// empty are the same silence and very different faults.
#[derive(Debug)]
pub enum BenchError {
    Unreadable { path: String, why: String },
    Malformed { path: String, why: String },
}

impl std::fmt::Display for BenchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BenchError::Unreadable { path, why } => write!(f, "{path} could not be read: {why}"),
            BenchError::Malformed { path, why } => write!(f, "{path} is not a sheet: {why}"),
        }
    }
}

#[derive(Deserialize)]
struct DeviceRow {
    #[serde(rename = "ref")]
    reference: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    family: String,
    #[serde(default)]
    make: String,
    #[serde(default)]
    brand: String,
}

#[derive(Deserialize)]
struct PinRow {
    pin: String,
    #[serde(rename = "ref")]
    reference: String,
    side: String,
    #[serde(default)]
    terminal: String,
    #[serde(default)]
    domain: String,
    #[serde(default)]
    signal: String,
    #[serde(default)]
    connector: String,
    #[serde(default)]
    node: String,
    #[serde(default)]
    topic: String,
    #[serde(default)]
    status: String,
}

/// Read a sheet off disk.
pub fn read(path: &Path) -> Result<Bench, BenchError> {
    let text = std::fs::read_to_string(path).map_err(|e| BenchError::Unreadable {
        path: path.display().to_string(),
        why: e.to_string(),
    })?;
    parse(&text, &path.display().to_string())
}

/// Parse a sheet. Separate from [`read`] so the whole of it is testable without
/// a file, which is what the tests below do.
pub fn parse(text: &str, source: &str) -> Result<Bench, BenchError> {
    let bad = |why: String| BenchError::Malformed { path: source.to_string(), why };

    let document: serde_json::Value =
        serde_json::from_str(text).map_err(|e| bad(format!("not JSON — {e}")))?;
    let object = document
        .as_object()
        .ok_or_else(|| bad("the top level is not an object".into()))?;

    // The sheet NAMES ITSELF: the file's single top-level key is the sheet, and
    // reading it rather than assuming `Bench` is what lets a second sheet be
    // announced by the same binary with `--model`.
    let (sheet, frame) = object
        .iter()
        .next()
        .ok_or_else(|| bad("the top level is empty".into()))?;
    if object.len() != 1 {
        return Err(bad(format!(
            "{} top-level keys; an OcaBin frame has exactly one, its sheet",
            object.len()
        )));
    }

    let blocks = frame
        .get("blocks")
        .and_then(|b| b.as_object())
        .ok_or_else(|| bad(format!("{sheet} has no `blocks`")))?;

    let rows = |name: &str| -> Result<&Vec<serde_json::Value>, BenchError> {
        blocks
            .get(name)
            .and_then(|b| b.get("data"))
            .and_then(|d| d.as_array())
            .ok_or_else(|| bad(format!("{sheet} has no `{name}` table")))
    };

    let device_rows: Vec<DeviceRow> = rows("Devices")?
        .iter()
        .map(|row| serde_json::from_value(row.clone()))
        .collect::<Result<_, _>>()
        .map_err(|e| bad(format!("a Devices row is not a device — {e}")))?;
    let pin_rows: Vec<PinRow> = rows("Pins")?
        .iter()
        .map(|row| serde_json::from_value(row.clone()))
        .collect::<Result<_, _>>()
        .map_err(|e| bad(format!("a Pins row is not a pin — {e}")))?;

    if device_rows.is_empty() {
        // A sheet with no boxes parses cleanly and announces nothing, which
        // would be reported as a successful run against an empty bench. That is
        // the failure mode CLAUDE.md section 5 names: a check that finds
        // nothing must be red, not green.
        return Err(bad("the Devices table is empty".into()));
    }

    let mut devices: Vec<Device> = device_rows
        .into_iter()
        .map(|row| Device {
            reference: row.reference,
            name: row.name,
            family: row.family,
            make: row.make,
            brand: row.brand,
            pins: Vec::new(),
        })
        .collect();

    for row in pin_rows {
        let Some(side) = Side::parse(&row.side) else {
            return Err(bad(format!(
                "pin {} is on side {:?}, which is not input, output or connection",
                row.pin, row.side
            )));
        };
        let Some(device) = devices.iter_mut().find(|d| d.reference == row.reference) else {
            // A pin naming a box that is not on the sheet is a broken model,
            // not a pin to drop quietly. Dropping it would announce a bench
            // with fewer endpoints than the drawing shows, and the two would
            // disagree with nothing to say so.
            return Err(bad(format!("pin {} names device {}, which is not on this sheet", row.pin, row.reference)));
        };
        device.pins.push(Pin {
            id: row.pin,
            side,
            terminal: row.terminal,
            domain: row.domain,
            signal: row.signal,
            connector: row.connector,
            node: row.node,
            topic: row.topic,
            status: row.status,
        });
    }

    Ok(Bench { sheet: sheet.clone(), source: source.to_string(), devices })
}

/// Find the sheet by walking up from `start` looking for the repository root.
///
/// The same shape as `config::find_ini`, and for the same reason: this binary
/// is run from the crate directory by `cargo run`, from the repository root by
/// `check.sh`, and from `/` in a container. A hard-coded relative path works
/// from exactly one of those.
pub fn find_model(start: &Path) -> Option<PathBuf> {
    let mut here = Some(start);
    while let Some(directory) = here {
        let candidate = directory.join(MODEL_RELATIVE_PATH);
        if candidate.is_file() {
            return Some(candidate);
        }
        here = directory.parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = r#"{
      "Bench": {
        "type": "OcaBin",
        "blocks": {
          "Devices": { "data": [
            { "ref": "U1", "name": "a talker", "family": "Audio Over IP", "make": "", "brand": "" },
            { "ref": "U2", "name": "a service", "family": "Other", "make": "", "brand": "" }
          ]},
          "Pins": { "data": [
            { "pin": "U1:I1", "ref": "U1", "side": "input",  "terminal": "LISTENER 0", "domain": "audio",
              "signal": "AVB stream sink", "connector": "", "node": "U1_I1", "topic": "t/in", "status": "identified" },
            { "pin": "U1:O1", "ref": "U1", "side": "output", "terminal": "TALKER 0", "domain": "audio",
              "signal": "AVB stream source", "connector": "", "node": "U1_O1", "topic": "t/out", "status": "identified" },
            { "pin": "U2:C1", "ref": "U2", "side": "connection", "terminal": "eth0", "domain": "network",
              "signal": "mDNS", "connector": "", "node": "U2_C1", "topic": "t/net", "status": "offline" }
          ]}
        }
      }
    }"#;

    fn sheet() -> Bench {
        parse(SHEET, "test").expect("the fixture parses")
    }

    #[test]
    fn the_sheet_names_itself_and_its_pins_hang_off_their_boxes() {
        let bench = sheet();
        assert_eq!(bench.sheet, "Bench");
        assert_eq!(bench.devices.len(), 2);
        assert_eq!(bench.pin_count(), 3);
        assert_eq!(bench.devices[0].pins.len(), 2);
    }

    #[test]
    fn a_connection_point_earns_both_endpoints() {
        // The claim the module header argues for, asserted rather than
        // described: without it, 55 of the real sheet's 94 boxes register a
        // Device with nothing on it.
        let bench = sheet();
        let service = &bench.devices[1];
        assert_eq!(service.senders().count(), 1);
        assert_eq!(service.receivers().count(), 1);
    }

    #[test]
    fn an_input_sends_nothing_and_an_output_receives_nothing() {
        let bench = sheet();
        let talker = &bench.devices[0];
        assert_eq!(talker.senders().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["U1:O1"]);
        assert_eq!(talker.receivers().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["U1:I1"]);
    }

    #[test]
    fn the_counts_are_over_the_whole_sheet() {
        let bench = sheet();
        assert_eq!(bench.sender_count(), 2);
        assert_eq!(bench.receiver_count(), 2);
    }

    #[test]
    fn an_empty_sheet_is_an_error_and_not_an_empty_bench() {
        let empty = r#"{ "Bench": { "blocks": { "Devices": { "data": [] }, "Pins": { "data": [] } } } }"#;
        let error = parse(empty, "test").expect_err("an empty Devices table is a fault");
        assert!(error.to_string().contains("empty"), "{error}");
    }

    #[test]
    fn a_pin_naming_a_box_that_is_not_there_is_an_error() {
        let orphan = r#"{ "Bench": { "blocks": {
            "Devices": { "data": [ { "ref": "U1" } ] },
            "Pins": { "data": [ { "pin": "U9:I1", "ref": "U9", "side": "input" } ] } } } }"#;
        let error = parse(orphan, "test").expect_err("an orphan pin is a fault");
        assert!(error.to_string().contains("U9"), "{error}");
    }

    #[test]
    fn an_unknown_side_is_an_error_rather_than_a_dropped_pin() {
        let odd = r#"{ "Bench": { "blocks": {
            "Devices": { "data": [ { "ref": "U1" } ] },
            "Pins": { "data": [ { "pin": "U1:X1", "ref": "U1", "side": "sideways" } ] } } } }"#;
        let error = parse(odd, "test").expect_err("an unknown side is a fault");
        assert!(error.to_string().contains("sideways"), "{error}");
    }

    #[test]
    fn a_missing_block_says_which_block() {
        let error = parse(r#"{ "Bench": { "blocks": {} } }"#, "test").expect_err("no tables");
        assert!(error.to_string().contains("Devices"), "{error}");
    }

    #[test]
    fn the_real_sheet_in_this_checkout_reads() {
        // The one test that is about THIS bench rather than a fixture. It is
        // skipped when the sheet is not in the checkout — a container runs
        // these tests with only the crate — and asserts nothing about the
        // counts, which move whenever the capture sweep runs.
        let Some(path) = find_model(Path::new(".")) else { return };
        let bench = read(&path).expect("the committed sheet parses");
        assert!(!bench.devices.is_empty());
        assert!(bench.sender_count() > 0, "a bench that announces no sender is not a bench");
        assert!(bench.receiver_count() > 0);
    }
}
