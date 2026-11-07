"""The pins of what the setup fetches and runs as root (docs/setup.md
「固定した版とハッシュの更新」): a container image is pinned by its digest, an apt
repository by its key's primary fingerprint, and each pin is in that table.

    python3 -m unittest discover -s scripts/tests
"""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SETUP = sorted((ROOT / "setup").rglob("*.sh"))
DOCS = (ROOT / "docs" / "setup.md").read_text()


def assignments(suffix):
    """name -> value of every `NAME<suffix>=value` line of the setup's shell."""
    found = {}
    pattern = re.compile(rf"^([A-Z][A-Z0-9_]*{suffix})=(\S+)$")
    for path in SETUP:
        for line in path.read_text().splitlines():
            match = pattern.match(line)
            if match:
                found[match.group(1)] = (match.group(2), path.relative_to(ROOT))
    return found


class SetupPins(unittest.TestCase):
    def test_an_image_is_pinned_by_its_digest(self):
        images = assignments("_IMAGE")
        self.assertIn("SEARXNG_IMAGE", images)
        for name, (value, path) in images.items():
            self.assertRegex(value, r"^[a-z0-9.-]+(/[a-z0-9._-]+)+:[A-Za-z0-9._-]+@sha256:[0-9a-f]{64}$", f"{name} in {path}")

    def test_a_repository_key_is_pinned_by_its_fingerprint(self):
        keys = assignments("_REPO_KEY_FINGERPRINT")
        self.assertIn("DOCKER_REPO_KEY_FINGERPRINT", keys)
        for name, (value, path) in keys.items():
            self.assertRegex(value, r"^[0-9A-F]{40}$", f"{name} in {path}")

    def test_each_pin_is_in_the_table_of_pins(self):
        table = DOCS.split("## 固定した版とハッシュの更新", 1)[1].split("\n## ", 1)[0]
        for name in [*assignments("_IMAGE"), *assignments("_REPO_KEY_FINGERPRINT")]:
            self.assertIn(f"`{name}`", table, f"{name} is not in docs/setup.md's table of pins")


if __name__ == "__main__":
    unittest.main()
