// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The bus connection, and the only file that names the MQTT client.
//!
//! WHAT THIS OWNS (2026-10-30 audit, Boundary Integrity): the session options,
//! the credentials (the contract's `broker_auth`, via `Config::credentials`) and
//! the mapping from the domain's [`Delivery`] to a QoS. `element.rs` decides
//! WHAT to read and how it must be delivered; this decides how that is spelled
//! for rumqttc. The session itself is the SDK's house constructor,
//! `apk_plugin_runner::session::Session` (sdk-v0.7): it decides the client id
//! (`apk-nmos-bridge-<node>-<pid>-<nonce>`, unique per node and process, so two
//! benches on one broker no longer evict each other), keep-alive 30 s and the
//! request-queue capacity.

use crate::config::Config;
use crate::element::{self, Delivery};
use apk_plugin_runner::session::Session;

pub use rumqttc::{Client, Connection, Event, Packet};

/// The QoS a domain delivery is made at (the measurement is in `element.rs`).
pub fn qos(delivery: Delivery) -> rumqttc::QoS {
    match delivery {
        Delivery::Unqueued => rumqttc::QoS::AtMostOnce,
        Delivery::Acknowledged => rumqttc::QoS::AtLeastOnce,
    }
}

/// One session for this process, built by the SDK's [`Session`]: its client id,
/// keep-alive 30 s, capacity 64, and the contract's credentials (`Config::credentials`,
/// i.e. `broker_auth`) when both are set.
pub fn connect(config: &Config) -> (Client, Connection) {
    Session::new("nmos", "bridge")
        .to(&config.broker_host, config.broker_port)
        .capacity(64)
        // rumqttc refuses an INCOMING packet over ~10 KB too. NetBox's
        // `devices` leaf (netbox.rs) is tens of KB; 1 MiB holds it with room.
        .max_packet(1 << 20)
        .credentials(config.credentials())
        .connect()
}

/// Every subscription, made again on each ConnAck (they do not survive a
/// reconnect). Errors are reported, not fatal.
pub fn subscribe_all(client: &Client) {
    for filter in element::SUBSCRIPTIONS.iter() {
        if let Err(e) = client.subscribe(filter, qos(element::subscription_delivery(filter))) {
            eprintln!("   ⚠️  [bridge] cannot subscribe {filter} — {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identity_replay_is_qos0_and_the_rest_qos1() {
        assert_eq!(qos(element::subscription_delivery("APK.audio/System/Protocols/+/Device/#")), rumqttc::QoS::AtMostOnce);
        assert_eq!(qos(element::subscription_delivery("APK.audio/Discovery/+/+")), rumqttc::QoS::AtLeastOnce);
    }
}
