# Contract Bindings — `PROTOCOL.discovery.NMOS`

Part of the **APK.audio** contracts framework (`contracts/` at the APK.audio repository root:
`@apkaudio/contracts` for TypeScript, `apkaudio-contracts` for Rust, `apkaudio_contracts` for Python).
`apkaudio-nmos-bridge` (0.2.0) takes `apkaudio-contracts` and `apk-plugin-runner` from APK.plugin.SDK at
`tag = "sdk-v0.7"` (git, so it works from the `../SRC` build context) and **calls** them: presence
(`apkaudio_contracts::discovery_presence::{parse, is_online}`), broker credentials
(`apkaudio_contracts::broker_auth::credentials`, `APK_MQTT_USERNAME`/`APK_MQTT_PASSWORD` passed through compose),
topic roots (`apkaudio_contracts::topics` builders), and the runner's `presence::LINK_LEAF`. Nothing is restated.

---

## No `System/Protocols/PROTOCOL.discovery.NMOS/…` mailbox

Nothing in this stack publishes to the bus. `nmos-bridge` is a subscriber only.

### What `nmos-bridge` reads (`SRC/bridge/src/element.rs`)

| Topic root | Becomes |
|---|---|
| `APK.audio/Discovery/{protocol}/{deviceId}` | one NMOS Device per discovered device (online ⇔ `lastOnline` later than `lastOffline`) |
| `APK.audio/System/BareMetal/{target}/…` | one NMOS Device per BareMetal element |
| `APK.audio/System/Protocols/{proto}/Device/…` | one NMOS Device per protocol device |

Agents (`APK.audio/System/Agents/…`) are not elements, so the bridge never registers itself.

### Bus topic families read — and the version that promises them

| Filter (`element::SUBSCRIPTIONS`, built on the contracts' roots) | QoS |
|---|---|
| `APK.audio/Discovery/+/+` | 1 |
| `APK.audio/System/Protocols/+/Device/#` | 0 (bulk retained replay; see `element.rs`) |
| `APK.audio/System/BareMetal/#` | 1 |

`apkaudio-nmos-bridge` **0.2.0** reads exactly these three. A rename of any of them in Discovery, the runner or
BareMetal is a breaking change for this crate: bump its MINOR (0.x) and update this table — the unit test
`element::tests::the_subscriptions_are_the_three_contract_families` fails until you do. Presence documents are
read by the contract's parse (exactly `lastOnline`, `lastOffline`, `lastDiscovered`; stamps `…Z` or `….mmmZ`).

### What it writes — to the NMOS registry, not the bus

IS-04 Registration API `POST`s to `registry_host:3210`: one Node, and per element one Device labelled
`APK:audio:…` with one Sender and one Receiver; ids are UUIDv5 of the element's bus identity; lease renewed
every 2 s; stale at 90 s, forgotten at 300 s. Its own IS-04 Node API on `:3218` is read-only (`405` on writes).

### What it publishes about itself — `GET :3218/x-catalog`

`Catalog::decisions()` (`SRC/bridge/src/catalog.rs`), schema `apk.audio/nmos-bridge-catalog@1`, also at
`/x-nmos/node/v1.3/x-catalog`; `503` until first built. Refreshed at most once a second on the message path and on
every heartbeat. Fields: `schema`, `bridge_version`, `api_version`, `subscriptions` (the three filters above),
`elements[]` (`key`, `label`, `origin` baremetal|discovery, `direction`, `basis`, `evidence`, `topics`),
`discovery[]` (`presence_topic`, `registerable`, `verdict`, `online`, `what`, `prefixes`) and `leaves[]`
(`leaf`, `direction`, `evidence` for each BareMetal leaf seen, plus `*`). NMOS.Server `bridge.html` renders it
instead of carrying a copy of these rules; a field changing meaning bumps the schema word.

## The NMOS surface this stack serves (all `127.0.0.1`)

3209 Settings · 3210 IS-04 Registration · 3211 IS-04 Query (+ 3213 WS) · 3212 mock-node IS-04 Node ·
3215 IS-05 Connection + IS-08 Channel Mapping · 3216 IS-07 Events (+ 3217 WS) · 3218 bridge Node API ·
10641 IS-09 System · 3208 sandbox dashboard · under `conformance`: 5000 AMWA suite, 5001 facade.
Registry expiry interval 12 s (`SRC/conf/registry.json`). No authentication; the loopback bind is the control.

## Validation

The contracts validator runs from the repository root: `npm --prefix contracts run validate`.
This stack's own checks: `SRC/test.sh` (cargo test --locked, the Python tools, compose config, docker build),
plus `SRC/paging_audit.py` and `SRC/nmos_rig.py` against a running bench.

## Self-described endpoints

`NMOS-Dev` carries `audio.apk.purpose` and `audio.apk.endpoint.1..10` (the ten IS-04/05/07/09 and bridge rows),
which DockTor's `K8/endpoints.sh` reads instead of hand-kept rows.
