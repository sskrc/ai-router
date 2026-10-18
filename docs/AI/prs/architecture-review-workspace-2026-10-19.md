# バックエンドを Cargo の workspace にし、AI ノードは rag-core だけを組むようにした (段 O9b、2026-10-19)

方針: [architecture-review-2026-10-16.md](../plan/done/architecture-review-2026-10-16.md) の段 O9 の後半 (AR-105)。前の段: `architecture-review-support-table-2026-10-19.md` (O9a)。

AI ノード (`RAG_NODE_ROLE=ai`) の whisper のために、バックエンドのクレート全体をビルドしていた (AR-105)。

- Cargo.toml は 1 パッケージ `fs` だけだった。`whisper_service` は、`fs::*` の薄い包みのバイナリだった。
- AI ノードの `cargo build --bin whisper_service --bin rag_convert_run` も、FUSE・HTTP API・SQLite・アーカイブの読み手などを含む 16 万行のクレートと 440 のパッケージを組んでいた。

## 変えたこと

- **2 つのクレートの workspace にした**。
  - **rag-core** (`apps/backend-rs/core/`): whisper サービスが使う範囲。common の 38 モジュールで、試験まで含めてバックエンドのほかの層を参照しない閉じた集合 (約 2.5 万行)。設定と環境・HTTP のクライアント・GPU の調停とインベントリ・変換器と仲介・ネイティブのバイナリ・文字起こし・ログなどで、`whisper_service` (旧 `workers::whisper_service`) とバイナリ `whisper_service`・`rag_convert_run` もここに入れた。
  - **fs**: バックエンド。rag-core のモジュールを `common::*` として再エクスポートするので、バックエンドのコードの `crate::common::env` などはそのまま。
  - rag-core の依存は、使うものだけ (207 パッケージ。fs は 442)。
- **試験の補助は feature `test-support`**。rag-core の中の、バックエンドの試験も使う補助と差し替えの口 (`env::set_for_test`・`converter::skipped`・`converter_sandbox::with_test_view` と、それが読む試験の見え方、試験の変換器の利用者、broker の試験の口 `convert_broker::test_broker`、`setup_script`・`source_scan` など) は、`#[cfg(any(test, feature = "test-support"))]` にした。
  - fs は dev-dependency でだけ、この feature を付ける。本番のビルドには入らない (`cargo tree` の通常の辺に `test-support` は 0 件)。
  - 本番のコードを走査する番人 (`source_scan::production_lines` と http の `without_test_code`) は、この属性の付いた項目も試験のコードとして飛ばす。
- **ソースを走査する番人は両方のクレートを見る**。
  - `source_scan::rust_sources` は `src/` と `core/src/` を、バックエンドのディレクトリからのパス (`src/api/files.rs`・`core/src/env.rs`) で返す。
  - 番人の一覧のパス (変わる static の名簿・子を起動するファイル・AI のクライアントを使うファイル・返事を上限付きで読むファイル・console に書くファイル) を、この形に揃えた。
  - 設定の表の検査 (`scripts/check-settings-registry.sh` と走査の awk) も、両方のクレートと `core/src/settings.rs` を読む。
- **rag-core に入れなかったもの**: 画像まわりのモジュール (サムネイル・ImageMagick・EXIF の向き・メディアの調べ・字幕など) は、rag-core の試験の閉包にだけ現れた。そこで、それを使う変換器の試験 3 件を、バックエンドの `common::converter_media_tests` に移した。rag-core は image などを組まない。
- **セットアップ**: AI ノードは `cargo_build -p rag-core --bin whisper_service --bin rag_convert_run`、メインのノードは `cargo_build --workspace --bins`。CI の backend のジョブは `--workspace` で試験・型検査・clippy を流す (`--bins` が rag-core を feature 無しで組むので、AI ノードのビルドも見る)。
- 生成する TS の見出し・フロントの試験が読む `media_types.rs`・文書 (docs/architecture.md の内部構成、docs/setup.md の AI ノード) と、過去の調査の文書のリンクを、新しい場所に直した。

## 確かめたこと

- `cargo check --workspace --all-targets`・`cargo clippy --workspace --all-targets -- -D warnings` が警告 0 件で通った。試験は fs が 1,315 件、rag-core が 268 件で、合わせて分ける前と同じ 1,583 件が通った。
- AI ノードのビルド (`cargo build --release --locked -p rag-core --bin whisper_service --bin rag_convert_run`) は、空の target から 47 秒で終わった (4 並列)。`whisper_service` は 10 MB、`rag_convert_run` は 3 MB。
- 設定の表の検査・中継の経路の検査・文書のリンクの検査・フロントの `serverThumbnailExtensions` の試験・TS の型の生成 (見出しの 1 行だけ変わった) が通った。
- **入れる手順 (AI ノードのセットアップ) は流していない。** AI ノードの環境が無い。

## 行わないと決めたもの

- **whisper サービスのバイナリを配ること** (方針の「バイナリとして配る」) は行わない。
  - 配ったバイナリは、それを作った版のバックエンドとしか約束事が合わない。rag-core (設定・HTTP のクライアント・変換器など) を変えるたびに、リリースの束を作り直して上げる手間が要る。
  - AI ノードが rag-core だけを 1 分足らずで組めるようになったので、残る手間は Rust の toolchain を入れることだけになった。
  - 開発の段階で rag-core がよく変わる今は、toolchain を入れる手間のほうが小さい。
- AI サービスの約束事 (`/api/ai/status`・load・unload) を、Python の `main.py` と Rust の whisper サービスが別々に持つことは、調査に残した (AR-105 の残り)。
