"""The ai-worker.env the setup would write, read from the settings table.

The worker keeps no default of its own (ai-worker-settings-2026-10-30.md):
the table's rows marked `a` are the one place a default is written. A test
that needs the worker's settings takes them from here, so the tests and the
setup agree on what an unset setting is.

The table is RAG-System's (setup/host/10-settings.sh in its repository), which
has the installer. This repository holds a copy of the rows marked `a`
(worker-settings-rows.txt, one row per line, as the table has them);
test_worker_settings_rows_copy.py and RAG-System's scripts/tests/
test_worker_rows_copy.py hold the same fingerprint of them, so a row changed
on one side fails the other side's test."""

import re
from pathlib import Path
from typing import Dict

TABLE = Path(__file__).resolve().parent / "worker-settings-rows.txt"
ROW = re.compile(r"^([A-Z][A-Z0-9_]*)\|([a-z]+)\|([^|]*)\|")


def table_rows() -> Dict[str, tuple]:
    """Every row of the table: name -> (write targets, default)."""
    rows = {}
    for line in TABLE.read_text(encoding="utf-8").splitlines():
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
