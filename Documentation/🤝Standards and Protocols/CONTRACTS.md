# Contracts: PROTOCOL.discovery.NMOS

Part of the **APK.audio** contracts framework (`contracts/` at the APK.audio repository root:
`@apkaudio/contracts` for TypeScript, `apkaudio-contracts` for Rust, `apkaudio_contracts` for Python).
`apkaudio-nmos-bridge` (2.0.0) takes `apkaudio-contracts` and `apk-plugin-runner` from APK.plugin.SDK at
`tag = "sdk-v2.5"` (git, so it works from the `../SRC` build context) and **calls** them: presence
(`apkaudio_contracts::discovery_presence::{parse, is_online}`), broker credentials
(`apkaudio_contracts::broker_auth::credentials`, `APK_MQTT_USERNAME`/`APK_MQTT_PASSWORD` passed through compose),
topic roots (`apkaudio_contracts::topics` builders), and the runner's `presence::LINK_LEAF`. Nothing is restated.

---

## What `nmos-bridge` publishes — `APK.audio/System/Protocols/nmos-bridge/…` (since 2026-11-05)

| Topic | Retained | What |
|---|---|---|
| `…/nmos-bridge/Events/<source_id>` | yes | IS-07 `state` message of one get source or a device's boolean tally (`events.rs`); cleared when the element is withdrawn |
| `…/nmos-bridge/Routes/<receiver_id>` | yes | one enabled IS-05 route: `listens_to`, `forwards_to`, `forwarding`, `why_not` (`routes.rs`); cleared when the route ends or is stale |
| the device's input, e.g. `…/visa/Device/<f>/<m>/<dev>/Write` | no | a routed sender's live message, forwarded; only one line of plain SCPI into a `/Write`, never a retained replay |

All three sit inside the contracts' `System/Protocols/{proto}/{...path}` family; the bridge subscribes to
none of the first two, so it cannot hear itself.

### What `nmos-bridge` reads (`SRC/bridge/src/element.rs`)

| Topic root | Becomes |
|---|---|
| `APK.audio/Discovery/{protocol}/{deviceId}` | one NMOS Device per discovered device (online ⇔ `lastOnline` later than `lastOffline`) |
| `APK.audio/System/BareMetal/{target}/…` | one NMOS Device per BareMetal element |
| `APK.audio/System/Protocols/{proto}/Device/…` | one NMOS Device per protocol device; its `…/Reading/<command>[/<field>]` become IS-07 sources (`events.rs`) |
| `APK.audio/System/Protocols/netbox/Device/<host>/index` | NetBox's inventory (`{data: {count, returned, index: [[id, name]…]}}`), matched by presence id → `apk.audio/netbox` tag (`netbox.rs`) |
| `APK.audio/System/Protocols/nmos-bridge/Routes/#` | its own route documents, read only to clear stale ones |
| each enabled route's `broker_topic` | the messages it forwards (subscribed per route) |

Agents (`APK.audio/System/Agents/…`) are not elements, so the bridge never registers itself.

### Bus topic families read — and the version that promises them

| Filter (`element::SUBSCRIPTIONS`, built on the contracts' roots) | QoS |
|---|---|
| `APK.audio/Discovery/+/+` | 1 |
| `APK.audio/System/Protocols/+/Device/#` | 0 (bulk retained replay; see `element.rs`) |
| `APK.audio/System/BareMetal/#` | 1 |

`apkaudio-nmos-bridge` reads exactly these three. A rename of any of them in Discovery, the runner or
BareMetal is a breaking change for this crate: bump its MINOR (0.x) and update this table — the unit test
`element::tests::the_subscriptions_are_the_three_contract_families` fails until you do. Presence documents are
read by the contract's parse (exactly `lastOnline`, `lastOffline`, `lastDiscovered`; stamps `…Z` or `….mmmZ`).

### What it writes — to the NMOS registry, not the bus

IS-04 Registration API `POST`s to `registry_host:3210`: one Node, and per element one Device labelled
`APK:audio:…` with one Sender and one Receiver; ids are UUIDv5 of the element's bus identity; lease renewed
every 2 s; stale at 90 s, forgotten at 300 s. Per answered get, an IS-07 Source/Flow/Sender (and one tally per
element). Its IS-04 Node API on `:3218` is read-only; beside it on the same port, the IS-05 Connection API
(`PATCH …/single/{senders|receivers}/<id>/staged`, `POST …/bulk/{senders|receivers}`) and the IS-07 Events API
(`GET …/events/v1.0/sources/<id>/{type,state}`). An activation re-registers the endpoint with its new
`subscription`; routes persist in `APK_NMOS_BRIDGE_STATE`.

### What it publishes about itself — `GET :3218/x-catalog`

`Catalog::decisions()` (`SRC/bridge/src/catalog.rs`), schema `apk.audio/nmos-bridge-catalog@1`, also at
`/x-nmos/node/v1.3/x-catalog`; `503` until first built. Refreshed at most once a second on the message path and on
every heartbeat. Fields: `schema`, `bridge_version`, `api_version`, `subscriptions` (the three filters above),
`elements[]` (`key`, `label`, `origin` baremetal|discovery, `direction`, `basis`, `evidence`, `topics`),
`discovery[]` (`presence_topic`, `registerable`, `verdict`, `online`, `what`, `prefixes`) and `leaves[]`
(`leaf`, `direction`, `evidence` for each BareMetal leaf seen, plus `*`); since 2026-11-05 `elements[].netbox`,
`discovery[].netbox` and a `netbox` block (`require`, `known`, `complete`, `devices`, `gate_closed`). NMOS.Server `bridge.html` renders it
instead of carrying a copy of these rules; a field changing meaning bumps the schema word.

## The NMOS surface this stack serves (all `127.0.0.1`)

3209 Settings · 3210 IS-04 Registration · 3211 IS-04 Query (+ 3213 WS) · 3212 mock-node IS-04 Node ·
3215 IS-05 Connection + IS-08 Channel Mapping · 3216 IS-07 Events (+ 3217 WS) · 3218 bridge Node + IS-05 + IS-07 APIs ·
10641 IS-09 System · 3208 sandbox dashboard · under `conformance`: 5000 AMWA suite, 5001 facade.
Registry expiry interval 12 s (`SRC/conf/registry.json`). No authentication; the loopback bind is the control.

## Validation

The contracts validator runs from the repository root: `npm --prefix contracts run validate`.
This stack's own checks: `SRC/test.sh` (cargo test --locked, the Python tools, compose config, docker build),
plus `SRC/paging_audit.py` and `SRC/nmos_rig.py` against a running bench.

## Self-described endpoints

`NMOS-Dev` carries `audio.apk.purpose` and `audio.apk.endpoint.1..10` (the ten IS-04/05/07/09 and bridge rows),
which DockTor's `K8/endpoints.sh` reads instead of hand-kept rows.

## Other routes on 3218

`GET /x-catalog` (above), `GET /x-suggestions` (planned streams as IS-05 connections, suggestions only; 503 without a stream plan) and `GET /x-manifest` (`{"bus":{"connected":bool}}`, 503 when the bus is down). All in `SRC/bridge/src/nodeapi.rs` `route()`.

## Environment

| Name | Use |
|---|---|
| `MQTT_HOST` / `APK_MQTT_HOST`, `MQTT_PORT` / `APK_MQTT_PORT` | broker |
| `APK_MQTT_USERNAME`, `APK_MQTT_PASSWORD` | broker identity, both or neither |
| `APK_NMOS_REGISTRY_HOST`, `APK_NMOS_REGISTRY_PORT` | Registration API |
| `APK_NMOS_NODE_BIND_HOST`, `APK_NMOS_NODE_HOST`, `APK_NMOS_NODE_PORT` | bridge Node API |
| `APK_NMOS_REQUIRE_NETBOX` | NetBox gate |
| `APK_NMOS_BRIDGE_STATE` | file for IS-05 routes |
| `APK_SIMULATION_MODEL`, `APK_SIMULATION_NODE_BIND_HOST`, `_HOST`, `_PORT`, `APK_BIM_API` | `nmos-simulation` only |
| `APK_NMOS_PROFILES` | `conformance` adds the AMWA suite (DockTor) |

`SRC/bridge/src/config.rs`, `simconfig.rs`.

## Config file

`SRC/bridge/config.ini`. `[nmos-bridge]`: `enabled`, `broker_host`, `broker_port`, `registry_host`, `registry_port`, `node_bind_host`, `node_advertise_host`, `node_port`, `label_prefix`, `stale_after_seconds`, `forget_after_seconds`, `heartbeat_seconds`, `require_netbox`, `mirror_protocols`, `state_file` (`SRC/bridge/src/config.rs:129-175`). Booleans accept `true`, `1`, `yes`. Defaults: registry `127.0.0.1:3210`, node `127.0.0.1:3218`, label prefix `APK:audio:`, stale 90 s, forget 300 s, heartbeat 2 s, mirror `nmos_device` (`:72-105`). The file is found as `config.ini` or `bridge/config.ini`, from the working folder up (`:241-252`). `[nmos-simulation]`: the same registry and node keys, `reload_seconds`, `bim_api`. The file holds no credentials.

## Command line

| Command | Arguments |
|---|---|
| `nmos-bridge` | `--dry-run`, `--for S`, `--config F`, `--help` |
| `nmos-router` | `--plan`, `--dry-run` |
| `SRC/nmos_tester.py` | `--registry`, `--path`, `--timeout` |
| `SRC/paging_audit.py` | `--query` |
| `SRC/nmos_rig.py` | `--up` |

## `HOSTNAME`, simulation and router command lines

| Item | Contract | Kept at |
|---|---|---|
| `HOSTNAME` | the name in the bridge node identity; default `apk-nmos-bridge` | `SRC/bridge/src/main.rs:493` |
| `nmos-simulation` | `--dry-run`, `--plan`, `--withdraw`, `--suggest`, `--systems F`, `--for S`, `--config F`, `--model F`, `--help` | `SRC/bridge/src/simmain.rs:357` |
| `nmos-simulation` Node API | port 3219 (`[nmos-simulation]` in `config.ini`) | `SRC/bridge/config.ini` |
| stream plan | reads `GET /api/bim/bench/systems` (systems of kind `stream`) and suggests IS-05 connections; it never applies them | `SRC/bridge/src/streamplan.rs:1` |
| `nmos-router` | also `--cards PATH`, `--label-prefix S`, `--host H`, `--port N`; it registers nothing | `SRC/bridge/src/routermain.rs:65` |

## Route documents and forwarding (`SRC/bridge/src/routes.rs`)

A `…/nmos-bridge/Routes/<receiver_id>` document is `{receiver_id, label, sender_id, listens_to, forwards_to[], forwarding, why_not}` (`:65-73`). Only receivers with `master_enable` make a route (`:103`). `listens_to` is the receiver's `transport_params[0].broker_topic`, else the sender's active `broker_topic`, else its `apk.audio/bus-topic` tag (`:79-113`). `why_not` is one of: no `sender_id`; no topic for the sender; no input topic for the device; the topic is this device's own input; the topic is another route's target (`:116-138`).

A forwarded message must be one line of printable ASCII, 1 to 512 bytes, not starting with `{` or `[` (`:155-162`). A retained replay is never forwarded (`SRC/bridge/src/main.rs:399-403`).

## HTTP paths of port 3218 (`SRC/bridge/src/nodeapi.rs:245-423`)

| Path | Reply |
|---|---|
| `/`, `/x-nmos`, `/x-nmos/{node,connection,events}` | version listings |
| `/x-nmos/node/v1.3/self`, `/<collection>[/<id>]`, `/x-manifest` | Node API resources |
| `/x-nmos/events/v1.0/sources[/<id>[/type\|state]]` | IS-07; `state.identity.flow_id` is removed (`:315-320`) |
| `/x-nmos/connection/<ver>/single/{senders,receivers}/<id>/{constraints,staged,active,transporttype}` | IS-05; a sender's `transportfile` is 404 (MQTT); `bulk` GET is 405 |

Errors are `{code, error, debug}`.

## NetBox index payload (`SRC/bridge/src/netbox.rs:63-84`)

`{data: {count, returned, index: [[id, name], …]}}` (the `data` wrapper is optional). The index of a server is complete when `count` equals `returned`. An empty payload removes that server.

## Compose contracts (`Docker/docker-compose.yml`)

- Project and network `protocols`; `NMOS-Dev` also joins `apk-audio_default` (external) as `bus`. Aliases `nmos-registry`, `nmos-node`, `nmos-sandbox`, `nmos-bridge`.
- `APK_NMOS_MQTT_HOST` (default `broker`) sets the container's `MQTT_HOST`. The compose file sets `APK_NMOS_BRIDGE_STATE=/var/lib/apk/nmos-bridge/routes.json` on volume `nmos-bridge-state`.
- `NMOS-Testing` (ports 5000, 5001) and `APK-NMOS-Facade` (profile `conformance`, build secret `APK_DEPS_TOKEN`). The facade is built from `PLUGIN.NMOS_CONTROL`.
- Health: `:3211` Query API and `:3212` Node API must answer.

## Container start and fixture files

| Item | Contract | Kept at |
|---|---|---|
| entrypoint | starts mDNS, Nginx, the registry, the mock node, then the bridge in a restart loop; the container ends when the registry or the node ends | `SRC/entrypoint-nmos-dev.sh` |
| entrypoint defaults | `MQTT_HOST` `host.docker.internal`, `APK_NMOS_NODE_HOST` `nmos-bridge`; compose values win | `SRC/entrypoint-nmos-dev.sh` |
| `conf/registry.json` | also settings port 3209 and IS-04 Node port 3220 | `SRC/conf/registry.json` |
| `conf/node.json` | mock node: 3212 node, 3215 connection, 3216 and 3217 events, 3223 settings, 3224 control protocol, 5107 logging | `SRC/conf/node.json` |
| `conf/UserConfig.py` | override file of the AMWA testing tool; only hosts, ports and timeouts, never a test switched off | `SRC/conf/UserConfig.py` |
| sandbox dashboard | reads `http://127.0.0.1:3211/x-nmos/query/v1.3/<resource>` from the browser | `SRC/sandbox/index.html:199` |

## Names in the source that are not contracts

The source holds these names. Each one is not a contract, for the reason given.

| Name | File and line | Why |
|---|---|---|
| `APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/APK-Shop/telemetry` | `SRC/bridge/src/catalog.rs:486` | test value in unit test code: instance of pattern `APK.audio/System/BareMetal/MonitorProbes/{probe}/{host}` |
| `APK.audio/System/BareMetal/HAL_Fader/status` | `SRC/bridge/src/catalog.rs:499` | test value in unit test code: instance of pattern `APK.audio/System/BareMetal/{target}/…` |
| `APK.audio/Discovery/dante/dante` | `SRC/bridge/src/catalog.rs:527` | test value in unit test code: instance of pattern `APK.audio/Discovery/{protocol}/{deviceId}`; full value `APK.audio/Discovery/dante/dante:00:0a:92:02:77:5b` |
| `APK.audio/System/Protocols/nmos/Device/172_22_0_8_3212_d1` | `SRC/bridge/src/catalog.rs:619` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/nmos/Device/<id>[/<field>]` |
| `APK.audio/Discovery/nmos_device/nmos_device` | `SRC/bridge/src/catalog.rs:620` | test value in unit test code: instance of pattern `APK.audio/Discovery/{protocol}/{deviceId}`; full value `APK.audio/Discovery/nmos_device/nmos_device:d1` |
| `APK.audio/System/Protocols/elsewhere/Device/echo` | `SRC/bridge/src/catalog.rs:646` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/Discovery/elsewhere/elsewhere` | `SRC/bridge/src/catalog.rs:647` | test value in unit test code: instance of pattern `APK.audio/Discovery/{protocol}/{deviceId}`; full value `APK.audio/Discovery/elsewhere/elsewhere:echo` |
| `APK.audio/System/Protocols/dante/Device/Metro16-DANTE2AVB` | `SRC/bridge/src/discovered.rs:405` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/visa/Device/LCR/4263A/Dev711` | `SRC/bridge/src/discovered.rs:441` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/Discovery/chromecast/chromecast` | `SRC/bridge/src/discovered.rs:467` | test value in unit test code: instance of pattern `APK.audio/Discovery/{protocol}/{deviceId}`; full value `APK.audio/Discovery/chromecast/chromecast:0bb426e5069e6ecc0866a8a9f387e649` |
| `APK.audio/System/Protocols/chromecast/Device/Speaker/Garage_speaker` | `SRC/bridge/src/discovered.rs:468` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/visa/Device/Power/66104A/Dev730-4/Reading/Read_IDN` | `SRC/bridge/src/discovered.rs:478` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/visa/Device/…/Reading/<command>` |
| `APK.audio/Discovery/_engine/status` | `SRC/bridge/src/discovered.rs:481` | test value in unit test code: instance of pattern `APK.audio/Discovery/_engine/status` |
| `APK.audio/Discovery/dnssd/dnssd` | `SRC/bridge/src/discovered.rs:498` | test value in unit test code: instance of pattern `APK.audio/Discovery/{protocol}/{deviceId}`; full value `APK.audio/Discovery/dnssd/dnssd:Living-Room.local` |
| `APK.audio/System/Protocols/dnssd/Device/_airplay__tcp/Living_Room` | `SRC/bridge/src/discovered.rs:499` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/dnssd/Device/_companion-link__tcp/Living_Room` | `SRC/bridge/src/discovered.rs:500` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/Gui/Mixer/Desk/Strip/_unrouted/Level` | `SRC/bridge/src/element.rs:552` | test value: a GUI topic that the unit test expects not to become an element |
| `APK.audio/System/Heartbeat` | `SRC/bridge/src/element.rs:553` | test value: a topic that the unit test expects not to become an element |
| `APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/APK-Shop/status` | `SRC/bridge/src/element.rs:577` | test value in unit test code: instance of pattern `APK.audio/System/BareMetal/MonitorProbes/{probe}/{host}` |
| `APK.audio/System/BareMetal/HAL_Fader` | `SRC/bridge/src/element.rs:608` | test value in unit test code: instance of pattern `APK.audio/System/BareMetal/{target}/…` |
| `APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/APK-Shop` | `SRC/bridge/src/element.rs:626` | test value in unit test code: instance of pattern `APK.audio/System/BareMetal/MonitorProbes/{probe}/{host}` |
| `APK.audio/System/Protocols/visa/Device/Scope/DS1104Z/DevDS1104Z` | `SRC/bridge/src/element.rs:663` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/visa/Device/DMM/34401A/DevttyUSB3/Reading/Get_Func` | `SRC/bridge/src/events.rs:340` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/visa/Device/…/Reading/<command>` |
| `APK.audio/System/Protocols/visa/Device/DMM/34401A/DevttyUSB3` | `SRC/bridge/src/events.rs:341` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/visa/Device/SA/N9320B/Dev1` | `SRC/bridge/src/events.rs:345` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/Protocols/visa/Device/Scope/x/Devx` | `SRC/bridge/src/nmos.rs:532` | test value in unit test code: instance of pattern `APK.audio/System/Protocols/<protocol>/Device/<device path>` |
| `APK.audio/System/BareMetal/HID/SpaceNavigator/status` | `SRC/bridge/src/nmos.rs:569` | test value in unit test code: instance of pattern `APK.audio/System/BareMetal/{target}/…` |

## Audit coverage

Line-by-line audit, 2026-12-24.

Files read: `Docker/docker-compose.yml`, `SRC/bridge/src/routes.rs` and `config.rs` (code before the unit tests), `netbox.rs` (first 80 code lines), the `route()` function of `nodeapi.rs`. Selected lines only, found by search, of `events.rs` and `main.rs`. Comments were filtered out.

First-party files not read: `Docker/Dockerfile`; `SRC/bridge/src/` `bench.rs`, `benchnmos.rs`, `browse.rs`, `bus.rs`, `catalog.rs`, `connection.rs`, `discovered.rs`, `element.rs`, `ids.rs`, `lib.rs`, `nmos.rs`, `registry.rs`, `router.rs`, `routermain.rs`, `routernmos.rs`, `simconfig.rs`, `simmain.rs`, `streamplan.rs`, and most of `events.rs`, `main.rs`, `nodeapi.rs`; `SRC/bridge/Cargo.toml`, `config.ini`; `SRC/conf/*`, `entrypoint-nmos-dev.sh`, `nmos_rig.py`, `nmos_tester.py`, `paging_audit.py`, `sandbox/index.html`, `test.sh`; `README.md`. The earlier entries of this page that depend on those files were not checked again in this audit.
