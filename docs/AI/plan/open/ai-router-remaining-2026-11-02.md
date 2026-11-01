# AI-Router: 残り (2026-11-02)

元の方針 (済んだ段と設計): [ai-router-2026-11-01.md](../done/ai-router-2026-11-01.md)。プロンプト: [ai-router-sonnet-prompts-2026-11-01.md](../done/ai-router-sonnet-prompts-2026-11-01.md)。調査: [ai-router-current-state-2026-11-01.md](../../research/done/ai-router-current-state-2026-11-01.md)。
最後の仕上げの記録: [ai-router-finishing-2026-11-01.md](../../prs/ai-router-finishing-2026-11-01.md)。

元の方針の段 A1〜A6・B1〜B5・R1〜R8・C1〜C5・C2b・C5a・F1〜F7・D1・D3 は全部 ✅ で済んでいる。ここに残るのは、**許可を待つ段 (D2)**・**実機でしか確かめられないもの**・**別の文書が持つ段 S の残り**・**設計の判断が要る持ち越し**だけである。
✅ は、検証が通ってから付ける。

## 進捗表

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| D2 | リポジトリを分ける (下の「D2 の手順」)。**利用者の許可を取ってから**。新しいリポジトリを作る・push する・名前・公開か非公開かを、許可なしに決めない | C5・D1 (済み)・利用者の許可 | 許可待ち。手順だけを書いた (2026-11-02)。リポジトリは作っていない・push していない |
| C3-実機 | AI-Router のメディアのツール (`media_transcript`・`view_image` ほか)・`ask_user`・Web 検索・MCP のカードを、実の LLM で確かめる | 利用者の操作 (dev の `rag-system` トークンの方針の `tools`) | 未 (下の「C3 の実機」) |
| C5-実機 | `./async-setup.sh --dev` の全体 (コンテナを作り直す道)・設定の画面と管理画面を dev の実ブラウザで開く・音楽と画像の生成の実機 | 利用者の操作 (dev を壊す恐れ) | 未 |
| S | セキュリティの見直しの直しの残り: 関門-1〜4・MCP の uid・`read_header`・RAG-System 本体の許可ホストの検査 | | 別の文書が持つ: [ai-router-security-fixes-remaining-2026-11-02.md](ai-router-security-fixes-remaining-2026-11-02.md) |
| 持ち越し | 設計の判断が要る小さいもの (下) | 利用者の判断 | 未 |

## D2 の手順

設計は元の方針の §10。ここは、**今のツリーの実際のパス**で書いた手順で、実行は許可の後。ほかの列のセッションを全部止めてから行う。

### 許可を取ること

1. 新しいリポジトリを作ってよいか。置き場 (GitHub の組織・利用者)・名前・公開か非公開か。
2. `git filter-repo` で履歴を書き換えた写しを push してよいか (元のリポジトリの履歴は変えない。写しだけ)。
3. 次の「決めること」の答え。

### 決めること (手順を始める前に)

**(1) `fs` が今も読む AI の部品を、どう切るか。** `apps/backend-rs/core/src/` の AI の部品は、AI-Router へ移す (§10)。しかし RAG-System の `fs` は、2026-11-02 の時点で次をまだ読んでいる (`grep -rn "common::<名前>\|rag_core::<名前>" apps/backend-rs/src` の件数。AI-Router と ai-harness が読む件数は `router/`・`harness/` で同じ数え方)。

| 部品 (`core/src/`) | fs が読む件数 | AI-Router・harness が読む件数 | 何のために fs が読むか (目安) |
| --- | --- | --- | --- |
| `arbiter` | 40 | 30 | メディアの枠 (ffmpeg・サムネイル・変換)。**GPU の部分だけが AI-Router へ**、メディアの部分は残る |
| `ai_service_client` | 25 | 47 | ジョブの型 (`OutputShape`・`SeparationModel`・`mock`)。AI-Router のジョブ API の入力・出力の形 |
| `ai_services` | 17 | 9 | AI サービスの系統名・死活の表示 (`ServiceKind`) |
| `transcription` | 14 | 3 | 文字起こしの型 (区間・保存) |
| `ai_backends` | 10 | 0 | 設定の画面の AI-Router の表示・割り当て |
| `image_upscale` | 10 | 6 | 高解像度化の上限・モデル表 (ベンチマークは消えた) |
| `text_tokens` | 10 | 0 | 検索の語の切り方 (AI ではない。移さない) |
| `llm`・`row_choice`・`thinking`・`tool_policy`・`llm_slots`・`llm_bundles`・`openai_compat`・`tool_draft` | 1〜8 ずつ | 1〜23 ずつ | 設定の `Settings` の欄の型 (`Kind::Carried`)・チャットの `ChatRequest` の欄 |
| `music_score` | 3 | 0 | 楽譜のメタデータ (RAG-System の画面) |
| `gpu_inventory` | 2 | 0 | 設定の画面の GPU 一覧 |

  `fs` が読まなくなるところまで先に直す (このリポジトリの中で) か、型だけを残して写す (両方のリポジトリに同じ型が残る) かを決める。**推奨: 先に直す**。写した型は、片方だけが変わると、設定の欄の型や JSON の形が静かにずれる (たとえば `Settings` の `Kind::Carried` の行は、AI-Router のハーネスが `Settings` を運び役に読む)。出来上がりの質で選ぶ。
  `ai-router-client` の公開の型 (`Capabilities`・`LeaseClass`・ジョブ・ターンの型) は AI の取り決めなので、AI-Router のリポジトリが持つ。RAG-System は、それを Cargo の `git` 依存 (タグ) で読む。

**(2) `ai-harness` を RAG-System がどう読むか。** 元の方針 (§10) は「RAG-System は `ai-router-client` とチャットの部品のパッケージだけを使う」と書くが、`fs` は `ai_harness` を 54 か所 (25 ファイル) で読む: `HostTools`・`HostToolSpec`・`HostToolCall`・`HostToolOutcome`・`ChatSessionState`・`wire` の出来事・`ToolResult`・`ToolError`・`Failure`・`trim_text` など、呼び手のツール (`FsHost`) の取り決めと、画面に流す出来事の型。次のどちらかを決める。

- (a) `ai-harness` も AI-Router のリポジトリのクレートとして、タグで使う (ループの本体も付いてくる。RAG-System のビルドが重くなる)。
- (b) 呼び手の取り決めの部分 (`host_tools`・`wire`・`result`・`text` の一部) を新しい小さなクレート (`ai-host-contract`) に分けて、`ai-harness` と `ai-router-client` と RAG-System がそれを読む。**推奨: (b)**。RAG-System が読むのは取り決めだけで、ループの本体を取らない。分けるのはこのリポジトリの中で先に行い、テストを通してから filter-repo にかける。

**(3) 写す基盤の扱い。** 両方に要る基盤 (`env`・`http`・`process`・`scratch`・`converter*`・`convert_broker`・`ffmpeg`・`media_types`・`language`・`config`・`logging`・`data_dir`・`egress_proxy`・`setup_constants`・`setup_script`・`source_scan`・`byte_lines`) は、AI-Router の `rag-core` の写しになり、2 つのリポジトリで別々に直される。ずれを許すか、RAG-System が使う `rag-core` を AI-Router のリポジトリのクレートにして一方向に読むか。**推奨**: まず写して分けて、ずれが出る基盤 (特に `converter`・`scratch`) を見てから、共通のクレートを切り出すか決める (分ける前に切るのは、依存の向きを 2 つ同時に変えるので、検証が難しくなる)。

**(4) 画面のパッケージの配り方。** 下の手順 5 のとおり。

**(5) 分けると切れる、リポジトリの境界をまたぐ参照** (2026-11-02 の `grep -rn "frontend-web\|backend-rs\|@rag-web" apps/{chat-ui,ui-kit,ai-types,ai-router-admin,ai-router-sdk-ts,example-minimal-chat}` から):

- `apps/chat-ui/examples/check.mjs`・`apps/ai-router-admin/e2e/checks.mjs`・`apps/example-minimal-chat/check/check.mjs` は、`apps/frontend-web/e2e/lib.mjs` (headless Chrome の道具) を読む。AI-Router 側へ道具を写すか、小さな共通のパッケージにする。
- `apps/ui-kit/src/testing/backendSource.ts`・`apps/chat-ui/src/__tests__/packageBoundary.test.ts` は、`apps/backend-rs/` の Rust のソースを読んで、型や名前の食い違いを検査する。AI-Router の側の Rust (`router/`・`harness/`) だけを読む形にし、RAG-System の Rust を読む検査は RAG-System 側に残す。
- `apps/ai-types/src/*.generated.ts` は Rust の試験が書く。書き先は、AI の型は AI-Router の `ai-types`、RAG-System の `api.generated.ts` などは `apps/frontend-web/src/types/`。`RAG_WRITE_GENERATED=1` で流す試験が、どちらのリポジトリでも自分の生成物だけを書く。
- 3 つの `eslint.config.js` と `apps/ai-router-admin/src/shared.test.ts`・`src/api/itemBody.ts`・`public/theme-init.js`、`apps/ui-kit/src/shortcuts/registry.ts`・`src/utils/fileExtensions.ts` は、`frontend-web` を名指している (どれも説明か、別名の設定。移すときに 1 つずつ読む)。

### 手順

0. **始める前の状態を固定する。** ほかの列を止める。`git status --short` が空 (他のセッションの変更が無い) のを確かめ、`git tag pre-ai-router-split-2026-11-02` を打つ (この名前は例。許可を取ってから)。`cargo test --workspace`・`cargo clippy --workspace --all-targets -- -D warnings`・画面の tsc/ESLint/vitest・e2e の台本・`pnpm check:example` が全部通ることを先に確かめる (通らないものを分けない)。

1. **決めること (1)(2) を、このリポジトリの中で先に済ませる。** `fs` から AI の部品の読みを減らし、`ai-host-contract` を切る。この段が済むまで 2 以降に進まない。確かめ方: `grep -rn "common::\(ai_service_client\|ai_services\|llm\|ollama\|thinking\|transcription\|image_upscale\)" apps/backend-rs/src` が、決めた残す型だけになる。

2. **移すものの一覧を作る** (`ai-router-keep.txt`、`git filter-repo --paths-from-file` に渡す)。次が今のツリーの実際のパス (§10 は目安。決めること (1)(3) で変わる):

   ```
   # AI-Router 本体とその周り
   apps/backend-rs/router/                 # ai-router (サーバー)・tests・client/ (ai-router-client)
   apps/backend-rs/harness/                # ai-harness (決めること (2) で ai-host-contract が分かれる)
   apps/ai-router-admin/                   # 管理画面
   apps/ai-router-sdk-ts/                  # サーバー用の SDK (TypeScript)
   apps/example-minimal-chat/              # 組み込みの最小の例
   apps/chat-ui/                           # チャットの部品 (<ai-chat>)
   apps/ui-kit/                            # 共通の部品
   apps/ai-types/                          # AI の取り決めの生成された型
   apps/ai-worker/                         # Python の AI ワーカー (OCR・顔・CLIP・分離など)
   apps/backend-rs/core/src/               # のうち、AI の部分 (下)・基盤 (写す。上の (3))
   deploy/ai-services.json
   deploy/code-sandbox/
   deploy/yt-dlp/
   deploy/support-services/searxng/
   docs/ai-router.md
   docs/ai-features.md
   docs/AI_Chat.md
   scripts/hashed-locks.py                 # のうち AI の Python のロック (3 つのプロジェクトの 1 つ)
   setup/host/65-ai-router.sh
   setup/container/92-ai-router.sh
   setup/lib/ai-services.sh
   native-stack.manifest.json              # のうち llama.cpp・whisper.cpp・モデルの束 (assets-dist.py の `--select component=...`)
   ```

   `apps/backend-rs/core/src/` で AI-Router へ移すのは、`ai_backends.rs`・`ai_service_client/`・`ai_services.rs`・`anthropic_compat.rs`・`arbiter/` の GPU の部分・`embedding_server.rs`・`gpu_group.rs`・`gpu_inventory.rs`・`gpu_memory.rs`・`image_upscale.rs`・`llm.rs`・`llm_bundles.rs`・`llm_call.rs`・`llm_slots.rs`・`music_score/`・`ollama.rs`・`openai_compat.rs`・`row_choice.rs`・`thinking.rs`・`tool_draft.rs`・`tool_policy.rs`・`transcription.rs`・`whisper_cpp.rs`・`whisper_service/`。ただし決めること (1) で RAG-System に残す型は、移さずに残す。

3. **履歴ごと新しいリポジトリへ** (許可を取ってから)。元のリポジトリは触らず、写しに対して行う:

   ```bash
   git clone --no-local /home/riichi/Desktop/RAG-System-2 /tmp/ai-router-split   # 作業用の写し (終わったら消す)
   cd /tmp/ai-router-split
   git filter-repo --paths-from-file ai-router-keep.txt           # 履歴ごと、パスを絞る
   git log --oneline | wc -l                                       # 履歴が残っていること
   ```

   `git filter-repo` が無ければ入れる (`pipx install git-filter-repo`)。作業ツリーを書き換えるコマンド (`git stash`・`checkout`・`reset` ほか) は元のリポジトリでは使わない。

4. **AI-Router のリポジトリを組み直す。** workspace の `Cargo.toml` (`router`・`router/client`・`harness`・`core`)・直下の `pnpm-workspace.yaml` (`apps/*`)・`package.json`・`pnpm-lock.yaml`・CI (下)・`CLAUDE.md` と `docs/AI/` (作業記録は両方に置く。履歴は元のリポジトリに残る)。確かめ: `cargo test --workspace`・`cargo clippy --workspace --all-targets -- -D warnings`・`pnpm install --frozen-lockfile` と各パッケージの tsc/ESLint/vitest・`pnpm check:example`。

5. **RAG-System を AI-Router のリポジトリの成果に向ける。**
   - `apps/backend-rs/Cargo.toml`: `ai-router-client = { git = "<新しいリポジトリ>", tag = "v0.1.0" }`、決めること (2) で選んだ取り決めのクレート。`router/`・`harness/` (またはその一部)・移した `core/src/` の部品を `git rm`。`Cargo.lock` を作り直す。
   - 画面: `apps/frontend-web` は `@rag-system/chat-ui`・`@rag-system/ui-kit`・`@rag-system/ai-types` を、workspace ではなくタグ付きの配布物 (npm のレジストリか、リポジトリのタグからの tarball) で読む。`pnpm-workspace.yaml` を `apps/frontend-web`・`apps/mobile-app` ほかだけに直す。**配布の方法 (レジストリか tarball か) が決めること (4)**: 新しい決めなので、許可と一緒に答えを貰う。
   - `scripts/assets-dist.py` の束: AI の束 (llama.cpp・whisper.cpp・モデル) は AI-Router のリポジトリの Release が持つ。RAG-System の `native-stack.manifest.json` は ffmpeg などの残りだけにする。両方で `assets-dist.py verify` を通す。
   - `setup/`: AI-Router のセットアップ (`65-ai-router.sh`・`92-ai-router.sh`・`ai-services.sh`) は AI-Router のリポジトリへ移る。RAG-System のセットアップは、`AI_ROUTER_URL` と 2 つのトークン (`AI_ROUTER_TOKEN`・`AI_ROUTER_WORKER_TOKEN`) を受けるだけにする。1 台に両方を入れる道 (`INSTALL_AI_ROUTER`) は、AI-Router のリポジトリのインストーラを呼ぶ形に直す。
   - CI (`.github/workflows/ci.yml`): `ai-router-sdk`・`ai-worker`・`frontend` の `ui-kit`・`chat-ui`・`ai-types` の job は AI-Router のリポジトリへ。`registry` の job の AI の設定の検査 (`settings_table`・`settings-reference.toml`) は、両方に置くものと一方だけのものを分ける。

6. **両方で確かめる。** 両方のリポジトリで、全部の試験 (Rust・画面・Python・e2e・`check:example`) が通る。dev のセットアップを作り直して全部動く (チャットの 1 往復・インデックス・検索・ジョブ 1 つ。`dev-env-drift-on-deploy.md` の手順)。`scripts/check-doc-links.py`・`scripts/check-code-doc-refs.py` が、両方で通る。

7. **記録。** 元のリポジトリの `docs/AI/prs/` に、いつ・何を・どのコミットから分けたかを書く (`git rev-parse` で、写しの元のコミットを残す)。この文書の D2 の行を ✅ にして、全部の行が済んだら `plan/done/` へ移す。

## C3 の実機

(元は [chat-on-ai-router-2026-11-01.md](../../prs/chat-on-ai-router-2026-11-01.md) の「実機 (dev、2 回目)」の未の項目)

- dev の `rag-system` トークンの方針は `tools.providers` の `agent`・`media`・`web`・`generate`・`code` が `false` のまま (2026-11-01 の時点)。直すには、**dev のコンテナで管理者のトークンを作る操作**が要る。この操作は自動の権限の確認で断られた (迂回しない)。ユーザーに頼むコマンド (dev のコンテナで root):

  ```bash
  echo '{"admin": true}' > /root/c3-admin.json
  A=$(ai_router --config /etc/rag-system/ai-router.toml token create --name c3-admin --policy /root/c3-admin.json)
  # `ai_router ... token list` で rag-system のトークンの id を見て、tools.providers の agent・media・web・generate・code を true にした方針を PUT:
  #   curl -X PUT -H "Authorization: Bearer $A" -H 'content-type: application/json' -d @policy.json http://127.0.0.1:8700/admin/tokens/<id>/policy
  ai_router --config /etc/rag-system/ai-router.toml token revoke c3-admin; rm /root/c3-admin.json
  ```

  (管理画面の「トークン」で、rag-system の方針の `tools` に 5 つを足す形でもよい。`./async-setup.sh --dev` は、新しい方針でトークンを作り直す。`apply-config --dev` だけでは、既にあるトークンの方針は変わらない。)
- そのあとで確かめること: (1) 録音を添付して「何を話している?」(`media_transcript`)、画像を添付して「何が映っている?」(`view_image`)。(2) 質問のカード (`ask_user`) が出て、答えるとターンが続く。(3) Web 検索のカード。(4) 外部の MCP のカード (承認で実行・拒否で実行されない・「常に許可」)。(5) 実画面で、ファイルのカードの承認・停止・つなぎ直し (CDP の台本は [ai-router-finishing-2026-11-01.md](../../prs/ai-router-finishing-2026-11-01.md) で通した)。

## 持ち越し (設計の判断・実機が要るもの)

コードで直せるものは [ai-router-finishing-2026-11-01.md](../../prs/ai-router-finishing-2026-11-01.md) で直した。残りは判断か実機が要る。

### 設計の判断が要る

| 内容 | どこ | 論点 |
| --- | --- | --- |
| 削除前の「読んだか」の確認 (`verify_before_destructive`) が、PDF・画像などのバイナリを読んだ後でも通らない | `ai_chat/safety.rs`・`fs_helpers.rs` の `record_text_read_for_edit` | 記録は UTF-8 のファイルだけ。バイナリは「読んだ」と記録するか、削除の確認を別の規則にするか |
| `host_tool_call` の `operation_ref` の `null` が消えた | [ai-types-turn-events-2026-11-01.md](../../prs/ai-types-turn-events-2026-11-01.md) | 呼び手が `null` を期待していたら、`null` を書く形に戻す |
| 文書の添付を 6,000 字で切ったことを、モデルへの文に書いていない | `ai_chat/attachments.rs`・[chat-document-text-2026-11-01.md](../../prs/chat-document-text-2026-11-01.md) | 切ったと書くと、ほかの添付とのトークンの合計の予算が動く |
| `transcript_append` の置き場所 | [ai-harness-crate-2026-11-01.md](../../prs/ai-harness-crate-2026-11-01.md) | 呼び手が保存する (B4 のまま) か、AI-Router の保存に替えるか |
| `Settings` の AI の行 (`ai_endpoints`・`ai_model_bundles`・`ai_chat_max_parallel_*` ほか `Kind::Carried`) | `rag-core` の `settings.rs` | D2 までは rag-core に残る。AI-Router のハーネスが `Settings` を運び役に読むため。D2 の決めること (1) で切る |
| AI-Router に届かないときの字幕の翻訳の 503 の文が「モデルが無い」のまま | `api/subtitle_translate.rs` | 「届かない」と言う文にしてよいか (利用者に見える文言の変更) |
| `ai-router-client` の `StoredFile`・`SessionToken` と、`router/src/files.rs`・`session_tokens.rs` の ts-rs 付きの型が同じ形で 2 つある | [ai-router-client-and-capabilities-2026-11-01.md](../../prs/ai-router-client-and-capabilities-2026-11-01.md) | どちらを正にして片方を再エクスポートにするか (D2 の取り決めのクレートの切り方と一緒に) |
| MCP の読むツールの並列 | [chat-parallel-reads-2026-11-01.md](../../prs/chat-parallel-reads-2026-11-01.md) | MCP の `readOnlyHint` を信じてよいか (サーバーが嘘を言える) |

### 実機・人の操作が要る

- 実機の SDK (Claude Code・OpenAI SDK) で `/v1/models`・互換のチャットを通す ([ai-router-compat-api-2026-11-01.md](../../prs/ai-router-compat-api-2026-11-01.md))。
- 公式の MCP サーバー (`npx @modelcontextprotocol/server-everything`) との相互運用 ([ai-router-sdk-2026-11-01.md](../../prs/ai-router-sdk-2026-11-01.md))。外のコードを取ってくるので、自動の権限の確認が断った。手で `McpStdioClient.connect` でつなぎ、`tools()` と 1 つの `callTool`。
- 枠が 1 の行で 2 人が同時にチャットを送り、順番が交互になること ([chat-turn-limits-and-fair-slots-2026-11-01.md](../../prs/chat-turn-limits-and-fair-slots-2026-11-01.md))。
- 本物の realesrgan・音楽・画像の生成の実機 ([ai-router-upscale-job-2026-11-01.md](../../prs/ai-router-upscale-job-2026-11-01.md)・[ai-router-engine-info-2026-11-01.md](../../prs/ai-router-engine-info-2026-11-01.md))。
- Node 18 での SDK の実行 (今は 22 だけ)。
- 実機の AI ノード (`RAG_NODE_ROLE=ai`・LXD の proxy → Caddy → AI-Router)・実際の Caddy での `/ui/`・`/admin/` の遮断 — 段 S の関門 (別の文書)。
- 画面を人が操作する確認 (チャットの音声の読み上げ・`:hover`・実ブラウザでの設定画面と管理画面)。
