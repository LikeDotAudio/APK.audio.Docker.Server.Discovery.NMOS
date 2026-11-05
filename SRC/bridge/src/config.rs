// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Where the broker is, where the registry is, and who this process is to both.
//!
//! # Three sources, one order, and it is stated rather than implied
//!
//! ```text
//! environment  >  config.ini  >  the default in this file
//! ```
//!
//! The environment wins because that is the only layer a container image can be
//! reconfigured through without a rebuild — everything in this stack is COPYed
//! into its image (`Dockerfile`, and `docker-compose.yml` says `--build` every
//! time), so an ini edit does not reach a running container and an env var
//! does. The ini wins over the default because a bench that wrote a number down
//! meant it.
//!
//! # Credentials come from the environment and NOWHERE else
//!
//! Restated from `contracts/rust/src/broker_auth.rs`, whose reasoning is not
//! restated in summary because it is the whole point: a `config.ini` in this
//! ecosystem is **published to the bus retained** at
//! `APK.audio/System/Config/<agent>`, so a password in one is a password
//! broadcast to every subscriber. There is no `username` key below and there
//! must not be one.
//!
//! This crate cannot import that module — see `Cargo.toml` — so the two
//! variable names are a fork, and this is the other end of it.
//!
//! # Two spellings of the broker host, and neither is new
//!
//! `MQTT_HOST` is what the orchestrator's compose sets; `APK_MQTT_HOST` is what
//! the heartbeat's does. `DockTor/manager/bus.py` reads both and says
//! the same thing at its line 48. Reading one of them is how a container comes
//! up pointed at loopback inside its own namespace.

use ini::Ini;
use std::env;
use std::path::{Path, PathBuf};

/// The ini section this agent reads. One section, one agent.
pub const SECTION: &str = "nmos-bridge";

#[derive(Debug, Clone)]
pub struct Config {
    pub enabled: bool,
    pub broker_host: String,
    pub broker_port: u16,
    pub registry_host: String,
    pub registry_port: u16,
    /// The address this bridge's own Node API is advertised on. Not always the
    /// address it BINDS: inside a container the two differ, which is why
    /// `node_advertise_host` exists separately.
    pub node_bind_host: String,
    pub node_advertise_host: String,
    pub node_port: u16,
    pub label_prefix: String,
    pub stale_after: u64,
    pub forget_after: u64,
    pub heartbeat_seconds: u64,
    /// Discovery protocols whose devices are ALREADY records in an NMOS
    /// registry, and so are never registered again. See `config.ini`.
    pub mirror_protocols: Vec<String>,
    /// Register only discovered devices NetBox holds (netbox.rs). Off by
    /// default; and even on, only once a complete inventory has been read.
    pub require_netbox: bool,
    /// Where IS-05 routes are kept across restarts (`state_file`, or
    /// `APK_NMOS_BRIDGE_STATE`). Unset = routes live in memory only, said at boot.
    pub state_file: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            broker_host: "127.0.0.1".into(),
            broker_port: 1883,
            // conf/registry.json beside this crate; docker-compose.yml publishes
            // it on loopback and the header there says why it stays there.
            registry_host: "127.0.0.1".into(),
            registry_port: 3210,
            node_bind_host: "127.0.0.1".into(),
            node_advertise_host: "127.0.0.1".into(),
            // 3218: the next free number above the four this stack already
            // publishes (3208 sandbox, 3209-3213 registry, 3215-3217 node).
            node_port: 3218,
            label_prefix: "APK:audio:".into(),
            // 3 and 10 missed 30-second windows. NOT a taste: it is the ratio
            // `contracts/src/device-record.ts` already writes for the documents
            // this bridge reads — "stale after 3 missed refresh windows,
            // removed after 10". See catalog.rs.
            stale_after: 90,
            forget_after: 300,
            // A fifth of `registration_expiry_interval`, which conf/registry.json
            // sets to 12. That is the ratio nmos-cpp's own node uses, and the
            // margin is what survives one missed beat.
            heartbeat_seconds: 2,
            // The token PLUGIN.NMOS_CONTROL says every registry Device under
            // (its `device_records::PROTOCOL`). A wire constant, not a device
            // list: re-registering those Devices fed the registry back into
            // itself — ROAD-3471, 11,722 of 11,844 Devices were echoes.
            mirror_protocols: vec!["nmos_device".into()],
            require_netbox: false,
            state_file: None,
        }
    }
}

impl Config {
    /// Read the ini if there is one, then let the environment override it.
    pub fn load(explicit: Option<&Path>) -> Self {
        let mut config = Config::default();
        if let Some(path) = explicit.map(PathBuf::from).or_else(find_ini) {
            if let Ok(ini) = Ini::load_from_file(&path) {
                config.apply_ini(&ini);
                println!("   ⚙️  [bridge] configuration from {}", path.display());
            } else {
                eprintln!("   ⚠️  [bridge] {} could not be parsed; using defaults", path.display());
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
        if let Some(v) = get("broker_host") {
            self.broker_host = v.to_string();
        }
        if let Some(v) = get("broker_port").and_then(|v| v.parse().ok()) {
            self.broker_port = v;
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
        if let Some(v) = get("stale_after_seconds").and_then(|v| v.parse().ok()) {
            self.stale_after = v;
        }
        if let Some(v) = get("forget_after_seconds").and_then(|v| v.parse().ok()) {
            self.forget_after = v;
        }
        if let Some(v) = get("heartbeat_seconds").and_then(|v| v.parse().ok()) {
            self.heartbeat_seconds = v;
        }
        // Present-but-empty is not "unset" here on purpose: `get` filters an
        // empty value out, so the only way to drop the default is a value.
        if let Some(v) = get("state_file") {
            self.state_file = Some(PathBuf::from(v));
        }
        if let Some(v) = get("require_netbox") {
            self.require_netbox = matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes");
        }
        if let Some(v) = get("mirror_protocols") {
            self.mirror_protocols =
                v.split(',').map(str::trim).filter(|p| !p.is_empty()).map(str::to_string).collect();
        }
    }

    fn apply_environment(&mut self) {
        // Both spellings — see the module header.
        if let Some(v) = first_environment(&["MQTT_HOST", "APK_MQTT_HOST"]) {
            self.broker_host = v;
        }
        if let Some(v) = first_environment(&["MQTT_PORT", "APK_MQTT_PORT"]).and_then(|v| v.parse().ok()) {
            self.broker_port = v;
        }
        if let Some(v) = first_environment(&["APK_NMOS_REGISTRY_HOST"]) {
            self.registry_host = v;
        }
        if let Some(v) = first_environment(&["APK_NMOS_REGISTRY_PORT"]).and_then(|v| v.parse().ok()) {
            self.registry_port = v;
        }
        if let Some(v) = first_environment(&["APK_NMOS_NODE_BIND_HOST"]) {
            self.node_bind_host = v;
        }
        if let Some(v) = first_environment(&["APK_NMOS_NODE_HOST"]) {
            self.node_advertise_host = v;
        }
        if let Some(v) = first_environment(&["APK_NMOS_NODE_PORT"]).and_then(|v| v.parse().ok()) {
            self.node_port = v;
        }
        if let Some(v) = first_environment(&["APK_NMOS_REQUIRE_NETBOX"]) {
            self.require_netbox = matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes");
        }
        if let Some(v) = first_environment(&["APK_NMOS_BRIDGE_STATE"]) {
            self.state_file = Some(PathBuf::from(v));
        }
    }

    /// The broker credentials, if this process has any — the contract's own
    /// policy (`apkaudio_contracts::broker_auth`, APK_MQTT_USERNAME/PASSWORD,
    /// both or neither), called rather than restated (2026-10-30 audit).
    pub fn credentials(&self) -> Option<(String, String)> {
        apkaudio_contracts::broker_auth::credentials()
    }

    /// One line for the boot log: who this run connects as, never the secret.
    pub fn describe_credentials(&self) -> String {
        match self.credentials() {
            Some((username, _)) => format!("as {username}"),
            None => "anonymously".to_string(),
        }
    }
}

fn first_environment(names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|name| env::var(name).ok())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// `config.ini`, found by walking UP from the working directory.
///
/// The same method `Protocol-visa/src/known_devices.rs` uses and for the same
/// reason: this binary runs from the crate directory, from the repository root
/// and from `/app` in the container, and no one chain of `..` is right in all
/// three. A fixed relative path here is the string-path-verified-by-nothing
/// that CLAUDE.md section 5 attributes three production outages to.
pub(crate) fn find_ini() -> Option<PathBuf> {
    const CANDIDATES: [&str; 2] = ["config.ini", "bridge/config.ini"];
    let mut directory = env::current_dir().ok()?;
    loop {
        for suffix in CANDIDATES {
            let candidate = directory.join(suffix);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        if !directory.pop() {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_addresses_this_stack_publishes() {
        let c = Config::default();
        assert_eq!((c.registry_host.as_str(), c.registry_port), ("127.0.0.1", 3210));
        assert_eq!((c.broker_host.as_str(), c.broker_port), ("127.0.0.1", 1883));
        assert_eq!(c.node_port, 3218);
        assert_eq!(c.label_prefix, "APK:audio:");
    }

    #[test]
    fn the_liveness_windows_keep_the_device_record_ratio() {
        // 3 missed windows to stale, 10 to removed — contracts/src/device-record.ts.
        // Drifting these apart is how two layers come to disagree about
        // whether a box is there.
        let c = Config::default();
        assert_eq!(c.stale_after * 10, c.forget_after * 3);
    }

    #[test]
    fn the_heartbeat_fits_inside_the_registrys_expiry() {
        // conf/registry.json sets registration_expiry_interval to 12. A
        // heartbeat that does not fit several times over inside it is a node
        // that gets garbage-collected on one slow beat.
        let c = Config::default();
        assert!(c.heartbeat_seconds * 4 <= 12, "heartbeat too slow for a 12s lease");
    }

    #[test]
    fn the_ini_is_read_and_the_environment_beats_it() {
        let ini = Ini::load_from_str(
            "[nmos-bridge]\nbroker_host = 10.0.0.9\nnode_port = 4000\nlabel_prefix = APK:audio:\n",
        )
        .expect("a parsable ini");
        let mut c = Config::default();
        c.apply_ini(&ini);
        assert_eq!(c.broker_host, "10.0.0.9");
        assert_eq!(c.node_port, 4000);

        // The precedence rule, asserted rather than described. The env is
        // process-global, so this test sets and clears its own variable.
        unsafe { env::set_var("APK_NMOS_NODE_PORT", "4321") };
        c.apply_environment();
        unsafe { env::remove_var("APK_NMOS_NODE_PORT") };
        assert_eq!(c.node_port, 4321);
    }

    #[test]
    fn registry_records_are_mirrors_by_default_and_the_ini_can_name_more() {
        // ROAD-3471: without this the bridge re-registered every Device the
        // registry already held, one generation per NMOS_CONTROL poll.
        assert_eq!(Config::default().mirror_protocols, ["nmos_device"]);
        let ini = Ini::load_from_str("[nmos-bridge]\nmirror_protocols = nmos_device, other_registry\n").expect("ini");
        let mut c = Config::default();
        c.apply_ini(&ini);
        assert_eq!(c.mirror_protocols, ["nmos_device", "other_registry"]);
    }

    #[test]
    fn an_unparsable_number_leaves_the_previous_value_standing() {
        // A typo'd port must not silently become 0 and bind everywhere.
        let ini = Ini::load_from_str("[nmos-bridge]\nnode_port = threethousand\n").expect("ini");
        let mut c = Config::default();
        c.apply_ini(&ini);
        assert_eq!(c.node_port, 3218);
    }

    #[test]
    fn a_half_set_credential_is_refused_rather_than_half_used() {
        unsafe { env::set_var("APK_MQTT_USERNAME", "bench") };
        unsafe { env::remove_var("APK_MQTT_PASSWORD") };
        let c = Config::default();
        assert!(c.credentials().is_none());
        assert_eq!(c.describe_credentials(), "anonymously");
        unsafe { env::remove_var("APK_MQTT_USERNAME") };
    }
}
