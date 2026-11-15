# Release `v0.5.0` を切った: 新しいバックエンド 3 系統と router_mode のアンロードの版 (2026-11-15)

方針 [new-backends-2026-11-15.md](../plan/done/new-backends-2026-11-15.md) の §4 の R1 の行。入っているものは各段の記録 ([P0a](new-backends-p0a-2026-11-15.md)・[P0b](new-backends-p0b-2026-11-15.md)・[L1](new-backends-l1-2026-11-15.md)・[T1](new-backends-t1-2026-11-15.md)・[M1](new-backends-m1-2026-11-15.md)・[V1](new-backends-v1-2026-11-15.md)・[D](new-backends-d-2026-11-15.md))、前の Release の切り方は [chat-product-split-release-v0-4-0-2026-11-14.md](chat-product-split-release-v0-4-0-2026-11-14.md)。

利用者の許可 (親のエージェントを通して): このリポジトリのタグ `v0.5.0` を打つこと・GitHub Release `v0.5.0` を作ること・資産を載せること。ほかのリポジトリ・秘密・設定には触れていない (ai-chat と RAG-System は `git archive` の写しを読んだだけ)。crates.io と npm には出していない。進捗表の ✅ は付けていない (親が付ける)。

## 何を上げたか

| 項目 | 値 |
| --- | --- |
| URL | <https://github.com/sskrc/ai-router/releases/tag/v0.5.0> |
| 題 | `v0.5.0 — AI-Router の crate と型 (新しいバックエンド 3 系統と router_mode のアンロード。v0.4.0 から壊れる)` |
| タグ | `v0.5.0` (注釈つき。タグのオブジェクト `fc66faf9ceada1d5d78b804bbdb83da292a045ae`) |
| コミット | `213ee113e8d784c26a89a8a174ebb2c7b8696689` (版を 0.5.0 にするコミット。push 済みの `main` の HEAD だった) |

| 資産 | 大きさ | sha256 |
| --- | --- | --- |
| `ai-router-crates-v0.5.0.tar.gz` | 154,456 バイト | `c44250d3082f495873a128a1480722255ea5f3c27eec07acbeb7824a27565350` |
| `sskrc-ai-router-types-0.5.0.tgz` | 6,840 バイト | `ccd6696c80c51be8d6e5b435ef65e4e89c2847edd42dc2c6565026390318faaa` |
| `SHA256SUMS` | 195 バイト | `3d090f94d806873c8b8e3f540f16a54572826d506b327a8e453ae0154a9368ee` |

資産の一覧は v0.4.0 と同じ 3 つ。ノートには、何が入っているか・破壊的変更・取る側が替えること・**実エンジン (VOICEVOX・COEIROINK・TripoSR・HyperFlow・llama.cpp router mode) での確認はまだ**・ライセンスと規約は運用者と呼び手の責任、を書いた。

## 版を直した場所

| 場所 | 変更 |
| --- | --- |
| `apps/backend-rs/Cargo.toml` | `workspace.package.version` 0.4.0 → 0.5.0 |
| `apps/backend-rs/Cargo.lock` | workspace の 5 つ (`ai-contract`・`ai-router-client`・`ai-router-core`・`ai-router`・`llm-wire`) の版だけ (`cargo update -w --offline`) |
| `apps/ai-types/package.json` | `version` 0.4.0 → 0.5.0 |
| `apps/ai-router-admin/package.json` | `version` 0.0.0 → 0.5.0 (private で配らないが、指示で全 package の版をそろえた。v0.4.0 のときは触らなかった) |
| `README.md` | 「v0.5.0 の変更」の「Cargo の版はまだ 0.4.0 で、Release を切るときに上げます」を外した |

触らなかったもの: 過去の記録・`docs/connect-apps.md` と README の「v0.4.0 以前の `ai-router-client`」(古い版を指す文で、版そのものではない)・`apps/ai-worker` の `pyproject.toml` (`version = "0"` で Release の版ではない)・CUDA ライブラリの版。Python の SDK と `ai-router-sdk-ts` はこのリポジトリに無い (チャットのリポジトリのもの)。`pack-crates.sh` は Cargo.toml の版を読むので、tarball の名前は `ai-router-crates-v0.5.0.tar.gz` になり、v0.4.0 のものと重ならない。

## 確かめたこと (タグを打つ前)

- `cargo test --workspace --locked --no-fail-fast`: **934 件が通る** (失敗 0、ignore 0)。clippy `-D warnings --all-features --all-targets`: 通る。
- 管理画面: `typecheck`・`lint`・`vitest` (12 ファイル 61 件)・`vite build`、`ai-types` の `typecheck`: 通る。
- `python3 -I -m unittest discover -s scripts/tests` 23 件・`scripts/check-doc-links.py` (90 files, 0 broken)・`check-code-doc-refs.py`・`scripts/vendor-packages.py check`・`scripts/check-pack-crates.sh` (別の workspace の下で 3 つが組め、`llm-wire` の試験が通る): 通る。
- **再現性**: タグのコミットを `git archive` で別々の空のディレクトリ 2 つに出し (`pnpm install --frozen-lockfile --offline`)、`scripts/pack-packages.sh` を 1 回ずつ流した。`SHA256SUMS`・2 つの資産とも `cmp` で同じバイト (sha256 は上の表)。`exports` の検査 (指す先が tarball にある) は通った。
- **中身**: 型の tarball の `exports` は 4 行 (`aiSettings`・`arbiter`・`userJobs`・`testing/routerSource`、v0.4.0 と同じ) で、版は 0.5.0。`aiSettings.generated.ts` に `Family` の `tts-wrapper`・`triposr`・`hyperflow`、`RowField`/`AiEndpoint` の `router_mode`、`AI_ENDPOINT_SERVICES` と `AI_SERVICE_TRAITS` の新しい 3 行がある。`ServiceKind` は型の tarball には出ない (`video-gen`・`mesh-gen` は Rust の `ai-contract` の中)。crate の tarball は 3 つの crate だけ (`contract`・`router/client`・`llm-wire`、どれも 0.5.0) と `deploy/ai-services.json`・`Cargo.lock` (163 パッケージ)。`ServiceKind::{VideoGen, MeshGen}`・`Family::{TtsWrapper, Triposr, Hyperflow}`・`JobKind::{Video, Mesh}`・`Engines { video_gen, mesh_gen }`・`llm-wire` の `router_mode` の口が入っている。

## Release を上げたあとの確かめ

`gh release download v0.5.0` を新しい空のディレクトリに流した。`sha256sum -c SHA256SUMS` が 2 つとも OK、3 つとも手元で作ったものと `cmp` で同じバイト。`gh release view` で、資産が 3 つ・大きさが上の表と同じ・下書きでも先行版でもないことを見た。

## 取り込む側の確認 (v0.5.0 に替えたときに壊れるもの)

`git archive HEAD` で出した写し (本物の作業ツリーは書き換えていない) の `vendor/` に v0.5.0 の tarball を展開して差し替えた。写しは ai-chat の HEAD `4b48146` と RAG-System の HEAD `e8ecca28`。

| 取り込む側 | 流したもの | 結果 |
| --- | --- | --- |
| ai-chat | `cargo check --offline --lib --tests --workspace` と `--all-targets` (`Cargo.lock` の版の行だけが動く) | **壊れる呼び出しは 0**。`ServiceKind` を網羅して扱う所が無く (`RouterService::of` は種類を選んで写すだけ)、通る。試験の実行はしていない (check だけ) |
| RAG-System | `cargo check --offline --lib --tests --workspace`・`tsc -b` (`apps/frontend-web`。`package.json` の `0.5.0`・`pnpm.overrides` の `file:` を写しの中で替え、`pnpm install --offline --no-frozen-lockfile`) | **壊れる呼び出しは 1 件**: `apps/backend-rs/src/services/ai_router.rs` の `test_engines()` (`#[cfg(test)]`) の `Engines { … }` が全部の欄を並べているので、`missing fields mesh_gen and video_gen` (E0063)。ライブラリ本体は通り、試験の組み立てだけ。直し方は `..Default::default()` を足す (`Engines` は `Default` を持つ。写しで試して `--lib --tests` が通った) か、2 欄に `None`。`tsc -b` は通る (型の `Family`・`AI_SERVICE_TRAITS` を網羅する表が RAG-System の側に無い) |

- RAG-System の写しの `vendor/` は、本物の作業ツリーの `vendor/ai-chat-*` が古い (0.1.0) ので、HEAD のマニフェストの `ai-chat` v0.2.0 の資産を `gh release download` で取り直して (sha256 は `SHA256SUMS` で確認) 使った。`ai-chat-crates` の `ai-host-contract` が `ai-contract` を path で読むので、新しい `ai-contract` の上で組めることも確かめられた。
- 取り込む側の `vendor/` の差し替え (マニフェストの `release_tag`・`name`・`size`・`sha256`、RAG-System は `files` の型の tarball の `path`・`asset`・`package.json` の版・`pnpm.overrides`) は親が行う。**取り込む側を先に替えてから AI-Router を入れ替える** (古い `ai-router-client` は新しい `capabilities` を読めない)。
- ai-chat の C1 は、道具 3 つ (`ServiceKind::{VideoGen, MeshGen}`・`JobKind::{Video, Mesh}`・声の `voicevox.<数>`) を足す側で、壊れる所は無く足すだけ。RAG-System の S2d は上の 1 件の直しと、新しい `kind` を使うなら `Engines` の 2 欄の扱い。

## 見られなかったこと

- **実エンジンでの確認**: VOICEVOX・COEIROINK・TripoSR・HyperFlow・llama.cpp の router mode (`POST /models/unload`・`GET /models` の `status`・`--api-key` の扱い) のどれも、この機械には無く、模擬のエンジンだけで試験した。応答の欄の名前・状態コード・`X-API-Key` を本物が受けること・長い生成の挙動は、各段の記録の「見られなかったこと」のまま。ノートにもそう書いた。
- 管理画面の実画面 (ブラウザ) は見ていない (`renderToStaticMarkup` の試験と build まで)。
- `scripts/check-shell.sh`・`check-settings-example.py`・`hashed-locks.py check` は流していない (`shellcheck` がこの機械に無い。シェルと `apps/ai-worker` は P0b の 1 行を除き変わっていない)。
- 取り込む側の試験の実行 (`cargo test`) はしていない。check と `tsc -b` だけ。
- `own_api.rs` 冒頭のコメント (「TripoSR と HyperFlow の client は骨で NOT_YET」) は古いまま ([D](new-backends-d-2026-11-15.md) が見つけた。Release の中身には入ったが、コメントだけ)。

## 作業の場所

作業物は `~/ai-router-release-v0.5.0/` (cargo の target・写し・落とし直した資産・ログ) と `~/ai-router-release-target/` (AI-Router の target) に置いた。記録を書いたあとに、小さなログ以外を消した。
