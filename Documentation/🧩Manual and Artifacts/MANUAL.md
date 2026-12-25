# Manual: PROTOCOL.discovery.NMOS

This manual is in Simplified Technical English (ASD-STE100).

## Purpose

This bench is an NMOS registry, a mock node and the APK.audio bridge. The bridge puts the devices on the MQTT bus into the registry. An optional profile adds the AMWA test suite.

## Before you start

- You need Docker with Compose.
- The broker and its network `apk-audio_default` must exist. DockTor starts them first.
- The log volume `apk-audio-logs` must exist.
- The ports in the contracts page must be free.

WARNING: No port has a login. The bridge accepts IS-05 connection requests on port 3218. Keep all ports on the loopback address.

## Start the bench

1. Run `PODS/POD.manager/MANAGER.Docktor/K8/up-stack.sh 'PROTOCOL.discovery.NMOS'` from the APK.audio root.
2. Open `http://127.0.0.1:3208/`.

To add the AMWA suite, set `APK_NMOS_PROFILES=conformance` before you run `K8/up.sh`.

## Read the dashboard

The page shows the number of nodes, devices, senders and receivers. Below that it shows the address of each API.

![Sandbox dashboard with the bench stopped](../%F0%9F%93%B8Shots/sandbox-bench-stopped.png)

*The real page with the bench stopped. The counts are empty and the page says why.*

## Check the registry

1. Run `python3 SRC/nmos_tester.py`.
2. Run `python3 SRC/paging_audit.py` to check the pages.

![Help text of the two tools](../%F0%9F%93%B8Shots/tools-help.png)

*Real output of the `--help` options.*

CAUTION: `SRC/nmos_rig.py` changes a route on a mock node. Do not use it on a registry that controls real equipment.

## Connect a route

1. Use an NMOS controller to PATCH the staged endpoint of a receiver on port 3218.
2. Set `sender_id` and `master_enable` to true.
3. Read the route document on the bus to see if the bridge forwards it.

The bridge forwards messages only into the `Write` input of a VISA device.

## Troubleshooting

| Problem | Cause | Action |
|---|---|---|
| Dashboard says Query API unreachable | The bench is stopped | Start the stack |
| Container restarts | The registry or the mock node stopped | Read `docker logs NMOS-Dev` |
| No `APK:audio:` devices | The bridge cannot reach the broker | Check the broker and the bridge log |
| A discovered device is missing | `require_netbox` is on and NetBox does not hold it | Add it to NetBox or set the key to false |
| Route does not forward | The route document gives `why_not` | Correct the cause that it names |
| `/x-suggestions` returns 503 | No `bim_api` is set | Set `APK_BIM_API` for `nmos-simulation` |

## Limits

- A device leaves the registry 300 seconds after the last message.
- `nmos-simulation` and `nmos-router` do not start in the container.
- `nmos-router` only makes a plan. It registers nothing.
