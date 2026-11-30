# 変更のたびに動いている `ai-router-dev` を最新にする規約と、その日の配備

2026-11-30。利用者の指示: 「常に更新したら今動いているものを再起動するかつ、push and commit するように AGENT.md や CLAUDE.md に書き込んで」。

## 変えたもの

- `CLAUDE.md` の「コミット」の下に「動いているものを最新にする」を足した。コードを変えたら、commit と push のあと、指示を待たずに `ai-router-dev` をビルドし直して再起動し、`/healthz` とログを見て、`prs/` に書く。変えたもの (Rust・管理画面・セットアップ・文書だけ) ごとの手順を書いた。セットアップを流すのは、前からのとおり利用者に確かめてから。
- `AGENTS.md` を作った (前は無かった)。中身は CLAUDE.md を指すことと、毎回行う 2 つ (commit と push・dev の更新) だけ。規約を 2 か所に書くとずれるので、本文は CLAUDE.md にだけ置く。

## その日の配備

- `ai-router-dev` の中で、ビルド用の利用者 `ai-dev-build` で `ai_router`・`ai_router_image` をビルドし直し (`d7d363f`。`ai-router-core` と `ai-router` が変わった。45 秒)、20:44 (JST) に `ai-router` を再起動した。`/healthz` は `{"status":"ok","version":"0.9.0"}`、`journalctl` に error・panic は無かった。管理画面と、ほかのサービスは変えていないのでビルドしていない。`router.db` の形は変えていない。
- 入ったもの: [voicevox-streaming-talk-2026-11-30.md](voicevox-streaming-talk-2026-11-30.md) (#24)・[trellis2-remove-background-2026-11-30.md](trellis2-remove-background-2026-11-30.md)。それより前の `unload-every-model-2026-11-30.md`・`tts-accent-editing-2026-11-30.md` ほか、「`ai-router-dev` には入れていない」と書いた同じ日の変更も、同じビルドに入っている (同じ作業ツリーのため)。
- dev の `tts-wrapper` の行で VOICEVOX の声が `tts.voices` に出るかは、トークンが要るので見ていない (**未確認**)。
