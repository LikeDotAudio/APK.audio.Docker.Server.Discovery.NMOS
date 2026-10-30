#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Full text in LICENSE at the root.
"""One question over HTTP: is there an NMOS registry there, and what is in it?

    python3 'PODS/POD.protocols/PROTOCOL.discovery.NMOS/SRC/nmos_tester.py'
    python3 '…/nmos_tester.py' --registry http://10.0.0.9:3211 --path /x-nmos/query/v1.3/nodes

THIS IS THE PROBE, NOT THE RIG: it answers "is anything listening and does it
speak Query API". nmos_rig.py beside it is the five-step conformance flow (run it by
hand; no root check.sh lane calls it any more). Reach for this one when the rig failed and you want the
registry own words.
The default is named here rather than read out of a config: the old version
resolved a config.ini path that had not existed since the crate was renamed, and
configparser reads a missing file without complaining — so every run fell back
to 127.0.0.1:8080 and reported a refusal against an address nobody chose.
"""

import argparse
import json
import sys
import urllib.error
import urllib.request
from pathlib import Path

# The stack's compose file, from this file's place (SRC/ and Docker/ are siblings).
COMPOSE = Path(__file__).resolve().parent.parent / "Docker" / "docker-compose.yml"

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
        print(f"   docker compose -f '{COMPOSE}' up -d --build")
        return 1

    print(f"  ⮜ {status} {reason}")
    try:
        # Pretty-printed, and TRUNCATED BY ELEMENT rather than by character:
        # cutting a JSON array at 1500 bytes prints a fragment that no longer
        # parses, so the one thing a person wants to do with the output is the
        # one thing they cannot.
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
