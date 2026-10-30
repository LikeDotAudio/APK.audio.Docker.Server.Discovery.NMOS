// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The IS-04 Registration API, from the client side.
//!
//! `apkaudio-nmos-control` one directory over speaks Query and Connection; it
//! does not speak Registration, because a controller reads and routes and never
//! registers. This is the missing third client and it lives here rather than
//! there for the reason that crate's own header gives about its sibling: a
//! crate whose header says one thing while its code does another is the defect
//! PLAN-319.01 was carved from.
//!
//! # A node is a lease, not a record
//!
//! Registering is half the protocol. The other half is `POST
//! /health/nodes/{id}` before `registration_expiry_interval` elapses —
//! `conf/registry.json` beside this crate sets that to **12 seconds** — and a
//! node that misses it is garbage-collected **together with every resource
//! underneath it**. So:
//!
//! * the heartbeat runs on its own thread and never behind the bus loop, because
//!   a busy bus must not be able to expire the node;
//! * a **404 on the heartbeat is not an error to log, it is a fact to act on**.
//!   It says the registry has forgotten this node, and everything the bridge
//!   registered is gone with it. [`Heartbeat::Expired`] is that fact, and the
//!   caller re-registers from the catalog rather than heartbeating a corpse.
//!   `nmos_rig.py` step 3 exists because a process check cannot see this state;
//!   this is the same blindness from the other side.
//!
//! # A status code is not evidence, except where it is
//!
//! `connection.rs` in the sibling crate makes the point that a 200 on a PATCH
//! does not mean a receiver adopted anything, and reads `/active` back to
//! prove it. Registration is genuinely different and it is worth saying why
//! rather than leaving the asymmetry to be noticed: 201 and 200 here are
//! defined by IS-04 as *created* and *updated* for the exact document that was
//! posted, and there is no second copy of the resource to disagree with it.
//! What is NOT taken on trust is the lease above.

use serde_json::Value;
use std::time::Duration;

/// Every way talking to the registry can fail, kept apart because they call for
/// different actions. Flattening them is how "the stack is down" comes to be
/// reported as "the registry rejected our document".
#[derive(Debug)]
pub enum RegistryError {
    /// The registry did not answer at all — nothing is running there.
    Transport(String),
    /// It answered, and disagreed.
    Status { code: u16, body: String },
}

impl std::fmt::Display for RegistryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RegistryError::Transport(e) => write!(f, "the registry did not answer: {e}"),
            RegistryError::Status { code, body } => {
                write!(f, "the registry answered {code}: {}", body.chars().take(300).collect::<String>())
            }
        }
    }
}

/// What a heartbeat found.
#[derive(Debug, PartialEq, Eq)]
pub enum Heartbeat {
    /// The lease was renewed.
    Held,
    /// The registry has no such node. Everything under it is gone; re-register.
    Expired,
}

pub struct RegistryClient {
    base: String,
    agent: ureq::Agent,
}

impl RegistryClient {
    pub fn new(host: &str, port: u16) -> Self {
        // Short timeouts on purpose. Every call here happens on a thread that
        // has other work — the bus loop or the heartbeat — and a registry that
        // has stopped answering must fail fast enough that the next heartbeat
        // is still inside the 12-second lease.
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(3))
            .timeout(Duration::from_secs(5))
            .build();
        Self { base: format!("http://{host}:{port}"), agent }
    }

    /// `POST /resource` — the one endpoint every resource type goes through.
    pub fn resource_url(&self) -> String {
        format!("{}/x-nmos/registration/{}/resource", self.base, crate::nmos::API_VERSION)
    }

    /// `POST /health/nodes/{id}`.
    pub fn health_url(&self, node_id: &str) -> String {
        format!(
            "{}/x-nmos/registration/{}/health/nodes/{node_id}",
            self.base,
            crate::nmos::API_VERSION
        )
    }

    /// `DELETE /resource/{type}s/{id}`.
    ///
    /// The pluralisation is the API's, not a guess: the collections are
    /// `nodes`, `devices`, `sources`, `flows`, `senders`, `receivers`, and each
    /// is its resource type plus `s`.
    pub fn delete_url(&self, kind: &str, id: &str) -> String {
        format!(
            "{}/x-nmos/registration/{}/resource/{kind}s/{id}",
            self.base,
            crate::nmos::API_VERSION
        )
    }

    /// Register or update one resource. `kind` is the singular IS-04 type.
    pub fn register(&self, kind: &str, data: &Value) -> Result<u16, RegistryError> {
        let body = serde_json::json!({ "type": kind, "data": data });
        match self.agent.post(&self.resource_url()).send_json(body) {
            Ok(response) => Ok(response.status()),
            Err(ureq::Error::Status(code, response)) => Err(RegistryError::Status {
                code,
                body: response.into_string().unwrap_or_default(),
            }),
            Err(other) => Err(RegistryError::Transport(other.to_string())),
        }
    }

    /// Renew the node's lease.
    pub fn heartbeat(&self, node_id: &str) -> Result<Heartbeat, RegistryError> {
        match self.agent.post(&self.health_url(node_id)).call() {
            Ok(_) => Ok(Heartbeat::Held),
            // The state the whole module header is about. Not an error.
            Err(ureq::Error::Status(404, _)) => Ok(Heartbeat::Expired),
            Err(ureq::Error::Status(code, response)) => Err(RegistryError::Status {
                code,
                body: response.into_string().unwrap_or_default(),
            }),
            Err(other) => Err(RegistryError::Transport(other.to_string())),
        }
    }

    /// Withdraw one resource.
    ///
    /// A 404 is success, and that is not laziness: the caller's intent is that
    /// the resource must not be in the registry, and a resource that was
    /// already garbage-collected satisfies it. Reporting it as a failure would
    /// make every restart-after-expiry log a wall of errors about work that
    /// does not need doing.
    pub fn delete(&self, kind: &str, id: &str) -> Result<(), RegistryError> {
        match self.agent.delete(&self.delete_url(kind, id)).call() {
            Ok(_) => Ok(()),
            Err(ureq::Error::Status(404, _)) => Ok(()),
            Err(ureq::Error::Status(code, response)) => Err(RegistryError::Status {
                code,
                body: response.into_string().unwrap_or_default(),
            }),
            Err(other) => Err(RegistryError::Transport(other.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> RegistryClient {
        RegistryClient::new("127.0.0.1", 3210)
    }

    // What is testable without a registry is the SHAPE of what goes on the
    // wire, and that is what these assert. The live half — that a node
    // registered and stayed registered — is `nmos_rig.py`'s kind of question
    // and belonged to the old `check.sh nmos-bridge` lane, which ran against the
    // stack (retired in 2240c51e5; nothing runs it now).

    #[test]
    fn the_registration_url_is_the_single_resource_endpoint() {
        assert_eq!(
            client().resource_url(),
            "http://127.0.0.1:3210/x-nmos/registration/v1.3/resource",
        );
    }

    #[test]
    fn the_health_url_names_the_node_under_nodes() {
        assert_eq!(
            client().health_url("abc-123"),
            "http://127.0.0.1:3210/x-nmos/registration/v1.3/health/nodes/abc-123",
        );
    }

    #[test]
    fn every_delete_url_uses_the_apis_own_plural() {
        let c = client();
        for (kind, collection) in [
            ("node", "nodes"),
            ("device", "devices"),
            ("source", "sources"),
            ("flow", "flows"),
            ("sender", "senders"),
            ("receiver", "receivers"),
        ] {
            assert_eq!(
                c.delete_url(kind, "id-1"),
                format!("http://127.0.0.1:3210/x-nmos/registration/v1.3/resource/{collection}/id-1"),
            );
        }
    }

    #[test]
    fn a_transport_failure_and_a_rejection_do_not_read_alike() {
        // `connection refused` means the stack is down; `409` means the stack
        // disagreed with us. nmos_rig.py makes the same distinction and says
        // why — flattening the two is how an operator chases the wrong thing.
        let down = RegistryError::Transport("connection refused".into()).to_string();
        let refused = RegistryError::Status { code: 409, body: "conflict".into() }.to_string();
        assert!(down.contains("did not answer"));
        assert!(refused.contains("409"));
        assert_ne!(down, refused);
    }
}
