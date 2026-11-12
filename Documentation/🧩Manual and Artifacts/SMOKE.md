# Smoke test — PROTOCOL.discovery.NMOS

Is `PROTOCOL.discovery.NMOS` deployed? Written by `.apk.scripts/smoke.py` from the module's own shape; what each check means is in that script's header.

← [Wiki home](../README.md)

**❌ FAIL** — 2/3 checks, since 2026-11-12 00:16 EST

| Check | Target | Result | Detail |
|---|---|---|---|
| pushed | [APK.audio.Docker.Server.Discovery.NMOS](https://github.com/LikeDotAudio/APK.audio.Docker.Server.Discovery.NMOS.git) | ❌ | 1 commit(s) not pushed |
| container | `NMOS-Dev` | ✅ | running, healthy |
| container | `APK-NMOS-Facade` | ⚪ | not started — opt-in profile `conformance` |
| container | `NMOS-Testing` | ✅ | running, healthy |

Re-run: `python3 .apk.scripts/smoke.py PODS/POD.protocols/PROTOCOL.discovery.NMOS`

<!-- smoke:sig cbb7ad3ece5e since 2026-11-12 00:16 EST -->
