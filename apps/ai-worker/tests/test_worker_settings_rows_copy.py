"""The copy of the worker's rows of the settings table is the table's.

RAG-System's scripts/tests/test_worker_rows_copy.py computes the same
fingerprint from the rows marked `a` of its setup/host/10-settings.sh. Change a
row in both places, and the fingerprint in both tests."""

import hashlib
import unittest
from pathlib import Path

ROWS = Path(__file__).resolve().parent / "worker-settings-rows.txt"
FINGERPRINT = "e3e6f44971488e91"


class WorkerRowsCopy(unittest.TestCase):
    def test_the_copy_is_the_one_the_fingerprint_names(self):
        rows = ROWS.read_text(encoding="utf-8").splitlines()
        self.assertEqual(len(rows), 10)
        digest = hashlib.sha256("\n".join(rows).encode()).hexdigest()[:16]
        self.assertEqual(digest, FINGERPRINT, "the rows are not the ones RAG-System's table has: change both, and the fingerprint in both tests")


if __name__ == "__main__":
    unittest.main()
