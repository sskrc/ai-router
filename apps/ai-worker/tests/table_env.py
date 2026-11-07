"""The ai-worker.env the setup would write, read from the settings table.

The worker keeps no default of its own (ai-worker-settings-2026-10-30.md):
the table's rows marked `a` are the one place a default is written. A test
that needs the worker's settings takes them from here, so the tests and the
setup agree on what an unset setting is.

The table is the installer's (setup/host/10-settings.sh): the rows marked `a`
are what the setup writes to ai-worker.env, and they are read from the file
itself, so no copy of them can drift."""

import re
from pathlib import Path
from typing import Dict

TABLE = Path(__file__).resolve().parents[3] / "setup" / "host" / "10-settings.sh"
ROW = re.compile(r"^([A-Z][A-Z0-9_]*)\|([a-z]+)\|([^|]*)\|")


def table_rows() -> Dict[str, tuple]:
    """Every row of the table: name -> (write targets, default)."""
    rows = {}
    text = TABLE.read_text(encoding="utf-8")
    body = text.split("cat <<'TABLE'\n", 1)[1].split("\nTABLE\n", 1)[0]
    for line in body.splitlines():
        match = ROW.match(line)
        if match:
            rows[match.group(1)] = (match.group(2), match.group(3))
    return rows


def worker_environment() -> Dict[str, str]:
    """What ai-worker.env holds with nothing set by the operator."""
    return {name: default for name, (targets, default) in table_rows().items() if "a" in targets}


def install() -> None:
    """Give the worker the settings of an operator who set nothing."""
    import ai_worker_common

    ai_worker_common.use_settings(ai_worker_common.WorkerSettings.read(worker_environment()))
