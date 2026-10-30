# NMOS (Networked Media Open Specifications - IS-04/IS-05) - Transmitter Specification

## Overview

This document outlines the requirements for a standalone, open-source Transmitter (Generator/Mock
Device) for testing purposes.

## Implementation: the `nmos-node` container

The mock device is the `nmos-node` service of
`PODS/POD.protocols/PROTOCOL.discovery.NMOS/` —
the same `rhastie/nmos-cpp` image as the registry, with `RUN_NODE=TRUE`, which is the one switch
that selects `nmos-cpp-node` over `nmos-cpp-registry` inside it. Its settings are
`conf/node.json`: the Node
API on 3212, IS-05 Connection and IS-08 Channel Mapping on 3215, IS-07 Events on 3216 and its
WebSocket on 3217.

**It does not discover the registry, it is told where it is.** `registry_address` names the
`nmos-registry` service directly. Both containers run an mDNSResponder, but multicast across a
docker bridge is not something to rest a fixture on, and a node that registered because it was
pointed at the registry proves the same IS-04 registration the mDNS path would.

## Requirements

A successful NMOS Transmitter (Node) must expose an HTTP API (IS-04), advertise to a Registry via
mDNS/HTTP, and expose connection management endpoints (IS-05) for senders/receivers. The mock device
registers its simulated video, audio and ancillary senders and receivers with the test registry so
that a controller can manipulate them.

**This fixture is three transports, not one**, and the difference decides which receiver a test may
use. Of the 55 receivers it registers, 20 are `urn:x-nmos:transport:rtp`, 20 are
`urn:x-nmos:transport:websocket` and 15 are `urn:x-nmos:transport:mxl`. Only the RTP ones take an
SDP — `nmos-cpp` carries the string *"MXL does not use a transport_file"* — so step 4 of
`testSchema.md` selects on transport **and** format before it stages anything.

## What holds this document to the tree

`python3 SRC/nmos_rig.py`, run by hand. Steps 2, 4 and 5 of `testSchema.md` are the
assertions that this node exists, registered, accepted a route, and adopted it.
