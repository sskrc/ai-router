# CLAUDE.md

## このリポジトリは公開 (public) である

GitHub の `sskrc/ai-router` は public で、誰でも読める。commit・push したもの、Issue・PR・Release・Actions のログに書いたものは、あとで消しても写しが残ると考える。書く前に、次のものが入っていないか確かめる。

- **秘密**: トークン・パスワード・鍵・`*.secrets.env` や `.claude/settings.local.json` の中身。見本の値は、見本と分かる形で書く。
- **個人の情報**: 実名・私用のメールアドレス・大学の識別子。コミットの作者は noreply (`95078404+sskrc@users.noreply.github.com`) にする。
- **内部の構成**: Tailscale (`100.x`)・LAN (`192.168.x`) のアドレス、dev や LAN の機械・コンテナの名前、`/home/<利用者名>` の絶対パス。`docs/AI/` の記録にも書かない。例が要るときは `example.com`・`192.0.2.x` (文書用のアドレス) に置き換える。
- **直していない弱点の詳細**: 再現の手順や、届く道の詳しい説明は、直して push するまで `docs/AI/`・Issue に書かない。直すまでは利用者の手元に置く。直したあとの `prs/` の記録には、何を直したかを書いてよい。

迷ったら、commit・push の前に利用者に確かめる。

## 作業記録は `docs/AI/` に置く

調査・方針・修正内容は、会話の中だけで終わらせずに `docs/AI/` 配下のファイルに残す。
置き場所は**中身の種類**と**処理が済んだかどうか**で決まる。

```
docs/AI/
├── research/   調査結果 — 何が起きているか、どこが壊れているか (直し方は書かない)
│   ├── open/   調査しただけ。まだ直していない
│   └── done/   その調査から出た修正が全部入った (または行わないと決めた)
├── plan/       修正方針 — どう直すか。段・チェックリスト付き
│   ├── open/   着手前、または途中
│   └── done/   進捗表が全部 ✅ になった (または行わないと決めた)
└── prs/        修正内容 — 何を変えたか。実装後に書く。移動しない
```

### どのフォルダに書くか

| 頼まれたこと | 書く先 |
| --- | --- |
| 調べる・原因を突き止める・監査する | `research/open/` に 1 ファイル |
| 直し方を決める・段に分ける | `plan/open/` に 1 ファイル。元の調査にリンクする |
| 実装する | 対応する `plan/` の進捗表を更新し、終わったら `prs/` に 1 ファイル |

調査と方針を同じ依頼でやるときも**ファイルは分ける**。調査は「事実」、方針は「判断」で、
後から見直すときに寿命が違う (事実は残るが、判断は覆る)。

### 命名

`<slug>-YYYY-MM-DD.md` (例: `media-job-queue-2026-09-16.md`)。日付は書き始めた日。
一部だけ済んだ文書から残りを分けた文書は `<元の slug>-remaining-YYYY-MM-DD.md` で、日付は分けた日
(例: `video-search-remaining-2026-09-28.md`)。`-remaining` は 1 回だけ付ける。残りの文書をもう一度分けるときも、
元の slug に付け直して日付を新しくする。

### 移動のタイミング

- `plan/open/` → `plan/done/` … 進捗表の全項目が ✅ になったとき
- `research/open/` → `research/done/` … その調査から出た修正が全部入ったとき
- 行わないと決めたものも `done/` に移す。本文の先頭に「行わない」と理由を書く
- 一部だけ済んだ場合は**分ける**。
  - 済んだ部分は元の名前のまま `done/` に移す。コードのコメントが元の名前で指しているのは実装済みの設計なので、名前は済んだ側に残す。
  - 残りは `<元の slug>-remaining-YYYY-MM-DD.md` として `open/` に置く。
  - 2 つの文書は互いにリンクする。

`prs/` の中身は移動しない。「いつ何を変えたか」の記録なので、時系列に積む。

### 進捗のマーキング

複数項目を直すときは、先に一覧表 (`plan/`) を作り、**1 件直して検証が通るごとに** ✅ を付ける。
まだ直していない項目に ✅ を先書きしてはいけない。

### コードからの参照

コード中のコメントから文書を指すときは**ファイル名だけ**を書く。パスは書かない。

```rust
// ...を踏まえてここは同期しない (sqlite-writer-holds-2026-10-06.md)。
```

`open/` と `done/` の間で文書が動くので、パスを書くと腐る。
項目番号で指す常設の表は置かない (2026-10-13 に `remaining.md` を廃止した。経緯は `docs/AI/README.md`)。
解決済みの話をコードのコメントから指すときは、その修正の `prs/` の文書名を書く。

### コミット

文書は、それが説明している修正と**同じコミット**に入れて push する。
`docs/AI/` を後回しにしない。
実装とテストが完了したら、明示的な指示を待たずに commit と push まで自動で行う。

### 動いているものを最新にする

コードを変えたら、**commit と push のあと、明示的な指示を待たずに**、動いている AI-Router (この機械の LXD コンテナ `ai-router-dev`) を最新にして再起動する。「試験は通ったが動いているものは古い」で終わらせない。

- コンテナの `/opt/ai-router` は、このリポジトリの作業ツリーそのもの (`dev-source` のマウント)。写し直しは要らない。ビルドは `setup/container/60-builds.sh` の dev の手順と同じに、ビルド用の利用者 `ai-dev-build` で行う (root でツリーの中をビルドしない)。`/usr/local/bin/ai_router` はビルド先 `/var/lib/ai-router-state/dev/rust-target/release/ai_router` への symlink なので、ビルドして再起動すれば入れ替わる。
- 変えたものに応じて:
  - **Rust** (`apps/backend-rs/`): `ai_router`・`ai_router_image` をビルドし直し (`ai-router-core` の別の bin、`embedding_service`・`whisper_service` などを変えたらそれも)、`systemctl restart ai-router` (と、変えた bin のユニット)。
    ```sh
    lxc exec ai-router-dev -- bash -c 'S=/var/lib/ai-router-state/dev H=$S/build-home TC=$S/rust-toolchain; cd /opt/ai-router/apps/backend-rs &&
      setpriv --reuid=ai-dev-build --regid=ai-dev-build --init-groups --no-new-privs -- env -i HOME=$H TMPDIR=$H/tmp \
        PATH=$TC/bin:/usr/local/bin:/usr/bin:/bin LANG=C.UTF-8 CARGO_HOME=$H/cargo CARGO_TARGET_DIR=$S/rust-target \
        cargo build --release --locked -p ai-router --bin ai_router --bin ai_router_image && systemctl restart ai-router'
    ```
    `rust-toolchain/.stamp` が `rustc -vV` の hash と違うときは、`60-builds.sh` の `cargo_build` のとおり写し直してから。
  - **管理画面** (`apps/ai-router-admin`・`apps/ai-types`): `60-builds.sh` の `build_admin_ui` の dev の道 (ビルド用の利用者の写しで `pnpm build` し、`publish_ai_router_admin`)。
  - **セットアップ・設定の形・ユニット**: 利用者に確かめてから `./ai-router-setup.sh --dev` (dev の設定ファイル `ai-router-dev.toml` は git の外。無ければ流さない)。
  - **文書だけ**: 再起動は要らない。
- 再起動のあと、`curl -fsS http://127.0.0.1:<port>/healthz` が `{"status":"ok",...}` で、`journalctl -u ai-router` に error・panic が無いことを見る。`router.db` の形を変えたときは、先に `router.db` をコンテナの中に写しておく。
- 入れたこと (日時・コミット・再起動したユニット・`/healthz`) を、その修正の `prs/` の文書に書く。入れられなかったときは、理由をそこと報告に書く。
- 本番のコンテナ `ai-router` が別の機械にあっても、そちらは利用者の仕事 (Release とインストーラで入れる)。ここで触るのは `ai-router-dev` だけ。

## Release を作る

コード (Rust・管理画面・`apps/ai-types`・セットアップ・`deploy/`) を変えて `ai-router-dev` を最新にしたら、**明示的な指示を待たずに** Release まで作る (2026-12-12 の利用者の指示)。文書だけの変更では作らない。

- 版: 前の Release (`git tag --sort=-creatordate`) からの変更で決める。足したもの・振る舞いや wire の変更は minor (`0.x.0`)、直しだけは patch (`0.x.y`)。
- 上げる所: `apps/backend-rs/Cargo.toml` の `[workspace.package] version` と `cargo update -w` (`Cargo.lock`)、`apps/ai-types`・`apps/ai-router-admin` の `package.json`、`docs/api/reference.md` の `/healthz` の例。
- README に「vX.Y.Z の変更 (前の版から)」を書く。取り込む側 (RAG-System) が直す所 (欄が増えた型・意味が変わった欄) を必ず書く。
- 版を上げたコミットで `cargo test --workspace` を流し、push し、注釈つきのタグ `vX.Y.Z` を push する。
- 資産: タグの `git archive` を空のディレクトリに 2 回出し、それぞれで `pnpm install --frozen-lockfile` と `scripts/pack-packages.sh` を流して `SHA256SUMS` が同じことを見る。`gh release create vX.Y.Z --verify-tag` で 3 つ (crate の束・types の tgz・`SHA256SUMS`) を上げる。
- 版を上げたら `ai-router-dev` を作り直し、`/healthz` の `version` が新しい版であることを見る。
- 記録は `docs/AI/prs/release-vX-Y-Z-YYYY-MM-DD.md` (URL・タグ・コミット・資産の大きさと sha256・取り込む側の注意・dev に入れたこと)。
- RAG-System の issue が新しい版を待っているなら、その issue に Release を書く。

## このリポジトリについて

AI-Router は、2026-11-02 に RAG-System (`sskrc/RAG-System-2`) から分けたリポジトリである。分けた経緯と、元のリポジトリに残したものは [docs/AI/prs/repo-split-2026-11-02.md](docs/AI/prs/repo-split-2026-11-02.md) にある。

- 分ける前の記録のうち、このリポジトリのコードや文書が名指すものは `docs/AI/` に**写して**ある。一覧は `docs/AI/imported-from-origin.txt`。写しは分けた時点のもので、元のリポジトリの文書とは別に変わる。写しの中の他の文書へのリンクは、元のリポジトリにあるものを指すので、`scripts/check-doc-links.py` は写しを読まない。ここで新しく書いた記録は読む。
- 分けた後の作業の記録は、このリポジトリの `docs/AI/` に書く。RAG-System の側の作業は、そちらの `docs/AI/` に書く。両方に関わる話は、それぞれに書いて互いの文書名を言う (パスでなくファイル名だけ)。
- `apps/backend-rs/core/` (`ai-router-core`) は RAG-System の `rag-core` の写しで、このあと別々に直される。ずれて困るものは、同じ内容であることを見る試験を両方に置く (一覧は repo-split の記録の「ずれの恐れがある写し」)。片方を直したらもう片方も見る。
- インストーラ (`ai-router-setup.sh`・`setup/`) は 2026-11-07 にこのリポジトリへ移した ([docs/AI/prs/installer-2026-11-07.md](docs/AI/prs/installer-2026-11-07.md))。**AI-Router だけ**を入れる (RAG-System の「ノードの役割」の考えは持たない)。RAG-System のインストーラは AI を入れない。コンテナは AI-Router 専用 (本番 `ai-router`・dev `ai-router-dev`)。`setup/constants.json` と `scripts/setup/gpu_probe.py` は `ai-router-core` も読む (原本はここ)。
- インストーラを変えたら、`cargo test --workspace` (`core/src/setup_script.rs` と `router/src/setup_files.rs` が書き出しを読む)・`scripts/check-shell.sh`・`python3 -m unittest discover -s scripts/tests` を通す。ユニット・設定・利用者の名前は `ai-` 接頭辞 (`rag-` は RAG-System のもの)。移行・後方互換のコードは書かない。
- RAG-System が取るもの (crate の tarball・画面のパッケージ・`SHA256SUMS`) は Release の資産で、`scripts/pack-packages.sh` が作る。native-stack の束はこのリポジトリの Release (`native-stack-<日付>`) で、`scripts/assets-dist.py` が取る。タグ・Release の作成は通常のコミットのあと (手順は上の「Release を作る」)。GitHub の秘密・鍵・課金・ブランチ保護は触らない (利用者の仕事)。
- チャット (ハーネス・組み込みツール・MCP・短いトークン・chat-ui・SDK・最小の例・コードの実行環境・yt-dlp) は、RAG-System (`sskrc/RAG-System-2`、手元は `~/Desktop/RAG-System-2`) のもので、このリポジトリには無い。2026-11-14 の A1 で別のリポジトリ `sskrc/ai-chat` へ分けたが、2026-11-20 に ai-chat を廃止して RAG-System へ戻した (RAG-System の `ai-chat-move-back-2026-11-20.md`)。チャットの移転先として `sskrc/ai-chat` を案内しない (sskrc/ai-router#6)。AI-Router の中にあった `chat/` の木と、ターン API (`router/src/turns`)・短いトークン・`[turns]`・`[harness]` は A1 で消した ([docs/AI/prs/chat-product-split-a1-2026-11-14.md](docs/AI/prs/chat-product-split-a1-2026-11-14.md))。AI-Router は GPU とモデルの基盤だけで、エージェントを持たない。`chat/` を作り直さない (番人 `the_chat_is_not_in_ai_router`)。 チャットの道具・ハーネスの文書 (ここにあった `docs/AI_Chat.md`) も今は RAG-System の `docs/AI_Chat.md`・`docs/chat-harness.md` にある ([docs/AI/prs/docs-cleanup-v2-2026-11-15.md](docs/AI/prs/docs-cleanup-v2-2026-11-15.md) で ai-chat へ移し、そこから RAG-System へ戻った)。AI-Router の文書には、チャットのことを「チャットは RAG-System のもの」の 1 節と、AI-Router が出す互換 API の事実だけを書く。
