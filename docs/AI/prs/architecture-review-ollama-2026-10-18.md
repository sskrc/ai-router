# Ollama のネイティブ API の持ち主を common::ollama の 1 つにした (段 L2、2026-10-18)

方針: [architecture-review-2026-10-16.md](../plan/done/architecture-review-2026-10-16.md) の段 L2 (AR-54)。前の段: `architecture-review-ai-worker-2026-10-18.md`。

OpenAI 互換の通信には `common::openai_compat` という持ち主があった。Ollama のネイティブ API には無く、7 か所の呼び手がそれぞれ URL を組み、JSON を作り、答えを読んでいた。

- `/api/chat`: チャットのストリーム・画像の説明・インデックスのキャプション・起動時の計測・モデルを降ろす `keep_alive: 0` (2 か所)。
- `/api/show`: チャットとインデックスに 1 つずつ。60 秒のキャッシュも 2 つ。画像を受けるかの判定は doc コメントまで同じ写しだった。
- `/api/pull`: チャットはストリームで、進捗の表に載せていた。インデックスは `stream: false` で最長 1800 秒、表に載らなかった。
- `/api/ps` と `/api/version`: グループを空ける処理、チャットの読み込み表示、死活の調べ。

「モデルが無い」の判定はすでにずれていた。チャットは 404 か本文の "not found / pull it" で判定し、インデックスは 404 だけで判定した。インデックスが始めた pull の間、チャットは「読み込み中」を出し続け、同じモデルの pull が 2 本並ぶことがありえた。

## 変えたこと

### `common::ollama`

- `Ollama` (Ollama の URL と AI のクライアント) の 1 つにした。
  - メソッド: `version`・`probe`・`reachable`・`show`・`chat` (全体を待つ)・`chat_stream` (状態を確かめた応答を返し、行を呼び手が読む)・`ps`・`unload`・`pull` (ストリーム、進捗の行を呼び手に渡す)。
  - 答えは上限まで読む (SE-61・SE-62)。
- 判定と読み取りの関数も 1 つずつにした。
  - 「モデルが無い」は 404 か本文の "model … not found / does not exist / pull it" で、`OllamaError::Missing` の 1 つ。
  - `supports_images` (画像を受けるか)・`context_length` (モデルの文脈の長さ)・`error_text`。
- `/api/show` の 60 秒のキャッシュは `ShowCache` 型の 1 つにした。持ち主ごとに持つ (チャットの状態と、索引ワーカーの `AiServices`)。
- `ensure_model`: キャッシュ、なければ `show`、無いモデルなら pull してもう一度 `show`。pull は `PullModel` で、誰が行うかを選ぶ。
  - バックエンド (`ai_chat::model_pull::Pulls`): チャットの進捗の表に載せ、同じ (Ollama, モデル) は 1 本ずつ。後から来た頼み手は先の pull を待ち、それがモデルを置いていれば pull しない。
  - 索引ワーカー (`BackendPull`): 自分では pull せず、バックエンドの新しい道 `POST /api/v1/worker/ollama/pull` に頼んで待つ。道が受けるのはエンドポイントの表にある Ollama だけ。インデックスの pull もチャットの表に載る。
- 番人の試験 `ollamas_paths_are_written_here_only`: Ollama の道 (`api/chat`・`show`・`pull`・`ps`・`version`・`generate`) と `keep_alive` を、このファイルの外に書くと落ちる。

### 呼び手

- チャット:
  - ターンの推論 (`chat_stream`、消えていたモデルは 1 回だけ pull し直す)。
  - 画像を受けるかの判定・画像の説明・読み込み中の表示 (`ps`)・死活 (`probe`)。
  - `ollama_url` と写しの関数 (`ollama_show_model`・`ollama_pull_model`・視覚の判定・本文の判定) を消した。
- インデックス: キャプションの行が画像を受けるか (`ensure_model` と `supports_images`)・キャプション (`chat`)・到達確認 (`reachable`)。写しの関数と、`stream: false` の pull を消した。
- 起動時の計測: 推論と、計測の後のアンロード。
- グループを空ける処理 (`gpu_group`): 残っているモデル (`ps`) とアンロード。
- 管理画面のサービスの一覧: Ollama の版 (`probe`)。
- 状態の調べの型 (`StatusProbe`・`ProbeOutcome`・`probe_status`) は `common::http` に置いた。AI サービスのクライアントと共有する。

## 確かめたこと

- 全体の試験 (Rust 1554 件)・clippy が通った。足したり移したりした試験は次のとおり。
  - 「モデルが無い」の判定は 1 つで、本文の文言でも 404 でも当たる。
  - pull の行の読み取り。進捗の行が終わらない pull と、上限を超える行は切る (SE-61)。本物と同じ行は最後まで読み、進捗を 50 回渡す。
  - 画像を受けるかと文脈の長さを、`/api/show` から読む。
  - 無いモデルは pull してから見せ直し、答えは 1 分持つ (2 回目は何も聞かない)。
  - 同じモデルを 2 人が頼んでも pull は 1 本。2 人目は 1 本目を待つ。
  - インデックスのキャプションの答えは上限まで読む (SE-62)。バックエンドが無ければ「pull できない」と言う。
  - 起動時の計測は、無いモデルを pull してから推論する (`/api/show` 2 回・pull 1 回)。
- dev に入れて確かめた。
  - 索引ワーカーの pull の道:
    - 表の Ollama で、すでにあるモデル (qwen3.8:27b) を頼むと 204 が返った (0.08 秒、`show` で済む)。
    - 表に無い URL は 400 で断った。
  - チャットの 1 ターン: 状態が `queue_wait`・`model_loading`・`inference` と進み、「こんにちは」が返った (`chat_stream` と `ps`)。
  - 画像 `l2-sun.png` を置いた。キャプションは gemma4:e4b の `chat` で 221 文字になり、インデックスは `ok`。
- 実際に無いモデルの pull は、dev では起こしていない (数 GB のダウンロードになる)。試験の偽の Ollama で確かめた。
