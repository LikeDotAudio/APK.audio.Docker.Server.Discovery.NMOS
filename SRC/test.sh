#!/usr/bin/env bash
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
# PROTOCOL.discovery.NMOS — every check this repo owns, as ONE local command
# (2026-10-30 audit; no CI workflow by house rule — checks run by hand):
#     PODS/POD.protocols/PROTOCOL.discovery.NMOS/SRC/test.sh             # all of it
#     PODS/POD.protocols/PROTOCOL.discovery.NMOS/SRC/test.sh --no-docker # 1-3 only
#   1. cargo test --locked of apkaudio-nmos-bridge (contracts by SDK tag)
#   2. the Python tools compile
#   3. docker compose config -q (this file alone)
#   4. docker build --target nmos-dev (the bridge's --locked release build inside)
# NOT HERE: the AMWA IS-04-04 ratchet (PLUGIN.NMOS_CONTROL SRC/conformance/is0404.py) needs the `conformance`
# profile up — run it by hand after `APK_NMOS_PROFILES=conformance up.sh`.
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
fail=0

echo "== 1/4 cargo test --locked (bridge)"
out="$(cd "$HERE/bridge" && cargo test --locked -q 2>&1)" || { echo "$out" | tail -20; echo "   FAILED"; fail=1; }
echo "$out" | grep -m1 "test result"

echo "== 2/4 python tools compile"
PYTHONDONTWRITEBYTECODE=1 python3 -c "import ast,sys; [ast.parse(open(f).read(), f) for f in sys.argv[1:]]" "$HERE"/*.py && echo "   ok" || fail=1

echo "== 3/4 compose config"
docker compose -f "$HERE/../Docker/docker-compose.yml" config -q && echo "   ok" || fail=1

if [ "${1:-}" = "--no-docker" ]; then
  echo "== 4 NOT RUN: --no-docker"; exit "$fail"
fi

echo "== 4/4 docker build --target nmos-dev"
docker build -q -f "$HERE/../Docker/Dockerfile" --target nmos-dev -t "${NMOS_TEST_IMAGE:-apkaudio-nmos:test}" "$HERE" >/dev/null \
  && echo "   ok" || { echo "   FAILED: docker build"; fail=1; }

[ "$fail" -eq 0 ] && echo "PROTOCOL.discovery.NMOS: every check held"
exit "$fail"
