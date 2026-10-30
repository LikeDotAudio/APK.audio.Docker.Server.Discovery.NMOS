# PODS/POD.protocols/PROTOCOL.discovery.NMOS — Consolidated NMOS Dev bench container.

# ---------------------------------------------------------------------------
# 1. Rust build stage for apkaudio-nmos-bridge
# ---------------------------------------------------------------------------
FROM rust:1.94-slim-bookworm AS bridge-build
WORKDIR /build
COPY ["bridge/Cargo.toml", "/build/Cargo.toml"]
COPY ["bridge/Cargo.lock", "/build/Cargo.lock"]
COPY ["bridge/src", "/build/src"]
RUN cargo build --release --locked

# ---------------------------------------------------------------------------
# 2. AMWA NMOS Testing Tool (conformance suite)
# ---------------------------------------------------------------------------
FROM amwa/nmos-testing@sha256:99a411dcca66c64306ea1b14739f1ec8ae0bf68e546aed17c3b304cfaed11ef9 AS nmos-testing
RUN rm -f /home/nmos-testing/nmostesting/UserConfig.py
COPY ["conf/UserConfig.py", "/home/nmos-testing/nmostesting/UserConfig.py"]

# ---------------------------------------------------------------------------
# 3. Consolidated NMOS-Dev Container (Registry + Node + Sandbox Nginx + Bridge)
# ---------------------------------------------------------------------------
FROM rhastie/nmos-cpp@sha256:c54c8ded3b61740dbd579c03892b0229842250417aa397d87a92e2b91ba645b8 AS nmos-dev

RUN apt-get update && apt-get install -y --no-install-recommends \
    nginx \
    curl \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY ["conf/registry.json",    "/home/registry.json"]
COPY ["conf/node.json",        "/home/node.json"]
# NO /home/container-config: that file configures rhastie/nmos-cpp's OWN
# entrypoint, which this image replaces with entrypoint-nmos-dev.sh. Ours starts
# no mosquitto (one broker per bench), POSTs to no switch, and keeps the labels.

# Copy sandbox HTML files to nginx document root
COPY ["sandbox/", "/var/www/html/"]

# Copy compiled nmos-bridge binary and config
COPY --from=bridge-build /build/target/release/nmos-bridge /usr/local/bin/nmos-bridge
WORKDIR /app
COPY ["bridge/config.ini", "/app/config.ini"]

# Copy entrypoint script
COPY ["entrypoint-nmos-dev.sh", "/home/entrypoint-nmos-dev.sh"]
RUN chmod +x /home/entrypoint-nmos-dev.sh

WORKDIR /home/
ENTRYPOINT ["/home/entrypoint-nmos-dev.sh"]
