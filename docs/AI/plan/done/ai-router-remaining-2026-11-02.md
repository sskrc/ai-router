# AI-Router: 残り (2026-11-02)

> 2026-11-15: **AI-Router の側の写しとして `done/` に移した。** この文書は RAG-System の同じ名前の文書の写しで、D2 (リポジトリを分ける) の AI-Router の側は済んでいる: リポジトリ `sskrc/ai-router` は 2026-11-02 に作られ ([repo-split-2026-11-02.md](../../prs/repo-split-2026-11-02.md))、そのあと v0.1.0〜v0.5.0 を Release した。D2 の手順の段 1 の残り・段 5 (RAG-System を AI-Router の成果に向ける) は **RAG-System のリポジトリの変更**で、RAG-System の側の同名の文書が持つ (ここは動かさない)。以下は書いた日の決めと事実で、直していない。
>
> 今の AI-Router の事実で見た、各行の行き先 (2026-11-15):
>
> | 行 | 行き先 |
> | --- | --- |
> | D2 | 済 (AI-Router の側)。RAG-System の側は RAG-System の文書 |
> | C3-実機 (メディアのツール・`ask_user`・Web 検索・MCP のカード) | **チャットは ai-chat へ移った**。ai-chat の文書が持つ (AI-Router の Web 検索のサービスの口は ai-router-web-search-2026-11-07.md で済) |
> | C5-実機 (`./async-setup.sh --dev` の全体・管理画面・音楽と画像の生成) | インストーラは AI-Router 専用になった。[installer-remaining-2026-11-07.md](../open/installer-remaining-2026-11-07.md) の I-1〜I-4 と [ai-router-remaining-2026-11-15.md](../open/ai-router-remaining-2026-11-15.md) の RM8 |
> | S (関門-1〜4・MCP の uid・`read_header`・許可ホストの検査) | [ai-router-security-fixes-remaining-2026-11-02.md](../open/ai-router-security-fixes-remaining-2026-11-02.md) (2026-11-15 に各行を今の事実で見直した) |
> | 持ち越し: `verify_before_destructive`・`host_tool_call` の `null`・文書の添付の 6,000 字・`transcript_append`・MCP の読むツールの並列 | **チャットのハーネスの話で、ai-chat へ移った**。AI-Router には無い |
> | 持ち越し: `Settings` の AI の行 | **済**: [dead-code-rag-system-remnants-2026-11-15.md](../../prs/dead-code-rag-system-remnants-2026-11-15.md) で `Settings` の表ごと消えた |
> | 持ち越し: 字幕の翻訳の 503 の文 | RAG-System の `api/subtitle_translate.rs` の話 (RAG-System の文書) |
> | 持ち越し: `StoredFile`・`SessionToken` の型が 2 つ | **済**: `StoredFile` は `router/client/src/files.rs` の 1 つだけ (`rg` で確かめた) |
> | 実機: SDK (Claude Code・OpenAI SDK) の互換 | [ai-router-remaining-2026-11-15.md](../open/ai-router-remaining-2026-11-15.md) RM6 |
> | 実機: 公式の MCP サーバーとの相互運用・Node 18 の SDK | SDK (`ai-router-sdk-ts`) は ai-chat へ移った (AI-Router の `apps/` に無い)。ai-chat の文書が持つ |
> | 実機: 枠が 1 の行で 2 人 | RM7 |
> | 実機: realesrgan・音楽・画像の生成 | RM8 |
> | 実機: AI ノード (`RAG_NODE_ROLE=ai`) | ゲートウェイごと廃止 (2026-11-01 R7)。無い |
> | 実機: 画面を人が操作する確認 | 管理画面は [installer-remaining-2026-11-07.md](../open/installer-remaining-2026-11-07.md)。チャットの画面は ai-chat |

> 注 (2026-11-15): ui-kit (`sskrc/ui-kit`・`@sskrc/ui-kit`) は **2026-11-14 に解体した** ([ui-kit-dissolution-2026-11-14.md](ui-kit-dissolution-2026-11-14.md))。ai-chat の chat-ui は自己完結し (`--chat-*` の色と自分のソースだけ)、AI-Router の管理画面・RAG-System も自分の部品を持つ。`sskrc/ui-kit` はアーカイブした (読み取り専用)。以下の ui-kit の記述は、書いた日の決めと事実で、直していない。

元の方針 (済んだ段と設計): [ai-router-2026-11-01.md](../done/ai-router-2026-11-01.md)。プロンプト: [ai-router-sonnet-prompts-2026-11-01.md](../done/ai-router-sonnet-prompts-2026-11-01.md)。調査: [ai-router-current-state-2026-11-01.md](../../research/done/ai-router-current-state-2026-11-01.md)。
最後の仕上げの記録: [ai-router-finishing-2026-11-01.md](../../prs/ai-router-finishing-2026-11-01.md)。

元の方針の段 A1〜A6・B1〜B5・R1〜R8・C1〜C5・C2b・C5a・F1〜F7・D1・D3 は全部 ✅ で済んでいる。ここに残るのは、**許可を待つ段 (D2)**・**実機でしか確かめられないもの**・**別の文書が持つ段 S の残り**・**設計の判断が要る持ち越し**だけである。
✅ は、検証が通ってから付ける。

## 進捗表

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| D2 | リポジトリを分ける (下の「D2 の手順」)。許可は出ている (2026-11-02: 利用者 `sskrc` の下に**非公開の** `ai-router` を作る・履歴を書き換えた**写し**を push する・このリポジトリには通常のコミットだけを積む) | C5・D1 (済み)・利用者の許可 | **途中** (2026-11-02)。段 0 済み (タグ `pre-ai-router-split-2026-11-02`)。段 1 は 1-a〜1-j・1-k まで済み (`fs` は `ai-harness` に頼らず、rag-core の `Settings` に AI-Router の行は無い)。**段 1 の残り**: (a) `router_turn::spawn_call` の「ターンを始めた session が残っているか」の確認が、画面のつなぎ直しやターンの停止後の応答で誤って止めないことの試験と dev の実物での確認 (誤って止まるなら外す)・(b) 訳 `chat.tools.*` の 17 本を chat-ui の `locales` から frontend-web へ動かす (`ChatHost.tools` が表示名・説明を言語ごとに運ぶ形)・(c) 段 1 の全部の検証 (画面の tsc/ESLint/vitest・e2e・`pnpm check:example`・管理画面の e2e・dev を HEAD から作り直しての実物)。**段 2 以降はまだ** (リポジトリは作っていない・push していない)。記録: [ai-router-split-2026-11-02.md](../../prs/ai-router-split-2026-11-02.md)・事実: [ai-router-split-coupling-2026-11-02.md](../../research/open/ai-router-split-coupling-2026-11-02.md) |
| C3-実機 | AI-Router のメディアのツール (`media_transcript`・`view_image` ほか)・`ask_user`・Web 検索・MCP のカードを、実の LLM で確かめる | 利用者の操作 (録音・画像の添付・実ブラウザ・MCP の用意) | 一部済み (ask_user・チャット・検索・読み上げは dev で確認)。残りは下の「C3 の実機」 |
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

- `apps/chat-ui/examples/check.mjs`・`apps/ai-router-admin/e2e/checks.mjs`・`apps/example-minimal-chat/check/check.mjs` は、`apps/frontend-web/e2e/lib.mjs` (headless Chrome の道具) を読む。AI-Router 側へ道具を写すか、小さな共通のパッケージにする。 **済 (1-c・1-k)**: `apps/e2e-kit/chrome.mjs` に写し、同じ内容であることを見る試験を両側に置いた。
- `apps/ui-kit/src/testing/backendSource.ts`・`apps/chat-ui/src/__tests__/packageBoundary.test.ts` は、`apps/backend-rs/` の Rust のソースを読んで、型や名前の食い違いを検査する。AI-Router の側の Rust (`router/`・`harness/`) だけを読む形にし、RAG-System の Rust を読む検査は RAG-System 側に残す。 **済 (1-j)**。
- `apps/ai-types/src/*.generated.ts` は Rust の試験が書く。書き先は、AI の型は AI-Router の `ai-types`、RAG-System の `api.generated.ts` などは `apps/frontend-web/src/types/`。`RAG_WRITE_GENERATED=1` で流す試験が、どちらのリポジトリでも自分の生成物だけを書く。
- 3 つの `eslint.config.js` と `apps/ai-router-admin/src/shared.test.ts`・`src/api/itemBody.ts`・`public/theme-init.js`、`apps/ui-kit/src/shortcuts/registry.ts`・`src/utils/fileExtensions.ts` は、`frontend-web` を名指している (どれも説明か、別名の設定。移すときに 1 つずつ読む)。 **済 (1-j)**: 1 つずつ読み、`theme-init.js` は ui-kit の原本 1 つに、残りは文言を中立にした。

### 段 1 の進み具合 (2026-11-02)

段 1 を始めて測ると、「`fs` が AI の部品を読む」の大半は試験の道具で、本番の読みは薄い。**しかし `fs` の `ai_chat` はハーネスの枠組みの上に建っており**、`ai-host-contract` は手順 (2) の「`host_tools`・`wire`・`result`・`text` の一部」より広い (事実は [ai-router-split-coupling-2026-11-02.md](../../research/open/ai-router-split-coupling-2026-11-02.md) の節 2〜4・7)。✅ は検証が通ったものだけ。

| 番号 | 内容 | 状態 |
| --- | --- | --- |
| 1-a | `ai-contract` を切る: `ai_services`・`thinking`・`byte_lines`・`LeaseClass`・`engine` (`EngineAbout`・`Voice`・`SeparationModel`・`OutputShape`・上限の定数・`EncodedTexts`)・`music` (`MusicCapabilities` ほか)・`transcription` (答えの型)・`tool_policy`・`image_upscale` (モデル表)。rag-core は再エクスポートで今のパスを保つ | ✅ |
| 1-b | `ai-router-client` が rag-core を読まない (依存は `ai-contract` だけ。`RouterClient::of` は `reqwest::Client`) | ✅ |
| 1-c | 確認の台本が `frontend-web/e2e/lib.mjs` を借りない (`apps/e2e-kit/chrome.mjs`)。管理画面の台本は、使い捨ての `ai_router` と `dist/` で 16 場面が全部通った | ✅ |
| 1-d | `fs` の本番が読む小さな型の持ち主を決めて動かす: `ToolCall`・`ContextUsage` (→ `ai-host-contract`)・画像のメッセージ部品・試験の材料 (→ `ai-contract`)・`RowLiveness` (`fs` の本番は `&Liveness`)・`ai_backends::{AiAssignments, Purpose}` (RAG-System の設定の型。rag-core に残す) | ✅ (`impl RowLiveness for Liveness` は 1-g まで残る) |
| 1-e | 高解像度化: RAG-System が `GET /v1/engines` の `upscale` (モデル・上限) を読み、`image_upscale` の静的な表と env (`AI_IMAGE_UPSCALE_MODEL_ID`) を読まなくする (表は router の `upscale_models.rs` へ。記録は prs の 1-e) | ✅ |
| 1-f | `ai-host-contract` を切る。**第 1 回 (済み)**: `contract`・`wire`・`text`・`lines`・`limits`・`error_text`・ツールの定義と結果 (`ToolDef`・`ToolResult`・ペイロード)・失敗 (`ToolError`・`Failure`)・`ToolCall`・`ContextUsage`。**第 2 回 (済み、2026-11-02)**: `fs` の本番が `ai_harness` を読まなくなった (`grep -rn "ai_harness" apps/backend-rs/src \| grep -v "loop_tests\|#\[cfg(test)\]"` が挙げるのは 1-g の `deployment_env.rs` だけ)。型の持ち主 (`args`・`schema`・`answers`・`chat_files` ほかを host-contract へ)・道具の表を `HostToolSpec` だけの形に・ループの入口を試験専用の `loop_entry.rs` に・`chatTools` を AI-Router の側 (router の試験) と RAG-System の側 (fs の試験。`frontend-web/src/types/fileTools.generated.ts`) に割って chat-ui は `ChatHost.tools` で受ける、は prs の「1-f (2 回目)」。`schema` 4 件・`tool_spec` 5 件の試験も移した (台帳)。**残り**: 下の「1-f の残り」 | 第 2 回 ✅・残り 小 |
| 1-g | `fs` の中のループの残りを消し、`ai_chat/loop_tests/` を B のとおりに振り分ける | **✅** (2026-11-02): `loop_tests/` と `loop_entry.rs`・`ServerChat` の試験用の `core`・`deployment_env` の `EnvDeployment` ほかを消し、`fs` の `Cargo.toml` から `ai-harness` を外した (`cargo tree -p fs` に出ない)。台帳は prs の「試験の振り分け (B) の台帳」、まとめは「1-g (済み)」 |
| 1-h | `Settings` の `Kind::Carried` 8 行を、ハーネスが読む harness の型 (`TurnSettings`) に移し、rag-core の `Settings` から消す | **✅** (2026-11-02): prs の「1-h」。`ai_tool_policy`・`ai_assignments`・`ai_chat_full_access_enabled` は RAG-System の設定なので rag-core に残る |
| 1-i | `apps/ai-types` の生成物の持ち主 (C): `hostTools` は host-contract の試験が書く。`aiApi`・`userJobs` は型を `ai-contract` に移して `ai-contract` の試験が書く (設定画面の側の型は fs に残して `frontend-web/src/types/` へ。記録は prs の「1-i (続き)」)。`chatTools` は割った: AI-Router のツール (ハーネスの組み込み 8・ルーターが動かす 13) は router の試験が `ai-types` に書き、ファイルのツール 17 本は fs の試験が `frontend-web/src/types/fileTools.generated.ts` に書く。chat-ui は `ChatHost.tools` で受ける (記録は prs の「1-f (2 回目)」) | ✅ |
| 1-j | 画面側の境界 3 件: `theme-init.js` の原本を ui-kit 1 つに (写しを消し、2 つのアプリの Vite の `themeInitPlugin` が配る)・`backendSource` を持ち主の側に (ui-kit の `routerSource` は AI-Router の Rust だけ、frontend-web の `backendSource` は RAG-System の Rust だけ。管理画面の試験が古い場所を読んで HEAD で落ちていたのも直した)・`frontend-web` を名指す所の文言 | ✅ (記録は prs の「画面側の境界」)。**残り**: frontend-web の試験のうち、となりのパッケージ (ui-kit・chat-ui・ai-types) のソースを相対パスで読む約 30 件と `vite.config.ts` の `kitRoot` は、配り方 (決めること (4)) と一緒に決める |
| 1-k | ずれの恐れがある写しを洗い出し、両側に同じ形の「同じ内容であることを見る試験」を足す (上限付きの読み取り・Chrome の道具・import の読み取り)。一覧は prs の「ずれの恐れがある写し」 | ✅ |

**決まったこと (2026-11-02、調整役の答え)**

- **A = (ii)。** `fs_host`・`tools`・`fs_helpers` の道具を `HostToolSpec` (呼び手の取り決め) だけで書き直し、ハーネスの枠組み (`ToolSpec`・`Offer`・`ToolResult` を作る側・`ports`・`ChatContext` など) は harness に残す。`ai-host-contract` は小さく (呼び手のツールの型・出来事・失敗の型・画面に流す出来事)。`Settings` に頼る部分は入れない。`fs` は `ai-harness` に頼らず、`ai-host-contract`・`ai-router-client`・`ai-contract` だけに頼る。
- **B = 消さない・写す。** `loop_tests/` の 122 件を 1 件ずつ振り分ける。(1) ループ・承認・MCP・質問・フォローアップ・道具の表の振る舞いの確かめは、harness の試験として `apps/backend-rs/harness/` へ (`testing.rs` の土台を使い、足りなければ育てる。harness に同じ確かめがあれば重複として消してよく、理由を prs の表に)。(2) `FsHost` (ファイルのツールの preview/execute・確認待ち・読む強制・バックアップ・`edit_match`・`write_file_destination` ほか) の確かめは `fs` に残し、**ループを通さず `HostTools` の口 (`call` の Preview/Execute) を直に呼ぶ小さな駆動役**で書き直す。ループ経由でしか確かめられなかったもの (`has_read` の強制・差し戻しなど) は (1) の harness の試験として、`target_args`・`family` を持つ呼び手のツールの偽で確かめる。(3) `fs` の dev-dependency に `ai-harness` を残さない。旧い試験名 → 新しい場所の表を prs に書き、ファイルのツールの安全の試験 (約 400 件) の件数が減らないこと・harness の試験が増えることを前後の件数で示す。
- **C = 型の持ち主は「その型を決める側」。** `hostTools`・`chatTools` は `ai-host-contract` の型にして AI-Router 側で書く。`aiApi`・`userJobs` のうち AI-Router の API の形 (ジョブの種類・状態・出力・`Reach`・使える機能) は `ai-contract` (または `ai-host-contract`) に置き、`fs` はそれを返す。RAG-System だけの形 (動画変換の詳細 `conversionAdvanced` など) は `fs` が持ち `apps/frontend-web/src/types/` に書く。混ざる型は分ける (写さない)。`RAG_WRITE_GENERATED=1` の試験は各リポジトリで自分の生成物だけを書く。

**1-f の残り (2026-11-02、第 2 回の後)**: (1) `fs_host.rs` の既存の試験 5 件 (`the_app_offers_the_files_tools_with_the_facts_of_the_rows`・`a_card_of_the_files_is_the_card_the_screen_knows`・`the_apps_answers_carry_what_the_tools_said`・`a_child_is_given_the_files_tools_by_what_they_do`・`a_turn_changes_the_files_through_the_app`) は、ハーネスのループ (`HostToolSet`・`settle_pending_result`・`execute_pending_operation`、最後の 1 件は `loop_tests::driver`) を通る。B(2) のとおり `HostTools::call` の `Preview`/`Execute` を直に呼ぶ形に書き直せば、`driver.rs` を消せる (ループの側の確かめ = 「いつも許可」「全権」でカードが自動で動く・子のループにファイルのツールが渡る は harness の `FakeFiles` の試験が持つ)。(2) ファイルのツールの訳 (`chat.tools.*` の 17 本) は chat-ui の `locales` にあり、frontend-web の試験が見張っている。RAG-System の側へ動かすのは、画面の配り方 (決めること (4)) と一緒に。(3) `Cargo.toml` の `ai-harness` を `[dev-dependencies]` だけにするのは、1-g の `deployment_env.rs` が消えてから。(4) `FailedClicks`・呼び出しごとの `SessionAlive` の確認 (prs の「1-f (2 回目)」の「挙動の変更」) は、利用者に確かめてもらうこと。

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

- **2026-11-02 に分かったこと**: `./async-setup.sh apply-config --dev` は「RAG-System の AI-Router のトークンにセットアップの方針を当てる」(`Giving the RAG-System's AI-Router tokens the setup's policy`) を行う。これで dev の `rag-system` トークンの方針に `tools` が入り、`/ai/status` の `tools` にメディアのツール (`media_transcript`・`view_image` ほか)・`ask_user`・`web_search` が出た。**管理者のトークンを作る操作は要らなかった** (前の担当が頼もうとした手順は不要)。
- この列で、dev の実の `gemma4:e4b` と、HEAD (`4673fbd4`) の `rag-backend`・`rag-ai-router` で確かめた: チャットの 1 往復 (`list_files` を呼んで名前を答える)・`search_rag` (AI-Router の埋め込みで問い合わせ)・`ask_user` (質問のカードが出て、ターンが `waiting_answer` で止まる)・読み上げ (`/ai/speech`、`audio/wav`)・写真検索 (CLIP)。
- **まだ**確かめていないこと (人の操作か、添付・外部のものが要る): (1) 録音を添付して「何を話している?」(`media_transcript`)、画像を添付して「何が映っている?」(`view_image`)。(2) 質問のカードに画面から答えてターンが続くこと。(3) Web 検索のカード (SearXNG が動いているか)。(4) 外部の MCP のカード (承認で実行・拒否で実行されない・「常に許可」)。(5) 実ブラウザで、ファイルのカードの承認・停止・つなぎ直し (画面の台本 (模擬の API) は、5 組 68 件 + チャットの 24 件が通った)。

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
