# CLAUDE.md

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

## このリポジトリについて

AI-Router は、2026-11-02 に RAG-System (`sskrc/RAG-System-2`) から分けたリポジトリである。分けた経緯と、元のリポジトリに残したものは [docs/AI/prs/repo-split-2026-11-02.md](docs/AI/prs/repo-split-2026-11-02.md) にある。

- 分ける前の記録のうち、このリポジトリのコードや文書が名指すものは `docs/AI/` に**写して**ある。一覧は `docs/AI/imported-from-origin.txt`。写しは分けた時点のもので、元のリポジトリの文書とは別に変わる。写しの中の他の文書へのリンクは、元のリポジトリにあるものを指すので、`scripts/check-doc-links.py` は写しを読まない。ここで新しく書いた記録は読む。
- 分けた後の作業の記録は、このリポジトリの `docs/AI/` に書く。RAG-System の側の作業は、そちらの `docs/AI/` に書く。両方に関わる話は、それぞれに書いて互いの文書名を言う (パスでなくファイル名だけ)。
- `apps/backend-rs/core/` (`ai-router-core`) は RAG-System の `rag-core` の写しで、このあと別々に直される。ずれて困るものは、同じ内容であることを見る試験を両方に置く (一覧は repo-split の記録の「ずれの恐れがある写し」)。片方を直したらもう片方も見る。
- インストーラ (`ai-router-setup.sh`・`setup/`) は 2026-11-07 にこのリポジトリへ移した ([docs/AI/prs/installer-2026-11-07.md](docs/AI/prs/installer-2026-11-07.md))。**AI-Router だけ**を入れる (RAG-System の「ノードの役割」の考えは持たない)。RAG-System のインストーラは AI を入れない。コンテナは AI-Router 専用 (本番 `ai-router`・dev `ai-router-dev`)。`setup/constants.json` と `scripts/setup/gpu_probe.py` は `ai-router-core` も読む (原本はここ)。
- `apps/backend-rs/router/turns-frozen/` は、`router/src/turns` が読むチャットのハーネスと host-contract の凍結の写しで ([README](apps/backend-rs/router/turns-frozen/README.md)、[docs/AI/prs/chat-product-split-freeze-2026-11-08.md](docs/AI/prs/chat-product-split-freeze-2026-11-08.md))、A1 で `turns` と一緒に消す。**直さない**。生きた側は `chat/apps/backend-rs/{harness,host-contract}`。
- インストーラを変えたら、`cargo test --workspace` (`core/src/setup_script.rs` と `router/src/setup_files.rs` が書き出しを読む)・`scripts/check-shell.sh`・`python3 -m unittest discover -s scripts/tests` を通す。ユニット・設定・利用者の名前は `ai-` 接頭辞 (`rag-` は RAG-System のもの)。移行・後方互換のコードは書かない。
- RAG-System が取るもの (crate の tarball・画面のパッケージ・`SHA256SUMS`) は Release の資産で、`scripts/pack-packages.sh` が作る。native-stack の束はこのリポジトリの Release (`native-stack-<日付>`) で、`scripts/assets-dist.py` が取る。タグ・Release の作成は通常のコミットのあと。GitHub の秘密・鍵・課金・ブランチ保護は触らない (利用者の仕事)。
- 共通の部品 `@sskrc/ui-kit` は、2026-11-07 に別のリポジトリ `sskrc/ui-kit` (手元は `~/Desktop/ui-kit`) へ分けた ([docs/AI/prs/ai-router-rag-remnants-rn9-2026-11-07.md](docs/AI/prs/ai-router-rag-remnants-rn9-2026-11-07.md))。このリポジトリは、その Release の tarball を `ui-kit-assets.manifest.json` で固定して `vendor/ui-kit/` に置き (`scripts/assets-dist.py`)、`pnpm.overrides` の `file:` で読む。キットを直すのは ui-kit のリポジトリで、ここには写しを置かない。新しい版を取る手順は `docs/setup.md` の「共通の部品 (ui-kit)」。
- `chat/` は、チャット (ハーネス・呼び手の取り決め・chat-ui・SDK・最小の例・`deploy/code-sandbox`・`deploy/yt-dlp`) の木で、別のリポジトリ `sskrc/ai-chat` の根に当たる (2026-11-07 の C0、[docs/AI/prs/chat-product-split-c0-2026-11-07.md](docs/AI/prs/chat-product-split-c0-2026-11-07.md))。自分の Cargo と pnpm の workspace を持ち、`apps/` から読んでよいのは `ai-contract`・`ai-router-client`・`llm-wire`・`ui-kit` だけ (一時の例外は番人の試験に、外れる段つきで並べてある)。`apps/backend-rs` の workspace は harness を members に持たず、`router` が path 依存で読む (A1 まで)。両方の workspace を流す。
