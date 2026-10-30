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
   `rust:1.94` stage from `SRC/bridge` (`--locked`). The facade builds from the APK.audio root, so a change
   in `PLUGIN.NMOS_CONTROL` or the Discovery Engine workspace rebuilds it too.
3. Upstream images move only when the digests in `Docker/Dockerfile` are edited.

## Test

```sh
cd SRC/bridge && cargo test --locked                 # 103 tests
python3 SRC/nmos_tester.py                           # exit 0 against a running NMOS-Dev
python3 SRC/paging_audit.py                          # every resource stable across page sizes
python3 SRC/nmos_rig.py                              # five-step flow (PATCHes a mock receiver)
python3 SRC/is0404.py --up                           # AMWA IS-04-04 against the facade, vs baseline
docker compose -f Docker/docker-compose.yml config -q
```

Smoke (`.apk.scripts/smoke.py`): see [SMOKE.md](../%F0%9F%A7%A9Manual%20and%20Artifacts/SMOKE.md).

## Not automated

- No CI workflow in this repository; `cargo test` and the Python tools are run by hand (the old
  `.apk.scripts/check.sh` lanes their docstrings name are gone).
- The conformance run and its baseline (`is0404.baseline.json`) are refreshed by hand.
- Nothing rebuilds `NMOS-Dev` or the facade when this repo or `PLUGIN.NMOS_CONTROL` changes.
