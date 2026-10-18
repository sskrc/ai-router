# AI サービスの一覧を deploy/ai-services.json の 1 つにした (段 L12、2026-10-18)

方針: [architecture-review-2026-10-16.md](../plan/done/architecture-review-2026-10-16.md) の段 L12 (AR-53)。前の段: `architecture-review-qdrant-2026-10-18.md`。前提にした死活の方針は `ai-liveness-polling-2026-10-18.md` で入れた。

AI サービスの一覧 (yomitoku・face・clip・whisper とポート 8601〜8604) は、4 言語の 18 か所ほどに手で書いてあった。

- セットアップ:
  - ユニットの名前の一覧 (有効と無効の 2 つ)
  - AI ゲートウェイの振り分け (ホストとコンテナで 2 つ。「両方を更新すること」の写し)
  - 既定のエンドポイント表
  - ユニットを書くループ (`yomitoku:8601 face:8602 clip:8603`)
  - Whisper のサービスのポート `WHISPER_SERVICE_PORT=8604`
  - 有効化のループ、dev で止める一覧 2 つ、ストレージを隠すユニットの一覧、案内の文
  - 設定の説明 (ポートとサービス名の列挙)
- Rust: エンドポイントの行に書けるサービス (`AI_ENDPOINT_SERVICES`)・既定の表・Whisper のポートの既定 8604
- ai-worker: 系統 (`FAMILIES`)・ポート (`AI_WORKER_SERVICE_PORT` か、効かない設定 `AI_WORKER_PORT` の 8000)
- docs: ポートの表

サービスを 1 つ足すと、どれかを書き忘れる。コンテナの写しを忘れると、AI ノード経由で 404 になる。

## 変えたこと

- `deploy/ai-services.json` を置いた。1 サービス 1 行で、次を持つ。
  - name (エンドポイントの行の service)
  - family: `llm`・`ai-worker`・`whisper`
  - unit・install (入れる設定)・port
  - model (既定の表の行のモデル)
- Rust は `common::ai_services` が読む (`include_str!`)。
  - `names()`: エンドポイントの行に書けるサービス。設定の確かめと、画面の型 (`settings.generated.ts` の `AI_ENDPOINT_SERVICES`) が使う。
  - `default_ai_endpoints()`: 入れるサービスを、一覧のポートと Ollama のモデルで並べる。
  - Whisper のサービスは、一覧のポートで待ち受ける。`WHISPER_SERVICE_PORT` は読まない。
  - `AI_ENDPOINT_SERVICES` と `DEFAULT_OLLAMA_MODEL` を消した。
- ai-worker は、一覧の `ai-worker` の行を系統として持ち、自分の系統のポートで待ち受ける。`AI_WORKER_SERVICE_PORT` と、設定の表の `AI_WORKER_PORT` を消した。
- セットアップ (`async-setup.sh`) は、一覧を読む関数にまとめた。
  - 関数: `ai_services`・`ai_service_installed`・`ai_service_port`・`ai_service_units`
  - これで書き直したもの: ユニットの有効と無効の一覧、AI ゲートウェイの振り分け、既定のエンドポイント表、ユニットを書くループ、有効化のループ、ループバックの番人の Whisper のポート、ストレージを隠すユニットの一覧、dev で止める一覧、案内の文
  - コンテナのインストールスクリプトには、ホストの関数を `declare -f` で書き出す。手で持っていた写しを消した。
  - ストレージを隠す道具 (`apply-storage-hide`) にも、一覧を読む関数を書き出す。
  - 設定の説明から、ポートとサービス名の列挙を外した。`docs/settings-reference.toml` は作り直した。
- docs (ai-features.md・architecture.md・setup.md) のポートの表と列挙を、一覧への案内にした。設定の例の URL は残した。

一覧が決めるのは、どのサービスがあり、それぞれ何で、どこで待ち受けるかだけである。サービスが何をするか (スケジューラとワーカーの名前ごとの振り分け) は、その仕事をする所に残した。

## 確かめたこと

- 全体の試験 (Rust 1572 件)・clippy が通った。
  - 足した試験 (Rust):
    - 一覧は、入れるサービスにユニット・設定・ポートを持ち、名前が重ならない。
    - セットアップの関数を実際に bash で動かす。ユニットの一覧、設定で外したサービスの抜け、ゲートウェイの振り分け (Python のサービスは `AI_WORKER_HOST`、Whisper はループバック)、Whisper のポートが、一覧と同じになる。
    - `ai_gateway_services` の定義は 1 つで、コンテナのスクリプトに書き出される。async-setup.sh にサービスのポートの数字が無い。
  - 直した試験: 既定の表をセットアップの関数で作り、バックエンドの既定の表と同じになる (一覧を読む関数ごと動かす)。番人の Whisper のポートが一覧から来る。
  - 足した試験 (ai-worker): 一覧の系統はどれもランタイムとルートを持ち、ポートが重ならない。一覧に無い系統は断る。
- セットアップの関数を bash で動かし、コンテナのインストールスクリプトを書き出した。
  - 書き出したスクリプトは `bash -n` が通る。
  - 先頭に一覧の関数と、一覧の場所 (`/opt/rag-system/deploy/ai-services.json`) が入る。
- dev で、バックエンド・インデックスワーカー・whisper のサービス・3 つの AI ワーカーを入れ直した。
  - `whisper_service` は 8604、yomitoku・face・clip は 8601〜8603 で待ち受けた。
  - 死活の巡回は 4 つとも `up` を返した。
- セットアップそのもの (`async-setup.sh` の実行) は dev で流していない。dev のユニットのファイルには、まだ古い `Environment=AI_WORKER_SERVICE_PORT` が残る。読む側を消したので効かない。次のセットアップで書き直される。
