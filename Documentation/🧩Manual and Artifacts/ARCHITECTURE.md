# Architecture — PROTOCOL.discovery.NMOS

How to use the NMOS bench and how it works inside. Where this bench sits among the NMOS plugins and OS
pages is in the repo [README](../../README.md) ("Where NMOS lives"); bus topics are in
[CONTRACTS.md](../%F0%9F%A4%9DStandards%20and%20Protocols/CONTRACTS.md).

← [Wiki home](../README.md)

## Use

```sh
PODS/POD.manager/MANAGER.Docktor/K8/up-stack.sh 'PROTOCOL.discovery.NMOS'
APK_NMOS_PROFILES=conformance ./PODS/POD.manager/MANAGER.Docktor/K8/up.sh   # plus the AMWA suite + facade
xdg-open http://127.0.0.1:3208/                                             # sandbox dashboard
python3 SRC/nmos_tester.py [--registry H:P] [--path P]                      # what is in the registry
python3 SRC/paging_audit.py                                                 # paging stable at every size
python3 SRC/nmos_rig.py [--up]                                              # testSchema.md's five steps (PATCHes!)
python3 PODS/POD.THICK/PLUGINS/PLUGIN.NMOS_CONTROL/SRC/conformance/is0404.py [--up] [--set-baseline]   # AMWA IS-04-04 vs baseline (owned there)
cargo run --manifest-path SRC/bridge/Cargo.toml -- --dry-run --for 10
```

## Containers

| Container | Built from | What runs |
|---|---|---|
| `NMOS-Dev` | `Docker/Dockerfile` target `nmos-dev` (base `rhastie/nmos-cpp@sha256:…`), context `SRC/` | `entrypoint-nmos-dev.sh`: mDNSResponder → nginx (sandbox, `SRC/sandbox/`) → `nmos-cpp-registry /home/registry.json` (waits for 3211) → `nmos-cpp-node /home/node.json` → `nmos-bridge` in a restart loop → wait on registry and node; exit when either dies |
| `NMOS-Testing` | target `nmos-testing` (base `amwa/nmos-testing@sha256:…`) + `SRC/conf/UserConfig.py` | AMWA suite on 5000/5001; `conformance` profile |
| `APK-NMOS-Facade` | `PODS/POD.THICK/PLUGINS/PLUGIN.NMOS_CONTROL/Docker/Dockerfile.facade` (owned there), context `PLUGIN.NMOS_CONTROL/SRC`, BuildKit secret `apk_deps_token` | `answer_the_suite 0.0.0.0 5001`, the `apkaudio-nmos-control` example from `PODS/POD.THICK/PLUGINS/PLUGIN.NMOS_CONTROL/SRC`, built standalone from its committed `Cargo.lock`; `conformance` profile, `restart: "no"` |

`NMOS-Dev` is on network `protocols` (aliases `nmos-registry`, `nmos-node`, `nmos-sandbox`, `nmos-bridge`) and
`apk-audio_default` (to reach `broker`).

## The bridge (`SRC/bridge/`, crate `apkaudio-nmos-bridge`)

1. `main()` (`src/main.rs:196`) reads `config.ini` (`[nmos-bridge]`), overridden by `MQTT_HOST`,
   `APK_NMOS_REGISTRY_HOST`/`_PORT`, `APK_NMOS_NODE_HOST`/`_BIND_HOST`/`_PORT`, `APK_MQTT_USERNAME`/`_PASSWORD`.
2. Subscribes to `APK.audio/Discovery/{protocol}/{deviceId}`, `APK.audio/System/BareMetal/…`,
   `APK.audio/System/Protocols/{proto}/Device/…` (`element.rs`, `discovered.rs`). Each bus element becomes an
   `Element` with a direction (measured from traffic, inferred from its class string, or — for the
   simulation — drawn).
3. `nmos.rs` turns elements into one NMOS Device `APK:audio:…` with a Sender and Receiver per element
   (`urn:x-nmos:transport:mqtt`, `urn:x-nmos:format:data`); ids from `ids.rs`.
4. `registry.rs` (`RegistryClient`) registers them into IS-04 Registration on the registry; `heartbeat_loop()`
   keeps the lease and sweeps stale/forgotten elements.
5. `nodeapi.rs` serves the same snapshot on 3218: the IS-04 Node API (read-only), the IS-05 Connection API
   (`/x-nmos/connection/v1.1/`, single and bulk; rules in `connection.rs`), the IS-07 Events API
   (`/x-nmos/events/v1.0/sources/<id>/{type,state}`) and `/x-catalog` (the catalog's decisions, with a
   `netbox` block), plus `/x-suggestions` and `/x-manifest`.
6. `events.rs` turns each `…/Device/…/Reading/<command>[/<field>]` of a registered element into an IS-07
   source/flow/sender plus one boolean tally per element, published retained at
   `APK.audio/System/Protocols/nmos-bridge/Events/<source_id>`.
7. `routes.rs` plans every enabled receiver's route (listens on its `broker_topic`, default the sender's
   topic) and forwards live messages into the device's input (`<VISA Device prefix>/Write`), with the
   guards in PRINCIPLES; route documents at `…/nmos-bridge/Routes/<receiver_id>`.
8. `netbox.rs` reads `APK.audio/System/Protocols/netbox/Device/<host>/index` (PLUGIN.NETBOX) and tags
   matched Devices `apk.audio/netbox`; `require_netbox` in `config.ini` (or `APK_NMOS_REQUIRE_NETBOX=true`
   in the environment `up-stack.sh` runs in) gates registration on it. Proven live 2026-11-05: on, 41
   devices NetBox did not hold (22 simulators, 19 NICs) were withdrawn and every registered discovery
   Device was NetBox-tagged; off again, they came back.

State: IS-05 routes are saved to `APK_NMOS_BRIDGE_STATE` (`/var/lib/apk/nmos-bridge/routes.json` on the
`nmos-bridge-state` volume) after every change. The MQTT session takes packets up to 1 MiB (`bus.rs`):
rumqttc's ~10 KB default silently drops NetBox's index.

Other binaries: `nmos-simulation` (`simmain.rs`) registers `PODS/POD.THIN/OS/Simulation/Bench.json` under its
own node on 3219, tagged `apk.audio/simulated` (not started by the container); `nmos-router` (`routermain.rs`)
plans the HP 3235's ports as an IS-04 node, `--plan`/`--dry-run` only.

## Ports (all `127.0.0.1`)

3208 sandbox · 3209 Settings · 3210 IS-04 Registration · 3211 Query · 3212 Node · 3213 Query WS · 3215 IS-05 +
IS-08 · 3216 IS-07 · 3217 IS-07 WS · 3218 bridge Node + IS-05 + IS-07 APIs · 10641 IS-09 · 5000/5001 suite
(conformance).

Grade the bridge: `curl -X POST http://127.0.0.1:5000/api -d '{"suite":"IS-05-01","host":["NMOS-Dev"],
"port":[3218],"version":["v1.1"],"selector":[null],"urlpath":[null],"output":"json"}'` (and `IS-07-01`,
`v1.0`). The suite PATCHes every endpoint and leaves them `master_enable: false`.

3212 is the MOCK node's Node API. The registry runs a Node API of its own, which nmos-cpp defaults to 3212
too; in this one container the registry starts first and took it, the mock node logged `Address already in
use`, and :3212 answered as the registry's never-expiring self-node (`nmos_rig.py` step 3 read its health as
i64::MAX and failed). `registry.json` pins the registry's to 3220, unpublished.

The mock node also serves a Settings API, a Logging API and an IS-12 control WebSocket, which nmos-cpp
defaults to 3209, 5106 and 3218 — the registry's Settings and Logging ports and the bridge's Node API. The
node lost both `asio listen` races (`Address already in use` twice at startup) and raced the bridge for 3218.
`node.json` pins them to 3223, 5107 and 3224, unpublished. In the container every nmos-cpp port is now
distinct: `ss -ltnp` shows each one held by exactly the process it belongs to.

## Files

| Path | Role |
|---|---|
| `SRC/conf/registry.json`, `SRC/conf/node.json` | nmos-cpp settings (mock node `how_many: 5`) |
| `SRC/conf/UserConfig.py` | AMWA suite config |
| `SRC/sandbox/` | dashboard on 3208 |
| `SRC/bridge/` | our crate, its own workspace, `Cargo.lock` committed |
| `SRC/*.py` | probes, rig, paging audit |
| `Documentation/🤝Standards and Protocols/Protocols/nmos/` | `testSchema.md` and the spec notes |
