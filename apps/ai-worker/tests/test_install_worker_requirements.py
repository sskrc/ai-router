import json
import re
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from install_worker_requirements import (  # noqa: E402
    CHOICES,
    choose,
    install_args,
    lock_python_version,
    machine_name,
    main,
    read_nvidia_gpus,
    run_pip,
)

AI_WORKER = Path(__file__).resolve().parents[1]
LOCKS = AI_WORKER / "locks"


class ChoiceTests(unittest.TestCase):
    def test_a_modern_nvidia_gpu_takes_cuda(self):
        choice, reason = choose("auto", [("GeForce RTX 4090", (8, 9))], "x86_64")
        self.assertEqual(choice, "cuda")
        self.assertIn("sm_89", reason)

    def test_pascal_takes_cu126_on_x86_64_only(self):
        # A GTX 1080 next to a newer GPU: the older CUDA 12 build runs on both.
        gpus = [("GeForce GTX 1080", (6, 1)), ("GeForce RTX 4090", (8, 9))]
        self.assertEqual(choose("auto", gpus, "x86_64")[0], "cu126")
        with self.assertRaises(SystemExit):
            choose("auto", gpus, "aarch64")

    def test_no_nvidia_gpu_takes_the_cpu_torch(self):
        choice, reason = choose("auto", [], "aarch64")
        self.assertEqual(choice, "cpu")
        self.assertIn("CPU", reason)

    def test_an_explicit_choice_is_taken_and_nothing_else(self):
        self.assertEqual(choose("cpu", [("GeForce RTX 4090", (8, 9))], "x86_64"), ("cpu", "using AI_WORKER_LOCK=cpu"))
        for unlisted in ["openvino", "pypi", "https://example.invalid/simple"]:
            with self.assertRaises(SystemExit, msg=unlisted):
                choose(unlisted, [], "x86_64")

    def test_the_gpus_come_from_the_inventory(self):
        with tempfile.TemporaryDirectory() as tmp:
            gpu_file = Path(tmp) / "gpu.json"
            gpu_file.write_text(json.dumps({
                "nvidia": [{"name": "GeForce GTX 1080", "compute_capability": [6, 1]}],
                "amd": [{"render_node": "/dev/dri/renderD129", "gfx": "gfx1100"}],
                "intel": [],
                "intel_npu": [],
            }))
            self.assertEqual(read_nvidia_gpus(gpu_file), [("GeForce GTX 1080", (6, 1))])
            # Without the inventory there is nothing to choose from: the install stops.
            with self.assertRaises(SystemExit):
                read_nvidia_gpus(Path(tmp) / "missing.json")

    def test_machine_names(self):
        self.assertEqual(machine_name("x86_64"), "x86_64")
        self.assertEqual(machine_name("AMD64"), "x86_64")
        self.assertEqual(machine_name("arm64"), "aarch64")
        with self.assertRaises(SystemExit):
            machine_name("riscv64")


class RunPipTests(unittest.TestCase):
    @staticmethod
    def _fake_run(calls, failing_returncode=1):
        def fake_run(cmd, **_kwargs):
            calls.append(cmd)
            if "--no-cache-dir" in cmd:
                return SimpleNamespace(returncode=0)
            return SimpleNamespace(returncode=failing_returncode)

        return fake_run

    def test_run_pip_does_not_retry_when_pip_succeeds(self):
        calls: list[list[str]] = []
        with mock.patch(
            "install_worker_requirements.subprocess.run",
            lambda cmd, **_kwargs: calls.append(cmd) or SimpleNamespace(returncode=0),
        ):
            run_pip("python", "install", ["torch"])

        self.assertEqual(calls, [["python", "-m", "pip", "install", "torch"]])

    def test_run_pip_retries_without_the_http_cache(self):
        calls: list[list[str]] = []
        with mock.patch("install_worker_requirements.subprocess.run", self._fake_run(calls)):
            run_pip("python", "install", ["-r", "x.txt"])

        self.assertEqual(
            calls,
            [
                ["python", "-m", "pip", "install", "-r", "x.txt"],
                ["python", "-m", "pip", "install", "--no-cache-dir", "-r", "x.txt"],
            ],
        )

    def test_run_pip_raises_when_the_retry_also_fails(self):
        calls: list[list[str]] = []
        with mock.patch(
            "install_worker_requirements.subprocess.run",
            lambda cmd, **_kwargs: calls.append(cmd) or SimpleNamespace(returncode=2),
        ):
            with self.assertRaises(SystemExit):
                run_pip("python", "install", ["torch"])

        self.assertEqual(len(calls), 2)


class HashedListTests(unittest.TestCase):
    """security-review-2026-10-07.md SC-72: one hashed list per choice, written
    from uv.lock (architecture-review-uv-lock-2026-10-19.md)."""

    def test_pip_takes_the_list_with_hashes_and_no_dependency_of_its_own(self):
        lock = Path("/x/locks/cu126.txt")
        self.assertEqual(install_args(lock), ["--require-hashes", "--no-deps", "--no-build-isolation", "--ignore-requires-python", "-r", str(lock)])

    @staticmethod
    def _packages(lock: Path) -> dict[str, list[str]]:
        packages: dict[str, list[str]] = {}
        for line in lock.read_text(encoding="utf-8").splitlines():
            match = re.match(r"^([A-Za-z0-9_.-]+)==([^ ;\\]+)", line)
            if match:
                packages.setdefault(match.group(1).lower().replace("_", "-"), []).append(match.group(2))
        return packages

    def test_the_generated_lists(self):
        pyproject = tomllib.loads((AI_WORKER / "pyproject.toml").read_text(encoding="utf-8"))
        self.assertEqual(sorted(pyproject["project"]["optional-dependencies"]), sorted(CHOICES))
        sdists = pyproject["tool"]["hashed-locks"]["sdists"]
        for choice in CHOICES:
            lock = LOCKS / f"{choice}.txt"
            text = lock.read_text(encoding="utf-8")
            self.assertEqual(lock_python_version(lock), "3.14", lock.name)
            options = [line for line in text.splitlines() if line.startswith("--")]
            # Wheels only, but the project's sdists; the indexes are the list's.
            self.assertEqual(options[0], "--only-binary :all:", lock.name)
            self.assertTrue(all(f"--no-binary {name}" in options for name in sdists if f"\n{name}==" in text), lock.name)
            self.assertIn("--index-url https://pypi.org/simple", options, lock.name)
            packages = self._packages(lock)
            self.assertIn("torch", packages, lock.name)
            # One onnxruntime build, the one the choice is for.
            onnxruntime = [name for name in packages if name.startswith("onnxruntime")]
            self.assertEqual(onnxruntime, ["onnxruntime" if choice == "cpu" else "onnxruntime-gpu"], lock.name)
            # Every package has its hashes.
            blocks = re.split(r"\n(?=[A-Za-z0-9_.-]+==)", text)
            for block in blocks[1:]:
                self.assertIn("--hash=sha256:", block, block.splitlines()[0])
        self.assertTrue(any(version.endswith("+cu126") for version in self._packages(LOCKS / "cu126.txt")["torch"]))
        self.assertTrue(all(version.endswith("+cpu") for version in self._packages(LOCKS / "cpu.txt")["torch"]))
        self.assertIn("--extra-index-url https://download.pytorch.org/whl/cu126", (LOCKS / "cu126.txt").read_text())
        self.assertNotIn("whl/cu126", (LOCKS / "cpu.txt").read_text(), "an index the list does not take from")

    def test_main_installs_the_list_for_this_gpu(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "locks").mkdir()
            lock = root / "locks" / "cuda.txt"
            lock.write_text("# GENERATED\n# Python 3.14, uv 0\n--only-binary :all:\n")
            gpu_file = root / "gpu.json"
            gpu_file.write_text(json.dumps({"nvidia": [{"name": "RTX 2060", "compute_capability": [7, 5]}]}))
            argv = ["--python", "py", "--gpu-file", str(gpu_file), "--locks", str(root / "locks"), "--lock", "auto"]
            calls = []
            patches = [
                mock.patch("install_worker_requirements.machine_name", return_value="x86_64"),
                mock.patch("install_worker_requirements.venv_python_version", return_value="3.14"),
                mock.patch("install_worker_requirements.run_pip", lambda *args: calls.append(args)),
            ]
            for patch in patches:
                patch.start()
            try:
                self.assertEqual(main(argv), 0)
                self.assertEqual(calls, [("py", "install", install_args(lock))])
                # Another Python than the list's stops the install.
                with mock.patch("install_worker_requirements.venv_python_version", return_value="3.13"):
                    with self.assertRaises(SystemExit):
                        main(argv)
                self.assertEqual(len(calls), 1)
            finally:
                for patch in patches:
                    patch.stop()


if __name__ == "__main__":
    unittest.main()
