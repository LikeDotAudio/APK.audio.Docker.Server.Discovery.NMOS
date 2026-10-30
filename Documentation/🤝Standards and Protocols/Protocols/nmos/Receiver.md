# NMOS (Networked Media Open Specifications - IS-04/IS-05) - Receiver Specification

## Overview

This document outlines the requirements for a standalone, open-source Receiver (Controller/Registry)
for testing purposes.

## Implementation: the `nmos-registry` container

The test registry is the `nmos-registry` service of
`PODS/POD.protocols/PROTOCOL.discovery.NMOS/` —
Sony's `nmos-cpp-registry`, taken as the published `rhastie/nmos-cpp` image and pinned by digest
rather than built from source. It provides the IS-04 Registration API on 3210, the Query API on 3211
and its WebSocket on 3213, and the IS-09 System API on 10641. Its settings are
`conf/registry.json`.

**Why the image and not the source.** PLAN-315.01 weighed three ways for `nmos-cpp` to arrive —
vendor it, fetch and build it, or take the container — and chose the container. Building it needs
CMake, a C++ toolchain and `dns_sd.h` on every bench that runs the lane; the image needs none of
them, and a digest is a stronger statement of *which* registry was tested against than a git tag
would be.

## Requirements

A successful NMOS Receiver (Controller/Registry) must discover nodes, index resources (devices,
senders, receivers, flows), and issue PATCH requests for connection management (IS-05). The test
registry is the central hub where the mock device registers, so that a controller can predictably
query and interact with an active, isolated NMOS inventory.

**Reading it back is not one request.** The Query API paginates at ten by default and caps
`paging.limit` at one hundred, and it says so only in the `X-Paging-Limit` and `Link` response
headers — a full page and a complete answer have identical bodies. The mock node contributes 55
receivers; a single unpaged `GET /receivers` returns ten of them and looks finished.
`nmos_rig.query()` follows `rel="next"` for this reason.

## What holds this document to the tree

`python3 SRC/nmos_rig.py`, run by hand. Steps 1 and 3 of `testSchema.md` are the
assertions that this registry exists, answers, and is holding what registered with it.
