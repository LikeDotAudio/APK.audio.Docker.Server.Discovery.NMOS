# 🛰️ PROTOCOL.discovery.NMOS — the NMOS bench

**Documentation:** [Manual](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/MANUAL.md) · [Contracts](Documentation/%F0%9F%A4%9DStandards%20and%20Protocols/CONTRACTS.md) · [Character](Documentation/%F0%9F%8F%9BPhilosophy/CHARACTER.md) · [Ideas](Documentation/%F0%9F%92%A1Notes%20and%20Ideas/DEVELOPMENT-IDEAS.md)

The AMWA NMOS specification bench in one container, `NMOS-Dev`: an nmos-cpp **registry** (IS-04
Registration + Query, IS-09 System), an nmos-cpp **mock node** (IS-04 Node, IS-05, IS-07, IS-08), an nginx
**sandbox dashboard**, and our **`nmos-bridge`** — the DataBus published as an NMOS node. Under the `conformance`
profile it adds the AMWA **NMOS Testing** suite and our controller-under-test **facade**.

| | |
|---|---|
| **Family** | PROTOCOL — how devices talk |
| **Category** | Protocol bench: third-party NMOS registry/node/test suite (pinned by digest) + one APK.audio crate (`apkaudio-nmos-bridge`, Rust) + Python probes |
| **Pipeline Stage** | Discovery — what the bus carries, registered as IS-04 resources; and the reference registry our NMOS plugins are tested against |
| **Web Portal Entry** | `http://127.0.0.1:3208/` — sandbox dashboard (`SRC/sandbox/index.html`); conformance GUI `http://127.0.0.1:5000/` |
| **Compose project** | `protocols` — `PODS/POD.protocols/Docker/docker-compose.yml` `include:`s this stack's file |
| **Pod** | `PODS/POD.protocols/` |

**Wiki:** [Documentation/README.md](Documentation/README.md) — principles, architecture, delivery.

## What runs (`Docker/docker-compose.yml`)

| Container | Image / target | Ports (all `127.0.0.1`) | What |
|---|---|---|---|
| `NMOS-Dev` | `apkaudio-nmos:local`, Dockerfile target `nmos-dev` on `rhastie/nmos-cpp@sha256:c54c8de…` | 3208 sandbox · 3209 Settings · 3210 IS-04 Registration · 3211 Query · 3212 Node · 3213 Query WS · 3215 IS-05 + IS-08 · 3216 IS-07 · 3217 IS-07 WS · 3218 bridge Node API · 10641 IS-09 | registry + mock node (`how_many: 5`) + nginx + `nmos-bridge`. On networks `protocols` (aliases `nmos-registry`, `nmos-node`, `nmos-sandbox`, `nmos-bridge`) and `apk-audio_default` (to reach `broker`) |
| `NMOS-Testing` | `nmos-testing:local`, target `nmos-testing` on `amwa/nmos-testing@sha256:99a411d…`, our `SRC/conf/UserConfig.py` | 5000 GUI/API · 5001 facade | `profiles: ["conformance"]` |
| `APK-NMOS-Facade` | `apkaudio-nmos-facade:local`, `PODS/POD.THICK/PLUGINS/PLUGIN.NMOS_CONTROL/Docker/Dockerfile.facade` (owned there) | — | the controller under test (`answer_the_suite 0.0.0.0 5001`); `profiles: ["conformance"]`, `restart: "no"`. Built from `PLUGIN.NMOS_CONTROL/SRC` alone (its committed `Cargo.lock`; BuildKit secret `apk_deps_token` for the private `apkaudio-nmos`) |

`SRC/entrypoint-nmos-dev.sh` (PID 1) starts mDNSResponder, nginx, `nmos-cpp-registry` (waits for the Query
API), `nmos-cpp-node`, then `nmos-bridge` in a restart loop, and then stays up exactly as long as the registry and the
mock node do: if either exits, the container exits non-zero and `restart: unless-stopped` brings the bench back.
`APK_NMOS_NODE_HOST` / `APK_NMOS_NODE_BIND_HOST` from compose are honoured (defaults `nmos-bridge` / `0.0.0.0`).
Healthcheck: `GET :3211/x-nmos/query/v1.3/` **and** `GET :3212/x-nmos/node/v1.3/`.

## The bridge (`SRC/bridge/`, crate `apkaudio-nmos-bridge`, edition 2024, its own workspace)

| Binary | What |
|---|---|
| `nmos-bridge` (default) | Subscribes to the bus (`APK.audio/Discovery/{protocol}/{deviceId}`, `APK.audio/System/BareMetal/…`, `APK.audio/System/Protocols/{proto}/Device/…`) and registers one NMOS Device `APK:audio:…` with a Sender and a Receiver per element. Node, IS-05 Connection and IS-07 Events APIs on 3218; publishes IS-07 state and route documents under `System/Protocols/nmos-bridge/` and forwards routed messages; never registers itself. UUIDv5 ids, so a restart re-registers the same resources. Elements go stale at 90 s, are forgotten at 300 s; 2 s heartbeat. The one binary the container runs |
| `nmos-simulation` | Registers what is drawn on `Simulation/Bench.json` under its own node (3219), tagged `apk.audio/simulated`. Not started by the container |
| `nmos-router` | The HP 3235's ports as an IS-04 node — `--plan` and `--dry-run` only; registers nothing |

Config: `SRC/bridge/config.ini` (`[nmos-bridge]`, `[nmos-simulation]`), overridden by `MQTT_HOST`/`APK_MQTT_HOST`,
`APK_NMOS_REGISTRY_HOST`/`_PORT`, `APK_NMOS_NODE_BIND_HOST`, `APK_NMOS_NODE_HOST`, `APK_NMOS_NODE_PORT`,
`APK_MQTT_USERNAME`/`_PASSWORD`.

## Run

```sh
./PODS/POD.manager/MANAGER.Docktor/K8/up.sh                                   # with the bench
APK_NMOS_PROFILES=conformance ./PODS/POD.manager/MANAGER.Docktor/K8/up.sh     # plus the AMWA suite
APKAUDIO_REPO="$PWD" docker compose -f PODS/POD.protocols/PROTOCOL.discovery.NMOS/Docker/docker-compose.yml up -d --build
xdg-open http://127.0.0.1:3208/
python3 PODS/POD.protocols/PROTOCOL.discovery.NMOS/SRC/nmos_tester.py         # is a registry there, what is in it
cargo run --manifest-path PODS/POD.protocols/PROTOCOL.discovery.NMOS/SRC/bridge/Cargo.toml -- --dry-run --for 10
```

## Python tools (`SRC/`)

| File | What |
|---|---|
| `nmos_tester.py` | The probe: `GET` the Query API (`--registry`, `--path`, `--timeout`) |
| `paging_audit.py` | Asserts every resource returns the same total at every page size (`--query`) |
| `nmos_rig.py` | The five steps of `testSchema.md` as assertions — **step 4 PATCHes a route onto a mock-node receiver** (`--up` starts the stack) |
| — | The AMWA IS-04-04 ratchet moved to `PODS/POD.THICK/PLUGINS/PLUGIN.NMOS_CONTROL/SRC/conformance/is0404.py` (+ baseline) with the facade |

No root gate runner calls these (the old `check.sh` NMOS lanes were deleted in 2240c51e5); run the
files directly. Each one's exit status is its verdict.

## Testing

Measured 2026-10-30:

- `SRC/test.sh` — 109 bridge tests (`cargo test --locked`), the Python tools, compose config and
  `docker build --target nmos-dev`; exit 0.
- `cargo test --locked` in `SRC/bridge` — 109 passed.
- `python3 SRC/nmos_tester.py` — exit 0 against the running `NMOS-Dev`.
- `python3 SRC/paging_audit.py` — every resource stable across page sizes (117 receivers/flows, 118 sources).
- `docker compose config -q` passes.
- `APK_DEPS_TOKEN=$(gh auth token) docker compose -f Docker/docker-compose.yml --profile conformance build nmos-facade` —
  builds `answer_the_suite` from PLUGIN.NMOS_CONTROL's `SRC/` alone (its committed lock, the private
  `apkaudio-nmos` fetched with the BuildKit secret `apk_deps_token`); the container answers on 5001.
- `NMOS-Dev` image: killing `nmos-cpp-node` or `nmos-cpp-registry` exits the container with status 1.
- `cargo run --bin nmos-simulation -- --dry-run` finds `PODS/POD.THIN/OS/Simulation/Bench.json`.

## Docs

`Documentation/🤝Standards and Protocols/Protocols/nmos/`: `testSchema.md` (the five-step flow), `Receiver.md`,
`Transmitter.md`, `AMWA_Testing_Deep_Dive.md`, `is12-next steps.wasm.md`. `Documentation/🤝Standards and Protocols/CONTRACTS.md`: what this stack
reads from the bus and serves.

## Where NMOS lives

NMOS has one reference registry, two bus-side plugins and one front door in the shell. Each piece has one job.

| Piece | Path | Its job |
|---|---|---|
| **This bench** | `PODS/POD.protocols/PROTOCOL.discovery.NMOS` | The reference registry (nmos-cpp IS-04 Registration + Query, IS-09), a mock node, `nmos-bridge` (the bus published as an NMOS node) and, under `conformance`, the AMWA suite. Our plugins and pages are tested against it. |
| **PLUGIN.NMOS** (token `nmos`) | `PODS/POD.THICK/PLUGINS/PLUGIN.NMOS` | Bus side, discovery: browses mDNS for `_nmos-node`, `_nmos-query`, `_nmos-register(ation)`, `_nmos-system` and publishes one row per host:port. It finds who *advertises* NMOS on the LAN; it walks no API. |
| **PLUGIN.NMOS_CONTROL** (token `nmos-control`) | `PODS/POD.THICK/PLUGINS/PLUGIN.NMOS_CONTROL` | Bus side, control: reads what is registered in an IS-04 Query API every 15 s and publishes one row per Device into the same table; carries the IS-04/IS-05 controller library. GETs only. |
| **OS NMOS** — the front door | `PODS/POD.THIN/OS/NMOS` (frames `Softapps/HARDWARE_AND_NETWORK/NMOS.Server/crawler.html`) | Every port on the bench asked for `/x-nmos/` and walked to its resources, collated into one set of lists; test points; the AMWA catalogue. Gated on PLUGIN.NMOS by `pluginAlive` (banner only — the crawl itself needs no plugin). |
| **OS Registry** (Forest, Trees, Ports) — the registry view | `PODS/POD.THIN/OS/Registry`, `Registry Trees`, `Registry Ports` | What the registry *holds*, read from the Query API on `:3211` and drawn three ways. This is the answer to "show me the NMOS registry". |
| **OS NMOS Bridge** | `PODS/POD.THIN/OS/NMOS Bridge` (frames `NMOS.Server/bridge.html`) | One service, `nmos-bridge`, end to end: the bus it reads, its rules, its Node API on `:3218`, the registry it registers into, and what got lost between them. A diagnostic, not a second registry view. |
| **Softapp NMOS.Server** | `PODS/POD.THIN/Softapps/HARDWARE_AND_NETWORK/NMOS.Server` | Holds the two pages above. Its launcher entry is a route to OS NMOS (`"route": "#/nmos-server"`); it has no page of its own. |

The crawler and PLUGIN.NMOS do not duplicate each other. The crawler walks HTTP on one host's ports and sees resources; the plugin listens to mDNS across the LAN and sees advertisements. They meet only on the bench registry's own Query and Registration endpoints, which both report. PLUGIN.NMOS_CONTROL and OS Registry read the same Query API — one for the bus, one for a person.

Removed by PLAN-3417.01: the NMOS.Server status page (`index.html`, which probed ports `8010–8014` that this stack does not publish) and the separate OS **NMOS Crawler** window (it framed the same `crawler.html` the OS NMOS window now frames).

## Philosophy

What this stack actually does, and where:

- **The specification's furniture is not ours; the one thing that is, is named so.** Registry, mock node and
  suite are upstream images pinned **by digest**, never by tag; our crate carries the `apkaudio-` prefix and
  `APK:audio:` on every label —
  `Docker/Dockerfile`, `SRC/bridge/Cargo.toml`.
- **The bridge writes only by rule.** IS-07 state, route documents and guarded forwarding; the Node API is
  read-only, the IS-05 API is the one write surface, and it cannot register itself —
  `SRC/bridge/src/events.rs`, `routes.rs`, `element.rs`.
- **Identity is derived, not minted.** UUIDv5 from the element's bus identity, so restarts do not duplicate
  resources; `nmos-router` refuses to register until its derivation is proved offline —
  `SRC/bridge/src/ids.rs`, `routermain.rs`.
- **Trust decays.** Elements unseen for 90 s are stale and for 300 s forgotten — `SRC/bridge/config.ini`.
- **Contracts are called, not restated.** The bridge takes `apkaudio-contracts` and `apk-plugin-runner` from
  the SDK tag `sdk-v2.5` (a git dependency works from this build context) — `SRC/bridge/Cargo.toml`,
  `src/discovered.rs`, `config.rs`, `element.rs`; the MQTT client lives only in `src/bus.rs`.
- **Optional weight is a profile** (Dockers law 5): the AMWA suite and the facade are `conformance` only.
- **No auth, so loopback only.** Every published port is `127.0.0.1` — compose `ports:`.
- **Assert, don't print.** The rig and the paging audit exit non-zero naming what disagreed —
  `SRC/nmos_rig.py`, `SRC/paging_audit.py`.

## Roadmap

No plans live here. Open work for this bench is on the ecosystem roadmap,
`Documentation/🛣Roadmap/roadmap.htm` in the APK.audio repository.

<!-- wiki:smoke -->
**Smoke test** — ✅ PASS 3/3 since 2026-11-12 00:40 EST — [results](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/SMOKE.md)
<!-- /wiki:smoke -->
