// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The parts two binaries share: NMOS identity, IS-04 rendering, the
//! Registration client, and a read-only Node API.
//!
//! # Why there is a library here at all
//!
//! There are two things in this folder that register with IS-04 and they are
//! not the same thing:
//!
//! ```text
//!   nmos-bridge       the DataBus, as an NMOS node — what is ON the bench
//!   nmos-simulation   Simulation/Bench.json, as an NMOS node — what is DRAWN
//! ```
//!
//! They differ in exactly one place — where the resources come from — and agree
//! everywhere else: the same UUIDv5 derivation, the same Registration client,
//! the same lease, the same read-only Node API. Copying those four into a
//! second binary is how two nodes on one bench come to disagree about a
//! resource id, which is the failure `ids.rs` exists to make impossible.
//!
//! # The two nodes are separate, and that is the load-bearing part
//!
//! `element.rs` refuses to read `Gui/…` because a drawing of a thing is not the
//! thing, and nothing here relaxes that. The simulation is not folded into the
//! DataBus node; it registers a node of its OWN, with `apk.audio/simulated` on
//! every resource under it. A controller can therefore drop the whole
//! simulation with one tag test, and a simulated box can never appear in the
//! same device list as a real oscilloscope by accident.

pub mod bench;
pub mod bus;
pub mod benchnmos;
pub mod browse;
pub mod catalog;
pub mod config;
pub mod connection;
pub mod discovered;
pub mod element;
pub mod events;
pub mod ids;
pub mod netbox;
pub mod nmos;
pub mod nodeapi;
pub mod router;
pub mod routes;
pub mod routernmos;
pub mod registry;
pub mod simconfig;
pub mod streamplan;
