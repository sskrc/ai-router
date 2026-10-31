# AI-Router の骨組み (段 R1、2026-11-01)

方針: [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の R1。設計は §5・§6・§10。調査: [ai-router-current-state-2026-11-01.md](../research/open/ai-router-current-state-2026-11-01.md)。利用者向けの文書は [docs/ai-router.md](../../ai-router.md)。

## 何を変えたか

`apps/backend-rs/router/` に新しいクレート `ai-router` (バイナリ `ai_router`) を作り、workspace の `members` に足した。頼るのは `rag-core` だけで、`fs` には頼らない。`rag-core` は変えていない。

- **設定** (`config.rs`): TOML 1 つに `listen` (必須)・`data_dir` (必須、絶対パス)・`public_url` (任意)。知らないキーはエラー。環境変数は読まない。
- **データベース** (`db.rs`・`schema.sql`): `<data_dir>/router.db`、スキーマは `schema.sql` の 1 本。別の形のファイルは開くときに `SchemaMismatch` で止める (比べ方は `fs` の `stores/db.rs` の DDL 比べと同じ。`fs` は使えないので小さく写した)。ディレクトリ 0700・ファイル 0600 で作る。サーバーと CLI が同じファイルを開き、WAL にする。
  - 表は 3 つ: `tokens` (id・名前・SHA-256・方針の JSON・作った時刻・取り消した時刻)・`endpoints` (`AiEndpoint` の行を JSON で、順番つき)・`bundles` (名前と行の id の配列)。
- **方針** (`policy.rs`): 方針 §5 の欄を全部持つ型 `Policy` (`models`・`services`・`external_providers`・`default_class`・`max_class`・`concurrency`・`tools`・`mcp_servers`・`files_bytes`・`files_ttl_seconds`・`rate_per_minute`・`cors_origins`)。まだ使わない欄も持つ。クラスは `rag_core::arbiter::gpu::LeaseClass` をそのまま使う。サービスの系統 `ServiceKind` は、エンドポイントの表のサービス名 (`yomitoku`・`face`・`kokoro` …) から引く 1 つの表で、`deploy/ai-services.json` の名前に引けないものがあれば試験が落ちる。
- **トークン** (`tokens.rs`): `air_` と 32 バイトの乱数 (URL-safe base64)。SHA-256 だけを保存する。照合は、出された値の SHA-256 を、保存した全部のハッシュと `subtle` の定数時間比較で、途中で抜けずに比べる。取り消したトークンも同じ比較をしてから断る。名前は取り消していないトークンの中で 1 つだけ。
- **エンドポイントの表** (`endpoints.rs`): `rag_core::config::AiEndpoint` の形のまま。取り込みは、RAG-System の読み方 (読めない行を黙って落とす) と違い、厳密にした: 形の違う行・知らないサービス・URL のない行・同じ id・空の表は、行の番号を挙げて断り、表は変わらない。正規化と検査は `rag_core::config` の `normalize_ai_endpoints`・`check_ai_endpoints` をそのまま使う。置き換えは 1 つのトランザクション。
- **束** (`bundles.rs`): `{name, rows}` の配列。名前は行の id と重ならないこと (方針の `models` が行と束を同じ名前で数えるため)、中の行は `model` を持つ LLM の行であること。
- **死活** (`liveness.rs`): 裏の巡回 1 つが 15 秒ごとに、表のサーバー (サービスと URL の組) を 2 秒の待ちで並行に調べ、結果を置く。要求の中では調べない。LLM は `LlmServer::probe`、YuE2-Turbo は `Yue2Turbo::load`、ほかは `AiService::probe` で、RAG-System の `services::liveness` と同じ道具を使う。巡回のたびに表を読み直すので、CLI で取り込んだ行は再起動なしで調べられる。
- **HTTP** (`api.rs`): `GET /healthz` (認証なし)。ほかは認証の層の後ろ。`Authorization: Bearer` か `x-api-key` で受ける。無い・違う・取り消し済みは同じ `401 invalid_token`。ルーターに無い道も、トークンが無ければ 401。
- **`GET /v1/capabilities`** (`capabilities.rs`): 方針で絞った行・束・系統・クラス・上限・死活・ツールの方針・MCP のサーバー。URL・グループ・API キーは出さない。
- **管理の CLI** (`cli.rs`): `serve`・`token create --name --policy`・`token list`・`token revoke`・`endpoints import`・`bundles set`。ファイルの代わりに `-` で標準入力。新しいトークンは標準出力にだけ出す。`serve` は SIGINT・SIGTERM で止まり (PID 1 で動くユニットでも止まるように、シグナルを自分で受ける)、最初に `forbid_inspection` を呼ぶ (行の API キーをメモリに持つため)。
- **番人** (`guards.rs`): クレートのソースと `Cargo.toml` に `fs` への依存・使用が無いこと、環境変数を読まないこと。
- `docs/ai-router.md` を作り、`docs/architecture.md` の workspace の説明に足した。`Cargo.lock` は追加だけ (新しい依存は `toml` とその部品。ほかは既に木にあったもの)。

## 方針と違うところ・決めたこと

- **束の形**: 方針は B2 が `llm_bundles` を `rag-core` に置くとしている。B2 はまだ入っていないので、R1 は束を名前と行の id の配列だけにして、AI-Router の DB に置いた。R2 は B2 の型に合わせて読み替える。
- **`models` は全サービスの行を id で数える**。方針の表は「使える行と束」とだけ書いている。LLM でない行 (OCR など) も、`services` に系統があり、`models` に id か `*` があるときだけ見える。
- **`default_class` を省いた方針ファイル**は、`max_class` と同じにする (`max_class` だけ `user_job` と書いたとき、既定の `interactive` が上限を超えて断られるのを避ける)。両方を書いて食い違えば断る。保存した方針は両方を持つ。
- **管理のトークン**は、方針 §5 の表に無いので作っていない。`/admin/...` は段 R3 で要る (管理のトークンだけ) ので、そのとき欄を足すか決める。
- 取り込みに `-`・ファイルのどちらも使えるようにした。方針の文は「JSON」とだけ書いている。

## 確かめ方

- `cargo test -p ai-router`: 35 件通過 (方針 6・トークン 4・表 2・束 2・死活 3・capabilities 3・HTTP 3・CLI 5・設定 2・DB 3・番人 2)。
  - トークンの照合: 正しい・違う (空・大文字にした・長すぎる)・取り消した。DB に秘密そのものが無いこと。
  - `capabilities` が方針で絞られる: 系統・id・公開 API の行・束の中の行。アドレス・グループ・キーが答えに無いこと。同じ表で 2 つのトークンが別の答えを得る。表を入れ替えた次の要求が新しい表を返す。
  - スキーマが違う DB で止まる (`db::tests`・`cli::tests`)。
- `cargo clippy -p ai-router --all-targets -- -D warnings`: 警告 0 件。
- 実機の通し (ホスト、ビルドした `ai_router`): 設定を書き、`token create` (標準出力はトークン 1 行だけ)・`endpoints import`・`bundles set`・`token list` を流し、`serve` を起動して、`/healthz` が 200、トークン無しの `/v1/capabilities` が 401、`Authorization` と `x-api-key` の両方で 200、15 秒後の巡回でホストの Ollama が `up`・止まっている OCR が `down`、`token revoke` の直後のトークンが 401、SIGTERM で止まることを確かめた。サーバーのログにトークンも行のキーも出ていない。

## 全体の確認

- `cargo test -p fs --lib`: 1596 件通過・3 件失敗。失敗は、前から落ちる 2 件 (`a_child_cannot_read_the_workers_environment`・`pdftotext_and_soffice_give_the_text_through_the_converter`) と、触っていない `services::user_jobs::tests::a_job_reserves_the_disk_until_its_work_is_over` (`room for the first: OutputQuota`。ほかの列のセッションの作業ツリーの書きかけか、空き容量に依る試験か。R1 の変更はこのクレートに入らない)。
- `scripts/check-doc-links.py`: 壊れたリンク 0 件。`scripts/check-code-doc-refs.py` は前からの 2 件 (`webvensimEmbed.ts`・`sqlite_preview.rs`) だけ。

## 残したこと

- R1 が動かすのは `capabilities` までで、方針の欄の多くは中身を持つだけ (`docs/ai-router.md` の「今の段で効くのは…」)。クラスへの引き下げと同時実行数・回数の上限は R2、仮置きは R5、ツールと MCP は R6。
- HTTPS・セットアップのユニットは R7。それまでの `serve` は平文なので、閉じた経路だけに向ける。
- `music-gen` の行の死活は状態の API だけを見る。RAG-System の巡回は、作れるものの答え (`/api/ai/music`) も確かめる。R5 で足す。
- `rag-core` の `Clients::new` は `FS_COLLABORA_ACCEPT_INVALID_CERTS` を読む (AI-Router には関係のない env)。`rag-core` を変えられない列だったので、そのままにした。
- メインノードのセットアップは `--workspace --bins` で組むので、`ai_router` も組まれるようになった (ユニットは入らない)。R7 で組む対象を決める。
- 範囲外の不具合: `cargo clippy --workspace --all-targets -- -D warnings` が、触っていない `apps/backend-rs/src/services/subtitle_translate.rs:873` (`await_holding_lock`、試験の中) で落ちる (既知)。
