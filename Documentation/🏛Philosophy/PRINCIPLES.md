# Principles — PROTOCOL.discovery.NMOS

The principles this NMOS bench keeps, each pointed at the code that keeps it. Ecosystem rules are the
APK.audio root `Documentation/🏛Philosophy/` — `Dockers/readme.Dockers.md` (profiles for optional weight,
loopback publishes, COPYed configuration) — cited, not copied.

← [Wiki home](../README.md)

## The specification's furniture is not ours; the one thing that is, is named so

Registry, mock node and AMWA suite are upstream images pinned **by digest** (`FROM rhastie/nmos-cpp@sha256:…`,
`FROM amwa/nmos-testing@sha256:…` in `Docker/Dockerfile`). Our crate carries the `apkaudio-` prefix
(`SRC/bridge/Cargo.toml`) and `APK:audio:` on every label.

## The bridge reads; it never writes

`nmos-bridge` subscribes to device topic roots only (`SUBSCRIPTIONS`, `SRC/bridge/src/element.rs:85`;
`DISCOVERY_ROOT` / `PROTOCOLS_ROOT`, `discovered.rs:51`), never publishes, serves a read-only Node API
(`nodeapi::route()`, `nodeapi.rs:107`, GET-only), and cannot register itself.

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

Every published port is `127.0.0.1` (compose `ports:`). The facade publishes nothing.

## Assert, don't print

`SRC/nmos_rig.py` and `SRC/paging_audit.py` exit non-zero naming what disagreed; `SRC/is0404.py` compares
the suite run against `SRC/is0404.baseline.json`.

## Where it falls short

- One container runs four processes (mDNSResponder, nginx, two nmos-cpp daemons) plus the bridge under a
  shell, not a supervisor; nginx dying is not noticed.
- The facade (`Docker/Dockerfile.facade`) and the IS-04-04 ratchet (`SRC/is0404.py`) still live here though
  they build and grade PLUGIN.NMOS_CONTROL; moving them is handed to that repo.

## Contracts are called, not restated

The bridge takes `apkaudio-contracts` and `apk-plugin-runner` from the SDK tag (`SRC/bridge/Cargo.toml`) and
calls their presence rule, credential policy, topic roots and link leaf. The MQTT client is named in one file,
`SRC/bridge/src/bus.rs`; `element.rs` speaks a domain `Delivery`, not a QoS.

## Kept by design: the bus network and the log volume

`NMOS-Dev` joins Broker-Mosquitto's external network `apk-audio_default` (DockTor `ensure_broker` brings the
protected broker up first) and mounts the bench-wide `apk-audio-logs` volume — both house patterns, not
couplings to remove.
