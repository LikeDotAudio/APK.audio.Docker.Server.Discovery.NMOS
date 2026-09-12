# APK:DOCKERS/Server:Discovery:NMOS — the three images of the NMOS bench.
#   nmos-cpp      the registry AND the mock node — one image, RUN_NODE picks
#   nmos-testing  the AMWA conformance suite, with this bench overrides
#   sandbox       nginx holding the dashboard page
# ⚠️ EVERY LAYER HERE EXISTS TO AVOID A BIND MOUNT, and not by style: on Docker
#    29.1.3 compose serialises even the long `type: bind` form back to
#    source:target:mode, and the daemon refuses any source crossing a colon
#    ("invalid volume specification"). A build context, unlike a mount source,
#    is a CLIENT-side path that never reaches the daemon as a colon-separated
#    field, so a path with two colons is packed and uploaded without complaint.
# THE CONTEXT IS THIS FOLDER, NOT THE REPO ROOT: everything these three need is
# beside this file, so `context: .` keeps the upload at a few kilobytes and no
# .dockerignore is involved.
# CONSEQUENCE, AND THE THING TO REMEMBER: the configuration is IN the image.
# Editing conf/registry.json and running `up -d` gets you the old settings —
# `up -d --build` is the documented verb for this stack.
# EVERY COPY IS THE JSON ARRAY FORM: the shell form splits on whitespace and
# this folder name contains a space.

# ---------------------------------------------------------------------------
# 1. The registry and the mock node. ONE image; the entrypoint RUN_NODE test
#    chooses the binary, and docker-compose.yml sets it per service.
# ---------------------------------------------------------------------------
FROM rhastie/nmos-cpp@sha256:c54c8ded3b61740dbd579c03892b0229842250417aa397d87a92e2b91ba645b8 AS nmos-cpp

# These three land ON TOP of files the image ships, and all three originals are
# wrong for this bench: the baked registry.json and node.json move the APIs to
# 8010/8011/11000, and the baked container-config starts a mosquitto and POSTs
# admin credentials at a Mellanox switch.
COPY ["conf/registry.json",   "/home/registry.json"]
COPY ["conf/node.json",       "/home/node.json"]
COPY ["conf/container-config", "/home/container-config"]

# ENTRYPOINT and WORKDIR are inherited deliberately — /home/entrypoint.sh is
# what starts mDNSResponder before either binary.

# ---------------------------------------------------------------------------
# 2. The AMWA NMOS Testing Tool.
# ---------------------------------------------------------------------------
FROM amwa/nmos-testing@sha256:99a411dcca66c64306ea1b14739f1ec8ae0bf68e546aed17c3b304cfaed11ef9 AS nmos-testing

# Config.py ends with `from . import UserConfig` inside a try/except
# ImportError, so a file the image does not otherwise have IS the whole override
# mechanism — no patch to rebase and no fork to maintain.
# ⚠️ THE `rm` IS LOAD-BEARING AND MUST NOT BE TIDIED AWAY. The image ships
#    nmostesting/UserConfig.py as a SYMLINK to /config/UserConfig.py and also
#    declares `VOLUME /config`. Copy onto that symlink and the file lands inside
#    a declared volume, where docker turns it into an ANONYMOUS VOLUME at run
#    time and compose PRESERVES it across `up --build` and even
#    --force-recreate: the container then serves the FIRST version ever built
#    out of a rebuilt image whose layer holds the right one — three md5s for one
#    path, and every symptom identical to an override that does not work.
#    Deleting the link first puts the file in the package directory, an ordinary
#    image layer no volume shadows.
RUN rm -f /home/nmos-testing/nmostesting/UserConfig.py
COPY ["conf/UserConfig.py", "/home/nmos-testing/nmostesting/UserConfig.py"]

# ---------------------------------------------------------------------------
# 3. The sandbox dashboard.
# ---------------------------------------------------------------------------
FROM nginx:alpine AS sandbox

COPY ["sandbox/", "/usr/share/nginx/html/"]

# ---------------------------------------------------------------------------
# 4. The bridge — the one APK.audio component in this stack.
# TWO STAGES, because a Rust toolchain is 1.3 GB and what it produces is one
# binary. The runtime carries the binary, config.ini and curl for the
# healthcheck.
# NOT PINNED BY DIGEST, unlike the two images above, and deliberately: a digest
# is pinned there because those images ARE the measurement, and `latest` on a
# conformance suite means the gate meaning changes without a commit. A compiler
# is a tool, and a version tag is the right grain for one. The crate versions,
# which ARE the thing being built, are pinned in bridge/Cargo.toml.
# `--locked` IS USED AND THE LOCK IS COMMITTED: this is a binary, so what ships
# is the resolved dependency graph. Without the flag a build reachable from the
# network can quietly resolve a different patch version, and the image and the
# checkout stop being the same program.
# ---------------------------------------------------------------------------
FROM rust:1.94-slim-bookworm AS bridge-build
WORKDIR /build
# The manifest and the lock first: they change least, so a source edit re-uses
# the dependency layer instead of resolving the tree again.
COPY ["bridge/Cargo.toml", "/build/Cargo.toml"]
COPY ["bridge/Cargo.lock", "/build/Cargo.lock"]
COPY ["bridge/src", "/build/src"]
RUN cargo build --release --locked

FROM debian:bookworm-slim AS bridge
RUN apt-get update \
 && apt-get install -y --no-install-recommends curl ca-certificates \
 && rm -rf /var/lib/apt/lists/*
COPY --from=bridge-build /build/target/release/nmos-bridge /usr/local/bin/nmos-bridge
# WORKDIR is where Config::load starts walking up from, so the ini has to be in
# it or beside it. See find_ini in src/config.rs for why it walks at all.
WORKDIR /app
COPY ["bridge/config.ini", "/app/config.ini"]
ENTRYPOINT ["/usr/local/bin/nmos-bridge"]
