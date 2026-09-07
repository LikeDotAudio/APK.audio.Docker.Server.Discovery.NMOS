// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The HP 3235's port map, read from `Cards.json`.
//!
//! `bench.rs` is the same wall one sheet over: it turns a drawing into boxes and
//! pins. This turns a mainframe into cards and ports, and it reads the file
//! `.apk.scripts/build_router_cards.py` writes off the routing workbook.
//!
//! # What nests, and what does not
//!
//! Cards, banks and relays nest — a relay is inside a bank is inside a card, and
//! `relay 4` alone names four different jacks because two cards use the same
//! bank numbers. A BUS does not nest: `AB0`–`AB3` run the length of the
//! mainframe, and a trunk that every slot can reach is not owned by the slot
//! that reaches it. So buses are a sibling of `cards` in the file and a plain
//! field here.
//!
//! # A thing that looks like a port and has no jack behind it
//!
//! Three populations carry `"physical": false`, and none of them may become a
//! routable Sender or Receiver:
//!
//! ```text
//!   the four analog buses    behind backplane relays 90–93
//!   the bank ties 70/71/72   cascade banks locally, occupying no global bus
//!   relay 0 of each bank     the bank common connector
//! ```
//!
//! [`Card::ports`] is the only way to walk them and it filters on that flag, so
//! a caller cannot forget. `announceable` is the count that survives it: **107**
//! of 135 relay positions across the four mux cards.
//!
//! # Which number is the card
//!
//! Three sources disagree — the sheet's `Card` column, the channel address
//! prefix, and `Router.json`'s block names. [`Card::slot`] is the ADDRESS
//! PREFIX, because that is what the instrument answers to, and an IS-04
//! resource id is hashed from a key: a registry that has already seen an id
//! cannot be corrected by a later rename. PLAN-355.01 settled it. `card_number`
//! carries the sheet's column untouched, as evidence rather than as identity.

use serde::Deserialize;
use std::fs;
use std::path::Path;

/// A string field that may be present, absent, or explicitly `null`.
///
/// `#[serde(default)]` covers absent and NOT null, and `Cards.json` writes
/// `"bus": null` for a port that reaches no trunk — which is a real answer, not
/// a missing one. Without this the whole frame failed to parse on the first
/// port that reached nothing.
fn text<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

/// Which way a port faces, from the ROUTER's side: a device's output arrives at
/// a router input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Facing {
    In,
    Out,
    /// The sheet did not say, and nothing here will guess. It is still a port —
    /// it is simply not announced as facing either way.
    Unstated,
}

impl Facing {
    pub fn parse(text: &str) -> Self {
        match text.trim().to_ascii_uppercase().as_str() {
            "IN" => Facing::In,
            "OUT" => Facing::Out,
            _ => Facing::Unstated,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Facing::In => "in",
            Facing::Out => "out",
            Facing::Unstated => "unstated",
        }
    }

    /// A router INPUT takes signal in, so the router receives on it.
    pub fn receives(self) -> bool {
        self == Facing::In
    }

    pub fn sends(self) -> bool {
        self == Facing::Out
    }
}

/// One jack. Flattened out of the bank/relay nesting, but carrying where it sat.
#[derive(Debug, Clone)]
pub struct Port {
    /// Stable within the frame, and what every id is derived from.
    pub key: String,
    pub label: String,
    pub facing: Facing,
    /// `stated` or `derived` — whether the direction was read or worked out.
    /// Carried into the tags for the same reason `benchnmos.rs` carries
    /// `drawn`: a controller sorting three producers must not have to know
    /// there are three.
    pub direction_basis: String,
    /// Slot of the card it is in — the address prefix, see the module header.
    pub card_slot: Option<i64>,
    pub card_label: String,
    /// `None` on a crosspoint edge and on the GP relay card, which have no banks.
    pub bank: Option<i64>,
    pub relay: Option<i64>,
    /// The channel address the instrument answers to, where there is one.
    pub address: Option<i64>,
    /// The global bus this port reaches, when it declares one.
    pub bus: String,
    /// `audio`, `signal` or `control`.
    pub domain: &'static str,
    pub channel: String,
    pub connected: String,
}

#[derive(Debug, Clone)]
pub struct Card {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub module: String,
    pub sheet: String,
    pub slot: Option<i64>,
    /// The sheet's own `Card` column, kept as evidence. NOT the identity.
    pub card_number: Option<i64>,
    pub ports: Vec<Port>,
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub model: String,
    pub description: String,
    pub source: String,
    pub cards: Vec<Card>,
    /// Every position the file holds, including the ones with no jack. Kept so
    /// the announcer can say what it DID NOT announce, which is the half a
    /// count alone would hide.
    pub positions: usize,
    /// Positions that name the same place twice. Dropped from `cards` and kept
    /// here — see [`load`]. One line per collision, naming what disagreed.
    pub collisions: Vec<String>,
}

impl Frame {
    pub fn announceable(&self) -> usize {
        self.cards.iter().map(|card| card.ports.len()).sum()
    }

    pub fn withheld(&self) -> usize {
        self.positions.saturating_sub(self.announceable())
    }

    pub fn senders(&self) -> usize {
        self.walk().filter(|port| port.facing.sends()).count()
    }

    pub fn receivers(&self) -> usize {
        self.walk().filter(|port| port.facing.receives()).count()
    }

    pub fn walk(&self) -> impl Iterator<Item = &Port> {
        self.cards.iter().flat_map(|card| card.ports.iter())
    }
}

// --------------------------------------------------------------- the file

#[derive(Deserialize)]
struct RawFrame {
    #[serde(default)]
    router: RawRouter,
    #[serde(default, rename = "_source", deserialize_with = "text")]
    source: String,
    #[serde(default)]
    cards: Vec<RawCard>,
}

#[derive(Deserialize, Default)]
struct RawRouter {
    #[serde(default, deserialize_with = "text")]
    model: String,
    #[serde(default, deserialize_with = "text")]
    description: String,
}

#[derive(Deserialize)]
struct RawCard {
    #[serde(default, deserialize_with = "text")]
    id: String,
    #[serde(default, deserialize_with = "text")]
    label: String,
    #[serde(default, deserialize_with = "text")]
    kind: String,
    #[serde(default, deserialize_with = "text")]
    module: String,
    #[serde(default, deserialize_with = "text")]
    sheet: String,
    #[serde(default)]
    slot: Option<i64>,
    #[serde(default, rename = "card")]
    card_number: Option<i64>,
    #[serde(default)]
    banks: Vec<RawBank>,
    /// The GP relay card states its closures directly, with no bank.
    #[serde(default)]
    relays: Vec<RawRelay>,
    #[serde(default)]
    rows: Vec<RawEdge>,
    #[serde(default)]
    columns: Vec<RawEdge>,
}

#[derive(Deserialize)]
struct RawBank {
    #[serde(default)]
    bank: Option<i64>,
    #[serde(default)]
    relays: Vec<RawRelay>,
}

#[derive(Deserialize)]
struct RawRelay {
    #[serde(default)]
    relay: Option<i64>,
    #[serde(default)]
    address: Option<i64>,
    #[serde(default, deserialize_with = "text")]
    channel: String,
    #[serde(default, deserialize_with = "text")]
    direction: String,
    #[serde(default, deserialize_with = "text")]
    direction_basis: String,
    #[serde(default, deserialize_with = "text")]
    bus: String,
    /// Absent means absent, not false — but every relay in this file states it,
    /// and a position that does NOT state it is withheld rather than assumed
    /// real. A jack invented by a default is the failure this flag exists for.
    #[serde(default)]
    physical: bool,
}

#[derive(Deserialize)]
struct RawEdge {
    #[serde(default)]
    row: Option<i64>,
    #[serde(default)]
    column: Option<String>,
    #[serde(default)]
    function: Option<String>,
    #[serde(default)]
    connected: Option<String>,
}

/// Read `Cards.json` into the frame, keeping only the ports with a jack.
pub fn load(path: &Path) -> Result<Frame, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let raw: RawFrame = serde_json::from_str(&text)
        .map_err(|error| format!("{}: {error}", path.display()))?;

    let mut positions = 0usize;
    let mut cards = Vec::new();
    let mut collisions: Vec<String> = Vec::new();

    for raw_card in raw.cards {
        let slot = raw_card.slot;
        let card_label = if raw_card.label.is_empty() {
            raw_card.id.clone()
        } else {
            raw_card.label.clone()
        };
        let mut ports = Vec::new();

        for bank in &raw_card.banks {
            for relay in &bank.relays {
                positions += 1;
                if !relay.physical {
                    continue; // a bus, a bank tie, or the bank common
                }
                ports.push(relay_port(&raw_card, &card_label, slot, bank.bank, relay));
            }
        }

        for relay in &raw_card.relays {
            positions += 1;
            if !relay.physical {
                continue;
            }
            let mut port = relay_port(&raw_card, &card_label, slot, None, relay);
            // Bench switching and mains. It is a port — that is where you find
            // out whether the thing actually closed — but calling it audio
            // would file it beside the snake.
            port.domain = "control";
            ports.push(port);
        }

        for (edge, mark) in [(&raw_card.rows, "R"), (&raw_card.columns, "C")] {
            for entry in edge {
                positions += 1;
                let Some(function) = entry.function.as_ref().filter(|f| !f.trim().is_empty())
                else {
                    continue; // an unused crosspoint is not a jack
                };
                let at = entry
                    .row
                    .map(|n| n.to_string())
                    .or_else(|| entry.column.clone())
                    .unwrap_or_default();
                let slot_text = slot.map(|s| s.to_string()).unwrap_or_else(|| "x".into());
                ports.push(Port {
                    key: format!("card{slot_text}/{mark}{at}"),
                    label: format!("{function} ({mark}{at})"),
                    // A crosspoint ROW reaches the instruments the matrix feeds
                    // and a COLUMN the sources it takes; the sheet states no
                    // `direction` for either, so the basis is `derived` and
                    // says so rather than borrowing `stated`.
                    facing: if mark == "R" { Facing::In } else { Facing::Out },
                    direction_basis: "derived".into(),
                    card_slot: slot,
                    card_label: card_label.clone(),
                    bank: None,
                    relay: None,
                    address: None,
                    bus: String::new(),
                    domain: "signal",
                    channel: function.clone(),
                    connected: entry.connected.clone().unwrap_or_default(),
                });
            }
        }

        // TWO PORTS THAT NAME ONE PLACE ARE ANNOUNCED AS NEITHER.
        //
        // `Cards.json` records the conflict this catches: sheet `500 -
        // Peripheral audio` lists bank 3 relay 4 twice, address 534 both times,
        // once on AB3 and once on an AB-04 this frame does not have. Both are
        // marked physical and the sheet does not say which is right.
        //
        // Minting an id for one of them picks the winner of a disagreement
        // nobody has settled, and an IS-04 id is hashed off its key: a registry
        // that has already seen it cannot be told later that the other one was
        // meant. Taking the last would silently drop the first. So NEITHER is
        // announced, and the collision is carried out of here by name.
        let mut counts: std::collections::HashMap<&str, usize> =
            std::collections::HashMap::new();
        for port in &ports {
            *counts.entry(port.key.as_str()).or_default() += 1;
        }
        let doubled: Vec<String> = counts
            .iter()
            .filter(|(_, n)| **n > 1)
            .map(|(key, _)| (*key).to_string())
            .collect();
        for key in &doubled {
            let names: Vec<String> = ports
                .iter()
                .filter(|p| &p.key == key)
                .map(|p| {
                    let bus = if p.bus.is_empty() { "no bus" } else { p.bus.as_str() };
                    format!("{} ({bus})", p.label)
                })
                .collect();
            collisions.push(format!(
                "{card_label}: {key} is named {} times — {} — announced as neither",
                names.len(),
                names.join(" vs ")
            ));
        }
        ports.retain(|port| !doubled.contains(&port.key));

        cards.push(Card {
            id: raw_card.id,
            label: card_label,
            kind: raw_card.kind,
            module: raw_card.module,
            sheet: raw_card.sheet,
            slot,
            card_number: raw_card.card_number,
            ports,
        });
    }

    Ok(Frame {
        model: raw.router.model,
        description: raw.router.description,
        source: raw.source,
        cards,
        positions,
        collisions,
    })
}

fn relay_port(
    card: &RawCard,
    card_label: &str,
    slot: Option<i64>,
    bank: Option<i64>,
    relay: &RawRelay,
) -> Port {
    let slot_text = slot.map(|s| s.to_string()).unwrap_or_else(|| "x".into());
    let bank_text = bank.map(|b| b.to_string()).unwrap_or_else(|| "x".into());
    let relay_text = relay.relay.map(|r| r.to_string()).unwrap_or_else(|| "x".into());
    let channel = if relay.channel.trim().is_empty() {
        "unlabelled".to_string()
    } else {
        relay.channel.trim().to_string()
    };
    Port {
        // The key carries the containment, because that IS what makes it
        // unique: `relay 4` is four jacks and `card4/bank0/relay4` is one.
        key: format!("card{slot_text}/bank{bank_text}/relay{relay_text}"),
        label: match relay.address {
            Some(address) => format!("{address} {channel}"),
            None => format!("{card_label} · {channel}"),
        },
        facing: Facing::parse(&relay.direction),
        direction_basis: if relay.direction_basis.trim().is_empty() {
            "unknown".into()
        } else {
            relay.direction_basis.trim().to_string()
        },
        card_slot: slot,
        card_label: card_label.to_string(),
        bank,
        relay: relay.relay,
        address: relay.address,
        bus: relay.bus.trim().to_string(),
        domain: if card.kind == "gp_relay" { "control" } else { "audio" },
        channel,
        connected: String::new(),
    }
}
