# Contract Bindings — `PROTOCOL.discovery.NMOS`

Part of the **APK.audio** contracts framework (`contracts/` at the APK.audio repository root:
`@apkaudio/contracts` for TypeScript, `apkaudio-contracts` for Rust, `apkaudio_contracts` for Python).
`apkaudio-nmos-bridge` cannot take a path dependency from its build context, so it **restates** two contract
rules and names their twins: presence (`src/discovered.rs` ↔ `contracts/rust/src/discovery_presence.rs`) and
broker credentials (`src/config.rs` ↔ `contracts/rust/src/broker_auth.rs`).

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

### What it writes — to the NMOS registry, not the bus

IS-04 Registration API `POST`s to `registry_host:3210`: one Node, and per element one Device labelled
`APK:audio:…` with one Sender and one Receiver; ids are UUIDv5 of the element's bus identity; lease renewed
every 2 s; stale at 90 s, forgotten at 300 s. Its own IS-04 Node API on `:3218` is read-only (`405` on writes).

## The NMOS surface this stack serves (all `127.0.0.1`)

3209 Settings · 3210 IS-04 Registration · 3211 IS-04 Query (+ 3213 WS) · 3212 mock-node IS-04 Node ·
3215 IS-05 Connection + IS-08 Channel Mapping · 3216 IS-07 Events (+ 3217 WS) · 3218 bridge Node API ·
10641 IS-09 System · 3208 sandbox dashboard · under `conformance`: 5000 AMWA suite, 5001 facade.
Registry expiry interval 12 s (`SRC/conf/registry.json`). No authentication; the loopback bind is the control.

## Validation

The contracts validator runs from the repository root: `npm --prefix contracts run validate`.
This stack's own checks are `cargo test` in `SRC/bridge`, `SRC/paging_audit.py` and `SRC/nmos_rig.py`.
