"""Take SIGTERM at the first line of the process, before any import that takes time.

Each AI worker service runs as the body of a systemd unit with
`PrivatePIDs=yes`, which makes the interpreter PID 1 of its own PID namespace.
The kernel drops a signal sent to such an init unless the process has a handler
for it, and Python has none for SIGTERM: uvicorn installs its own only once it
serves, after the imports of torch and the models' libraries (seconds) and the
app's creation. A `systemctl stop` that came in that time was dropped, and the
unit ended in SIGKILL after its 90 s limit
(early-sigterm-and-probe-warn-2026-11-15.md).

This module installs a handler on import, so `import early_stop` is the first
line of `main.py`; the handler ends the process cleanly. uvicorn's own
handlers replace it when the server runs (and give the signal back to it when
the server ends, so a stop during the serving is uvicorn's, as before).
"""

import signal
import sys


def _end(signum, frame) -> None:
    # SystemExit, not os._exit: what is open is closed, and `finally` runs.
    raise SystemExit(0)


def install() -> None:
    if sys.platform == "win32":
        return
    signal.signal(signal.SIGTERM, _end)


install()
