// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Every NMOS id this bridge writes, derived from the thing it names.
//!
//! # Why not v4
//!
//! An IS-04 registration is keyed by `id`. Register a device with a fresh
//! random id on every boot and the registry holds one row per restart: the old
//! ones survive until the node's health expires, and a node that comes straight
//! back keeps the whole stale set alive under it. A controller then shows six
//! oscilloscopes because the bridge was restarted six times.
//!
//! So the id is a **function of the element's identity on the bus**, and the
//! same element gets the same id forever — across restarts, across machines,
//! across a rebuilt container. Re-registering is then an idempotent update
//! (the registry answers 200 instead of 201) rather than a duplicate, and
//! `DELETE` can find a row this process never created.
//!
//! # The namespace
//!
//! UUIDv5 needs a namespace UUID. Inventing a constant and pasting it in is the
//! usual way, and it is a magic number nobody can re-derive. This derives it
//! too — v5 of the DNS namespace over `apk.audio`, which is a name that already
//! means this project — so the whole id chain is reproducible from two strings
//! and no literal.
//!
//! # The kind prefix is load-bearing
//!
//! One element yields up to five resources (device, source, flow, sender,
//! receiver) and they must not collide. The kind goes into the hashed string,
//! so `device:BareMetal/HAL_Fader` and `sender:BareMetal/HAL_Fader` are
//! different ids for the same element rather than the same id for two rows.

use uuid::Uuid;

/// The project's own UUID namespace, derived rather than pasted.
pub fn namespace() -> Uuid {
    Uuid::new_v5(&Uuid::NAMESPACE_DNS, b"apk.audio")
}

/// The id for one NMOS resource of `kind` belonging to element `key`.
///
/// `kind` is the IS-04 resource type in the singular — `node`, `device`,
/// `source`, `flow`, `sender`, `receiver`.
pub fn resource_id(kind: &str, key: &str) -> String {
    Uuid::new_v5(&namespace(), format!("{kind}:{key}").as_bytes()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_element_gets_the_same_id_every_time() {
        // The property the whole module exists for. If this ever fails, a
        // restart starts duplicating devices in the registry.
        assert_eq!(
            resource_id("device", "BareMetal/HAL_Fader"),
            resource_id("device", "BareMetal/HAL_Fader"),
        );
    }

    #[test]
    fn one_element_yields_distinct_ids_per_resource_kind() {
        let key = "BareMetal/HAL_Fader";
        let ids = [
            resource_id("device", key),
            resource_id("source", key),
            resource_id("flow", key),
            resource_id("sender", key),
            resource_id("receiver", key),
        ];
        let mut unique = ids.to_vec();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ids.len(), "resource kinds collided: {ids:?}");
    }

    #[test]
    fn different_elements_get_different_ids() {
        assert_ne!(
            resource_id("device", "BareMetal/HAL_Fader"),
            resource_id("device", "BareMetal/ESP32_Beskar2d2"),
        );
    }

    #[test]
    fn the_ids_are_v5_and_the_namespace_is_reproducible() {
        // Re-derivable from two strings and no literal — the claim in the
        // module header, asserted rather than described.
        assert_eq!(namespace(), Uuid::new_v5(&Uuid::NAMESPACE_DNS, b"apk.audio"));
        let id = Uuid::parse_str(&resource_id("node", "x")).expect("a UUID");
        assert_eq!(id.get_version_num(), 5);
    }
}
