"""scripts/vendor-packages.py: the apps' versions of a package taken from
another repository's Release, and the root's `pnpm.overrides`, are what the
manifests say (docs/setup.md).

    python3 -m unittest discover -s scripts/tests
"""
import subprocess
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "vendor-packages.py"


class PackagesFollowTheManifest(unittest.TestCase):
    def test_the_package_files_are_what_the_manifests_say(self):
        done = subprocess.run([sys.executable, "-I", str(SCRIPT), "check"], capture_output=True, text=True)
        self.assertEqual((done.returncode, done.stdout.strip()), (0, "OK"), done.stderr)


if __name__ == "__main__":
    unittest.main()
