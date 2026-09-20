# チャット送信時に Ollama がモデルを自動 pull している間「モデルをダウンロード中 NN%」を出す (2026-09-20)

前段 (同日): [llm-model-rows-2026-09-20.md](llm-model-rows-2026-09-20.md)。調査・方針ファイルは無し (依頼の場で方針が決まり、1 段で終わる修正)。

## 経緯

最初の依頼は「LLM バックエンドが Ollama のとき、設定画面にモデルの pull ボタンを出してほしい (リモート Ollama で自由にモデルを使えるように)」で、
`POST /api/v1/internal/ai/ollama/pull` (管理者限定・SSE 中継) と設定表のボタンまで書き始めたところで、利用者が
「すでに自動でモデルをダウンロードするようなので、チャット欄で何かを送ったときにダウンロードするのであれば『ダウンロード中』と出してほしい。
API から取得できないならそれでよい」と方針を変えた。ボタンと専用 API は取り下げ、既存の自動 pull に進捗表示を付ける形にした。

これまでの動き: Ollama 行のモデルがサーバーに無いと、チャットの 1 ステップ目 (`ollama_chat_once` → `ensure_ollama_model_available`) が
`POST /api/pull` を **`stream: false` で 1 回**呼び、最大 30 分 (`DEFAULT_OLLAMA_PULL_TIMEOUT_SECONDS`) 黙って待っていた。
その間、状態ポーラー (`ollama_model_status`) は `/api/ps` にモデルが載っていないので `model_loading` を 1 回出すだけで、
画面は数分〜1 時間「モデル読み込み中...」のまま。しかもポーラーのループは 120 秒 (240 × 500 ms) で終わるので、
長い pull の後半は状態の更新も止まっていた。

## 何を変えたか

| 場所 | 内容 |
| --- | --- |
| `ai_chat/model_pull.rs` (新規) | `pull_model_streaming`: `/api/pull` を `stream: true` で呼び、NDJSON の各行 (`pulling manifest` / `pulling sha256:… total completed` / `verifying` / `writing manifest` / `success` / `error`) を解釈して、プロセス全体の**進捗レジストリ** (`(base_url, model)` → 最新行、static Mutex) に載せる。`success` で `Ok`、`error` 行は即エラー、進捗が **5 分**止まったらエラー (`PULL_IDLE_TIMEOUT_SECONDS`)。全体の時間上限は**無くした** (進み続けている遅い回線は完走させる)。登録は `Drop` で消えるので、チャットの中断 (future の drop) でも残らない。`active_pull(base_url, model)` が読み口 |
| `ai_chat/ollama.rs` | `ollama_pull_model` の本体を `pull_model_streaming` の呼び出しに置き換え。呼び出し側 (`ensure_ollama_model_available`、ビジョン判定、`/api/chat` が "model not found" を返したときの再試行、起動ベンチ) は無変更 |
| `ai_chat/runtime.rs` | `ollama_model_status`: `/api/ps` に載っていない間、レジストリに pull があれば `{"type":"status","stage":"model_downloading","completed":N,"total":M}`、無ければ `model_loading`。**直前に送ったイベントと違うときだけ**送る (500 ms の poll が間引きになる)。ループの 240 回上限は「ダウンロード中でない poll」だけ数えるので、pull の間は何分でも生きる。読込 → ダウンロード → 読込 → `inference` と遷移する |
| `AIChat.tsx`、`chatTypes.ts` | `status` イベントの `completed` / `total` を `Message.statusProgress` に入れ、`model_downloading` のときは「モデルをダウンロード中... 42% (1.1 GB / 2.6 GB)」(`formatSize`) を出す |
| `locales/{ja,en}` | `chat.stageModelDownloading` |
| `docs/ai-features.md`、`docs/setup.md` | 段階の列に `model_downloading` を足し、pull の時間上限の変更を書いた |

`workers/rag_index_worker/ollama.rs` にある索引ワーカー側の同名関数 (別バイナリ) は触っていない。そちらは UI が無く、
`stream: false` + 30 分上限のまま。

## 判断の理由

**なぜ設定画面のボタンではなく、自動 pull に進捗を付けたか。** 利用者の指示。自動 pull が既にあるので、
「無いモデルを使えるようにする」という目的は達していて、足りなかったのは**待たされている理由が見えないこと**だった。
ボタンだと「先に取得しておく」操作が増えるだけで、うっかり未取得のまま送ったときの体験は変わらない。

**なぜ進捗をチャネル (tx) に直接流さず、static のレジストリを経由するか。** pull が始まる場所が 3 か所ある
(チャット呼び出し、ビジョン判定、"model not found" 再試行) 上に、サブエージェントや画像解析からの呼び出しは SSE のチャネルを持っていない。
一方、状態ポーラーはターンの間ずっと動いていて `tx` を持っている。「pull する側は現在地を置く、ポーラーが読んで報告する」の形なら、
呼び出し経路を 1 本も変えずに全部の pull が見える。既存の `/api/show` キャッシュが同じ場所に同じ形 (static Mutex) で置いてあるのにも揃う。

**なぜ `completed` / `total` は「ブロブ単位」のままにしたか。** Ollama の `/api/pull` はレイヤーごとに `total` を出し、モデル全体の合計は
マニフェストを別に読まないと分からない。`ollama pull` の CLI 自体がレイヤー単位の表示なので、同じ見え方にした。
GGUF 本体が 1 レイヤーなので、実際にはほぼモデル全体の進捗として読める (小さなテンプレート・パラメータのレイヤーで一瞬 0% に戻る)。

**なぜ全体の 30 分上限を外したか。** 進捗が見えるようになった以上、動いている pull を途中で切る理由は無い。
代わりに「5 分進まなければ失敗」で、止まった pull は従来より早く報告される。

## 検証 (dev、2026-09-20)

dev の Ollama (0.34.1、`gemma4:e4b` のみ) に無い `qwen3:0.6b` (523 MB) の行を一時的に足し (`id: pulltest`)、その行でチャットを送った。
終わったら `DELETE /api/delete` でモデルを消し、`ai_endpoints` を元に戻した。

| 確認 | 結果 |
| --- | --- |
| SSE (`curl` 相当の Python で `/api/fs/ai/chat`) | `model_downloading` が 0.5 秒ごとに `completed` を進めて届く (`107258560/522640096` → … → `522640096/522640096`)。続いて小レイヤー (`total: 1723` / `11338` / `120` / `490`、`completed` 無し) → `model_loading` (25 秒、Ollama がロード) → `inference` → 58 秒で最初のトークン、返答完了 |
| 画面 (headless Chrome + CDP、`aiChat.modelId = pulltest`、`Input.insertText` で入力して送信ボタンを実クリック) | 「Queue待機中...」→「モデルをダウンロード中...」→「モデルをダウンロード中... 1% (5.96 MB / 498.43 MB)」→ … →「モデルをダウンロード中... 0% (0 B / 11.07 KB)」→「モデル読み込み中...」→ 返答。状態行の更新 49 回。スクリーンショットで斜体ミュート色の状態行として表示されているのを確認 |
| 単体テスト | `cargo test --lib -- model_pull pulls_missing_model` 4 件 OK (NDJSON 解釈・レジストリの登録/更新/Drop・`error` 行・起動ベンチの pull モック)。`cargo test --lib` 全件は末尾参照 |
| フロント静的 | `tsc -p tsconfig.app.json --noEmit` 0 件、`eslint` の新規警告 0、vitest `translationKeys` / `styleConventions` 15 件 OK |

**見つけたこと**: レイヤー単位の `total` なので、本体 (498 MB) の 100% の後に 11 KB・120 B のレイヤーで一瞬 0% に戻る。
`ollama pull` の CLI と同じ見え方なので、そのままにした (合計を出すにはマニフェストを別に読む必要がある)。
また、この dev では送信直後に「Queue待機中...」が 10 秒出た (索引ワーカーが GPU を持っていた)。pull 自体は GPU を使わないが、
状態ポーラーは GPU スロットの解放を待ってから始まるので、pull の進捗が見え始めるのもその後になる。

## 後段

索引ワーカー側 (`workers/rag_index_worker/ollama.rs`) の pull はまだ `stream: false` + 30 分上限。UI が無いので急がないが、
遅い回線で 30 分を超える大きなモデルの pull が失敗する点は同じなので、同じ `stream: true` + アイドル 5 分に揃える価値はある。
