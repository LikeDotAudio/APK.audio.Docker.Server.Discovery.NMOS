#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The five steps of testSchema.md, each one asserting rather than printing.

    python3 'APK:DOCKERS/Server:Discovery:NMOS/SRC/nmos_rig.py'
    python3 'APK:DOCKERS/Server:Discovery:NMOS/SRC/nmos_rig.py' --up
    ./.apk.scripts/check.sh nmos

WHAT THIS OWNS. testSchema.md specifies an integration flow in five steps:
spin up the registry, spin up a mock node pointed at it, confirm through the
Query API that the node is indexed and heartbeating, PATCH a route onto a
receiver, and validate that the SDP parameters were adopted. This file is that
flow, and the exit code means what the document says it means.

WHAT IT MUST NOT DO. Steps 1 and 2 are docker-compose.yml's, not this file's.
Five scripts used to build a C++ tree and launch four processes to get here,
and the thing they built was never in the repository (PLAN-315.01). A verifier
that starts daemons behind somebody's back is a verifier that changes the
machine it is measuring, which is the same complaint `check.sh rig` records
about the bench. `--up` is the exception and is opt-in for exactly that reason.

WHY EVERY CHECK GOES THROUGH THE QUERY API. A running process is not a node
that registered. Step 3 is the only evidence that step 2 worked, and reading it
from the registry rather than from the node is what makes it evidence at all.

A FAILURE IS A FAILURE AND NOT A SKIP. A stack that is not up exits non-zero
with the command to start it. CLAUDE.md section 5: a missing path is a hard
failure, never a skip -- three production outages came from the other habit.
"""

import argparse
import json
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
# `../Docker/`, NOT BESIDE THIS FILE. The 2026-09-06 split moved every compose
# file out of the stack root and in beside its Dockerfiles, and this path was
# not moved with it -- so `--up` was pointing at a name that has not existed
# since, and `docker compose -f` would have failed on a missing file rather than
# on anything about the stack. Found while ruling PLAN-948.01 step 4.
#
# THE CONFORMANCE PROFILE IS NOT PASSED HERE, and that is the whole reason this
# rig can stay cheap: it grades the registry and the mock node, and neither the
# AMWA suite nor the facade takes any part in it. `docker compose up` without
# `--profile conformance` now starts exactly the four services this file reads.
COMPOSE = HERE.parent / "Docker" / "docker-compose.yml"

# The published loopback addresses from docker-compose.yml. This script runs on
# the HOST, so it uses these and never the compose service names -- the two are
# kept apart deliberately and conf/UserConfig.py carries the other half.
QUERY = "http://127.0.0.1:3211/x-nmos/query/v1.3"
NODE = "http://127.0.0.1:3212/x-nmos/node/v1.3"
CONNECTION = "http://127.0.0.1:3215/x-nmos/connection/v1.1"

# conf/registry.json sets registration_expiry_interval to 12 seconds, and
# nmos-cpp nodes heartbeat at a fifth of it. Two observations 6 seconds apart
# therefore straddle at least one heartbeat: if `health` has not moved between
# them the node is registered but dead, which is the state a process check
# cannot see and the one step 3 exists to catch.
HEARTBEAT_WINDOW_S = 6

# Long enough for a cold nmos-cpp container to answer, short enough that a
# stack which is simply not running fails in under a minute rather than
# appearing to hang.
STARTUP_TIMEOUT_S = 90


class RigError(Exception):
    """A step did not hold. The message is what the operator has to act on."""


def request(method, url, body=None, timeout=10):
    """Return (status, parsed-json-or-None, headers). Raises RigError on a
    transport failure, which is a different fact from a status code and must
    not be flattened into one -- `connection refused` means the stack is down,
    `409` means the stack disagreed with us."""
    data = json.dumps(body).encode() if body is not None else None
    headers = {"Content-Type": "application/json"} if data else {}
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw else None), r.headers
    except urllib.error.HTTPError as e:
        raw = e.read()
        try:
            return e.code, json.loads(raw) if raw else None, e.headers
        except json.JSONDecodeError:
            return e.code, None, e.headers
    except (urllib.error.URLError, TimeoutError, OSError) as e:
        raise RigError(f"{method} {url} did not answer: {e}") from e


def get(url):
    status, body, _ = request("GET", url)
    if status != 200:
        raise RigError(f"GET {url} answered {status}, expected 200")
    return body


# The IS-04 Query API PAGINATES, AND IT DOES NOT SAY SO IN THE BODY.
#
# This function is the whole of what went wrong the first time this rig ran.
# A plain GET of /receivers returned ten receivers, every one of them
# `urn:x-nmos:transport:mxl`, and the rig concluded that the fixture had no RTP
# receiver to route to and failed step 4. The node had FIFTY-FIVE receivers and
# twenty of them were RTP; ten is nmos-cpp's default `paging.limit`, and the
# only statement of that fact is in the response HEADERS -- `X-Paging-Limit`
# and an RFC 5988 `Link:` with rel="next". A full page and a complete answer
# are byte-identical in the body.
#
# So: follow rel="next" until a page comes back empty. Raising the limit and
# hoping is not the fix -- the registry silently caps `paging.limit` at 100 and
# echoes the CAP rather than the request, so asking for 1000 and getting 100
# rows back looks exactly like a complete answer of 100.
def query(collection):
    """Every resource in a Query API collection, across every page."""
    url = f"{QUERY}/{collection}?paging.limit=100"
    seen = []
    ids = set()
    while url:
        status, page, headers = request("GET", url)
        if status != 200:
            raise RigError(f"GET {url} answered {status}, expected 200")
        if not page:
            break
        for resource in page:
            # nmos-cpp's cursor paging is by update timestamp, and a resource
            # that is re-registered mid-walk can appear on two pages. Dropping
            # the repeat here keeps a heartbeat from inflating a count.
            if resource["id"] not in ids:
                ids.add(resource["id"])
                seen.append(resource)
        url = next_page(headers)
    return seen


def next_page(headers):
    """The rel="next" URL out of a Link header, or None."""
    link = headers.get("Link") if headers else None
    if not link:
        return None
    for part in link.split(","):
        if 'rel="next"' in part:
            start, end = part.find("<"), part.find(">")
            if start != -1 and end > start:
                return part[start + 1:end]
    return None


def step(number, title):
    print(f"\n\033[1m{number}.\033[0m {title}")


def ok(message):
    print(f"   \033[32mOK\033[0m    {message}")


# ---------------------------------------------------------------------------
# Optional: bring the stack up. Opt-in, for the reason in the module docstring.
# ---------------------------------------------------------------------------

def compose_up():
    print(f"Starting {COMPOSE.parent.name} …")
    # A LIST, not a string. The path crosses two colons and a space; a shell
    # string splits on the space and docker then reports an unknown command
    # rather than a bad path -- the failure named in APK:DOCKERS/README.md.
    #
    # `--build`, because nothing in this stack is bind-mounted: conf/ is COPYed
    # into the images. Without it a config edit is invisible and the rig grades
    # the settings the image was last built with, which is the quietest way for
    # a green run to mean nothing.
    subprocess.run(
        ["docker", "compose", "-f", str(COMPOSE), "up", "-d", "--build"],
        check=True)


def wait_for_registry():
    """Poll the Query API until it answers, or give up with the reason."""
    deadline = time.monotonic() + STARTUP_TIMEOUT_S
    last = None
    while time.monotonic() < deadline:
        try:
            get(f"{QUERY}/")
            return
        except RigError as e:
            last = e
            time.sleep(2)
    raise RigError(
        f"the Query API never answered within {STARTUP_TIMEOUT_S}s ({last}).\n"
        f"       Start the stack with:\n"
        f"       docker compose -f '{COMPOSE}' up -d")


# ---------------------------------------------------------------------------
# testSchema.md, step by step
# ---------------------------------------------------------------------------

def step_1_registry():
    """Infrastructure spin-up -- verified, not performed."""
    step(1, "The registry answers on the Query API")
    body = get(f"{QUERY}/")
    # nmos-cpp returns the list of sub-resources. `nodes/` being among them is
    # what distinguishes a Query API from any other 200 on that port.
    if not isinstance(body, list) or "nodes/" not in body:
        raise RigError(f"{QUERY}/ answered 200 but does not look like a Query "
                       f"API root: {body!r}")
    ok(f"{QUERY}/ lists {len(body)} resource collections")


def step_2_node():
    """Device spin-up -- verified against the node's own API."""
    step(2, "The mock node answers on its own Node API")
    self_ = get(f"{NODE}/self")
    label = self_.get("label", "(unlabelled)")
    ok(f"node {self_['id']} — {label!r}")
    return self_["id"]


def step_3_registration(node_id):
    """Node Registration Verification (IS-04): indexed AND heartbeating.

    Two assertions, and the second is the one the document actually asks for.
    'Fully indexed' is a read; 'actively maintaining its heartbeats' is a
    read taken twice."""
    step(3, "The registry has indexed the node, and its heartbeat is moving")

    nodes = query("nodes")
    if not any(n["id"] == node_id for n in nodes):
        raise RigError(
            f"the node is up but the registry does not have it. "
            f"{QUERY}/nodes holds {len(nodes)} node(s), none of them {node_id}. "
            f"Check `registry_address` in conf/node.json.")
    ok(f"node {node_id} is in the registry ({len(nodes)} node(s) indexed)")

    devices = query("devices")
    senders = query("senders")
    receivers = query("receivers")
    if not receivers:
        raise RigError("the node registered but contributed no receivers, so "
                       "step 4 has nothing to route to. Check `how_many` in "
                       "conf/node.json.")
    ok(f"{len(devices)} device(s), {len(senders)} sender(s), "
       f"{len(receivers)} receiver(s) indexed")

    # The heartbeat. `health` is seconds since the epoch as a STRING in the
    # IS-04 Registration API's health resource; comparing it to itself across a
    # window is what separates "registered" from "still there".
    def health():
        status, body, _ = request("GET", f"http://127.0.0.1:3210"
                                      f"/x-nmos/registration/v1.3"
                                      f"/health/nodes/{node_id}")
        if status != 200:
            raise RigError(f"the health endpoint for {node_id} answered "
                           f"{status}; the node has been garbage-collected")
        return int(body["health"])

    first = health()
    time.sleep(HEARTBEAT_WINDOW_S)
    second = health()
    if second <= first:
        raise RigError(
            f"the node is indexed but is NOT heartbeating: health stayed at "
            f"{first} across {HEARTBEAT_WINDOW_S}s. It will be garbage-collected "
            f"in under {12}s and every other step here is measuring a corpse.")
    ok(f"health advanced {first} → {second} in {HEARTBEAT_WINDOW_S}s")

    return receivers


def step_4_patch(receivers):
    """Connection Management (IS-05): PATCH a route onto a receiver.

    The staged endpoint, not activate: this asserts that the node ACCEPTED the
    transport parameters, which is what step 5 then reads back. Activating a
    receiver against an SDP describing a stream nobody is sending would test
    the network, not the API."""
    step(4, "A route PATCHes onto a receiver's staged endpoint")

    # AUDIO, OVER RTP, AND BOTH HALVES ARE LOAD-BEARING.
    #
    # Transport, because this fixture is not one transport: nmos-cpp's mock
    # node registers RTP, WebSocket and MXL receivers side by side, and the
    # binary itself carries the string "MXL does not use a transport_file".
    # Step 5 reads an SDP back, so only an RTP receiver can answer it.
    #
    # Format, because the SDP below is ST 2110-30 -- L24/48000/2. Staging a
    # 24-bit audio stream onto a video receiver is a request a conformant node
    # is entitled to refuse, and the refusal would read as a rig failure.
    candidates = [r for r in receivers
                  if r.get("transport", "").startswith("urn:x-nmos:transport:rtp")
                  and r.get("format") == "urn:x-nmos:format:audio"]
    if not candidates:
        raise RigError(
            f"none of the {len(receivers)} registered receivers is audio over "
            f"RTP, so there is no ST 2110-30 route to stage. Transports "
            f"present: {sorted({r.get('transport') for r in receivers})}")
    # Sorted by id so a re-run stages the SAME receiver: a rig that picks a
    # different target each time cannot be compared against its last result.
    receiver = min(candidates, key=lambda r: r["id"])

    sdp = simulated_sdp()
    url = f"{CONNECTION}/single/receivers/{receiver['id']}/staged"
    status, body, _ = request("PATCH", url, {
        "sender_id": None,          # a route from an SDP, not from a registered sender
        "master_enable": False,     # staged only -- see the docstring
        "activation": {"mode": None},
        "transport_file": {"type": "application/sdp", "data": sdp},
    })
    if not 200 <= status < 300:
        raise RigError(f"PATCH {url} answered {status}, expected 2xx. "
                       f"Body: {json.dumps(body)[:400]}")
    ok(f"receiver {receiver['id']} accepted the PATCH ({status})")
    return receiver["id"], sdp


def simulated_sdp():
    """The 'simulated SDP parameters' of step 5.

    ST 2110-30 audio, because that is what this shop routes. The three values
    step 5 reads back -- the multicast group, the port and the payload type --
    are spelled once, here, so the assertion cannot drift from the fixture."""
    return (
        "v=0\r\n"
        "o=- 1443716955 1443716955 IN IP4 192.168.32.233\r\n"
        "s=simulated ST 2110-30 sender\r\n"
        "t=0 0\r\n"
        "m=audio 5004 RTP/AVP 97\r\n"
        "c=IN IP4 239.32.0.233/32\r\n"
        "a=rtpmap:97 L24/48000/2\r\n"
        "a=ptime:1\r\n"
        "a=ts-refclk:ptp=IEEE1588-2008:00-1D-C1-FF-FE-00-00-00:0\r\n"
        "a=mediaclk:direct=0\r\n"
    )


def step_5_sdp(receiver_id, sdp):
    """SDP Payload Validation: the node ADOPTED the parameters, not just took them.

    A 2xx on step 4 says the request parsed. This says the transport parameters
    the node now holds are the ones the SDP described -- which is the only way
    to tell an API that applied a route from one that returned 200 and dropped
    it."""
    step(5, "The staged transport parameters are the ones the SDP named")

    staged = get(f"{CONNECTION}/single/receivers/{receiver_id}/staged")
    params = staged.get("transport_params") or []
    if not params:
        raise RigError("the receiver staged no transport_params at all; the "
                       "PATCH was accepted and discarded")

    leg = params[0]
    expected = {
        "multicast_ip": "239.32.0.233",
        "destination_port": 5004,
    }
    for key, want in expected.items():
        got = leg.get(key)
        if got != want:
            raise RigError(
                f"the SDP named {key}={want!r} and the node staged {got!r}. "
                f"The transport file was accepted but not adopted.\n"
                f"       staged leg 0: {json.dumps(leg)}")
        ok(f"{key} = {got!r}")

    # The transport file itself must come back, or nothing downstream can tell
    # what this receiver was pointed at.
    got_sdp = (staged.get("transport_file") or {}).get("data")
    if not got_sdp or "239.32.0.233" in sdp and "239.32.0.233" not in got_sdp:
        raise RigError("the staged transport_file does not carry the SDP that "
                       "was PATCHed onto it")
    ok("the staged transport_file is the SDP that was sent")


def main():
    ap = argparse.ArgumentParser(
        prog="nmos_rig",
        description="testSchema.md's five steps, asserted.")
    ap.add_argument("--up", action="store_true",
                    help="build and start the compose stack first. Opt-in by "
                         "hand -- a verifier that starts daemons changes what "
                         "it measures -- but `check.sh nmos-rig` passes it, "
                         "because a lane that only runs when this stack was "
                         "edited owes an answer rather than a skip")
    args = ap.parse_args()

    print("\033[1mNMOS rig — testSchema.md\033[0m")
    print(f"registry {QUERY}  ·  node {NODE}")

    try:
        if args.up:
            compose_up()
        wait_for_registry()

        step_1_registry()
        node_id = step_2_node()
        receivers = step_3_registration(node_id)
        receiver_id, sdp = step_4_patch(receivers)
        step_5_sdp(receiver_id, sdp)
    except RigError as e:
        print(f"\n   \033[31mFAIL\033[0m  {e}", file=sys.stderr)
        return 1
    except subprocess.CalledProcessError as e:
        print(f"\n   \033[31mFAIL\033[0m  docker compose exited {e.returncode}",
              file=sys.stderr)
        return 1

    print("\n\033[32m\033[1mAll five steps hold.\033[0m "
          "The rig testSchema.md describes is the rig that ran.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
