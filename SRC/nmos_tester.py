#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""One question, asked over HTTP: is there an NMOS registry there, and what is in it?

    python3 'APK:DOCKERS/Server:Discovery:NMOS/SRC/nmos_tester.py'
    python3 '…/nmos_tester.py' --registry http://10.0.0.9:3211 --path /x-nmos/query/v1.3/nodes

Moved here from `APK:Documentation/230_📐📡🤝 Standards and Protocols/Protocols/nmos/`
with the four runner scripts it sat beside, and rewritten on the way. The old
version read its address out of `_proto_util.config("nmos")`, which resolves
`APK_BareMetal/backend/ComProtocols/apkaudio-nmos/config.ini` relative to the
documentation hub — a path that has not existed since the crate was renamed
`Protocol-nmos` and moved under `APK:DOCKERS/`. `configparser` reads a missing
file without complaining, so every run of it silently fell back to
127.0.0.1:8080 and reported a connection refused against an address nobody had
chosen. Naming the default here, next to the compose file that publishes it, is
the fix.

THIS IS THE PROBE, NOT THE RIG. It answers "is anything listening and does it
speak Query API". `nmos_rig.py` beside it is the five-step conformance flow
testSchema.md specifies, and it is what `check.sh nmos` runs. Reach for this
one when the rig failed and you want to see the registry's own words.
"""

import argparse
import json
import sys
import urllib.error
import urllib.request

# The Query API as docker-compose.yml publishes it. Spelled here and in
# nmos_rig.py and nowhere else; conf/registry.json is what decides it.
DEFAULT_REGISTRY = "http://127.0.0.1:3211"


def main():
    ap = argparse.ArgumentParser(prog="nmos_tester")
    ap.add_argument("--registry", default=DEFAULT_REGISTRY,
                    help=f"base URL of the registry (default {DEFAULT_REGISTRY})")
    ap.add_argument("--path", default="/x-nmos/query/v1.3/",
                    help="the resource to read (default: the Query API root)")
    ap.add_argument("--timeout", type=float, default=5.0)
    args = ap.parse_args()

    url = args.registry.rstrip("/") + args.path
    print(f"🌐 [NMOS] GET {url}")
    try:
        with urllib.request.urlopen(url, timeout=args.timeout) as r:
            status, reason, raw = r.status, r.reason, r.read()
    except urllib.error.HTTPError as e:
        status, reason, raw = e.code, e.reason, e.read()
    except (urllib.error.URLError, TimeoutError, OSError) as e:
        # A refused connection is the ordinary answer when the stack is down,
        # and the useful half of the message is what to type next.
        print(f"❌ [NMOS] {e}")
        print("   docker compose -f 'APK:DOCKERS/Server:Discovery:NMOS"
              "/docker-compose.yml' up -d --build")
        return 1

    print(f"  ⮜ {status} {reason}")
    try:
        # Pretty-printed, and TRUNCATED BY ELEMENT rather than by character:
        # cutting a JSON array at 1500 bytes — which is what this used to do —
        # prints a fragment that no longer parses, so the one thing a person
        # wants to do with the output is the one thing they cannot.
        body = json.loads(raw)
        if isinstance(body, list) and len(body) > 5:
            print(json.dumps(body[:5], indent=2))
            print(f"  … and {len(body) - 5} more "
                  f"(the Query API pages at 100; see nmos_rig.query())")
        else:
            print(json.dumps(body, indent=2))
    except json.JSONDecodeError:
        print(raw.decode("utf-8", "replace")[:1500])

    return 0 if 200 <= status < 300 else 2


if __name__ == "__main__":
    sys.exit(main())
