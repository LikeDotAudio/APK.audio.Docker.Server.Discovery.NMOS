# APK:DOCKERS/Server:Discovery:NMOS — the three images of the NMOS bench.
#
# Three targets, three unrelated bases, one recipe:
#
#   nmos-cpp      the registry AND the mock node — one image, RUN_NODE picks
#   nmos-testing  the AMWA conformance suite, with this bench's overrides
#   sandbox       nginx holding the dashboard page
#
# EVERY LAYER HERE EXISTS TO AVOID A BIND MOUNT, AND THAT IS NOT A STYLE
# CHOICE. `APK:DOCKERS/README.md` rule 2 says a bind whose source crosses a
# colon must use the long `type: bind` form. On Docker 29.1.3 that is no longer
# enough: `docker compose` still serialises the long form back to the short
# `source:target:mode` string on its way to the daemon, and the daemon refuses
#
#   invalid volume specification:
#     '…/Server:Discovery:NMOS/conf/registry.json:/home/registry.json:ro'
#
# — the same class of failure the README already records for `docker -v`. The
# sibling MQTT stack carries the identical mount and fails identically on this
# engine; it is not this stack's to fix. A build context, unlike a mount
# source, is a CLIENT-side path that never reaches the daemon as a
# colon-separated field, so a path with two colons in it is packed and uploaded
# without complaint. Verified, not assumed.
#
# THE CONTEXT IS THIS FOLDER, NOT THE REPO ROOT. The three sibling images build
# the repo root because the sources they compile live there. Everything these
# three need is beside this file, so `context: .` keeps the upload at a few
# kilobytes and means no `.dockerignore` is involved at all.
#
# CONSEQUENCE, AND IT IS THE THING TO REMEMBER: the configuration is IN the
# image. Editing conf/registry.json and running `up -d` gets you the old
# settings. `up -d --build` is the documented verb for this stack, and
# docker-compose.yml says so at the top.
#
# EVERY `COPY` IS THE JSON ARRAY FORM. The shell form splits on whitespace and
# this folder's name contains a space, so the plain form silently reads
# `registrry/conf/…` as two arguments and fails naming a path nobody wrote.

# ---------------------------------------------------------------------------
# 1. The registry and the mock node. ONE image; the entrypoint's RUN_NODE test
#    chooses between /home/nmos-cpp-registry and /home/nmos-cpp-node, and
#    docker-compose.yml sets it per service.
# ---------------------------------------------------------------------------
FROM rhastie/nmos-cpp@sha256:c54c8ded3b61740dbd579c03892b0229842250417aa397d87a92e2b91ba645b8 AS nmos-cpp

# These three land ON TOP of files the image already ships, and all three of
# the originals are wrong for this bench: the baked registry.json and node.json
# move the APIs to 8010/8011/11000, and the baked container-config starts a
# mosquitto and POSTs admin credentials at a Mellanox switch. Each of the three
# files beside this one carries the specific reason in its own head.
COPY ["conf/registry.json",   "/home/registry.json"]
COPY ["conf/node.json",       "/home/node.json"]
COPY ["conf/container-config", "/home/container-config"]

# ENTRYPOINT and WORKDIR are inherited deliberately — /home/entrypoint.sh is
# what starts mDNSResponder before either binary, and restating it here would
# be a second copy of a decision the upstream image owns.

# ---------------------------------------------------------------------------
# 2. The AMWA NMOS Testing Tool.
# ---------------------------------------------------------------------------
FROM amwa/nmos-testing@sha256:99a411dcca66c64306ea1b14739f1ec8ae0bf68e546aed17c3b304cfaed11ef9 AS nmos-testing

# Config.py ends with `from . import UserConfig` inside a try/except
# ImportError, so a file the image does not otherwise have IS the whole
# override mechanism — there is no patch to rebase and no fork to maintain.
# What that import does NOT do is read names out of the module, which is the
# separate trap conf/UserConfig.py's own header records at length.
#
# THE `rm` IS LOAD-BEARING AND MUST NOT BE TIDIED AWAY. The image ships
# nmostesting/UserConfig.py as a SYMLINK to /config/UserConfig.py, and it also
# declares `VOLUME /config`. Copy onto that symlink and the file lands inside a
# declared volume, where docker turns it into an ANONYMOUS VOLUME at run time
# and compose then PRESERVES that volume across `up --build` and even
# `--force-recreate`. The result is a container serving the FIRST version of
# this file that was ever built, out of a rebuilt image whose layer holds the
# right one — three different md5s for one path, and every symptom identical
# to an override that simply does not work.
#
# Deleting the link first puts the file in the package directory, which is an
# ordinary image layer that no volume shadows. Measured on Docker 29.1.3.
RUN rm -f /home/nmos-testing/nmostesting/UserConfig.py
COPY ["conf/UserConfig.py", "/home/nmos-testing/nmostesting/UserConfig.py"]

# ---------------------------------------------------------------------------
# 3. The sandbox dashboard.
# ---------------------------------------------------------------------------
FROM nginx:alpine AS sandbox

COPY ["sandbox/", "/usr/share/nginx/html/"]

# ---------------------------------------------------------------------------
# 4. The bridge — the one APK.audio component in this stack.
#
# TWO STAGES, because a Rust toolchain is 1.3 GB and the thing it produces is
# one static-ish binary. The runtime carries the binary, `config.ini`, and curl
# for the healthcheck, and nothing else.
#
# NOT PINNED BY DIGEST, unlike the two images above, and the difference is
# deliberate rather than an oversight. A digest is pinned there because those
# images ARE the measurement — `latest` on a conformance suite means the gate's
# meaning changes without a commit. A compiler is not a measurement; it is a
# tool, and a version tag is the right grain for one. The crate versions, which
# ARE the thing being built, are pinned in `bridge/Cargo.toml`.
#
# `--locked` IS USED, AND THE LOCK IS COMMITTED. This is a binary, not a
# library: what ships is the resolved dependency graph, so the graph is a
# tracked file and the build refuses to move it. Without the flag, a `cargo
# build` inside an image reachable from the network can quietly resolve a
# different patch version than the one this bench tested, and the image and the
# checkout stop being the same program. The sibling workspace next door commits
# its lock for the same reason.
# ---------------------------------------------------------------------------
FROM rust:1.94-slim-bookworm AS bridge-build
WORKDIR /build
# The manifest and the lock first. They are what change least, so a source edit
# re-uses the dependency layer instead of resolving the tree again.
COPY ["bridge/Cargo.toml", "/build/Cargo.toml"]
COPY ["bridge/Cargo.lock", "/build/Cargo.lock"]
COPY ["bridge/src", "/build/src"]
RUN cargo build --release --locked

FROM debian:bookworm-slim AS bridge
RUN apt-get update \
 && apt-get install -y --no-install-recommends curl ca-certificates \
 && rm -rf /var/lib/apt/lists/*
COPY --from=bridge-build /build/target/release/nmos-bridge /usr/local/bin/nmos-bridge
# WORKDIR is where `Config::load` starts walking up from, so the ini has to be
# in it or beside it. See `find_ini` in src/config.rs for why it walks at all.
WORKDIR /app
COPY ["bridge/config.ini", "/app/config.ini"]
ENTRYPOINT ["/usr/local/bin/nmos-bridge"]
