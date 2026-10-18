import json
import re
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from install_worker_requirements import (  # noqa: E402
    CHOICE_INDEXES,
    DEFAULT_CPU_INDEX_URL,
    DEFAULT_CU126_INDEX_URL,
    DEFAULT_ORT_CUDA12_INDEX_URL,
    LOCKS_DIRNAME,
    PYPI_INDEX_URL,
    SDIST_PACKAGES,
    choose_lock,
    choose_onnxruntime_index_url,
    choose_onnxruntime_package,
    choose_torch_index_url,
    lock_python_version,
    locked_install_args,
    machine_name,
    main,
    read_nvidia_gpus,
    run_pip,
)
import tempfile  # noqa: E402

LOCKS = Path(__file__).resolve().parents[1] / LOCKS_DIRNAME


class InstallWorkerRequirementsTests(unittest.TestCase):
    def test_choose_onnxruntime_package_prefers_cuda_when_nvidia_present(self):
        package, reason = choose_onnxruntime_package(
            "auto",
            [("GeForce RTX 4090", (8, 9))],
        )

        self.assertEqual(package, "onnxruntime-gpu")
        self.assertIn("NVIDIA", reason)

    def test_choose_onnxruntime_package_honors_explicit_override(self):
        package, reason = choose_onnxruntime_package("cpu", [("GeForce RTX 4090", (8, 9))])

        self.assertEqual(package, "onnxruntime")
        self.assertIn("explicit", reason)
        # No build for Intel's accelerators has a list.
        with self.assertRaises(SystemExit):
            choose_onnxruntime_package("openvino", [])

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

    def test_choose_torch_index_uses_cu126_for_pascal(self):
        index_url, reason = choose_torch_index_url(
            "auto",
            [("GeForce GTX 1080", (6, 1))],
        )

        self.assertEqual(index_url, DEFAULT_CU126_INDEX_URL)
        self.assertIn("legacy NVIDIA GPU", reason)

    def test_choose_torch_index_defaults_for_modern_gpu(self):
        index_url, reason = choose_torch_index_url(
            "auto",
            [("GeForce RTX 4090", (8, 9))],
        )

        self.assertIsNone(index_url)
        self.assertIn("default PyPI wheel", reason)

    def test_choose_torch_index_honors_explicit_cpu_override(self):
        index_url, reason = choose_torch_index_url("cpu", [])

        self.assertEqual(index_url, DEFAULT_CPU_INDEX_URL)
        self.assertIn("explicit AI_WORKER_TORCH_INDEX_URL", reason)

    def test_choose_onnxruntime_index_uses_cuda12_feed_with_cu126_torch(self):
        index_url, reason = choose_onnxruntime_index_url(
            "auto", "onnxruntime-gpu", DEFAULT_CU126_INDEX_URL
        )

        self.assertEqual(index_url, DEFAULT_ORT_CUDA12_INDEX_URL)
        self.assertIn("cu126", reason)

    def test_choose_onnxruntime_index_defaults_to_pypi_for_modern_gpu(self):
        index_url, _ = choose_onnxruntime_index_url("auto", "onnxruntime-gpu", None)

        self.assertIsNone(index_url)

    def test_choose_onnxruntime_index_ignores_cpu_package(self):
        index_url, _ = choose_onnxruntime_index_url(
            "auto", "onnxruntime", DEFAULT_CU126_INDEX_URL
        )

        self.assertIsNone(index_url)

    def test_choose_onnxruntime_index_honors_explicit_override(self):
        index_url, reason = choose_onnxruntime_index_url("cuda12", "onnxruntime", None)

        self.assertEqual(index_url, DEFAULT_ORT_CUDA12_INDEX_URL)
        self.assertIn("explicit", reason)

        index_url, _ = choose_onnxruntime_index_url(
            "pypi", "onnxruntime-gpu", DEFAULT_CU126_INDEX_URL
        )
        self.assertIsNone(index_url)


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
            run_pip("python", "install", ["--index-url", "https://example.invalid", "torch"])

        self.assertEqual(
            calls,
            [
                ["python", "-m", "pip", "install", "--index-url", "https://example.invalid", "torch"],
                [
                    "python",
                    "-m",
                    "pip",
                    "install",
                    "--no-cache-dir",
                    "--index-url",
                    "https://example.invalid",
                    "torch",
                ],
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
    """security-review-2026-10-07.md SC-72: one hashed list per choice."""

    def test_each_choice_has_its_list(self):
        self.assertEqual(choose_lock(None, "onnxruntime-gpu", None), "pypi-cuda")
        self.assertEqual(
            choose_lock(DEFAULT_CU126_INDEX_URL, "onnxruntime-gpu", DEFAULT_ORT_CUDA12_INDEX_URL), "cu126"
        )
        self.assertEqual(choose_lock(None, "onnxruntime", None), "pypi-cpu")
        self.assertEqual(choose_lock(DEFAULT_CPU_INDEX_URL, "onnxruntime", None), "cpu")
        # No list, no install: an index of one's own was never resolved.
        for unlisted in [
            ("https://example.invalid/simple", "onnxruntime", None),
            (DEFAULT_CU126_INDEX_URL, "onnxruntime-gpu", None),
            (None, "onnxruntime", DEFAULT_ORT_CUDA12_INDEX_URL),
        ]:
            with self.assertRaises(SystemExit, msg=unlisted):
                choose_lock(*unlisted)

    def test_no_nvidia_gpu_gets_the_cpu_build(self):
        package, reason = choose_onnxruntime_package("auto", [])
        self.assertEqual(package, "onnxruntime")
        self.assertIn("CPU", reason)

    def test_machine_names(self):
        self.assertEqual(machine_name("x86_64"), "x86_64")
        self.assertEqual(machine_name("AMD64"), "x86_64")
        self.assertEqual(machine_name("arm64"), "aarch64")
        with self.assertRaises(SystemExit):
            machine_name("riscv64")

    def test_pip_takes_hashes_and_wheels_only(self):
        lock = Path("/x/locks/cu126-x86_64.txt")
        args = locked_install_args(lock, CHOICE_INDEXES["cu126"])
        for flag in ["--require-hashes", "--no-deps", "--no-build-isolation"]:
            self.assertIn(flag, args)
        self.assertEqual(args[args.index("--only-binary") + 1], ":all:")
        self.assertEqual([args[i + 1] for i, arg in enumerate(args) if arg == "--no-binary"], list(SDIST_PACKAGES))
        indexes = [args[i + 1] for i, arg in enumerate(args) if arg in {"--index-url", "--extra-index-url"}]
        self.assertEqual(indexes, [DEFAULT_CU126_INDEX_URL, DEFAULT_ORT_CUDA12_INDEX_URL, PYPI_INDEX_URL])
        self.assertEqual(args[-2:], ["-r", str(lock)])
        # PyPI alone: pip's default index, no other.
        args = locked_install_args(lock, CHOICE_INDEXES["pypi-cuda"])
        self.assertNotIn("--index-url", args)
        self.assertNotIn("--extra-index-url", args)

    @staticmethod
    def _packages(lock: Path) -> dict[str, str]:
        packages = {}
        for line in lock.read_text(encoding="utf-8").splitlines():
            match = re.match(r"^([A-Za-z0-9_.-]+)==([^ ;\\]+)", line)
            if match:
                packages[match.group(1).lower().replace("_", "-")] = match.group(2)
        return packages

    def test_the_generated_lists(self):
        lists = sorted(LOCKS.glob("*.txt"))
        names = {path.stem for path in lists}
        for choice in CHOICE_INDEXES:
            self.assertIn(f"{choice}-x86_64", names)
        for lock in lists:
            text = lock.read_text(encoding="utf-8")
            self.assertEqual(lock_python_version(lock), "3.14", lock.name)
            packages = self._packages(lock)
            self.assertIn("torch", packages, lock.name)
            onnxruntime = [name for name in packages if name.startswith("onnxruntime")]
            self.assertEqual(len(onnxruntime), 1, f"{lock.name}: {onnxruntime}")
            gpu = lock.stem.startswith(("pypi-cuda", "cu126"))
            self.assertEqual(onnxruntime[0], "onnxruntime-gpu" if gpu else "onnxruntime", lock.name)
            # Every package has its hashes.
            blocks = re.split(r"\n(?=[A-Za-z0-9_.-]+==)", text)
            for block in blocks[1:]:
                self.assertIn("--hash=sha256:", block, f"{lock.name}: {block.splitlines()[0]}")
            if lock.stem.startswith("cu126"):
                self.assertTrue(packages["torch"].endswith("+cu126"), packages["torch"])
                major_minor = tuple(int(part) for part in packages["nvidia-cuda-runtime-cu12"].split(".")[:2])
                self.assertGreaterEqual(major_minor, (12, 9))
            if lock.stem.startswith("cpu-"):
                self.assertTrue(packages["torch"].endswith("+cpu"), packages["torch"])

    def test_main_installs_the_list_for_this_gpu(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "requirements.txt").write_text("torch\n")
            (root / LOCKS_DIRNAME).mkdir()
            lock = root / LOCKS_DIRNAME / "pypi-cuda-x86_64.txt"
            lock.write_text("# GENERATED\n# choice pypi-cuda, x86_64, uv 0, Python 3.14, 2026-10-10\n")
            gpu_file = root / "gpu.json"
            gpu_file.write_text(json.dumps({"nvidia": [{"name": "RTX 2060", "compute_capability": [7, 5]}]}))
            argv = ["--python", "py", "--gpu-file", str(gpu_file), "--requirements", str(root / "requirements.txt")]
            calls = []
            patches = [
                mock.patch("install_worker_requirements.machine_name", return_value="x86_64"),
                mock.patch("install_worker_requirements.venv_python_version", return_value="3.14"),
                mock.patch("install_worker_requirements.run_pip", lambda *args: calls.append(args)),
            ]
            for patch in patches:
                patch.start()
            try:
                env = {name: "" for name in ("AI_WORKER_TORCH_INDEX_URL", "AI_WORKER_ONNXRUNTIME_PACKAGE", "AI_WORKER_ONNXRUNTIME_INDEX_URL")}
                with mock.patch.dict("os.environ", env):
                    self.assertEqual(main(argv), 0)
                self.assertEqual(len(calls), 1)
                self.assertEqual(calls[0][2][-1], str(lock))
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
