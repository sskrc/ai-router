"""The AI worker takes SIGTERM at the first line of main.py: the unit's body is
PID 1 of its own PID namespace (PrivatePIDs=yes), which drops a SIGTERM that has
no handler, and the imports of the models' libraries take seconds before uvicorn
installs its own (early-sigterm-and-probe-warn-2026-11-15.md)."""

import os
import signal
import subprocess
import sys
import time
import unittest
from pathlib import Path

WORKER_DIR = Path(__file__).resolve().parents[1]


class EarlyStopTests(unittest.TestCase):
    def test_a_stop_during_a_slow_start_ends_the_process_cleanly(self):
        # A start that is still importing: a sleep after the module's first line.
        code = "import early_stop, time\nprint('imported', flush=True)\ntime.sleep(60)\n"
        process = subprocess.Popen(
            [sys.executable, "-I", "-c", "import sys; sys.path.insert(0, %r)\n" % str(WORKER_DIR) + code],
            stdout=subprocess.PIPE,
            text=True,
        )
        try:
            self.assertEqual(process.stdout.readline().strip(), "imported")
            began = time.monotonic()
            process.send_signal(signal.SIGTERM)
            returncode = process.wait(timeout=10)
            self.assertLess(time.monotonic() - began, 5)
            # Exit 0 by its own handler; without one the process would die of the
            # signal (-15), and as PID 1 would not die at all.
            self.assertEqual(returncode, 0)
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()

    def test_main_takes_the_signal_before_anything_else_loads(self):
        source = (WORKER_DIR / "main.py").read_text(encoding="utf-8")
        first = source.index("import early_stop")
        for later in ("import asyncio", "from fastapi", "import ai_worker_common", "import clip_worker", "uvicorn.run("):
            self.assertLess(first, source.index(later), later)


if __name__ == "__main__":
    unittest.main()
