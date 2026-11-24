"""The TOML loader (scripts/setup/load_toml_config.py): its output is eval'd by
the host's setup and sourced by the container's installer, so an [env] name
must be a shell variable's name and must not be one of the settings, the
installer's own variables or the shell's; DEV_MODE comes from --dev only
(issue-audit-fixes-2026-11-24.md).

    python3 -m unittest discover -s scripts/tests
"""
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LOADER = ROOT / "scripts" / "setup" / "load_toml_config.py"


def settings_table():
    """The table as the setup writes it for the loader (settings_table)."""
    return subprocess.run(
        ["bash", "-c", 'source "$1/setup/host/10-settings.sh" && settings_table', "bash", str(ROOT)],
        capture_output=True, text=True, check=True,
    ).stdout


class LoadTomlConfig(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.dir = tempfile.TemporaryDirectory()
        cls.table = Path(cls.dir.name) / "table"
        cls.table.write_text(settings_table())

    @classmethod
    def tearDownClass(cls):
        cls.dir.cleanup()

    def load(self, toml):
        config = Path(self.dir.name) / "config.toml"
        config.write_text(toml)
        return subprocess.run([sys.executable, str(LOADER), str(config), str(self.table)], capture_output=True, text=True)

    def assert_refused(self, toml, words):
        result = self.load(toml)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertEqual(result.stdout, "")
        self.assertIn(words, result.stderr)

    def test_a_setting_and_an_env_name_are_written(self):
        result = self.load('[deploy]\nAI_ROUTER_PORT = 28091\n[env]\nCUDA_VISIBLE_DEVICES = "0"\nhttp_proxy = "http://proxy:3128"\n')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout.splitlines(),
            ["AI_ROUTER_PORT=28091", "CUDA_VISIBLE_DEVICES=0", "http_proxy=http://proxy:3128", "EXTRA_ENV_VARS='CUDA_VISIBLE_DEVICES http_proxy'"],
        )

    def test_an_env_name_that_is_not_a_variable_is_refused(self):
        for key in ['"A B"', '"X;touch /tmp/pwned;Y"', '"FOO\\n"', '"1ABC"', '"A-B"', '""']:
            with self.subTest(key=key):
                self.assert_refused(f'[env]\n{key} = "1"\n', "環境変数の名前は")

    def test_an_env_name_that_is_a_setting_is_refused(self):
        for key in ["AI_ROUTER_PORT", "LXD_CONTAINER_NAME"]:
            with self.subTest(key=key):
                self.assert_refused(f'[env]\n{key} = "1"\n', "表にある設定です")
        self.assert_refused('[env]\nMALLOC_ARENA_MAX = "4"\n', "自動生成される値")

    def test_an_env_name_the_installer_or_the_shell_uses_is_refused(self):
        names = ["PATH", "HOME", "IFS", "BASH_ENV", "BASH_XTRACEFD", "SCRIPT_DIR", "CONFIG_FILE", "EXTRA_ENV_VARS",
                 "AI_ENV_FILE_VARS", "CADDY_PROXY_PORT_AI", "AI_STATE_DIR", "CARGO_HOME", "TMPDIR", "setting_name"]
        for key in names:
            with self.subTest(key=key):
                self.assert_refused(f'[env]\n{key} = "1"\n', "[env] には書けません")

    def test_dev_mode_is_not_a_setting_to_write(self):
        for toml in ['DEV_MODE = true\n', '[deploy]\nDEV_MODE = "false"\n']:
            with self.subTest(toml=toml):
                self.assert_refused(toml, "DEV_MODE: --dev で決まる値")

    def test_an_unknown_setting_is_still_refused(self):
        self.assert_refused('AI_ROUTER_PORTT = 1\n', "未知の設定です")


if __name__ == "__main__":
    unittest.main()
