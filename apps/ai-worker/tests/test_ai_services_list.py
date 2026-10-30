"""The modes this worker serves are the entries of deploy/ai-services.json
whose runtime is `ai-worker`, the list the setup and the backend read too
(architecture-review-ai-services-2026-10-18.md): each has a runtime, routes and
its own port, and nothing else is served."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import table_env  # noqa: E402

table_env.install()  # the worker's settings: the table's defaults

import main  # noqa: E402


class AiServicesListTest(unittest.TestCase):
    def test_every_listed_family_is_served_and_nothing_else(self):
        self.assertEqual(set(main.FAMILIES), set(main._RUNTIMES))
        self.assertEqual(set(main.FAMILIES), set(main._ROUTES))
        self.assertTrue(main.FAMILIES)

    def test_each_family_has_a_port_of_its_own(self):
        ports = list(main.FAMILY_PORTS.values())
        self.assertEqual(len(ports), len(set(ports)))
        self.assertTrue(all(isinstance(port, int) and port > 0 for port in ports))

    def test_a_family_the_list_does_not_name_is_refused(self):
        with self.assertRaises(ValueError):
            main.create_app("whisper")


if __name__ == "__main__":
    unittest.main()
