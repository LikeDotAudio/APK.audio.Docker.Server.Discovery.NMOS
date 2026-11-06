// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Where the registry is, which sheet is announced, and on what port it answers.
//!
//! # A second section, not a second file
//!
//! `config.rs` opens with "one section, one agent", and this is the second
//! agent — so it reads `[nmos-simulation]` out of the same `config.ini`, and
//! every key it reads is named beside its function there the same way. One file
//! because the two agents share a registry and a label prefix, and two settings
//! for one registry address is how a bench ends up with half its resources in a
//! registry nobody is looking at.
//!
//! # 3219, and why the port matters
//!
//! Registering a Node publishes an `href`, and `nodeapi.rs` spends its header on
//! why that address has to answer. 3218 is the bridge's. 3219 is the next free
//! number in the block this stack publishes, and the two must not be the same:
//! the second binder would fail, and `simmain.rs` treats that as fatal rather
//! than registering a node whose API is somebody else's.
//!
//! # No broker keys, and no credentials
//!
//! This agent never connects to the bus. It reads a file and talks to the
//! registry, so there is no `broker_host` here and nothing that could carry a
//! password — `config.rs` says at length why a `config.ini` in this ecosystem
//! is not a place to put one.

use ini::Ini;
use std::env;
use std::path::{Path, PathBuf};

/// The ini section this agent reads.
pub const SECTION: &str = "nmos-simulation";

#[derive(Debug, Clone)]
pub struct SimulationConfig {
    pub enabled: bool,
    pub registry_host: String,
    pub registry_port: u16,
    pub node_bind_host: String,
    pub node_advertise_host: String,
    pub node_port: u16,
    pub label_prefix: String,
    pub heartbeat_seconds: u64,
    /// The sheet to announce. `None` means "walk up from the working directory
    /// looking for the committed one" — see `bench::find_model`.
    pub model: Option<PathBuf>,
    /// How often the sheet is re-read from disk. The model is a FILE and
    /// nothing on the bus announces a change to it, so the only way this node
    /// tracks a rebuild is by looking.
    pub reload_seconds: u64,
    /// The BIM API (`…/api/bim`) whose `bench/systems` holds the stream plan the node
    /// SUGGESTS IS-05 connections from (streamplan.rs). `None` = no suggestions.
    pub bim_api: Option<String>,
}

impl Default for SimulationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            registry_host: "127.0.0.1".into(),
            registry_port: 3210,
            node_bind_host: "127.0.0.1".into(),
            node_advertise_host: "127.0.0.1".into(),
            node_port: 3219,
            label_prefix: "APK:audio:".into(),
            // The same fifth of the registry's 12-second lease the bridge uses,
            // and for the same reason. conf/registry.json is the source of the
            // 12; two agents holding leases against it must not disagree about
            // the margin.
            heartbeat_seconds: 2,
            model: None,
            // A sheet is rebuilt by hand, by `build_simulation_model.py`. Every
            // 30 seconds is fast enough that a rebuild shows up in the registry
            // while somebody is still looking at it, and slow enough that
            // re-reading a 330 KB file is not a background load.
            reload_seconds: 30,
            bim_api: None,
        }
    }
}

impl SimulationConfig {
    /// Read the ini if there is one, then let the environment override it.
    pub fn load(explicit: Option<&Path>) -> Self {
        let mut config = SimulationConfig::default();
        if let Some(path) = explicit.map(PathBuf::from).or_else(crate::config::find_ini) {
            if let Ok(ini) = Ini::load_from_file(&path) {
                config.apply_ini(&ini);
                println!("   ⚙️  [simulation] configuration from {}", path.display());
            } else {
                eprintln!("   ⚠️  [simulation] {} could not be parsed; using defaults", path.display());
            }
        }
        config.apply_environment();
        config
    }

    fn apply_ini(&mut self, ini: &Ini) {
        let Some(section) = ini.section(Some(SECTION)) else { return };
        let get = |key: &str| section.get(key).map(str::trim).filter(|v| !v.is_empty());

        if let Some(v) = get("enabled") {
            self.enabled = matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes");
        }
        if let Some(v) = get("registry_host") {
            self.registry_host = v.to_string();
        }
        if let Some(v) = get("registry_port").and_then(|v| v.parse().ok()) {
            self.registry_port = v;
        }
        if let Some(v) = get("node_bind_host") {
            self.node_bind_host = v.to_string();
        }
        if let Some(v) = get("node_advertise_host") {
            self.node_advertise_host = v.to_string();
        }
        if let Some(v) = get("node_port").and_then(|v| v.parse().ok()) {
            self.node_port = v;
        }
        if let Some(v) = get("label_prefix") {
            self.label_prefix = v.to_string();
        }
        if let Some(v) = get("heartbeat_seconds").and_then(|v| v.parse().ok()) {
            self.heartbeat_seconds = v;
        }
        if let Some(v) = get("model") {
            self.model = Some(PathBuf::from(v));
        }
        if let Some(v) = get("reload_seconds").and_then(|v| v.parse().ok()) {
            self.reload_seconds = v;
        }
        if let Some(v) = get("bim_api") {
            self.bim_api = Some(v.to_string());
        }
    }

    fn apply_environment(&mut self) {
        // The registry variables are the BRIDGE's names, deliberately. Both
        // agents talk to one registry, and a compose file that moved it would
        // otherwise have to set two pairs of variables and would move one.
        if let Some(v) = environment("APK_NMOS_REGISTRY_HOST") {
            self.registry_host = v;
        }
        if let Some(v) = environment("APK_NMOS_REGISTRY_PORT").and_then(|v| v.parse().ok()) {
            self.registry_port = v;
        }
        if let Some(v) = environment("APK_SIMULATION_NODE_BIND_HOST") {
            self.node_bind_host = v;
        }
        if let Some(v) = environment("APK_SIMULATION_NODE_HOST") {
            self.node_advertise_host = v;
        }
        if let Some(v) = environment("APK_SIMULATION_NODE_PORT").and_then(|v| v.parse().ok()) {
            self.node_port = v;
        }
        if let Some(v) = environment("APK_SIMULATION_MODEL") {
            self.model = Some(PathBuf::from(v));
        }
        if let Some(v) = environment("APK_BIM_API") {
            self.bim_api = Some(v);
        }
    }
}

fn environment(name: &str) -> Option<String> {
    env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_addresses_this_stack_publishes() {
        let c = SimulationConfig::default();
        assert_eq!((c.registry_host.as_str(), c.registry_port), ("127.0.0.1", 3210));
        assert_eq!(c.node_port, 3219);
        assert_eq!(c.label_prefix, "APK:audio:");
    }

    #[test]
    fn the_two_agents_do_not_share_a_node_port() {
        // Both bind and both advertise. If these ever matched, the second to
        // start would exit and the first would be serving the other's href.
        assert_ne!(
            SimulationConfig::default().node_port,
            crate::config::Config::default().node_port,
        );
    }

    #[test]
    fn both_agents_default_to_the_same_registry() {
        // Half the bench's resources in a registry nobody is reading is the
        // failure this asserts against.
        let simulation = SimulationConfig::default();
        let bridge = crate::config::Config::default();
        assert_eq!(simulation.registry_host, bridge.registry_host);
        assert_eq!(simulation.registry_port, bridge.registry_port);
        assert_eq!(simulation.label_prefix, bridge.label_prefix);
    }

    #[test]
    fn the_heartbeat_fits_inside_the_registrys_expiry() {
        // conf/registry.json sets registration_expiry_interval to 12.
        assert!(SimulationConfig::default().heartbeat_seconds * 4 <= 12);
    }

    #[test]
    fn it_reads_its_own_section_and_not_the_bridges() {
        // One file, two sections. A reader that fell through to `[nmos-bridge]`
        // would bind this node on 3218 and take the bridge's API over.
        let ini = Ini::load_from_str(
            "[nmos-bridge]\nnode_port = 3218\n\n[nmos-simulation]\nnode_port = 4400\nreload_seconds = 5\n",
        )
        .expect("a parsable ini");
        let mut c = SimulationConfig::default();
        c.apply_ini(&ini);
        assert_eq!(c.node_port, 4400);
        assert_eq!(c.reload_seconds, 5);
    }

    #[test]
    fn an_ini_with_no_simulation_section_leaves_the_defaults_standing() {
        let ini = Ini::load_from_str("[nmos-bridge]\nnode_port = 3218\n").expect("ini");
        let mut c = SimulationConfig::default();
        c.apply_ini(&ini);
        assert_eq!(c.node_port, 3219);
    }

    #[test]
    fn the_environment_beats_the_ini() {
        let ini = Ini::load_from_str("[nmos-simulation]\nnode_port = 4400\n").expect("ini");
        let mut c = SimulationConfig::default();
        c.apply_ini(&ini);
        unsafe { env::set_var("APK_SIMULATION_NODE_PORT", "4501") };
        c.apply_environment();
        unsafe { env::remove_var("APK_SIMULATION_NODE_PORT") };
        assert_eq!(c.node_port, 4501);
    }
}
