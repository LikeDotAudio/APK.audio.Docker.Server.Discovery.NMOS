# NMOS (Networked Media Open Specifications - IS-04/IS-05) - Test Schema

## Framework

This schema defines the integration test boundary between the NMOS test rig and the APK.audio core.

**The rig is four containers, and it is in the repository.** It is
`PODS/POD.protocols/PROTOCOL.discovery.NMOS/` —
an `nmos-cpp` registry, an `nmos-cpp` mock node, the AMWA NMOS Testing Tool and a dashboard, each
pinned by image digest and published on the loopback interface only.

    docker compose -f 'PODS/POD.protocols/PROTOCOL.discovery.NMOS/Docker/docker-compose.yml' up -d --build

Until 2026-09-04 this document described a `nmos-cpp-master` source tree built by five runner
scripts beside this file. That tree was never in this repository, so all five failed on a missing
directory and nothing here had ever run. The scripts are gone and the containers replaced them
(PLAN-315.01).

## Automated Test Flow

The five steps below are one script —
`nmos_rig.py` — and each one
**asserts**. `python3 SRC/nmos_rig.py` is the gate (run by hand; no root lane calls it); its exit
code means what this document says it means.

1. **Infrastructure spin-up**: the `nmos-cpp-registry` container answers its Query API on 3211.
   Registration is on 3210, the query WebSocket on 3213, IS-09 System on 10641.
2. **Device spin-up**: the `nmos-cpp` mock node container answers its own Node API on 3212, with
   `registry_address` naming the registry directly rather than discovering it — mDNS across a
   docker bridge is not evidence of anything.
3. **Node registration verification (IS-04)**: the node is indexed in the registry's Query API,
   **and its heartbeat is moving**. Two reads of `/health/nodes/{id}` six seconds apart, because a
   registered node that has stopped heartbeating is indistinguishable from a live one in a single
   read, and is garbage-collected twelve seconds later.
4. **Connection management (IS-05)**: a `PATCH` onto an audio-over-RTP receiver's `staged`
   endpoint, carrying an ST 2110-30 SDP. Audio and RTP are both required: the fixture also
   registers WebSocket and MXL receivers, and `nmos-cpp` itself states that *MXL does not use a
   transport_file*.
5. **SDP payload validation**: the staged `transport_params` are read back and must carry the
   multicast group and destination port the SDP named. A 2xx on step 4 says the request parsed; only
   this says the node adopted it.

## What the rig does not cover

- **APK.audio is not the controller in this flow.** `Protocol-nmos` is `discovery-only` — it browses
  mDNS and calls no HTTP API — so steps 4 and 5 are issued by `nmos_rig.py` against the mock node,
  not by APK.audio. Grading APK.audio as a controller is PLAN-316.01, and it is blocked on
  PLAN-319.01 for exactly this reason.
- **The AMWA suite is in the stack but is not this gate.** It runs a conformance suite against the
  fixture; a first run of `IS-04-01` against the reference `nmos-cpp` node does not return zero
  failures, so a lane gating on that would be red from birth. PLAN-316.01 carries the ceiling.
