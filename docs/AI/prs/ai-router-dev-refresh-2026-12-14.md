# `ai-router-dev` の古かった bin を入れ直した (2026-12-14)

利用者の「今動いているもの最新に」を受けて、`ai-router-dev` で動いているものが HEAD (`0d91616`、v0.13.0) のものかを見た。

## 見たこと

| もの | 状態 | したこと |
| --- | --- | --- |
| `ai_router`・`ai_router_image` | 2026-12-12 17:42 のビルド (v0.13.0 の版上げ `960848d` の後)。`/healthz` は `0.13.0` | ビルドし直しても hash が同じ。何もしない |
| 管理画面 (`web-src` の写し) | ソースは HEAD と同じ。違うのは `ai-router-admin`・`ai-types` の `package.json` の `version` だけ (画面は版を埋め込まないので、出来上がりは同じ) | 何もしない |
| `embedding_service`・`whisper_service`・`ai_convert_run` | 2026-12-05 のビルド。その後 `ai-router-core` が変わった (`5d2de1b`・`caedb90`・版 0.13.0) | ビルドし直した (hash が変わった)。`ai-embedding`・`ai-whisper` を再起動。`ai-convert@` は socket で 1 回ごとに起きるので、次の変換から新しい bin |
| ai-worker のユニット (`ai-kokoro`・`ai-separator`・`ai-birefnet`・`ai-clip`・`ai-face`・`ai-yomitoku`) | 起動は 2026-12-12 23:01 以降。`apps/ai-worker` の最後の変更は 2026-12-01 (`f91b38a`) | 何もしない |

## 入れたこと

- 日時: 2026-12-14 10:57:53 (JST) に `ai-embedding`・`ai-whisper` を再起動。
- コミット: `0d91616` (v0.13.0)。
- ビルド: CLAUDE.md の手順の `cargo build --release --locked` に `-p ai-router-core --bin embedding_service --bin whisper_service --bin ai_convert_run` を足したもの。`rust-toolchain/.stamp` は `rustc -vV` の hash と同じ。
- 確かめ: `/healthz` は `{"status":"ok","version":"0.13.0"}`。埋め込みの `/api/ai/status` は `status: ok`。3 つのユニットは `active`。再起動の後の `journalctl -u ai-embedding -u ai-whisper -u ai-router -p warning` は空。

## 気づいたこと

CLAUDE.md の Rust の手順は `ai_router`・`ai_router_image` だけをビルドする。`ai-router-core` の別の bin は「変えたらそれも」とあるが、版を上げただけ・core の共有のコードを変えただけでは見落としやすい。版を上げたあとは、core の bin もビルドし直して hash で確かめると漏れない。
