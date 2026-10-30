# Smoke test — PROTOCOL.discovery.NMOS

Is `PROTOCOL.discovery.NMOS` deployed? Written by `.apk.scripts/smoke.py` from the module's own shape; what each check means is in that script's header.

← [Wiki home](../README.md)

**✅ PASS** — 2/2 checks, since 2026-10-30 12:51 EDT

| Check | Target | Result | Detail |
|---|---|---|---|
| pushed | [APK.audio.Docker.Server.Discovery.NMOS](https://github.com/LikeDotAudio/APK.audio.Docker.Server.Discovery.NMOS.git) | ✅ | HEAD is on origin |
| container | `NMOS-Dev` | ✅ | running, healthy |
| container | `APK-NMOS-Facade` | ⚪ | not started — opt-in profile `conformance` |
| container | `NMOS-Testing` | ⚪ | not started — opt-in profile `conformance` |

Re-run: `python3 .apk.scripts/smoke.py PODS/POD.protocols/PROTOCOL.discovery.NMOS`

<!-- smoke:sig 9f0e1b1635bd since 2026-10-30 12:51 EDT -->
