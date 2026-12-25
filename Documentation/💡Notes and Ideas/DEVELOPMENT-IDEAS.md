# Development ideas: PROTOCOL.discovery.NMOS

Directions that the code and history show. Roadmap items live only in the APK.audio root `roadmap.htm`.

- **Every GET is an event.** Instrument readings become IS-07 sources when they first answer.
- **The plan and the registry meet.** The BIM stream plan is offered as suggestions (ROAD-3582).
- **Contracts by tag.** The bridge pins the SDK tag, so a change arrives only with a new tag (ROAD-3535).
- **The drawn bench as a node.** `nmos-simulation` registers the model, tagged as simulated.
- **A router as a node.** `nmos-router` plans the HP 3235 ports and waits for proof before it registers.
- **Echo protection.** Devices that already are NMOS records are not registered again (ROAD-3471).
