# AI-Router: Sonnet 5.5 のセッションに渡すプロンプト (2026-11-01)

方針 [ai-router-2026-11-01.md](ai-router-2026-11-01.md) の段を、Sonnet 5.5 のセッションで 1 本ずつ実装するためのプロンプト。
元の調査は [ai-router-current-state-2026-11-01.md](../../research/done/ai-router-current-state-2026-11-01.md)。
形は [sonnet-session-prompts-2026-10-30.md](../done/sonnet-session-prompts-2026-10-30.md) に合わせた。

**2026-11-02 に `done/` へ移した** (方針と同じ扱い)。タスクの大半 (D2 を除く全部) は済んでいる。D2 の手順は、今のツリーのパスで書き直して、[ai-router-remaining-2026-11-02.md](../open/ai-router-remaining-2026-11-02.md) の「D2 の手順」に移した。下の「タスク D2」は元の短い形で、実行するときは移した手順を使う。

## 使い方

- 1 回のセッションに、「共通の前提」のブロックと、「タスク」のブロックを 1 つ、続けて貼る。
- 進み具合は、方針の進捗表 (§11) で見る。この文書の表には状態を書かない。
- 作業ツリーは他のセッションと共有している。同時に流してよいのは、**列ごとに 1 本、全部で 3 本まで**。
  - 列「後」: バックエンド (`apps/backend-rs/src/` と `core/`)
  - 列「ル」: AI-Router (`apps/backend-rs/router/`)
  - 列「前」: 画面 (`apps/frontend-web/`、のちに `apps/chat-ui/`)
- 表の「core」に ● があるタスクは `rag-core` (`apps/backend-rs/core/`) を変える。● のタスクは同時に 2 本流さない。`rag-core` の書きかけは、全部の Rust のビルドを落とすため。
- 先に要るタスクが済んでから流す。例: 最初は A1 (後)・R1 (ル)・F1 (前) を同時に流せる。
- セッションが途中で切れたら、同じ 2 つのブロックに「方針の進捗表と `git log` を見て、済んだ所の続きから始めて」を足して貼り直す。
- 1 回のセッションで終わらないほど大きいタスクは、済んだ所までで止めてよい。進捗表の行には ✅ を付けず、状態の欄に「途中: 〜まで」と書く。残りは `prs/` の文書の「残り」に書く。

## 順番

「先に要る」は中身の依存だけ (方針の §11 と同じ)。同じ列の中は、下の「列ごとの順」で流す。

| # | タスク | 列 | core | 先に要る |
| --- | --- | --- | --- | --- |
| A1 | チャットの中の分離と高解像度化をターンの横で | 後 | | なし |
| A2a | 順番待ちにモデルの表 | 後 | ● | なし |
| A2b | GPU の呼び手を `use_model` に | 後 | ● | A1・A2a |
| A3 | ターンの上限と公平な枠 | 後 | ● | A2b・B2 |
| A4 | 読むツールの並列とサブエージェントの数 | 後 | ● | なし |
| A5 | PDF・Office の添付の文字 | 後 | | なし |
| A6 | 外部 MCP の改善 | 後 | | なし |
| B1 | ツールの提供元と方針 | 後 | ● | なし |
| B2 | LLM の束 | 後 | ● | なし |
| B2b | LLM を呼ぶときの欄 `CallOptions` | 後 | ● | B2・R2 |
| B3a | 呼び手のツールの取り決め | 後 | | B1 |
| B3b | ファイルのツールを `FsHost` に | 後 | | B3a |
| B4 | ループから保存を外す | 後 | | B3b |
| B5 | クレート `ai-harness` | 後 | | B4・A3・A4・A6 |
| R1 | AI-Router の骨組み | ル | | なし |
| R2 | 互換 API | ル | | R1・B2・A3 |
| R3 | 順番待ちと窓 | ル | ● | R2・A2b |
| R4 | 埋め込み | ル | ● | R3 |
| R5 | AI サービスの API と仮置き | ル | | R4 |
| R6 | ターン API | ル | | R5・B5 |
| R7 | AI-Router のセットアップ | ル | | R6 |
| C1 | RAG-System のクライアントと設定 | 後 | ● | R6 |
| C2 | インデックスを AI-Router に | 後 | | C1・R7 |
| C3 | チャットを AI-Router に | 後 | | C1・R7 |
| C4 | ファイルのジョブを AI-Router に | 後 | | C1・R7 |
| R8 | エンジン情報の API と、系統指定への替え | ル | | C4 |
| C2b | RAG 文書の字句の検索器と、C2 の回避の 3 点の解消 | 後 | | C2 |
| C5a | 用途の割り当てを AI-Router のモデル id に | 後 | | C2・C3・R8 |
| C5 | RAG-System から AI の部分を消す | 後 | ● | C2・C2b・C3・C4・C5a・R8・F7 |
| F1 | 差し込み口 `ChatHost` | 前 | | なし |
| F2 | チャットの見た目を部品の中へ | 前 | | F1 |
| F3 | 通信の差し込み口 `ChatTransport` | 前 | | F1 |
| F4 | 汎用のカード | 前 | | F3・B3b |
| F5 | 束をモデルのメニューに | 前 | | F3・B2 |
| F6a | `AIChat/` の閉包から `lib/api`・`services/` を切る | 前 | | F2・F4・F5 |
| F6w | pnpm の workspace にする | 前 | | F6a |
| F6b | 共通の部品のパッケージ `apps/ui-kit/` | 前 | | F6w |
| F6g | 生成された型の置き場 (`apps/ai-types/`) | 前 | ● | F6b |
| F6h | ターンの出来事の型を TS に生成する | 前 | | F6g・R6 |
| F6c | `AIChat/` を `apps/chat-ui/` へ | 前 | | F6h |
| F6d | カスタム要素と訳の束 | 前 | | F6c |
| F7 | AI-Router の管理画面 | 前 | | R3 |
| D1 | サーバー用の SDK と例 | ル | | R6・F6d・F6h |
| D2 | リポジトリを分ける (許可を取ってから) | 全部 | ● | C5・D1 |
| D3 | 公開の前のセキュリティの見直し | ル | | R7・D1 |

### 列ごとの順

- 後: A1 → A2a → A2b → B2 → A3 → A4 → A5 → A6 → B1 → B3a → B3b → B4 → B5 → C1 → C2 → C3 → C4 → C5
  - B2 と A3 を早めに置くのは、AI-Router の列の R2 がそれを待つため。
- ル: R1 → (B2・A3 を待つ) R2 → R3 → R4 → R5 → (B5 を待つ) R6 → R7 → D1 → D3
  - 待っている間は、この列を空けておく。
- 前: F1 → F2 → F3 → (B2 を待つ) F5 → (B3b を待つ) F4 → F6 → (R3 を待つ) F7
- 最後に D2 (全部の列を止めてから)。

### 最初に流せる組

- A1 (後)・R1 (ル)・F1 (前) の 3 本。
- 次は A2a (後・core)。R の列は R1 の後、B2 と A3 が済むまで空く。
- core の ● どうしは同時に流さない。たとえば R3 は、後の列が ● のタスク (A3・A4・B1 など) を流している間は始めない。

## 共通の前提

`````markdown
# 共通の前提

あなたは `/home/riichi/Desktop/RAG-System-2` で作業する。このあとに続く「タスク」に書いた段を実装する。
全体の方針は `docs/AI/plan/done/ai-router-2026-11-01.md`。AI の機能を RAG-System から別のサーバー AI-Router に分ける計画で、タスクはその段の 1 つ。

## 最初に読むもの

- リポジトリ直下の `CLAUDE.md` (作業記録の規約。自動で読み込まれている)。
- 方針 `docs/AI/plan/done/ai-router-2026-11-01.md` の全部と、元の調査 `docs/AI/research/done/ai-router-current-state-2026-11-01.md`。調査の行番号は 11-01 の時点なので、コードを読み直してから直す。
- 先に要るタスクの `docs/AI/prs/` の文書 (方針の進捗表からたどる)。方針と実際のコードが違ったら、コードに合わせ、違いを方針の文に書き足す。
- 記憶の索引 `/home/riichi/.claude/projects/-home-riichi-Desktop-RAG-System-2/memory/MEMORY.md` と、タスクに挙げた記憶のファイル。

## 作業ツリーの決まり (他のセッションと共有している)

- 同時に別の列のセッションが動いている。自分の列の場所だけを変える。`rag-core` (`apps/backend-rs/core/`) を変えてよいのは、タスクに「core を変える」と書いてあるときだけ。
- `git stash`・`checkout`・`reset`・`clean`・`add -A`・`commit -a`・`git mv` は使わない。ファイルの移動は普通の `mv` で行う。
- 着手前とコミットの直前に `git status --short` を見る。自分が触っていない `M`・`??` はそのまま残す。
- コミットは、自分のパスだけを `git add <path>` で明示する。
- 1 項目を直して検証が通るごとに、方針の進捗表 (§11) の行に ✅ と確かめ方を短く書く。コード・文書と同じコミットに入れ、main に commit → push する (main への直接の push は恒久の許可がある)。
- ✅ は検証が通ってから付ける。先に書かない。
- コミットのメッセージは日本語で、`git log` と同じ形にする。件名は `feat(router): …`・`fix(chat): …` のように書き、本文に何を・なぜ・どう確かめたかを書く。末尾の行は `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`。
- 終わったら `docs/AI/prs/<slug>-YYYY-MM-DD.md` (日付は書き始めた日) に、何を変えたか・なぜ・どう確かめたか・何が残ったかを書く。調子は最近の `docs/AI/prs/` に合わせる (短い文の平易な日本語)。挙動や API が変わったら、利用者向けの `docs/` も直す (AI-Router は `docs/ai-router.md`)。
- コードのコメントから文書を指すときは、ファイル名だけを書く (例: `ai-router-2026-11-01.md`)。
- 方針の全部の行が ✅ になったら、方針を `done/` に移す。元の調査も同じ。一部だけ済んだら CLAUDE.md の分け方 (`-remaining`) に従う。移したら、リンクと `docs/AI/README.md` の一覧を直す。

## 設計の決まり

- 移行と後方互換のコードは書かない。RAG-System のスキーマは `apps/backend-rs/src/stores/schema/metadata.sql` の 1 本。AI-Router のスキーマも 1 本 (`apps/backend-rs/router/src/schema.sql`) で、形の違う DB は開くときに止める。
- 実装の手間や差分の大きさではなく、出来上がりの質で選ぶ。
- 周りのコードの書き方・名前・コメントの量に合わせる。新しいクレートも、`rag-core` と `fs` の書き方に合わせる。
- 1 つのことは 1 か所で行う (記憶 `architecture-review-2026-10.md` の一覧)。たとえば、LLM の行は `LlmClient`・HTTP のクライアントは `common::http::Clients`・env は `common::env`・設定は `settings!` の行。
- API の誤りは文でなくコードで返す。画面の文言は `apps/frontend-web/src/locales/ja/translation.json` と `en` の両方に書く。
- 既存の番人の試験 (guard test) は規約を表している。弱めずに通す。新しい境界には番人を足す。
- 方針が具体的な理由で間違っていたら、方針の文に理由を書いてから、良い方を行う。
- 分からないこと・決めきれないことは、推測で進めずに止めて聞く。
- 範囲を広げない。タスクの外の不具合に気づいたら、直さずに報告する。

## 検証のコマンド

- バックエンド (`apps/backend-rs`。workspace は fs=`src/`・rag-core=`core/`、のちに ai-router=`router/`・ai-harness=`harness/`):
  - 試験: `cargo test -p fs --lib <filter>`・`cargo test -p rag-core --lib <filter>`・`cargo test -p ai-router`・`cargo test -p ai-harness`
  - clippy: `cargo clippy --workspace --all-targets -- -D warnings`
  - ホストの clippy は、触っていない 3 か所 (`core/src/openai_compat.rs`・`core/src/scratch.rs`・`src/vfs/link.rs`) に古い指摘を出す。これは無視してよい。
  - このホストで前から落ちる試験が 3 つある: `child::a_child_cannot_read_the_workers_environment`・`pdftotext_and_soffice`・`rag_index_worker` の `/proc/<pid>/environ`。
  - 生成した型 (`*.generated.ts`) は、それを書く試験を `RAG_WRITE_GENERATED=1` で流して作り直し、一緒にコミットする。
- フロント (`apps/frontend-web`):
  - 型: `node_modules/.bin/tsc -p tsconfig.app.json --noEmit`
  - lint: `node_modules/.bin/eslint <files>`
  - 試験: `node_modules/.bin/vitest run --configLoader runner <paths>`
  - ホストで `pnpm` と `tsc -b` は使わない (node_modules の持ち主が別)。
- 画面の台本と比較: `apps/frontend-web/e2e/README.md` と記憶 `frontend-e2e-harness.md`。前の版は `e2e/build.sh <着手時の HEAD> <out>`、直した版は `e2e/build.sh WORKTREE <out>`。撮った PNG と dist は終わったら消す。
- ディスクの空きは約 120GB (11-01 に、Claude の作業用の写しの残り 96GB を消した後)。
  - ビルドの前に `df -h /` を見て、15G を切っていたら止めて報告する。
  - 重いコマンド (cargo・全体の tsc・vitest の全件・e2e) を同時に何本も流さない。cargo は別の列のセッションとロックを取り合うので、待たされても止めない。
  - サブエージェントを worktree の隔離 (`isolation: "worktree"`) で走らせない。写しごとに Rust のビルドを最初からやり直して 7〜13GB を使い、終わっても消えずに残る (11-01 に 11 個・96GB が残っていた)。
  - `free -g` の available が 4G を切っていたら待つ。
- 作業ツリーは共有なので、他のセッションの書きかけでビルドが落ちることがある。自分が触っていないファイルの誤りなら、少し待ってから流し直す。

## dev への反映 (RAG-System のバックエンドを変えたとき)

- push の後、dev (`rag-system-dev`) の release を作り直し、`rag-backend` と `rag-index-worker` を入れ直す。手順は記憶 `dev-env-drift-on-deploy.md`。他のセッションの書きかけがあるときは、`git archive HEAD` → clean-src でビルドする。スキーマが変わっていないかを先に見る。
- AI-Router は、R7 で dev に入るまで反映しない。
- 画面 (Vite) は作業ツリーからそのまま反映される。dev の DB やファイルに試験のデータを書かない。

## セキュリティに関わる文書の書き方

コメント・文書・コミットのメッセージには、欠陥とその根拠 (ファイル・関数) と直し方を書く。攻撃の手順は書かない。

## 最後に返すもの

- 直した行と、それぞれの確かめ方 (コマンドと結果)
- コミットの一覧
- 残したこと・決めきれなかったこと・気づいた範囲外の不具合
`````

## タスク A1: チャットの中の分離と高解像度化を、ターンの横で走らせる

`````markdown
# タスク A1 (列: 後)

- 方針の段: A1。設計は §3 の前提。調査 §2 の「チャットの中の音源分離と高解像度化」。
- 読む記憶: `chat-media-tools.md`・`task-queue-and-stage-batching.md`・`media-job-gate-and-derivatives.md`・`chat-agent-permissions-and-subagents.md`
- 参考: 生成を同じ形で直した記録 `chat-generation-waits-2026-10-25.md` (`docs/AI/` の下を `ls docs/AI/*/*/chat-generation-waits* docs/AI/prs/chat-generation-waits*` で探す)。`RemoteAiWork::beside_turn` のコメント。

## やること

1. チャットのターンの中で待つ分離 (`src/ai_chat/separation.rs` → `services/user_jobs/separation.rs`) を、生成と同じく `beside_turn` で走らせる。ターンの確保の横で `InteractiveLease::for_tool` を取る (`remote_ai.rs` の `hold_row_group`)。
2. チャットのターンの中で待つ高解像度化 (`chat_file_jobs.rs` → `services/user_jobs/upscale.rs` の `hold_gpu`) も、ターンの中なら `for_tool` で手元のグループを取る。
3. エクスプローラから始めたジョブと、承認したカードから始めたジョブ (ターンの外) は、今の `UserJob` の保持のまま。
4. 試験: グループにターンの確保が生きているとき、チャットの中の分離と高解像度化が待たずにグループを取る。ターンの外のジョブは今どおり。`core/src/arbiter/gpu.rs` と `src/ai_chat/media.rs` の試験の書き方に合わせる。

## 確かめ方

- `cargo test -p fs --lib user_jobs`・`cargo test -p fs --lib ai_chat`・clippy。
- dev に入れる。実機の確認 (GPU 1 枚で、チャットから添付の分離) は、できれば行い、できなければ prs の「次に確かめること」に書く。
`````

## タスク A2a: 順番待ちにモデルの表を足す

`````markdown
# タスク A2a (列: 後・core を変える)

- 方針の段: A2a。設計は §3。調査 §2。
- 読む記憶: `task-queue-and-stage-batching.md`・`ai-worker-memory-and-gpu.md`・`architecture-review-2026-10.md` (GPU の順番待ちは `common::arbiter` 1 つ)・`llm-provider-openai-compat.md`

## やること (`core/src/arbiter/`)

1. 新しいモジュール (例: `core/src/arbiter/models.rs`) に、グループごとのモデルの表を置く。
   - `ModelKey { group, service, model }`。行は、使っている数・常駐か・大きさ (`Option<u64>`、この段では使わない)・最後に使った時刻。
   - `GpuGroups::use_model(&ModelKey, LeaseClass, wait) -> Option<ModelUse>`。`ModelUse` は落とすと数を 1 減らす (panic でも戻る)。
2. 規則は §3 の 1〜5。大きさが分からないので、規則 4 の「常駐でないモデルは 1 つずつ」を使う。
   - 別のモデルが待っている間は、同じかより低いクラスの新しい使用を、その後ろに並べる。待つ側が飢えないため。
   - バッチの保持が持つモデルなら、今の「道を譲る」(`set_yielded`) と同じ印で、バッチに手放させる。
3. 下ろす操作は、持ち主が 1 回だけ渡す `Evictor` (trait、`read_local_group_from` と同じ渡し方) で行う。この段では、今の `common::gpu_group` の下ろし方 (Ollama はモデル単位の `keep_alive: 0`・AI サービスは unload) を `Evictor` として `src/app/build.rs` で渡す。
4. 別のプロセス (インデックスのワーカー) が使えるよう、取り決め (`core/src/arbiter/protocol.rs` の `GpuClient` と `/api/v1/worker/arbiter/*`) に `use_model`・`renew`・`release` を足す。別のプロセスの使用は期限つき (今の保持と同じ)。
5. ダッシュボードのスナップショットに、載っているモデルと使っている数を足し、`arbiter.generated.ts` を作り直す。画面は型が合うだけでよい (表示はこの段では足さない)。
6. 試験: 規則ごとに 1 つ以上。特に「使っているモデルは下ろさない」「同じモデルは載せ換えない」「別のモデルはクラスの順で待つ」「待つ側の後ろに新しい使用が並ぶ」「バッチは道を譲る」「`ModelUse` が panic でも戻る」。`tokio::time::pause` で時刻を進める。

この段では呼び手を変えない (A2b)。

## 確かめ方

- `cargo test -p rag-core --lib arbiter`・`cargo test -p fs --lib arbiter`・clippy。
`````

## タスク A2b: GPU の呼び手を `use_model` に載せ替える

`````markdown
# タスク A2b (列: 後・core を変える)

- 方針の段: A2b。設計は §3。A2a の prs を読む。
- 読む記憶: `chat-media-tools.md`・`whisper-server-pitfalls.md`・`task-queue-and-stage-batching.md`・`yue2-music-backends.md`・`ai-worker-memory-and-gpu.md`

## やること

1. 自分でグループを空けている所を、全部 `use_model` に替える。`rg "unload_group_endpoints|unload_service|release\(\)" apps/backend-rs` で探す。少なくとも次の所:
   - チャットの文字起こし (`src/ai_chat/media.rs`)・音声入力 (`voice.rs`)・読み上げ (`services/speech`)
   - 生成・音楽・分離 (`services/user_jobs/remote_ai.rs`・`music.rs`・`separation.rs`)・吹き替え (`dubbing.rs`)・高解像度化 (`upscale.rs`、鍵は手元のグループ)
   - バッチ (`workers/stage_batch.rs`): 段のモデルを `ModelUse` で持ち、道を譲るときに手放す。前後に空ける処理は表に任せる。
   - チャットの LLM の呼び出し (`src/ai_chat/provider.rs` の `chat_once`): 行の枠と一緒に、行のモデルの `ModelUse` を呼び出しの間だけ持つ。サブエージェント・題名・字幕の翻訳 (`api/subtitle_translate.rs`) も同じ入口を通る。
   - `analyze_image` (`provider.rs`): 画像の説明の行のモデルの `ModelUse` を取る (行の枠は A3)。
2. `common::gpu_group::unload_group_endpoints` を消す。下ろすのは `Evictor` だけにする。
3. 試験: 「利用者 A の LLM の呼び出しが走っている間に、利用者 B の文字起こしが同じグループで呼ばれる」場面を、偽の `Evictor` と偽のサービスで組む。B は A の呼び出しが終わるまで待ち、A のモデルを下ろしてから走る。A の次の段は、B の後ろで待つ。
4. `docs/ai-features.md` と `docs/AI_Chat.md` の、GPU を空ける説明を直す。

## 確かめ方

- `cargo test -p fs --lib`・`cargo test -p rag-core --lib`・clippy。
- dev に入れる。2 つのタブで、チャットの返事の途中に別の会話で添付の文字起こしを始め、ジャーナルで下ろす順を確かめる (記憶 `dev-live-measurement-recipe.md`)。できなければ prs に書く。
`````

## タスク A3: ターンの上限と、利用者ごとに公平な行の枠

`````markdown
# タスク A3 (列: 後・core を変える)

- 方針の段: A3。調査 §1。B2 の prs を読む (行の枠 `llm_slots` は B2 で `rag-core` に移した)。
- 読む記憶: `config-registry-and-toml.md`・`chat-agent-permissions-and-subagents.md`・`llm-provider-openai-compat.md`

## やること

1. 設定の行を足す (`core/src/settings.rs` の `settings!`): 全体の同時のターンの数 (既定 16)・1 人の同時のターンの数 (既定 3)・行の枠を待つ上限の秒 (既定 600)。画面の設定に出すかは、周りの AI チャットの設定の行に合わせる。
2. ターンを始めるとき (`persistence.rs` の `SessionTurnGuard` の近く) に上限を見る。超えたら、文でなくコード (例 `ChatBusy`) で断る。画面はそのコードを訳の文にする (ja・en)。`session_id` の無い要求も数える。
3. 行の枠 (`rag-core` の `llm_slots`) を、届いた順から利用者ごとの順番に替える。AI-Router (R2) は、同じ枠をトークンごとの順番に使う。空いたら、待っている利用者のうち、最後に枠をもらったのが一番前の人に渡す。同じ利用者の中は届いた順。
4. 枠を 2 秒より長く待ったら、ターンの状態の出来事で「順番待ち (前に N 件)」を出す (今の状態の出し方を探して合わせる)。上限の秒を過ぎたら、コードの誤りで返す。
5. `analyze_image` も枠を取る。
6. 試験: 上限で断る・利用者ごとの順番 (A が 4 本、B が 1 本待つとき、B は A の 2 本目より先)・待ちの期限・`analyze_image` が枠を取る。

## 確かめ方

- `cargo test -p fs --lib llm_slots`・`ai_chat`・`rag-core` の settings の試験・clippy・画面の tsc と vitest (訳を足したら)。
- dev に入れる。
`````

## タスク A4: 1 段の中の読むツールを並列に、サブエージェントの数を設定に

`````markdown
# タスク A4 (列: 後・core を変える。設定の行を足すため)

- 方針の段: A4。調査 §1。
- 読む記憶: `chat-agent-permissions-and-subagents.md`・`ai-edit-tool-safety.md` (ループの番人 `loop_guard.rs`)・`llm-provider-openai-compat.md` (Anthropic の思考の署名)

## やること

1. `agent_step.rs` で、1 回の返事の中で続いて並ぶ「読む」ツール (`ToolSpec` の分類が `Read` のもの) を、まとめて同時に走らせる。上限は新しい設定の行 (既定 4)。
   - 読む以外の呼び出しが来たら、そこで区切る (前の読むツールが全部終わってから、1 つずつ)。
   - モデルに返す結果の順は、呼び出しの順のまま。
   - 確認待ちになるもの (読む行でも `confirm_reads` の行ではカードになる) は並べない。
   - 停止 (`turn_stopped`) と、ループの番人の数え方は今と同じに保つ。
2. 画面に流す `tool_start`・`tool_end` が、呼び出しの id で正しく結び付くか、画面の側 (`components/AIChat/`) で確かめる。順が入れ替わると壊れるなら、`tool_end` を呼び出しの順に出す。
3. サブエージェントの同時の数 (`subagent.rs` の `MAX_PARALLEL_TASKS = 4`) を設定の行にする (既定 4、上限 8)。
4. 試験: 3 つの読むツールが同時に走る (全部始まってから終わる)・書くツールで区切られる・結果の順・停止で全部止まる・サブエージェントの上限。

## 確かめ方

- `cargo test -p fs --lib ai_chat`・clippy。画面を触ったら tsc・vitest・e2e のチャットの場面。
- `docs/AI_Chat.md` の「1 ステップあたりのツール呼び出し数」の説明を直す。dev に入れる。
`````

## タスク A5: PDF・Office の添付から文字を取り出す

`````markdown
# タスク A5 (列: 後)

- 方針の段: A5。調査 §4。
- 読む記憶: `parser-helper-and-converter-uids.md`・`security-audit-2026-09.md` (パーサの前提)・`chat-media-tools.md`

## やること

1. インデックスの取り出し (`src/workers/rag_index_worker/documents.rs` の `extract_document_text` と、それが使う関数) を、`src/common/` の共有のモジュール (例 `common/document_text.rs`) に移す。インデックスのワーカーはそれを使う。変換器のサンドボックスを通す今の形を保つ。
2. チャットの文書の添付 (`src/ai_chat/attachments.rs` の `is_document_attachment` の枝) で、バイトを作業場所に書き、それで文字を取り出す。上限の字数は今と同じ。取り出せなかったら、モデルに「文字を取り出せなかった」と伝える (バイト列をそのまま渡さない)。
3. `read_file chat:<id>` の文書 (`chat_files.rs`) も同じ取り出しを使う。
4. 試験: docx (zip の XML) と rtf の添付から文字が出る・壊れたファイルは「取り出せなかった」になる。pdf の試験はこのホストで落ちる既知の試験と同じ理由で流せないことがあるので、そう書く。

## 確かめ方

- `cargo test -p fs --lib attachments`・`chat_files`・`rag_index_worker`・clippy。
- dev に入れて、PDF を添付して中身を聞く。
`````

## タスク A6: 外部 MCP の改善

`````markdown
# タスク A6 (列: 後)

- 方針の段: A6。調査 §5。
- 読む記憶: `security-audit-2026-09.md`・`chat-agent-permissions-and-subagents.md`
- 必ず守ること: `docs/AI_Chat.md` の「MCP Host」に書いた安全の決まり (stdio のサーバーの環境を空にしてから利用者 `rag-mcp` に替える・`setpriv`・名前空間・残ったプロセスを止める)。

## やること

1. 一覧の取り直しでターンを止めない。`McpHost::tool_definitions` は、前の一覧があればすぐ返し、古ければ裏で取り直す。一覧がまだ無いときだけ待つ。そのときもサーバーごとに同時に問い合わせ、全体で `AI_MCP_TIMEOUT_SECONDS` までにする。
2. サーバーにつなぎっぱなしにする。サーバーごとにクライアントを 1 つ持ち、使われないまま一定の時間 (新しい env、既定 300 秒) が過ぎたら閉じる。失敗したら 1 回だけつなぎ直す。stdio のプロセスの片付け (`rag-mcp` の残りを止める処理) は、閉じたときに行う。1 つのつなぎの上で同時の呼び出しができないなら、サーバーごとに順に流す。
3. 結果の画像のブロックを取り込む。モデルに画像として見せ (今の `open_original_file` の画像と同じ渡し方)、画面には会話のファイルとして出す。音声のブロックは会話のファイルにし、モデルには説明だけを渡す。
4. 試験: 試験用の MCP サーバー (既にあれば使う。無ければ stdio で答える小さなもの) で、一覧の取り直しが待たせない・つなぎっぱなしで 2 回目の呼び出しが起動しない・画像が取り込まれる。

## 確かめ方

- `cargo test -p fs --lib mcp`・clippy。`docs/AI_Chat.md` の MCP Host の節を直す。dev に入れる。
`````

## タスク B1: ツールの提供元と方針

`````markdown
# タスク B1 (列: 後・core を変える)

- 方針の段: B1。設計は §7 の「組み込みツールの方針」と §5 の `tools`。
- 読む記憶: `config-registry-and-toml.md`・`chat-agent-permissions-and-subagents.md`・`architecture-review-2026-10.md` (チャットのツールは `ai_chat::tool_spec` の表)

## やること

1. `ToolSpec` (`src/ai_chat/tool_spec.rs`) に提供元の欄を足す: `builtin:files`・`builtin:photos`・`builtin:media`・`builtin:web`・`builtin:generate`・`builtin:code`・`builtin:agent`。行ごとに 1 つ。MCP のツールは `mcp:<サーバー>`。
2. 方針の型 `ToolPolicy` を 1 つ作る。提供元ごとの on/off と、ツールごとの on/off。ツールごとの指定が提供元より勝つ。
3. 設定の行 `ai_tool_policy` (JSON、画面には出さない、env `AI_TOOL_POLICY`) を足す。既定は全部 on。今の設定のスイッチ (`code_sandbox_enabled` など) と MCP の `allowTools`・`denyTools` は残し、どちらかが off なら出さない。
4. `Offer` に方針を足し、出す・振り分ける・カードを実行するの 3 か所 (`tool_spec.rs`・`tools.rs`・`operations.rs`) で同じ判定を使う。
5. 画面の `chatTools.generated.ts` を作り直す (提供元が入る)。
6. 試験: 全部の行に提供元がある (番人)・提供元を切ると出ない・ツールを切ると出ない・切ったツールを名前で呼んでも断る・MCP のサーバーを切ると出ない。

## 確かめ方

- `cargo test -p fs --lib ai_chat`・`cargo test -p rag-core --lib settings`・clippy・画面の tsc。
- `docs/AI_Chat.md` に方針の節を足す。`docs/settings-reference.toml` を作り直す (`./async-setup.sh settings --toml`、記憶 `ai-node-gateway.md`)。dev に入れる。
`````

## タスク B2: LLM の束

`````markdown
# タスク B2 (列: 後・core を変える)

- 方針の段: B2。設計は §6 の「束」。調査 §3。
- 読む記憶: `llm-provider-openai-compat.md`・`config-registry-and-toml.md`・`backend-workspace-rag-core.md`
- 参考: 10-26 にチャットの既定を 1 行に戻した理由 `docs/AI/prs/ai-chat-default-single-2026-10-26.md`。束は「管理者が同じモデルと宣言した行の組を、名前 1 つで見せる」ので、あの問題 (画面と答えるモデルのずれ) にはならない。

## やること

1. `services/row_choice.rs` と `services/llm_slots.rs` を `rag-core` に移す。死活 (`services::liveness`) は trait (「この行は応答しているか」) で受ける。AI-Router (R2) も同じものを使う。枠を利用者ごとに公平にするのは A3 (この段では移すだけ)。
2. `rag-core` に `llm_bundles` を置く: `ModelBundle { id, label, members }`、設定の行 `ai_model_bundles` (env `AI_MODEL_BUNDLES`)、`Settings::validate` での検査 (メンバーが LLM の行・id が重ならない・行の id とも重ならない)。
3. 選び方の関数: 束の中で、落ちている行を除き、前のターンの行の枠が空いていればそれ、空いていなければ `row_choice` と枠の空きで選ぶ。ターンの間は変えない。サブエージェントの子は自分で選ぶ。
4. 束の能力 = 中の行の最小 (画像・思考の深さ・文脈の長さ)。
5. チャット: 会話の `model_id` と既定 (`AiAssignments::chat`) に束の id を置ける。答えた行の id をメッセージの情報に残す。前のターンと行が替わり、どちらかが Anthropic なら、前の思考を外して送る (`anthropic_compat.rs` の `bind_blocks` の近く)。
6. 画面がモデルの一覧を受け取る API に、束を `kind: "bundle"` で足す。画面の表示は F5。
7. 試験: 選び方 (前の行を続ける・混んでいたら別の行・落ちた行を避ける)・能力の最小・検査・思考を外す・答えた行の記録。

## 確かめ方

- `cargo test -p rag-core --lib`・`cargo test -p fs --lib`・clippy。生成した型があれば作り直す。
- `docs/ai-features.md` と `docs/AI_Chat.md` に束を書く。dev に入れる。
`````

## タスク B3a: 呼び手のツールの取り決め

`````markdown
# タスク B3a (列: 後)

- 方針の段: B3a。設計は §7 の全部 (特に `HostToolSpec`・確認待ちの流れ・カードの形)。
- 読む記憶: `chat-agent-permissions-and-subagents.md`・`ai-edit-tool-safety.md`・`architecture-review-2026-10.md` (ツールの表・`ToolError`)

## やること

1. `src/ai_chat/host_tools.rs` に、§7 の型を置く: `HostToolSpec`・`HostToolCall` (`phase`: `Preview`・`Execute`、`operation_ref`)・`HostToolOutcome`・汎用のカード `ApprovalCard`。serde で JSON にできる形にする (R6 でそのまま通信に載る)。カードの型は ts-rs で画面に出す。
2. trait `HostTools`: ツールの定義を返す関数と、呼び出しを実行する非同期の関数。ターンは 0 個以上の `HostTools` を持つ。
3. ループの対応:
   - 出すツール = 組み込み (方針の中) + 呼び手のツール。名前がぶつかったらターンを始めない。
   - 確認の要否は `HostToolSpec::approval` と `reads` で決め、判定は今の `approval.rs` の 1 か所を通す (`settle_pending_result`)。
   - 確認が要るとき: `Preview` で呼び、カードと `operation_ref` を確認待ちの店に積み、ターンを止める。承認されたら `Execute` を `operation_ref` 付きで呼ぶ。「常に許可」はカードの `approval_key` で効く。
   - 確認が要らないとき: すぐ `Execute`。
   - `defer` のツールは `tool_search` で読む。
4. 試験用の呼び手 (読むツール 1 つ・確認の要る書くツール 1 つ) を試験の中に作り、偽の LLM でターンを回す。読む → カード → 承認 → 実行 → 続きのターン、の全部の道を確かめる。

この段では、ファイルのツールは今のまま (B3b)。

## 確かめ方

- `cargo test -p fs --lib ai_chat`・clippy。
`````

## タスク B3b: ファイルのツールを `FsHost` に載せ替える

`````markdown
# タスク B3b (列: 後)

- 方針の段: B3b。B3a の prs を読む。
- 読む記憶: `ai-edit-tool-safety.md`・`chat-agent-permissions-and-subagents.md`・`fsevent-driven-architecture.md`・`viewer-share-url-conventions.md`

## やること

1. ファイルに結び付くツール (調査 §8 の一覧: `search_rag`・`search_files`・`list_files`・`read_file`・`open_original_file`・`inspect_file`・`grep_files`・`edit_file_*`・`write_file`・`move_file`・`delete_file`・`create_directory`・`photo_search`・`save_chat_files`・`present_files`) を、`HostTools` を実装する `FsHost` に移す。
2. 変えてはいけないもの: ACL の確かめ方・ファイルを uuid で固定するカード・読んでから編集の規則 (`safety.rs`)・行の `confirm_reads`・差分のプレビュー・「常に許可」の鍵・`ask_user` の pick・`present_files` のカード。`Preview` が今の確認待ちの操作を作り、その id を `operation_ref` にする。`Execute` は今の `operations.rs` を通す。
3. カードは、汎用の形 (`ApprovalCard`) に今の種類 (`kind`) を入れ、画面は今の描き方のまま (汎用の描き方は F4)。
4. 組み込みのツールの表 (`tool_spec.rs`) から、移したツールの行を外す。`chatTools.generated.ts` を作り直す。
5. 試験: 今の `ai_chat` の試験が全部通る (振る舞いは変えない)。足りなければ、移す前に試験を足してから移す。

## 確かめ方

- `cargo test -p fs --lib`・clippy・画面の tsc と vitest。
- e2e のチャットの場面 (確認待ちのカード・差分・移動・削除・pick) を前と後で撮り、差が無いこと。
- dev に入れ、編集と移動のカードを実際に通す。
`````

## タスク B4: ループから保存を外す

`````markdown
# タスク B4 (列: 後)

- 方針の段: B4。設計は §7 の `transcript_append`。
- 読む記憶: `chat-agent-permissions-and-subagents.md`・`collab-editing-lineage.md` (会話の続きの考え方の参考)・`dev-live-measurement-recipe.md` (`tool_trace`)

## やること

1. ループ (ターンを回す部分) が、前のやり取りを引数で受け取り、出来事と `transcript_append` を返す形にする。ループの中で `AiChatStore` を読み書きしない。
2. 保存は `fs` の側の `TurnDriver` (名前は周りに合わせる) が行う: 前のやり取りを読む → ループを回す → 出来事を画面に流す → `transcript_append` と、今保存しているもの (本文・`model_content`・`tool_trace`・添付・出典・提示したファイル) を書く。
3. 確認待ちの店と、会話のファイル (`chat:<id>`) の店を trait にする (`PendingStore`・`ChatFiles`)。`fs` が SQLite とプールで実装する。
4. `ChatContext` の中で、ループが使ってよいものを型で絞る。ループが `AppContext` に触れないことを番人にする (ソースを読む試験、`lib.rs` の `layering` と同じ形)。
5. 振る舞いは変えない。

## 確かめ方

- `cargo test -p fs --lib`・clippy・e2e のチャットの場面 (前と後で差が無いこと)・dev に入れて会話の続き・停止・つなぎ直しを通す。
`````

## タスク B5: クレート `ai-harness`

`````markdown
# タスク B5 (列: 後)

- 方針の段: B5。設計は §10 のリポジトリ。B3a・B3b・B4 の prs を読む。
- 読む記憶: `backend-workspace-rag-core.md`・`large-file-splitting-recipe.md`・`chat-code-sandbox.md`

## やること

1. `apps/backend-rs/harness/` にクレート `ai-harness` を作り、workspace に足す。頼れるのは `rag-core` だけ。
2. 移すもの: ループ・確認待ちの判定 (`approval.rs`)・`loop_guard`・プロンプトの組み立ての汎用の部分・ツールの定義の組み立て・`tool_search`・`todo_write`・`ask_user`・`task` (サブエージェント)・外部 MCP・`web_search`・`http_request`・`run_code` (とそのサンドボックス)・追い打ちのターン (`followup`)・トレース・出来事・`host_tools` の型。
3. `fs` に残すもの: `FsHost` (ファイルのツール・`edit_match`・`text_diff`)・`TurnDriver` と保存・添付とアップロード・API の道。
4. メディアと生成のツール (文字起こし・フレーム・高解像度化・分離・変換・生成・音楽・yt-dlp) は、`fs` の側の呼び手 `MediaHost` にする。C3 で AI-Router の組み込みに替わるまでの形。
5. RAG-System に固有の文 (ファイルのツールの使い方の案内など) は、呼び手のツールの説明か `instructions` で渡す。ハーネスに RAG-System の言葉を残さない。
6. 番人: `ai-harness` のソースに `fs` の型の名前 (`TreeStore`・`FileOps`・`AppContext` など) が無いこと。依存の向きは Cargo が守る。
7. 1 回で終わらなければ、済んだ所までで止める (共通の前提の「使い方」)。

## 確かめ方

- `cargo test -p ai-harness`・`cargo test -p fs --lib`・clippy・e2e のチャットの場面・dev に入れる。
- `docs/AI_Chat.md` の「実装の主な参照先」を直す。
`````

## タスク R1: AI-Router の骨組み

`````markdown
# タスク R1 (列: ル)

- 方針の段: R1。設計は §5・§6・§10。
- 読む記憶: `ai-node-gateway.md`・`backend-workspace-rag-core.md`・`config-registry-and-toml.md`・`registry-driven-service-monitoring.md`・`security-audit-2026-09.md`
- `rag-core` は読むだけ。変えたくなったら止めて聞く (列「後」と取り合うため)。

## やること

1. `apps/backend-rs/router/` にクレート `ai-router` (バイナリ `ai_router`) を作り、workspace に足す。頼れるのは `rag-core` だけ (`fs` に頼らない)。
2. 設定: TOML のファイル 1 つ (待ち受けのアドレス・データの場所・公開の URL)。表・束・トークン・方針は SQLite (`router.db`、スキーマ `router/src/schema.sql` の 1 本) に置く。
3. トークン: `air_` で始まる乱数を作り、SHA-256 だけを保存する。照合は定数時間。方針は §5 の欄を全部持つ型にする (まだ使わない欄も)。
4. エンドポイントの表: `rag_core::config::AiEndpoint` の形をそのまま使う。死活は RAG-System の `services::liveness` と同じ考え方で、裏の巡回 1 つ (15 秒) が調べ、要求の中では調べない。
5. HTTP (axum): `GET /healthz` (認証なし)・認証の層・`GET /v1/capabilities` (§5)。
6. 管理の CLI: `ai_router serve`・`token create --name <名前> --policy <JSON のファイル>` (トークンを 1 回だけ表示)・`token list`・`token revoke`・`endpoints import <RAG-System の AI_ENDPOINTS の JSON>`・`bundles set <JSON>`。
7. 利用者向けの文書 `docs/ai-router.md` を作る (何か・設定・CLI・API の一覧。この段で動くものだけを書き、残りは「予定」として方針へのリンク)。
8. 試験: トークンの照合 (正しい・違う・取り消した)・`capabilities` が方針で絞られる・スキーマが違う DB で止まる。

## 確かめ方

- `cargo test -p ai-router`・clippy (workspace)。
`````

## タスク R2: 互換 API

`````markdown
# タスク R2 (列: ル)

- 方針の段: R2。設計は §2・§6。B2 の prs を読む (`row_choice`・`llm_slots`・`llm_bundles` は `rag-core` にある)。
- 読む記憶: `llm-provider-openai-compat.md`・`chat-agent-permissions-and-subagents.md`
- `rag-core` は読むだけ。

## やること

1. `GET /v1/models`: トークンが使える束と行。
2. `POST /v1/chat/completions` (OpenAI 互換) と `POST /v1/messages` (Anthropic 互換)。ストリームあり・なし。ツールの定義と呼び出しはそのまま通す (組み込みツールは動かさない)。
   - 受けた形を `rag-core` の中の形に読み、選んだ行に `LlmClient` で送り、返事を受けた形に書き直す。OpenAI で受けて Anthropic の行へ、その逆も通す。
   - Anthropic で受けて Anthropic の行に送るときは、思考の署名をそのまま返す。形が替わるときは、送れない思考を外す。
3. 束と行の選び方は `llm_bundles`、行の枠は `llm_slots` (トークンを「利用者」として公平に配る)。
4. クラス (§2): `X-AI-Priority` と `service_tier` を読み、トークンの上限で下げる。トークンとクラスごとの同時実行数を超えたら `Retry-After` 付きの 429。
5. 試験: 偽の上流 (OpenAI・Ollama・Anthropic の形) を試験の中に立て、3 × 2 の形の組み合わせ・ストリーム・ツールの呼び出し・束の選び方・429 を確かめる。

## 確かめ方

- `cargo test -p ai-router`・clippy。`docs/ai-router.md` に API を書く。
`````

## タスク R3: 順番待ちと窓

`````markdown
# タスク R3 (列: ル・core を変える)

- 方針の段: R3。設計は §3・§4。A2a・A2b の prs を読む。
- 読む記憶: `task-queue-and-stage-batching.md`・`ai-worker-memory-and-gpu.md`・`pascal-gpu-vulkan-fallback.md`

## やること

1. AI-Router のプロセスで `rag-core` の順番待ち (`arbiter`) を使う。グループは AI-Router の表から。
2. モデルの表に大きさを足す (`rag-core`、§3 の規則 4): グループの VRAM の量 (設定で上書きできる・無ければ `nvidia-smi --query-gpu=index,memory.total`)・載せた後の大きさ (Ollama の `/api/ps` の `size_vram`・AI サービスの状態。AI ワーカーと whisper の状態に VRAM の量が無ければ足す: `apps/ai-worker/`・`core/src/whisper_service/`)。量が分かるグループでは予算に入るだけ一緒に載せ、同じ機械の余白 (既定 512 MB) を引く。
3. 窓の API (§4): `POST /v1/windows` (需要を申告して待つ・最長 20 秒)・`/renew` (`ok` か `yield`)・`DELETE`。`X-AI-Window` の付いた要求だけを `batch` で受け、無い `batch` は 429。
4. 需要の表と選び方 (§4): 件数と古さ・最低の時間 (3 分)・上限の時間 (20 分)・トークンを順に回す。
5. R2 の互換 API の LLM の呼び出しも `use_model` を通す。
6. ダッシュボード用の `GET /admin/arbiter` (順番待ちのスナップショット)。
7. 試験: `tokio::time::pause` で、2 つのトークンが別のモデルの需要を出す場面・対話が割り込んで窓が `yield` になる場面・予算に入る 2 つが一緒に載る場面・窓の期限切れ。

## 確かめ方

- `cargo test -p ai-router`・`cargo test -p rag-core --lib arbiter`・`cargo test -p fs --lib arbiter`・clippy。Python を触ったら AI ワーカーの試験 (`apps/ai-worker/`)。
`````

## タスク R4: 埋め込み

`````markdown
# タスク R4 (列: ル・core を変える)

- 方針の段: R4。設計は §9。調査 §6。
- 読む記憶: `embedding-server-single-slot.md`・`native-stack-distribution.md`・`photo-search-architecture.md`

## やること

1. `deploy/ai-services.json` に系統 `embedding` のサービスを足す (今の `rag-llama-embedding` の llama-server。ポートは表の 1 か所に書く)。`rag-core` の `ai_services` に系統を足す。
2. `POST /v1/embeddings` (OpenAI 互換): トークン・クラス・行の選び方。応答の `model` に行のモデルを入れる。
3. エンジンの手前に、クラスの順の待ち列を置く。エンジンへは 16 件ずつ送り、`interactive` の要求は件の切れ目で先に通す。
4. 埋め込みのモデルを常駐にする (§3 の規則 5)。
5. 試験: 大きい `batch` の要求の途中に来た `interactive` が先に返る・`model` が入る・常駐が下りない。

## 確かめ方

- `cargo test -p ai-router`・`cargo test -p rag-core --lib`・clippy。`docs/ai-router.md` を直す。
`````

## タスク R5: AI サービスの API と仮置き

`````markdown
# タスク R5 (列: ル)

- 方針の段: R5。設計は §6・§8。調査 §4。
- 読む記憶: `whisper-server-pitfalls.md`・`yue2-music-backends.md`・`ai-analysis-image-is-not-the-original.md`・`hashed-dependency-locks.md`・`parser-helper-and-converter-uids.md`

## やること

1. 仮置き (§8): `POST /v1/files`・`GET`・`DELETE`。トークンごとの容量と期限・同じ中身を 1 つに・期限切れの掃除・全体の上限。中身から作ったものの覚え書き (ハッシュで引く)。
2. OpenAI 互換: `/v1/audio/transcriptions` (whisper、`verbose_json` の区間と、長い音声の区切り)・`/v1/audio/speech` (読み上げ)・`/v1/images/generations` (画像の生成の行)。
3. 独自: `/v1/ocr`・`/v1/faces`・`/v1/clip/image`・`/v1/clip/text` (AI ワーカーの API を `rag-core` の `ai_service_client` で呼ぶ)。
4. ジョブ: `POST /v1/jobs` (`separation`・`upscale`・`music`・`cover`)・`GET`・`DELETE`。進み具合・取り消し・出力は仮置きのファイル。高解像度化は `rag-core` の `image_upscale` (realesrgan) を AI-Router の機械で動かす。
5. 全部 `use_model` とクラスと方針 (`services`) を通す。
   - 仮置きのファイルとジョブは、作ったトークン (短いトークンならその `end_user`) だけが読める。
   - 分離の 2 件目を 409 で断らず、`use_model` で待たせる (AI ワーカーの分離の 409 は、AI-Router からは見えないようにする)。
6. 1 回で終わらなければ、済んだ所までで止める。
7. 試験: 偽のサービスで、それぞれの道・方針で断る・容量で断る・期限で消える・ジョブの取り消し・ほかのトークンのジョブとファイルを読めない・分離の 2 件目が待って通る。

## 確かめ方

- `cargo test -p ai-router`・clippy。`docs/ai-router.md` を直す。
`````

## タスク R6: ターン API

`````markdown
# タスク R6 (列: ル)

- 方針の段: R6。設計は §7 の全部。B3a〜B5 の prs を読む。
- 読む記憶: `chat-agent-permissions-and-subagents.md`・`chat-media-tools.md`・`chat-code-sandbox.md`・`security-audit-2026-09.md`

## やること

1. `ai-harness` を AI-Router に載せる: `POST /v1/turns` (SSE)・`/v1/turns/{id}/host-results`・`/decisions`・`/stop`・`GET /v1/turns/{id}/stream?after=`。出来事の名前と欄は §7 のとおり。
2. 呼び手のツール: `host_tool_call` を流し、結果の POST を待つ (既定 10 分)。呼び手は AI-Router につながる側だけ。
3. 確認待ちのカードを `router.db` に置く (トークン・`end_user`・期限)。
4. 組み込みツール: ハーネスのもの (web_search・http_request・run_code・todo・ask_user・task・tool_search・MCP) と、R5 の上に作り直すメディアのツール (文字起こし・フレーム・高解像度化・分離・ffmpeg の変換・生成・音楽・yt-dlp)。メディアのツールが受けるのは仮置きのファイル (`file:<id>`) で、出力も仮置き。`ffmpeg` は `rag-core` の組み立てとサンドボックスを使う。
5. 方針: トークンの `tools`・`mcp_servers` と、要求の `builtin` (狭めるだけ)。
6. 短いトークン: `POST /v1/session-tokens` (§5)。
7. 試験: 偽の呼び手 (HTTP で `host-results` を返す) と偽の LLM で、読む → カード → 承認 → 実行 → 続きのターン・停止・つなぎ直し・期限切れ・方針で断る。

## 確かめ方

- `cargo test -p ai-router`・`cargo test -p ai-harness`・clippy。`docs/ai-router.md` にターン API を書く。
`````

## タスク R7: AI-Router のセットアップ

`````markdown
# タスク R7 (列: ル)

- 方針の段: R7。設計は §10。
- 読む記憶: `setup-structure-and-entries.md`・`ai-node-gateway.md`・`native-stack-distribution.md`・`hashed-dependency-locks.md`・`dev-env-drift-on-deploy.md`・`admin-privilege-origins.md`
- 守ること: 記憶 `setup-structure-and-entries.md` の「PrivatePIDs のユニットの本体は SIGTERM のハンドラが要る」・AI のポートは持ち主のユニットだけが受ける (nftables)。

## やること

1. `RAG_NODE_ROLE=ai` を AI-Router の役割に置き換える (後方互換は作らない)。作るもの: `ai_router`・`whisper_service`・`rag_convert_run`。ユニット: AI-Router・AI ワーカーの各モード・whisper・埋め込み・Ollama。
2. Caddy: AI-Router の 1 か所だけを外に開く。HTTPS (公開の名前があれば自動の TLS、無ければ前のプロキシで終端。`docs/setup.md` の今の書き方に合わせる)。今の AI ゲートウェイ (`ai_gateway_caddy_block`) は消す。
3. 最初のトークンを作って、セットアップの終わりに 1 回だけ表示する。
4. 1 台に両方を入れる既定: RAG-System と AI-Router を同じ機械に入れ、RAG-System の側には自分の AI-Router の URL とトークンを書く (C1 の設定の行が入るまでは、書く場所だけを用意する)。
5. dev (`rag-system-dev`) に AI-Router を入れる。
6. `docs/setup.md` を直す。

## 確かめ方

- セットアップのシェルの検査 (今の CI と同じもの、`bash -n` など)・dev に入れて `/healthz` と `/v1/capabilities` を叩く。
`````

## タスク C1: RAG-System のクライアントと設定

`````markdown
# タスク C1 (列: 後・core を変える)

- 方針の段: C1。設計は §5・§10。R1〜R6 の prs と `docs/ai-router.md` を読む。
- 読む記憶: `config-registry-and-toml.md`・`registry-driven-service-monitoring.md`・`architecture-review-2026-10.md` (`Settings::in_effect`)

## やること

1. `apps/backend-rs/router/client/` にクレート `ai-router-client` (型つきのクライアント) を作る。RAG-System が使う道だけ。
2. 設定の行 `ai_router_url`・`ai_router_token` ([Secret]) を足す。
3. 死活の巡回が `GET /v1/capabilities` を読み、使える機能の答えを持つ。`Settings::in_effect`・ツールの出し分け・設定の画面の「使える機能」の表示は、その答えを読む。
4. 呼ぶ所の載せ替えは C2〜C4。この段では「何が使えるか」だけを替える。
5. 試験: 偽の AI-Router で、使える機能が答えに合わせて変わる・届かないときは AI の機能だけが止まる。

## 確かめ方

- `cargo test -p fs --lib`・`cargo test -p ai-router`・clippy・画面の tsc。dev に入れる。
`````

## タスク C2: インデックスを AI-Router に

`````markdown
# タスク C2 (列: 後)

- 方針の段: C2。設計は §4・§9。
- 読む記憶: `task-queue-and-stage-batching.md`・`rag-index-enqueue-sites.md`・`photo-search-architecture.md`・`embedding-server-single-slot.md`・`transcript-data-separation.md`

## やること

1. `StageRunner` (`workers/stage_batch.rs`) を窓に載せ替える: 需要を出して窓を待ち、窓の同時件数だけ自分の待ち行列から取り、`yield` で止める。
2. 段の処理 (画像の説明・OCR・顔・CLIP・文字起こし・埋め込み) を、AI-Router の API に替える。送る前に縮める今の形を保つ。
3. 検索の問い合わせの埋め込みは `interactive` で送る。届かないときは BM25 だけで答える。
4. インデックスに埋め込みのモデルの名前と次元を記録し、AI-Router の答えと違ったら、密ベクトルの検索とインデックスを止め、管理者に再インデックスを求める。
5. 試験: 偽の AI-Router で、窓の取得・`yield`・期限切れで行が戻る・モデルの違いで止まる。

## 確かめ方

- `cargo test -p fs --lib`・clippy。dev で、写真と文書のインデックスが AI-Router 経由で進むこと・検索が答えること。
`````

## タスク C3: チャットを AI-Router に

`````markdown
# タスク C3 (列: 後)

- 方針の段: C3。設計は §7。
- 読む記憶: `chat-agent-permissions-and-subagents.md`・`chat-media-tools.md`・`explorer-chat-hook-structure.md`

## やること

1. RAG-System のチャットの API が、AI-Router のターンを始め、流れを画面へ中継する。画面が受ける出来事の形は今のまま (違いは中継で吸収する。F3 の `ChatTransport` が入っていれば、それに合わせてよい)。
2. `host_tool_call` を受けたら `FsHost` で実行し、結果を返す。
3. `transcript_append` を今の表に保存する。添付は AI-Router の仮置きに送り、AI-Router が作ったファイルは会話のファイル (`ai-chat-attachments`) に写す。
4. 判断 (カードの承認・`ask_user` の答え)・停止・つなぎ直しを AI-Router に送る。
5. RAG-System の中のハーネスの呼び出しと `MediaHost` を消す。
6. 試験: 偽の AI-Router で、ファイルのツールの往復・カード・添付・停止。

## 確かめ方

- `cargo test -p fs --lib`・clippy・e2e のチャットの場面・dev で会話・編集のカード・添付の文字起こし。
`````

## タスク C4: ファイルのジョブを AI-Router に

`````markdown
# タスク C4 (列: 後)

- 方針の段: C4。
- 読む記憶: `media-job-gate-and-derivatives.md`・`yue2-music-backends.md`・`ffmpeg-vaapi-container-gap.md`

## やること

1. エクスプローラのジョブ (高解像度化・分離・読み上げ・吹き替え・字幕の翻訳・音楽・画像の生成) を、AI-Router のジョブと API に替える。入力は仮置きに送り、出力をフォルダに保存する。ジョブの表と画面の進み具合は RAG-System のまま。
2. 動画の変換 (ffmpeg・NVENC) は RAG-System に残す。
3. 試験: 偽の AI-Router で、ジョブの開始・進み具合・取り消し・出力の保存。

## 確かめ方

- `cargo test -p fs --lib`・clippy・dev でそれぞれのジョブを 1 回ずつ。
`````

## タスク C5: RAG-System から AI の部分を消す

`````markdown
# タスク C5 (列: 後・core を変える)

- 方針の段: C5。設計は §1 の表。
- 読む記憶: `ai-node-gateway.md`・`setup-structure-and-entries.md`・`db-redesign-no-legacy.md`・`shared-working-tree-no-stash.md` (消すのは `git ls-files` に出るものだけ)

## やること

1. RAG-System の中から消す: GPU の順番待ちの使用 (メディアの枠は残す)・`/api/v1/worker/arbiter/*`・エンドポイントの表と割り当ての設定と画面 (管理画面は F7 へ)・`gpu_group`・AI の行の死活・埋め込みのユニット・メインノードへの AI ワーカーの導入 (AI-Router の役割が入れる)。
2. `docs/setup.md`・`docs/ai-features.md`・`docs/AI_Chat.md`・`docs/architecture.md` を直す。
3. 記憶の `MEMORY.md` の索引で、消したものを指す行を直す (記憶のファイルの更新)。

## 確かめ方

- `cargo test --workspace`・clippy・画面の tsc・vitest・e2e の全場面・dev のセットアップを作り直して全部動く。
`````

## タスク F1: 差し込み口 `ChatHost`

`````markdown
# タスク F1 (列: 前)

- 方針の段: F1。設計は §7 の「チャットの部品」。調査 §8 の画面の一覧。
- 読む記憶: `explorer-chat-hook-structure.md`・`react-compiler-hook-order.md`・`viewer-share-url-conventions.md`・`shortcut-dispatch-architecture.md`・`frontend-router.md`・`control-names-convention.md`

## やること

1. `components/AIChat/` に `ChatHost` の型と文脈を置く: ファイルを開く・場所を選ぶ (`ask_user` の pick と添付の保存)・提示したファイルのカードを描く・ジョブの進み具合・利用者と設定・エクスプローラで開く。
2. RAG-System の実装 (`FullPreviewOverlay`・`PathPickerModal`・`PresentedFiles`・`Thumbnail`・`explorerLink`・`navigate`・`fs/events`・`UserContext`・`ConfigContext`・`UserJobsContext` を使うもの) を `AIChat/` の外に置き、チャットを置く 2 か所 (タブとプレビューの横) で渡す。
3. 番人 (vitest): `components/AIChat/` の中から、`components/FileExplorer`・`src/router`・`contexts/` を import しない (`ChatHost` の実装の側だけが読む)。今の番人の試験の書き方に合わせる。
4. 振る舞いと見た目は変えない。

## 確かめ方

- tsc・ESLint・vitest (`AIChat` と番人)・e2e のチャットの場面を前と後で撮り、差が 0。
`````

## タスク F2: チャットの見た目を部品の中へ

`````markdown
# タスク F2 (列: 前)

- 方針の段: F2。
- 読む記憶: `css-modules-architecture.md`・`theme-switching-architecture.md`・`responsive-css-single-mechanism.md`・`component-class-vocabulary.md`・`z-index-bands-and-containing-blocks.md`

## やること

1. `src/index.css` の `.chat-` の規則 (約 175 個) を、`components/AIChat/` の CSS Modules に移す。外のライブラリの DOM に当てるものは、記憶の決まりどおり `*.skin.css`。
2. チャットが読む CSS 変数を 1 か所 (例 `AIChat/chatTheme.css`) に並べ、部品の外から渡す変数の一覧として説明を書く。値は今の全体の変数を参照する。
3. 見た目は変えない。

## 確かめ方

- tsc・ESLint・vitest (スタイルの番人を含む)・e2e の全部のチャットの場面を、明るい・暗い・スマホの幅で前と後に撮り、差が 0。
`````

## タスク F3: 通信の差し込み口 `ChatTransport`

`````markdown
# タスク F3 (列: 前)

- 方針の段: F3。
- 読む記憶: `api-route-table-and-generated-types.md`・`explorer-chat-hook-structure.md` (SSE はつなぎ直すフック)・`insecure-context-web-apis.md`

## やること

1. `components/AIChat/` が使う API (会話の一覧と操作・ターンの開始と流れ・つなぎ直し・停止・カードの実行・`ask_user` の答え・アップロード・添付の URL・好み・状態・音声) を、`ChatTransport` の型にまとめる。
2. RAG-System の実装は今の `lib/api/routes.ts` の道を使い、`AIChat/` の外に置く。
3. 番人: `components/AIChat/` の中から `lib/api` を直接 import しない (`ChatTransport` の実装の側だけ)。
4. 振る舞いは変えない。

## 確かめ方

- tsc・ESLint・vitest・e2e のチャットの場面の差が 0。
`````

## タスク F4: 汎用のカード

`````markdown
# タスク F4 (列: 前)

- 方針の段: F4。設計は §7 のカードの形。B3a・B3b の prs と、生成されたカードの型を読む。
- 読む記憶: `control-names-convention.md`・`chat-agent-permissions-and-subagents.md`・`component-class-vocabulary.md`

## やること

1. 汎用のカード (`title`・`summary`・`preview` の `diff`・`markdown`・`json`・`text`・`approval_key`) を描く部品を作る。長い中身は今のカードと同じく畳む。
2. `kind` ごとの描き方を、`ChatHost` から登録できるようにする。RAG-System は今のカード (差分・移動・削除など) を登録する。
3. 登録の無い `kind` は汎用で描く。
4. 試験: 汎用の 4 つの形・登録した描き方が勝つ・秘密らしいキーの伏せ字 (今の決まり)。

## 確かめ方

- tsc・ESLint・vitest・e2e のカードの場面の差が 0 (RAG-System のカード)。汎用のカードは新しい場面を足して撮る。
`````

## タスク F5: 束をモデルのメニューに

`````markdown
# タスク F5 (列: 前)

- 方針の段: F5。B2 の prs を読む。
- 読む記憶: `component-class-vocabulary.md` (SelectMenu)・`control-names-convention.md`

## やること

1. チャットのモデルのメニューに、束を行と分けて出す (束の名前・中の行の数・束の能力)。選べば会話の `model_id` が束の id になる。
2. 答えた行を、メッセージの情報 (今モデル名を出している所) に出す。
3. 設定の「チャットの既定」の選択肢にも束を出す。
4. 訳は ja・en の両方。

## 確かめ方

- tsc・ESLint・vitest・e2e にメニューの場面を足して撮る。
`````

## タスク F6a〜F6d: チャットの部品のパッケージ (F6 を 5 つに分けた)

F6 は着手前の測定 (`docs/AI/research/open/chat-ui-package-scope-2026-11-01.md`) で、`AIChat/` を `mv` するだけでは済まないと分かり、次の 5 つに分けた。判断はオーケストレーターが「出来上がりの質」で決めた (実装の量は理由にしない)。**この順に 1 つずつ流す (列: 前)**。

決めたこと:

1. 共通の部品の置き場 = **共有パッケージ `apps/ui-kit/`** を切り出す (frontend-web・chat-ui・F7 の管理画面が使う)。`@rag-web` 別名で互いのソースを読む形・`ChatHost` に差し込ませる形は採らない。ui-kit は `lib/api`・`services/`・ルーター・アプリの文脈を読まない。どこまでを ui-kit に入れるかは、F6b が閉包の測定に基づいて決める (チャットが使う `components/common/` の部品・Markdown・`shortcuts/`・`useEventCallback` や `useModalLayer` などの hooks・`fileUtils` などの utils・尺度の変数)。ui-kit に入れたものを frontend-web が読むときも ui-kit から読む (写しを残さない)。F7 の `@rag-web` 別名は、F6b で ui-kit に置き換えて廃止する。
2. **pnpm の workspace にする** (直下に `pnpm-workspace.yaml`・lockfile 1 つ)。各アプリが別の lockfile を持つ形は採らない。
3. カスタム要素は **light DOM** (CSS Modules の名前は hash で衝突しない・ダイアログのポータルが `document.body` に届く)。shadow DOM は使わない。見た目は `--chat-*` の変数で渡す。
4. 尺度 (`--space-*`・`--text-*`・`--radius-*`・`--z-*`・`--shadow-*` など) は ui-kit が既定の値を持つ (ui-kit の基本の CSS)。アプリは同じ名前を上書きできる。チャットの色は今の `--chat-*` のまま。
5. 訳は、ui-kit とチャットがそれぞれ自分の束 (ja/en の JSON と `resources` の export) を持つ。アプリは `addResourceBundle` で足す。`AIChat/` が引く `chat.*` 以外の 9 個 (`common`・`preview`・`jobs`・`pathPicker`) は、持ち主の束に移すか、チャットの束に置く。

共通のやること・決まり: 「共通の前提」のブロックに従う。ディスク・メモリを確かめる。pnpm の依存の変更・`node_modules` の作り直しは LXD コンテナ (`rag-system-dev`) の中で (記憶 `frontend-dev-workflow.md`)。権限で詰まったら「途中」として、ユーザーに頼むコマンドを返す。e2e の後始末に広いパターンの `pkill` を使わない。確かめ方はどれも tsc・ESLint・vitest・e2e のチャットの全場面 (と、触った他の場面) の前後の差 0。✅ は検証が通ってから。

### F6a: `AIChat/` の閉包から `lib/api`・`services/` を切る

`useSpeech`→`speechApi`→`lib/api`、`services/UserJobService` の `isActiveState` (型の側へ)、ほか `AIChat/` が `lib/api`・`services/`・`config/externalServices` などアプリ固有のものを読む所を、`ChatHost`/`ChatTransport` の差し込み口か、型・純関数への移動で切る。結果の閉包に `axios` が入らないこと (番人を 1 つ足す)。調査の文書の閉包の表を出発点にして、切ったあとの閉包を prs に書く。

### F6w: pnpm の workspace にする

リポジトリ直下に `pnpm-workspace.yaml` と lockfile (`apps/frontend-web`・`apps/ai-router-admin` を入れる。lockfile は 1 つ)。`async-setup.sh` の `setup/`・CI (`.github/`)・`scripts/hashed-locks.py`・`pnpm.auditConfig`・`apps/frontend-web/e2e/build.sh`・dev のコンテナの手順・ドキュメントを追随させる。コードは動かさない。コンテナの中で `pnpm install --frozen-lockfile`・ビルド・vitest・e2e の `build.sh` が通ること、セットアップのスクリプトが新しい形を読むことを確かめる (インストーラの全体は流せなければ、読んで確かめた範囲を prs に書く)。

### F6b: 共通の部品のパッケージ `apps/ui-kit/`

決めたこと 1・4 のとおり。`mv` で動かし、frontend-web・F7 の管理画面の import を ui-kit に付け替える。`src/` を走査する番人 (`cssModules`・`cssLayers`・`focusVisible`・`hoverFeedback`・`controlNames`・`clickables`・`modalDialogs`・`styleConventions`・`dimensionScale`・`motionAndElevation` など) が ui-kit も見ること (パスを足し、動いていることを意図的な違反で確かめる)。ui-kit の試験の設定 (vitest)・`tsconfig`・ESLint。訳は決めたこと 5 のとおり ui-kit の束を持つ。

### F6g: 生成された型の置き場 (core ●、列: 前だがバックエンドの試験の書き先も変える)

F6b の担当が見つけた: `types/*.generated.ts` の書き先が Rust の試験に固定されている (`core/src/arbiter/mod.rs`・`core/src/settings.rs`・`src/api/response_types.rs`・`src/services/user_jobs/mod.rs`・`src/ai_chat/loop_tests/{tool_spec,host_tools}.rs` ほか。grep で全部洗い出す)。新しい workspace パッケージ `apps/ai-types/` (`@rag-system/ai-types`) を作り、AI の取り決めの型 (チャットのツール・呼び手のツール・arbiter・AI の設定・ターンの出来事など、AI-Router の API に出る型) をそこへ書き出す。RAG-System の答えの型 (`api.generated`) から AI の分を切り離す。ui-kit・chat-ui・管理画面・frontend-web が `@rag-system/ai-types` から読む。ui-kit は生成された型を読まない (F6b の決めのまま)。旧い置き場・symlink・写しは残さない。`rag-core` を変える ● のタスク: 他の ● と同時に流さない。生成のテスト (`cargo test … export_bindings` の類) が新しい置き場に書くこと、`git diff` が空 (再生成して差が出ない) こと、frontend-web・管理画面の tsc・ESLint・vitest・ビルドが通ること、`async-setup`・CI・`e2e/build.sh`・dev のユニットの `ReadWritePaths=`・番人 `the_tree_is_one_pnpm_workspace_that_the_dev_unit_can_install` が新しいパッケージに追随することを確かめる。管理画面の `@rag-web` のうち生成された型の分をここで外す (行の編集の部品は C5)。

### F6h: ターンの出来事の型を TS に生成する

F6g の担当の指摘: R6 のターン API の出来事 (`turn_end`・`approval_required`・`ask_user`・`host_tool_call`・`files`・`content`・`tool_end`・`done` ほか。`docs/ai-router.md` と `docs/AI/prs/ai-router-turn-api-2026-11-01.md` が正) と、呼び手が送る本文 (`POST /v1/turns` の要求・`host-results`・`decisions`・`session-tokens`) に TS の生成された型が無く、`apps/frontend-web/src/components/AIChat/chatStreamEvents.ts` が手で読んでいる。Rust 側 (`apps/backend-rs/harness/`・`router/` の型) に `ts-rs` の型を付け、F6g の `settle_generated(GeneratedHome::AiTypes, …)` で `apps/ai-types/src/turn.ts` (名前は任せる) に書き出し、チャットの手書きの読みを生成された型に替える (D1 の TS SDK もこの型を使う)。RAG-System の `TurnDriver` (fs 側) が画面に流す出来事と router のターンの出来事の関係は、prs に整理して書く (同じ型に揃えられるなら揃える。fs 側の出来事の名前を変える必要が出たら止めて報告する)。あわせて、B5 で `mcp.rs`・`simulation.rs` が `apps/backend-rs/harness/` に移ったため、`apps/frontend-web` の試験 `cardPreview`・`simulationFrame` が Rust のファイルを読めず落ちている: 読む先を新しい場所に直す (Rust の別のファイルを読むテストは、置き場が動いたとき静かに通ってしまわないよう、ファイルが無いときに落ちる形にする)。生成物の再生成で `git diff` が空・frontend-web・管理画面・ui-kit・ai-types の tsc/ESLint/vitest が通ること・チャットの e2e 台本が通ることを確かめる。

### F6c: `AIChat/` を `apps/chat-ui/` へ

`mv` + ライブラリのビルド (vite のライブラリの形、`react` などは peer)。`RagSystemChat/` は frontend-web に残り、パッケージを使う。番人・試験 (33 件)・`vitest` の設定・e2e のパスの付け替え。パッケージのビルドの出力が RAG-System の本番の束に含まれること。`chatHostBoundary` は、パッケージが frontend-web を読まないことを Cargo のように package.json の依存の向きで守る形に置き換える。

### F6d: カスタム要素と訳の束

`<ai-chat>` の登録の関数 (`defineAiChatElement()` のような。light DOM。属性とプロパティで `ChatHost`・`ChatTransport`・色を受ける)、チャットの訳の束 (ja/en、`resources` の export)、RAG-System が `addResourceBundle` で足す。CSP: インラインのスクリプトを足さない (記憶 `spa-csp-preview-frames.md`)。カスタム要素を素の HTML のページに置いて動く最小の例を 1 つ (試験かハーネス) 持つ。

## タスク F7: AI-Router の管理画面

`````markdown
# タスク F7 (列: 前)

- 方針の段: F7。R1〜R3 の prs と `docs/ai-router.md` を読む。
- 読む記憶: `css-modules-architecture.md`・`control-names-convention.md`・`theme-switching-architecture.md`

## やること

1. `apps/ai-router-admin/` に、AI-Router が配る管理画面を作る: トークン (作る・一覧・取り消す・方針を編集)・エンドポイントの表・束・順番待ちの様子 (`/admin/arbiter`)。
2. RAG-System の「AI サービス エンドポイント」の画面の部品を移して使う (RAG-System の側からは C5 で消える)。
3. AI-Router が静的なファイルとして配る道を足す (列「ル」と相談が要るなら止めて聞く)。

## 確かめ方

- tsc・ESLint・vitest・画面の台本を足して撮る。
`````

## タスク D1: サーバー用の SDK と例

`````markdown
# タスク D1 (列: ル)

- 方針の段: D1。設計は §7 のサーバー用の SDK。R6・F6d の prs を読む。

## やること

1. `apps/ai-router-sdk-ts/` (TypeScript、Node) を作る: ターンの開始と流れの中継 (Node の `fetch` の Response を作る関数)・呼び手のツールの登録 (名前ごとに `preview` と `execute`)・会話の保存の関数・仮置きへのアップロード・短いトークンの発行・手元の MCP サーバー (stdio) を呼び手のツールとして中継する機能。
2. 最小の例のアプリ (`examples/minimal-chat/`): サーバー 1 つ・独自のツール 1 つ (確認の要る書くツール)・チャットの部品。
3. `docs/ai-router.md` に組み込みの手順を書く。

## 確かめ方

- SDK の試験 (偽の AI-Router)・例のアプリを dev の AI-Router につないで、ツールの往復とカードを通す。
`````

## タスク D2: リポジトリを分ける

`````markdown
# タスク D2 (列: 全部を止めてから)

- 方針の段: D2。設計は §10 のリポジトリ。
- **始める前に利用者の許可を取る。** 新しいリポジトリを作ること・push すること・名前・公開か非公開か。許可が無ければ、手順の文書を書くところで止める。
- ほかの列のセッションを全部止めてから行う。

## やること

1. 移すものの一覧を、今のツリーで作り直す (§10 の一覧は目安)。
2. `git filter-repo` で履歴ごと新しいリポジトリへ移す。`rag-core` の AI の部分は AI-Router へ、両方に要る基盤は写す。
3. RAG-System は `ai-router-client` とチャットの部品をタグで使う。CI と `scripts/assets-dist.py` の束を両方で直す。
4. 両方のリポジトリでビルドと試験が通る。

## 確かめ方

- 両方のリポジトリの全部の試験・dev のセットアップを作り直して全部動く。
`````

## タスク D3: 公開の前のセキュリティの見直し

`````markdown
# タスク D3 (列: ル)

- 方針の段: D3。
- 読む記憶: `security-audit-2026-09.md` (書き方: 欠陥と根拠と直し方を書き、攻撃の手順は書かない)
- `security-audit` のスキルが使えるなら使う。

## やること

1. AI-Router 全体を見直す: トークンと短いトークン・方針の抜け・CORS・仮置き (容量と型)・`http_request` と yt-dlp の外への通信・MCP・`run_code` のサンドボックス・ジョブの id の推測・ログに中身を残さないこと・ターンとカードの持ち主の確かめ方。
2. 見つけたものを `docs/AI/research/open/` に書き、直す方針を `plan/open/` に書く (この段では直さない)。

## 確かめ方

- 文書の確認だけ。
`````
