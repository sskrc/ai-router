# ai のユニットのサンドボックスに ProtectKernelTunables/Modules・ProtectControlGroups・UMask を足す (2026-11-30)

sskrc/ai-router#17。方針: [issue-audit-fixes-remaining-2026-11-24.md](../plan/done/issue-audit-fixes-remaining-2026-11-24.md) の R2。前の 5 行は [issue-audit-fixes-2026-11-24.md](issue-audit-fixes-2026-11-24.md)。

## 変えたこと

| 何 | どこ |
| --- | --- |
| `ai_unit_sandbox_lines` に `ProtectKernelTunables=yes`・`ProtectKernelModules=yes`・`ProtectControlGroups=yes`・`UMask=0077` | `setup/container/85-users-and-storage.sh` |
| 試験: 7 つの ai のユニットと Ollama の drop-in がこの 4 行を持つ | `apps/backend-rs/core/src/setup_script.rs` (`the_ai_units_sandbox_takes_what_a_parser_has_no_use_for`) |

使うユニットは ai-embedding・ai-whisper・ai-worker の各モード (ai-yomitoku・ai-face・ai-clip・ai-kokoro・ai-separator) と、Ollama の `sandbox.conf`。

## `UMask=0077` で困る所が無いか

- ai-service と ollama が書いた物を読むのは、同じ利用者か、ルーター (root、`CapabilityBoundingSet` に `CAP_DAC_OVERRIDE` がある) だけ。
- whisper の媒体を ffmpeg (`ai-convert@`、動的な利用者) に渡すのは、ファイルの名前ではなく fd (`SCM_RIGHTS`、`convert_broker.rs`) なので、mode に関わらない。
- `/run/ai-router/native-backends/llama/llama-server.selection.json` は、入れたあとも 0644 だった (書く側が mode を決めている)。

## 確かめたこと (NVIDIA の実機、dev の `ai-router-dev`、RTX 2060)

4 行を runtime の drop-in (`/run/systemd/system/<unit>.d/`) で 8 つのユニットに入れ、再起動して、前と後で同じ要求をルーター越しに 1 つずつ流した。

| サービス | 前 | 後 |
| --- | --- | --- |
| 埋め込み (`/v1/embeddings`、llama-server の CUDA 版) | 200 | 200 |
| 読み上げ (kokoro) | 200 | 200 |
| 文字起こし (whisper-server の CUDA 版) | 200 | 200 |
| OCR (yomitoku、`device: cuda`) | 200 | 200 |
| 顔・CLIP (画像・文) | 200 | 200 |
| 分離 (`/v1/jobs` の `separation`) | done | done |
| Ollama (`qwen3:1.7b`、`ollama ps` で `100% GPU`) | 200 | 200 |

後のほうで、どのユニットも cgroup の中のプロセスが `/dev/nvidia*` を開いていて (埋め込み・whisper は子が載っている間)、主プロセスの umask は 0077 だった。`journalctl` に EPERM・`Read-only file system`・`Permission denied` は出なかった。

**AMD (ROCm) では確かめていない** (この機械には AMD の GPU が無い)。足したのはどれも書き込みとモジュールの読み込みを取り上げるもので、同じコンテナのルーターのユニットは既に同じ行で GPU の子 (Vulkan) を動かしている。ROCm のホストで GPU が使えなくなったら、まずこの 4 行を疑う。

`cargo test --workspace`・`python3 -m unittest discover -s scripts/tests` が通った。`scripts/check-shell.sh` も、PyPI の `shellcheck-py` (ShellCheck 0.11.0) で通した (この機械に `shellcheck` が無く、CI は課金の理由でジョブが始まらない)。dev には runtime の drop-in のまま残してある (次のセットアップで、ユニットそのものに入る)。
