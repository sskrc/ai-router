# サービスの死活を裏の巡回 1 つにした (2026-10-18)

方針: [ai-liveness-polling-2026-10-16.md](../plan/done/ai-liveness-polling-2026-10-16.md) の段 2〜5。調査: [chat-model-switcher-missing-2026-10-16.md](../research/done/chat-model-switcher-missing-2026-10-16.md)。設計の監査の AR-60 (死活の調べ方が 3 系統) もこれで済んだ。段 1 (当座の 5 秒の待ち) は `chat-model-switcher-timeout-2026-10-16.md`。

方針を書いたセッションは 10-17 から動いていなかった。設計の監査の段 L12 (AI サービスの一覧を 1 ファイルに) がこの方針の後と決めてあるので、こちらで入れた。

## 変えたこと

### バックエンド

- `services::liveness` を置いた。死活の登録簿 (`Liveness`) と、15 秒ごとの巡回 (`run`)。
  - 巡回は 1 回で全部の対象を並行に調べる。打ち切りは 2 秒。
  - 対象: Collabora (office のクライアント)・Qdrant (キー付き)・埋め込みのサーバー・エンドポイント表の (サービス, URL) ごと。
  - 巡回は重ならない。次の巡回は、前の巡回が終わってから始まる。
  - モデルの表が保存されたら (`apply_changes` の `ai_endpoints`)、間隔を待たずに 1 巡する (`Liveness::wake`)。
  - 起動直後は、対象を `unknown` で並べてから最初の巡回に入る。
- 対象ごとに持つもの:
  - 状態 (`up`・`down`・`unknown`・`disabled`)
  - 最後に調べた時刻と、状態が変わった時刻
  - 応答の時間とエラー
  - LLM の版、AI サービスの `busy`
  - AI サービス自身の状態の答え (`detail`。OCR は yomitoku の、顔は face の)
- `/system/services` は登録簿を返すだけにした (`core` の版・`checked_at`・`services`)。
  - 10 秒のキャッシュと、単発の調べのロック (`HealthCache`) を消した。
- `/ai/status` は何も調べない。
  - `probe_llm_row`・`probe_ai_worker`・`probe_qdrant` と、管理者の応答の `qdrant`・`ai_worker`・`chat_backend` を消した。
  - モデルの行に `reachable` を足した (`true`・`false`・`null`=まだ調べていない)。一般ユーザーにも渡すのはこれだけで、URL とエラーは渡さない (SR-51)。
- `/system/office-status` を消した。`/system/services` と同じ Collabora の確認を別に持っていた。
  - Collabora の確認は、こちらにあった office のクライアント (証明書の扱いを設定に従う) を使うようにした。

### フロント

- ダッシュボードの監視を `/system/services` の 1 本にした。
  - `/system/office-status` の読みと、`/system/services` が答えない間に出していた手書きの代わりのカード (office 9980・ollama 11434・qdrant 6333・ai-worker 8000) を消した。
  - 開いた直後に `system/stats` を 2 回読んでいたのを 1 回にした。
  - `unknown` は「確認中」と出す。見出しの下に最終確認の時刻を出す。
  - OCR と顔の行は、各サービスの `detail` から読む。前は OCR のサービスに顔の状態も聞いていたので、顔の行はいつも disabled だった。
- チャットのモデルのメニューは、応答しない行に「応答なし」を付ける。選んでいる行が応答しないときは、チップにも印を出す。印だけで、行は選べる (状態は最大 15 秒古い)。
- `/ai/status` の待ちを 5 秒にしていた定数 `AI_STATUS_TIMEOUT_MS` と、バックエンドの打ち切りと比べる番人を消した。どちらの読みも 3 秒で打ち切る。

## 確かめたこと

- 全体の試験 (Rust 1570 件、フロント 1815 件)・clippy・tsc・eslint が通った。
  - 足した試験 (Rust):
    - 1 巡で登録簿が埋まる。答える AI サービスは `up` で、`busy` と `detail` が入る。答えないものは `down`。モデル 2 行の同じサーバーは 1 回だけ調べる。
    - `wake` で、間隔を待たずに次の巡回が始まる。
    - 状態が変わらない間は、変わった時刻を保つ。
    - 接続を受けて答えないサーバーの行があっても、`/ai/status` は管理者にも一般ユーザーにもすぐ返る (500 ms 以内)。
  - 足した試験 (フロント): 応答しない行に印が付き、選べる。チップの印は、選んでいる行が応答しないときだけ出る。
- dev に入れて確かめた。
  - 再起動の直後、`/system/services` は全部 `unknown` で返った。2 秒ほどで最初の巡回が終わった。
    - この機械のサービス 9 つは `up` (1〜12 ms)。
    - 別ノードの 3 つ (P40 と Strata の機械、落ちている) は `down`。
  - `/system/services` と `/ai/status` は、どちらも 1 ms ほどで返った。前は、落ちている行があると `/ai/status` が 2 秒かかっていた。
  - モデルの行の `reachable`: gemma4:e4b @ gpu1 だけが `true`、ほかの 4 行は `false`。
  - headless Chrome で実画面を開いた (GET だけ)。
    - ダッシュボード: 最終確認の時刻が出る。12 のカードのうち 3 つが停止。OCR の行は「yomitoku · auto → cuda」、顔の行は「insightface · CUDAExecutionProvider · cuda」。
    - チャットのメニュー: 4 行に「応答なし」が付き、選んでいる行 (Strata) のチップに印が出る。
