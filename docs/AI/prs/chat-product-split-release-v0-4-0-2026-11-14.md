# Release `v0.4.0` を切った: A1 でチャットの機能を外した版 (2026-11-14)

方針 [chat-product-split-2026-11-07.md](../plan/open/chat-product-split-2026-11-07.md) の A1・S2 の行。外した中身は [chat-product-split-a1-2026-11-14.md](chat-product-split-a1-2026-11-14.md) の「取り込む側 (Release) への影響」、前の Release の切り方は [ai-router-release-v0.3.0-2026-11-09.md](ai-router-release-v0.3.0-2026-11-09.md)。

利用者の許可 (親のエージェントを通して。「Releaseの許可をだします」): このリポジトリのタグ `v0.4.0` を打つこと・GitHub Release `v0.4.0` を作ること・資産を載せること。ほかのリポジトリ・秘密・設定には触れていない。crates.io と npm には出していない。

進捗表の ✅ は付けていない (親が付ける)。

## 何を上げたか

破壊的変更を含む版なので、v0.3.0 の次を 0.4.0 にした (全 package が同じ X.Y.Z、タグと版を同じ数に)。互換の別名・旧い版を救う道は足していない。

| 項目 | 値 |
| --- | --- |
| URL | <https://github.com/sskrc/ai-router/releases/tag/v0.4.0> |
| 題 | `v0.4.0 — AI-Router の crate と型 (チャットの機能を外した版。v0.3.0 から壊れる)` |
| タグ | `v0.4.0` (注釈つき。タグのオブジェクト `e5c9abce8c20f32fba8ee0d92ea16c1ff030c0ad`) |
| コミット | `7b5086ef3b8fe0fb93c424801803223f4164d31b` (版を 0.4.0 にするコミット。push 済みの `main` の HEAD) |
| ノート | v0.3.0 と同じ形: 資産・取り方・取り込む側が先に替える順番・壊れるもの |

| 資産 | 大きさ | sha256 |
| --- | --- | --- |
| `ai-router-crates-v0.4.0.tar.gz` | 150,096 バイト | `445467f6f456ed544690815ea948d43a0969f1c6dd8e7ea32d0ca5a2de9a2152` |
| `sskrc-ai-router-types-0.4.0.tgz` | 6,476 バイト | `55ba563069a4c5d9cc41006acfb875bbcf31632d635c7130ad5ad55b878f8d45` |
| `SHA256SUMS` | 195 バイト | `8de19f6d044cd8f539415745ff35144813d544937cf2ee462d19f35b8cdd75ec` |

資産の一覧は v0.3.0 と同じ 3 つ。crate の tarball は `ai-contract`・`ai-router-client`・`llm-wire` と `deploy/ai-services.json` (展開すると `ai-router/apps/backend-rs/{contract,router/client,llm-wire}`。`Cargo.lock` は 163 パッケージ)。型の tarball の `exports` は 4 行 (`aiSettings`・`arbiter`・`userJobs`・`testing/routerSource`) で、`turn`・`chatTools`・`hostTools` は無い。大きさが v0.3.0 (156,319・12,071) より小さいのは、A1 で消えたものの分。

## 版を直した場所

`rg '0\.3\.0'` で全部探し、版そのものを表すものだけを直した。

| 場所 | 変更 |
| --- | --- |
| `apps/backend-rs/Cargo.toml` | `workspace.package.version` 0.3.0 → 0.4.0 |
| `apps/backend-rs/Cargo.lock` | workspace の 5 つ (`ai-contract`・`ai-router-client`・`ai-router-core`・`ai-router`・`llm-wire`) の版だけ (`cargo update -w --offline`。`ai-harness`・`ai-host-contract` は A1 で消えたので v0.3.0 の 7 つより 2 つ少ない) |
| `apps/ai-types/package.json` | `version` 0.3.0 → 0.4.0 (`pnpm-lock.yaml` は workspace の中が `workspace:*` なので動かない) |
| `README.md` | 「呼び手のアプリが取るもの」に「v0.4.0 の破壊的変更」の節を足した (CHANGELOG の代わり。CHANGELOG のファイルは無い) |

触らなかったもの: `scripts/pack-crates.sh`・`pack-packages.sh`・`check-pack-crates.sh` の注と `docs/ai-router.md`・`README.md` の `v0.3.0` (v0.3.0 の Release を指す記録の名前や「v0.3.0 から入らない」の文で、版そのものではない)、`apps/ai-worker` の `cuda-toolkit 13.0.3.0` など (別の版)。`pack-crates.sh` は Cargo.toml の版を読んで tarball の名前と各 crate の `version` に書く。

## 確かめたこと (タグを打つ前)

- `cargo check --workspace --locked`・`cargo build --release -p ai-router --locked`: 通る。
- `cargo test --workspace --locked --no-fail-fast`: 817 件が通る (失敗 0、ignore 0。A1 の記録の 816 より 1 件多いが、A1 の後に足された分と思われ、版の変更の影響ではない)。guards・指紋・doc 検査を含む。
- `scripts/check-pack-crates.sh`: OK (外の workspace の下で 3 つを path で組み、tarball の workspace の中で `llm-wire` の 102 件が通る。tarball に 3 つのほかの crate が無いことも見る)。
- `scripts/vendor-packages.py check`: OK。`scripts/check-doc-links.py` (73 files, 0 broken)・`scripts/check-code-doc-refs.py`: OK。`python3 -m unittest discover -s scripts/tests` 24 件。
- **再現性**: タグのコミットを `git archive` で空のディレクトリに出し (`vendor/ui-kit/` の tarball を写して `pnpm install --frozen-lockfile --offline`)、`scripts/pack-packages.sh` を 2 回 (別の出し先に) 流した。`SHA256SUMS` が同じバイトで、2 つの資産の sha256 は上の表のとおり。
- `pack-packages.sh` の `exports` の検査 (exports の指す先が tarball にある) は通った。

## Release を上げたあとの確かめ

`gh release download v0.4.0` で空のディレクトリに落とし直した。`sha256sum -c SHA256SUMS` が 2 つとも OK。3 つとも、手元で作ったものと `cmp` で同じバイト。`gh release view` で、資産が 3 つ・大きさが上の表と同じ・下書きでも先行版でもないことを見た。タグ `v0.4.0` のコミットは `7b5086e` (`git rev-parse v0.4.0^{commit}`)。

## 取り込む側の確認 (v0.4.0 に替えたときに壊れるもの)

`git archive HEAD` で出した写しに v0.4.0 の tarball を展開して (本物の作業ツリーは書き換えていない)、v0.3.0 の `vendor/` の代わりに差し替えた。写しは ai-chat の HEAD `1946fbb` と RAG-System の HEAD `1d2a7c53` (S2a を含む)。

| 取り込む側 | 流したもの | 結果 |
| --- | --- | --- |
| ai-chat | `cargo check --workspace --all-targets` (`Cargo.lock` の 3 行の版だけが動く)・`cargo test -p ai-chat-server -p ai-chat-client` | **壊れる呼び出しは 0**。check は通り、試験は 382 件が通る (失敗 0)。最初の流しで落ちた 5 件 (`run_code` の試験) は、私が `TMPDIR` を長いパスにしたために unix socket の名前が `SUN_LEN` を超えたもので、短いパスにして直した (v0.4.0 とは無関係) |
| RAG-System | `cargo check --lib --tests` (`Cargo.lock` の 2 行の版だけが動く)・`cargo test --lib services::` | **壊れる呼び出しは 0**。check は通り、`services::` の 151 件が通る (失敗 0)。S2a (`1d2a7c53`) で `router_user.rs` から `session_tokens` の使い手が消えているので、A1 の記録が壊れると言った所は、もう無い |

- RAG-System の `services/fake_router.rs` の `capabilities` の JSON は `"tools": {...}` を持つ (チャットサーバーの答えの形の名残)。v0.4.0 の `Capabilities` は `deny_unknown_fields` を付けていないので、余った欄は読み飛ばされ、試験は通った。偽物から `tools` を消すかは RAG-System 側の判断 (消さなくても動く)。
- A1 の記録の「取り込む側」の表と一致した。ai-chat は `turns`・`session_tokens`・`Capabilities.tools`・`tool_policy` を使わず、RAG-System は S2a で替わっている。
- 取り込む側の `vendor/` を v0.4.0 に差し替える作業は、親が行う。資産の表 (`ai-router-assets.manifest.json`) の `release_tag`・`name`・`size`・`sha256` を v0.4.0 の値にし、RAG-System は `files` の型の tarball の `path`・`asset` も `0.4.0` にする (`package.json` の版・`pnpm.overrides` の `file:` も)。

## 見られなかったこと

- `scripts/hashed-locks.py check` は、手元の uv が 0.11.19 (CI は 0.13.5) で、`uv export --frozen` が失敗して通せなかった。この版の変更は `apps/ai-worker` と `locks/` に触れていない (`uv.lock`・`locks/*.txt` は変わっていない) ので、影響は無いはず。
- `scripts/check-shell.sh` と `check-settings-example.py` は流していない (版の変更の範囲外)。
- ai-chat の `cargo test --workspace --all-features` の全部と RAG-System の `cargo test` の全部は流していない (流したのは上の表の範囲)。実機 (dev) での確かめは、親の指示を待つ。
- GitHub の Release の画面上の「Latest」の印は見ていない (`gh release view` の項目に無かった)。v0.3.0 のときと同じなら `v0.4.0` が Latest になる。`scripts/assets-dist.py` は manifest の `release_tag` で名指すので、native-stack の取り方は変わらない。

## 作業の場所

作業物は `~/ai-router-release-v0.4.0/` (cargo の target・写し・落とし直した資産・試験のログ) に置いた。記録を書いたあとに消す。
