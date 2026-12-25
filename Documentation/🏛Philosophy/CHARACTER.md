# Character: PROTOCOL.discovery.NMOS

This bridge wants the registry to be true. It registers only what it saw, answers for what it advertises and says why a thing did not happen.

## What it cares about

- **No lie in the registry.** A node that registers an address must answer on it. (`SRC/bridge/src/nodeapi.rs`)
- **Stable identity.** "A controller then shows six oscilloscopes because the bridge was restarted six times." (`SRC/bridge/src/ids.rs`)
- **A reason for each refusal.** Each route document has `why_not`.
- **Suggest, never route.** The stream plan is "read as IS-05 connections to SUGGEST — never to make." (`SRC/bridge/src/streamplan.rs`)

## Voice

Module headers that start with what the module owns, then the history that forced it:

- "A node is a lease, not a record" (`SRC/bridge/src/registry.rs`)
- "A declared key is not inert here either — it is a public claim." (`SRC/bridge/config.ini`)
- "NO CREDENTIALS, EVER." (`SRC/bridge/config.ini`, because a config file is published retained)

## Scars

- On 2026-10-31 the registry held 11,844 devices. 11,722 were echoes of the bridge itself. `mirror_protocols` stops the loop.
- The registry and the mock node both wanted port 3212. The settings files now pin each port.
- The MQTT library drops large packets without an error. The bridge takes packets up to 1 MiB.
- The owner's rule of 2026-11-04: what NetBox holds should be NMOS registered.
