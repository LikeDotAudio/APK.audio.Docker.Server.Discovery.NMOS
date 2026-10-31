// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The bus connection, and the only file that names the MQTT client.
//!
//! WHAT THIS OWNS (2026-10-30 audit, Boundary Integrity): the session options,
//! the credentials (the contract's `broker_auth`, via `Config::credentials`) and
//! the mapping from the domain's [`Delivery`] to a QoS. `element.rs` decides
//! WHAT to read and how it must be delivered; this decides how that is spelled
//! for rumqttc. The SDK's `apk_plugin_runner::session::Session` is the house
//! constructor, but it is not in the `sdk-v0.5` tag this standalone crate
//! pins — at the next SDK tag this file becomes a call to it.

use crate::config::Config;
use crate::element::{self, Delivery};
use std::time::Duration;

pub use rumqttc::{Client, Connection, Event, Packet};

/// The QoS a domain delivery is made at (the measurement is in `element.rs`).
pub fn qos(delivery: Delivery) -> rumqttc::QoS {
    match delivery {
        Delivery::Unqueued => rumqttc::QoS::AtMostOnce,
        Delivery::Acknowledged => rumqttc::QoS::AtLeastOnce,
    }
}

/// One session for this process: `apkaudio-nmos-bridge-<pid>`, keep-alive 30 s,
/// the contract's credentials when both are set.
pub fn connect(config: &Config) -> (Client, Connection) {
    let mut options = rumqttc::MqttOptions::new(
        format!("apkaudio-nmos-bridge-{}", std::process::id()),
        &config.broker_host,
        config.broker_port,
    );
    options.set_keep_alive(Duration::from_secs(30));
    if let Some((username, password)) = config.credentials() {
        options.set_credentials(username, password);
    }
    rumqttc::Client::new(options, 64)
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
