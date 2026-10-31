# 🛣 Improvements — PROTOCOL.discovery.NMOS (from the 2026-10-30 architecture audit)

What this repo should change to meet the standard, most valuable first. Source: [🔍Audits/ARCHITECTURE-AUDIT.md](../%F0%9F%94%8DAudits/ARCHITECTURE-AUDIT.md).
← [Roadmap](INDEX.md)

| # | Improvement | Category | Effort (S/M/L) | Evidence |
|---|---|---|---|---|
| 1 | Move `Dockerfile.facade`, the `nmos-facade` service and `is0404.py` + baseline into PLUGIN.NMOS_CONTROL (or have it publish an image this compose pulls by tag); this repo then only references an image. **Waiting on PLUGIN.NMOS_CONTROL (handoff filed).** | Coupling & Cohesion | M | `Docker/Dockerfile.facade:39-46`, `docker-compose.yml` `nmos-facade` |

Delivered items: see [🌍Publishing/DELIVERY.md](../%F0%9F%8C%8DPublishing/DELIVERY.md).
