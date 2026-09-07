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
