# 🔍 Architecture audit — PROTOCOL.discovery.NMOS (2026-10-30)

Audited against the APK.audio multi-repo architecture standard: coupling, boundaries, duplication, contracts.
← [Audits](INDEX.md) · Improvements: [🛣Roadmap/IMPROVEMENTS.md](../%F0%9F%9B%A3Roadmap/IMPROVEMENTS.md)

## Bounded context
The NMOS bench: an nmos-cpp registry + mock node + sandbox (upstream images, pinned by digest), the AMWA conformance suite, and the one APK.audio component here — `apkaudio-nmos-bridge` (Rust, ~6.9 k lines in `SRC/bridge/src/`, three binaries: `nmos-bridge`, `nmos-simulation`, `nmos-router`) that registers what is on the DataBus as IS-04 resources. Sampled: `Docker/*`, `SRC/bridge/Cargo.toml`, `lib.rs`, `main.rs`, `config.rs`, `discovered.rs`, `element.rs`, `registry.rs`, `catalog.rs` tests, `SRC/is0404.py`, [CONTRACTS.md](../CONTRACTS.md).

## Context map
| Talks to | How (topic / endpoint / file / import) | Relationship |
|---|---|---|
| Discovery plugins / Engine | subscribes `APK.audio/Discovery/{protocol}/{deviceId}`, `APK.audio/System/Protocols/{proto}/Device/…` (`discovered.rs:51-52`) | Customer of the bus Published Language |
| NODE.BareMetal | subscribes `APK.audio/System/BareMetal/{target}/…` | Customer |
| `contracts/` (`apkaudio-contracts`) + `apk-plugin-runner` | git dependency on APK.plugin.SDK `sdk-v0.5`: presence, broker auth, topic roots, `LINK_LEAF` | Shared Kernel (published) |
| nmos-cpp registry | IS-04 Registration API POSTs, `registry.rs` (ureq) | Conformist to the AMWA spec (correct) |
| PLUGIN.NMOS_CONTROL + DISCOVERY.Engine workspace | `Docker/Dockerfile.facade:39-46` COPYs eight trees from other repos and builds `apkaudio-nmos-control` | Direct file coupling |
| Broker-Mosquitto | external network `apk-audio_default` (`docker-compose.yml`, `bus:`) | temporal dependency (broker must exist first; DockTor `ensure_broker` guarantees it) |
| POD.protocols aggregator | `include:`s this compose; shared network `protocols`, external volume `apk-audio-logs` | Shared Kernel (pod) |

## Scorecard
| Category | Score (0–3) | Finding |
|---|---|---|
| Coupling & Cohesion | 1 | The main image is self-contained (`context: ../SRC`), but `Dockerfile.facade` builds another repo's crate from eight foreign trees with the monorepo root as context. |
| Boundary Integrity | 3 | ureq is confined to `registry.rs`, rumqttc to `bus.rs`; IDs are UUIDv5 of bus identity (`ids.rs`), the Node API is read-only. |
| Duplication Control | 3 | Presence, credentials, topic roots and the link leaf come from the SDK crates; nothing restated. |
| Testing & Contracts | 3 | 107 unit tests, compose config and image build from one command (`SRC/test.sh`); the IS-04-04 ratchet runs by hand against the conformance profile. |
| Change management | 3 | Upstream images pinned by digest, `--locked` builds, explicit IS-04 v1.3; crate `0.2.0` with the bus families it reads recorded and test-held. |
Score key: 3 meets the standard · 2 minor gaps · 1 significant gaps · 0 absent / violated.

## Findings

1. **Waiting on PLUGIN.NMOS_CONTROL (handoff filed) — cross-repo build.** [`Docker/Dockerfile.facade`](../../Docker/Dockerfile.facade) COPYs eight foreign trees with the monorepo root as context to build `apkaudio-nmos-control`'s `answer_the_suite`; `SRC/is0404.py` + `is0404.baseline.json` grade that controller. Both belong to PLUGIN.NMOS_CONTROL; the move is handed to it (exact files in the handoff). Once it owns the facade image, the `nmos-facade` service here references it by `image:`/its compose and these files are deleted.
2. **Good — honest identity.** Every NMOS id is UUIDv5 of the element's bus identity (`ids.rs`), so restarts re-register the same resources; no IP is used as identity.
3. **Good — adapter for the registry.** All HTTP to the registry is in `registry.rs`; `nodeapi.rs` serves a read-only IS-04 Node API (`405` on writes, per CONTRACTS.md).
4. **Good — loopback-only ports, digest-pinned upstreams**, and the bench publishes nothing on the bus (CONTRACTS.md), so it cannot corrupt bus state.
