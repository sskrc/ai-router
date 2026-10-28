"""SC-47: the AI services make themselves undumpable at the start, so the
programs they start (as the same user) cannot read the other requests' data
from /proc/<pid>/mem."""

import subprocess
import sys
import unittest
from pathlib import Path

WORKER_DIR = Path(__file__).resolve().parents[1]


class ForbidInspectionTests(unittest.TestCase):
    @unittest.skipUnless(sys.platform.startswith("linux"), "prctl is Linux's")
    def test_forbid_inspection_makes_the_process_undumpable(self):
        # In a process of its own: the flag would stay on the test runner.
        code = (
            "import ctypes, ai_worker_common as c\n"
            "libc = ctypes.CDLL(None)\n"
            "before = libc.prctl(3, 0, 0, 0, 0)\n"
            "c.forbid_inspection()\n"
            "print(before, libc.prctl(3, 0, 0, 0, 0))\n"
        )
        result = subprocess.run(
            [sys.executable, "-c", code], cwd=WORKER_DIR, capture_output=True, text=True, check=True
        )
        self.assertEqual(result.stdout.split()[-2:], ["1", "0"], result.stdout + result.stderr)

    def test_main_makes_itself_undumpable_before_anything_loads(self):
        source = (WORKER_DIR / "main.py").read_text(encoding="utf-8")
        call = source.index("_common.forbid_inspection()")
        for later in ("import face_worker", "import clip_worker", "import ocr_worker", "app = FastAPI("):
            self.assertLess(call, source.index(later), later)


if __name__ == "__main__":
    unittest.main()
