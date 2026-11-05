# Principles — PROTOCOL.discovery.NMOS

The principles this NMOS bench keeps, each pointed at the code that keeps it. Ecosystem rules are the
APK.audio root `Documentation/🏛Philosophy/` — `Dockers/readme.Dockers.md` (profiles for optional weight,
loopback publishes, COPYed configuration) — cited, not copied.

← [Wiki home](../README.md)

## The specification's furniture is not ours; the one thing that is, is named so

Registry, mock node and AMWA suite are upstream images pinned **by digest** (`FROM rhastie/nmos-cpp@sha256:…`,
`FROM amwa/nmos-testing@sha256:…` in `Docker/Dockerfile`). Our crate carries the `apkaudio-` prefix
(`SRC/bridge/Cargo.toml`) and `APK:audio:` on every label.

## The bridge reads the bus; it writes exactly three things, and only by rule

`nmos-bridge` subscribes to device topic roots only (`SUBSCRIPTIONS`, `SRC/bridge/src/element.rs`) and
cannot register itself. Since 2026-11-05 it writes, and nothing else:

- **IS-07 state**, retained, at `APK.audio/System/Protocols/nmos-bridge/Events/<source_id>` (`events.rs`) —
  a tree nothing it reads can match, so it cannot hear itself.
- **Route documents**, retained, at `…/nmos-bridge/Routes/<receiver_id>` for every *enabled* IS-05 route,
  with `forwarding` and `why_not` (`routes.rs`); stale ones are cleared on sight (`prune_route_doc`).
- **Forwarded messages** of an active route into the device's own input, guarded: never a retained replay,
  only one line of plain SCPI into a VISA `/Write`, no route that listens to its own input or to another
  route's target (`routes.rs`).

The Node API is read-only; the IS-05 Connection API beside it is the one write surface, and it is why the
port stays on loopback (below).

## Patchable means graded, not claimed

Every bridge Device advertises `urn:x-nmos:control:sr-ctrl/v1.1` and `urn:x-nmos:control:events/v1.0`.
Staging and activation are pure functions (`connection.rs`): immediate, scheduled (TAI — IS-05 times are
UTC + 37 s), bulk, 423 while a schedule is pending, 400 on anything the schemas forbid. An activation
rewrites the IS-04 `subscription` and re-registers it; routes persist in the `nmos-bridge-state` volume and
scheduled ones are re-armed at boot. The AMWA suite is the judge: IS-05-01 59 pass / 0 fail, IS-07-01
17 pass / 0 fail (2026-11-05).

## An event exists when the instrument has answered

An IS-07 source is made for a get the moment its first `Reading/<command>` arrives, never from a command
list (`events.rs`). Its type comes off the value — a KOMAND reading of a declared SCPI `BOOL` arrives as a
JSON boolean — and never changes: a different type gets a sibling source. Numbers carry the reading's unit
and SCPI's own ±9.9E37 as range. Each device has one boolean **tally**: true while it is online and every
answered get is under `forget_after` (300 s) old. KOMAND's refresh re-asks the gets, so the tally is live.

## NetBox is the inventory of record

A discovered device is the NetBox device NAMED by its presence id — the identity `netbox-sync` writes — so
there is no second key and never an IP (`netbox.rs`). Matched Devices carry `apk.audio/netbox`.
`require_netbox` (default off) withholds devices NetBox does not hold, but only on a COMPLETE inventory
(the agent's `index` leaf, `count == returned`): a bench without a token is never darkened.

## Identity is derived, not minted

Every resource id is UUIDv5 from the element's bus identity — `resource_id()` (`SRC/bridge/src/ids.rs:45`) —
so a restart re-registers the same resources instead of duplicating them.

## Trust decays

Elements unseen for 90 s are stale and for 300 s forgotten; the registry heartbeat is every 2 s —
`stale_after_seconds`, `forget_after_seconds`, `heartbeat_seconds` in `SRC/bridge/config.ini`, applied in
`heartbeat_loop()` (`SRC/bridge/src/main.rs:378`).

## A container is alive only while what it serves is

`SRC/entrypoint-nmos-dev.sh` waits on the registry and mock-node PIDs and exits non-zero when either dies,
so `restart: unless-stopped` restores the bench; the compose healthcheck probes both the Query API (3211)
and the Node API (3212). The bridge restarts itself in its own loop and is deliberately not probed, so a
broker outage does not mark the NMOS bench unhealthy.

## Configuration has one owner

Compose sets `APK_NMOS_NODE_HOST` / `APK_NMOS_NODE_BIND_HOST`; the entrypoint only supplies defaults for a
bare `docker run`. Registry and node JSON are COPYed into the image (`Docker/Dockerfile`).

## Optional weight is a profile

The AMWA suite (`NMOS-Testing`) and the controller under test (`APK-NMOS-Facade`) run only under
`profiles: ["conformance"]` (`Docker/docker-compose.yml`).

## No auth, so loopback only

Every published port is `127.0.0.1` (compose `ports:`). The facade publishes nothing. This matters more
since the bridge's :3218 accepts IS-05 PATCH/POST: a write surface with no authentication.

## Assert, don't print

`SRC/nmos_rig.py` and `SRC/paging_audit.py` exit non-zero naming what disagreed (the IS-04-04 ratchet now lives
with the controller it grades, in PLUGIN.NMOS_CONTROL `SRC/conformance/`).

## Where it falls short

- Forwarding knows one kind of device input, the VISA `/Write`; any other routed device is recorded and
  says `no input topic is known for this device`.

- One container runs four processes (mDNSResponder, nginx, two nmos-cpp daemons) plus the bridge under a
  shell, not a supervisor; nginx dying is not noticed.

## Contracts are called, not restated

The bridge takes `apkaudio-contracts` and `apk-plugin-runner` from the SDK tag (`SRC/bridge/Cargo.toml`) and
calls their presence rule, credential policy, topic roots and link leaf. The MQTT client is named in one file,
`SRC/bridge/src/bus.rs`; `element.rs` speaks a domain `Delivery`, not a QoS.

## Kept by design: the bus network and the log volume

`NMOS-Dev` joins Broker-Mosquitto's external network `apk-audio_default` (DockTor `ensure_broker` brings the
protected broker up first) and mounts the bench-wide `apk-audio-logs` volume — both house patterns, not
couplings to remove.
