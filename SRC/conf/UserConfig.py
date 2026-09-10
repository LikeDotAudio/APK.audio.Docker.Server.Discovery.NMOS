# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Bench overrides for the AMWA NMOS Testing Tool.

The Dockerfile beside this file COPYs it to
`/home/nmos-testing/nmostesting/UserConfig.py`, which the image ships as a
SYMLINK to `/config/UserConfig.py` -- so the copy lands in `/config/` and the
tool's own import path picks it up. That symlink is the image's documented
configuration hook; do not replace it with a file.

EVERY LINE HERE MUTATES `CONFIG`, AND A BARE ASSIGNMENT DOES NOTHING.
`Config.py` ends with `from . import UserConfig` inside a try/except -- it
IMPORTS this module, it does not read names out of it. A file that says

    ENABLE_DNS_SD = False

at module level therefore binds a name nothing looks at: the tool starts, the
override is silently ignored, and `Config.ENABLE_DNS_SD` is still True. That
was measured, not guessed -- the first version of this file was written that
way and `nmostesting.Config` reported every upstream default back. The form
below is the one `UserConfig.example.py` in the image demonstrates.

WHAT THIS FILE IS ALLOWED TO BE. Timeouts, hosts and ports only. It must never
turn a mandatory test off: the tool's verdict is the point of running it, and a
suppression written here is a green lane that means nothing. PLAN-316.01 says
the same thing about gating on optional results.
"""

from . import Config as CONFIG

# DNS-SD IS OFF, AND THIS IS NOT A CONVENIENCE. The tool's default is to browse
# mDNS for the registry. Both this stack's nmos-cpp containers run an
# mDNSResponder, but they answer on a docker bridge, and the tool would find
# the mock registry it starts for its own Node tests as readily as ours -- a
# suite that grades a registry it also created grades itself. Naming the Query
# API explicitly is what makes the target unambiguous.
#
# WHICH SUITES THAT ARGUMENT IS ABOUT, WHICH IS NOT ALL OF THEM. It is about
# the REGISTRY-FACING suites -- IS-04-01 and its siblings, where the subject is
# `nmos-registry` and a mock the tool started itself is a wrong answer. For
# `IS-04-04`, the Controller suite, the subject is a CONTROLLER and the registry
# the tool creates IS the thing it is supposed to be found: `test_01`
# (*"Ensure NCuT uses unicast DNS-SD to find registry"*) stands up its own DNS
# server on PORT_BASE + 100 and passes when the controller queries it. So the
# argument above does not carry there -- and this one line settles both, which
# is why `test_01` reads `Test Disabled` and `is0404.baseline.json` records it
# as such.
#
# SEPARATING THEM IS NOT SOMETHING THIS FILE CAN DO. `Config.py` does
# `from . import UserConfig` once, into one process-wide `CONFIG`, and
# `is0404.py` drives the suite through that same container's `POST /api` -- so
# there is no per-suite hook here to hang an override on. It needs a second
# testing container with its own `UserConfig`, and that is a compose change with
# a live run behind it. PLAN-975.01 step 1, still open, and recorded here rather
# than left as the absence of a comment.
#
# The other two thirds of that plan have landed and are NOT waiting on this:
# `Protocol/Protocol-nmos/src/unicast.rs` is the PTR/SRV/TXT walk against a
# named resolver, with its own tests, and its header records both the decision
# about which crate owns it and the precedence rule -- an explicitly supplied
# Query API URL always wins, discovery is a fallback and never an override.
CONFIG.ENABLE_DNS_SD = False

# Service name, not 127.0.0.1: this runs INSIDE the compose network, where the
# loopback is the testing container itself. The published 127.0.0.1:3211 on the
# host is for a person and for nmos_rig.py, not for this.
CONFIG.QUERY_API_HOST = "nmos-registry"
CONFIG.QUERY_API_PORT = 3211

# The GUI and the mock services (5000..5006), the six WebSocket servers
# (6000..6005) and the Testing Facade. Restated rather than inherited because
# docker-compose.yml publishes exactly these numbers, and a default that moved
# upstream would silently publish the wrong ones.
CONFIG.PORT_BASE = 5000
CONFIG.WEBSOCKET_PORT_BASE = 6000
CONFIG.TESTING_FACADE_PORT = 5001

# One second is the upstream default and it is measured against a device on the
# same switch. A cold nmos-cpp container answering its first Query API request
# has taken longer than that on this bench, and the failure reads as a
# non-conformance rather than as a timeout.
CONFIG.HTTP_TIMEOUT = 5
