#!/bin/bash
set -e

# Make local resolution of nmos-registry/nmos-node/nmos-bridge point to loopback
if ! grep -q "nmos-registry" /etc/hosts; then
    echo "127.0.0.1 nmos-registry nmos-node nmos-bridge" >> /etc/hosts
fi

echo -e "\nStart of NMOS-Dev consolidated container entrypoint..."

# 1. Start mDNSResponder service
echo -e "Starting mDNSResponder service..."
/etc/init.d/mdns start || true

# 2. Update config label & params
if [ -f "/home/registry.json" ]; then
    echo -e "Setting up registry and node configs..."
    jq --arg key "$(hostname)-registry" '. + {label: $key}' "/home/registry.json" > /home/registry.json.tmp && mv /home/registry.json.tmp /home/registry.json
    jq --arg key "$(hostname)-node" '. + {label: $key}' "/home/node.json" > /home/node.json.tmp && mv /home/node.json.tmp /home/node.json
fi

# 3. Start Nginx for Sandbox Dashboard (port 80 inside container)
echo -e "Starting Nginx (Sandbox Dashboard)..."
nginx 2>/dev/null || service nginx start 2>/dev/null || true

# 4. Start NMOS Registry Daemon (background)
echo -e "Starting NMOS Registry Application..."
/home/nmos-cpp-registry /home/registry.json &
REG_PID=$!

# Wait briefly for registry port 3211
for i in {1..30}; do
    if curl -s http://127.0.0.1:3211/x-nmos/query/v1.3/ >/dev/null 2>&1; then
        echo "NMOS Registry is ready."
        break
    fi
    sleep 0.5
done

# 5. Start NMOS Node Application (background)
echo -e "Starting NMOS Node Application..."
/home/nmos-cpp-node /home/node.json &
NODE_PID=$!

# 6. Start APK NMOS Bridge (auto-restarting background loop)
echo -e "Starting APK NMOS Bridge..."
export MQTT_HOST="${MQTT_HOST:-host.docker.internal}"
export APK_NMOS_REGISTRY_HOST="${APK_NMOS_REGISTRY_HOST:-127.0.0.1}"
# THE COMPOSE FILE'S VALUES WIN. These are defaults for a bare `docker run`;
# the entrypoint used to overwrite APK_NMOS_NODE_HOST with nmos-bridge whatever
# compose said (LOOSE-nmos-entrypoint-nmos-dev).
export APK_NMOS_NODE_BIND_HOST="${APK_NMOS_NODE_BIND_HOST:-0.0.0.0}"
export APK_NMOS_NODE_HOST="${APK_NMOS_NODE_HOST:-nmos-bridge}"

(
    while true; do
        if [ -f "/usr/local/bin/nmos-bridge" ]; then
            cd /app && /usr/local/bin/nmos-bridge || true
        else
            echo "Warning: /usr/local/bin/nmos-bridge binary not found."
        fi
        sleep 2
    done
) &

# 7. Stay up exactly as long as the registry and the mock node do.
# This used to end in `exec tail -f /dev/null`, so a dead registry or mock node
# left the container "running" (and, for the node, healthy). Now the container
# exits with the dead process's status and `restart: unless-stopped` brings the
# bench back whole. The bridge is ours and restarts itself in the loop above.
# (LOOSE-nmos-entrypoint-nmos-dev)
while kill -0 "$REG_PID" 2>/dev/null && kill -0 "$NODE_PID" 2>/dev/null; do
    sleep 5
done
status=0
if ! kill -0 "$REG_PID" 2>/dev/null; then
    wait "$REG_PID" || status=$?
    echo "NMOS Registry exited (status $status); stopping the container." >&2
else
    wait "$NODE_PID" || status=$?
    echo "NMOS Node exited (status $status); stopping the container." >&2
fi
exit $(( status == 0 ? 1 : status ))
