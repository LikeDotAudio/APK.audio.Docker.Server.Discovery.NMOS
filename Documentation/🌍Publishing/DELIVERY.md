# Delivery — PROTOCOL.discovery.NMOS

How the NMOS bench is built, tested and shipped, and where it lands.

← [Wiki home](../README.md)

## Where it lands

Containers in the `protocols` compose project on the bench host, included by
`PODS/POD.protocols/Docker/docker-compose.yml`: `NMOS-Dev` (image `apkaudio-nmos:local`) always;
`NMOS-Testing` (`nmos-testing:local`) and `APK-NMOS-Facade` (`apkaudio-nmos-facade:local`) under the
`conformance` profile. URLs are loopback only: dashboard `http://127.0.0.1:3208/`, Query API
`http://127.0.0.1:3211/x-nmos/query/v1.3/`, suite `http://127.0.0.1:5000/`. No registry push, no public URL.
The OS pages that read this registry (OS Registry, OS NMOS, OS NMOS Bridge) ship in the OS images, not here.

## Build and ship

1. Commit here; push this submodule (by hand, or `.apk.scripts/deploy_all.py` at the APK.audio root) and
   bump the pointer in the root.
2. Rebuild on the bench: `PODS/POD.manager/MANAGER.Docktor/K8/up-stack.sh 'PROTOCOL.discovery.NMOS'`, or
   `APK_NMOS_PROFILES=conformance …/K8/up.sh` for the suite. `NMOS-Dev` builds the bridge in a
   `rust:1.94` stage from `SRC/bridge` (`--locked`). The facade (PLUGIN.NMOS_CONTROL's Dockerfile) builds from the APK.audio root, so a change
   in `PLUGIN.NMOS_CONTROL` or the Discovery Engine workspace rebuilds it too.
3. Upstream images move only when the digests in `Docker/Dockerfile` are edited.

## Test

```sh
SRC/test.sh [--no-docker]                            # every check below that needs no bench, one command
cd SRC/bridge && cargo test --locked                 # 109 tests (2026-10-31, sdk-v0.9)
python3 SRC/nmos_tester.py                           # exit 0 against a running NMOS-Dev
python3 SRC/paging_audit.py                          # every resource stable across page sizes
python3 SRC/nmos_rig.py                              # five-step flow (PATCHes a mock receiver)
python3 PODS/POD.THICK/PLUGINS/PLUGIN.NMOS_CONTROL/SRC/conformance/is0404.py --up   # AMWA IS-04-04 vs baseline (PLUGIN.NMOS_CONTROL owns it)
docker compose -f Docker/docker-compose.yml config -q
```

Smoke (`.apk.scripts/smoke.py`): see [SMOKE.md](../%F0%9F%A7%A9Manual%20and%20Artifacts/SMOKE.md).

## Not automated

- No CI workflow in this repository (house rule: checks run by hand); `SRC/test.sh` is the one command.
- Nothing rebuilds `NMOS-Dev` or the facade when this repo or `PLUGIN.NMOS_CONTROL` changes.

## Delivered from the 2026-10-30 audit

- **Contracts from the SDK tag, restatements deleted** — `SRC/bridge/Cargo.toml` takes `apkaudio-contracts` and
  `apk-plugin-runner` by git `tag = "sdk-v0.5"`; `discovered.rs` presence = `discovery_presence::{parse,
  is_online}` (the local ISO parser is gone), roots from `topics::discovery_wildcard`/`protocols_wildcard`,
  `LINK_LEAF` = `apk_plugin_runner::presence::LINK_LEAF`; `config.rs` credentials = `broker_auth::credentials`;
  `element.rs` roots/subscriptions from `topics::baremetal_wildcard`. Behaviour note: presence is now the
  contract's strict parse (exactly the three keys, `…Z`/`….mmmZ` stamps), which the runner's tracker writes.
  Verified: `cargo test --locked` 107 passed; `docker build --target nmos-dev` (fetches the tag) ok.
  The pin has since moved to `sdk-v0.6` (`9114ba0`) and `sdk-v0.7` (`b1aeaf4`, Cargo.toml and Cargo.lock).
  Measured 2026-10-31: `cargo test --locked` 109 passed against `sdk-v0.7`.
- **MQTT client out of domain code** — new `SRC/bridge/src/bus.rs` (session options, credentials, QoS mapping,
  subscribe-on-ConnAck); `element.rs` returns a domain `Delivery`. The runner's `Session` was not in `sdk-v0.5`;
  `sdk-v0.7` (pinned now) has it, and since 2026-10-31 (LOOSE-sdk-v07-adoptions) `bus::connect` is
  `Session::new("nmos", "bridge")`: the client id is the SDK's `apk-nmos-bridge-<node>-<pid>-<nonce>` instead of
  `apkaudio-nmos-bridge-<pid>` (pid 1 in every container). Verified: `cargo test --locked` 109 passed.
- **One command for the checks** — new `SRC/test.sh` (cargo test --locked, Python tools, compose config,
  docker build). No CI workflow (house rule). `is0404.py` needs the conformance profile up and stays a hand run.
  Verified: exit 0.
- **Version + bus families recorded** — crate `0.2.0`; CONTRACTS.md "Bus topic families read" lists the three
  filters and the bump rule, held by `element::tests::the_subscriptions_are_the_three_contract_families`.
- **BM-02 broker credentials reach the bridge** (from the SDK/contracts audit) — `Docker/docker-compose.yml`
  passes `APK_MQTT_USERNAME`/`APK_MQTT_PASSWORD` (`${…:-}`) to `NMOS-Dev`. Verified: `docker compose config -q`.
- **Self-described endpoints for DockTor** — `audio.apk.purpose` + `audio.apk.endpoint.1..10` labels on
  `NMOS-Dev` (W06 handoff); DockTor's endpoints.sh can drop its ten hand rows once the container is recreated.
- **The bridge publishes its catalog decisions** (for NMOS.Server IMPROVEMENTS #1) — `GET :3218/x-catalog`
  (`Catalog::decisions()`, schema `apk.audio/nmos-bridge-catalog@1`; CONTRACTS.md), so NMOS.Server's
  `bridge.html` deleted its JavaScript copy of `element.rs`/`discovered.rs`. Verified: `cargo test --locked`
  109 passed (`the_decisions_say_what_is_held_and_why_the_rest_is_not`,
  `x_catalog_serves_the_published_decisions_or_says_it_has_none`).
- **Bus network and log volume** — Kept by design (PRINCIPLES.md): protected broker first, bench-wide logs.
- **Facade and IS-04-04 ratchet moved to PLUGIN.NMOS_CONTROL** — its 00575d9 owns `Docker/Dockerfile.facade` and
  `SRC/conformance/is0404.py` + baseline; the `nmos-facade` service here builds that Dockerfile and this repo's
  three copies are deleted. Verified: `docker compose -f Docker/docker-compose.yml config -q` (also with
  `--profile conformance`).
- **SDK `sdk-v0.9`** (PLAN-3432.01) — `SRC/bridge/Cargo.toml` takes the SDK at `tag = "sdk-v0.9"`; `SRC/bridge/Cargo.lock` re-resolved minimally against GitHub. Verified 2026-10-31: the tree alone (`git archive`, no `.cargo` patch) against GitHub, `cargo test --workspace --locked` in `SRC/bridge` — 109 pass; one `apkaudio-contracts` in the lock.
- **The façade builds from PLUGIN.NMOS_CONTROL's `SRC/` alone** (LOOSE-nmos-facade-standalone) — the
  `nmos-facade` service's context is `../../../POD.THICK/PLUGINS/PLUGIN.NMOS_CONTROL/SRC` (was the
  checkout root), with `secrets: [apk_deps_token]` and a top-level `secrets: apk_deps_token:
  { environment: APK_DEPS_TOKEN }` (PLUGIN.SQL's pattern) for the private `apkaudio-nmos`. Verified
  2026-10-31: `docker compose config -q` (with and without `--profile conformance`, here and at the
  POD.protocols root); `APK_DEPS_TOKEN=… docker compose --profile conformance build nmos-facade` built
  `apkaudio-nmos-facade:local`.

## Delivered 2026-11-11 – 2026-11-12

From this repository's own commits (the commit message is the record):

- pin sdk-v2.4 (ROAD-3731: contracts 2.4.0 published) (`cb0aaba`)
- wiki: lanes, README and smoke result refreshed (wiki.py + smoke.py) (`8be64de`)
- docs(smoke): pass — results in the wiki (`cad4961`)

## Releases
- **Released `2.0.0`, tag `v2.0.0`** (2026-11-01, ROAD-3452, the owner's V2) — on `sdk-v2.0` (contracts 2.0.0); every manifest says 2.0.0; GitHub release `v2.0.0`.
