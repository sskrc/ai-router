# AI チャット Tool リファレンス

このドキュメントは、AI チャットのエージェントループから呼び出せる Tool と、その機能をまとめたものです。
AI 機能全体 (RAG インデックス・OCR・文字起こし・写真 AI) の概要は [ai-features.md](ai-features.md) を参照してください。

実装の主な参照先:

- `apps/backend-rs/src/ai_chat/mod.rs`: Tool 定義、Tool 呼び出しループ、Tool 実行ディスパッチ
- `apps/backend-rs/src/ai_chat/mcp.rs`: MCP Host/Client。外部 MCP server の `tools/list` と `tools/call` を担当
- `apps/backend-rs/src/ai_chat/runtime.rs`: Chat リクエスト処理、ストリーミング、redaction
- `apps/backend-rs/src/ai_chat/tools.rs`: 一般ファイル検索/一覧/読み取り/編集/作成/移動/削除、yt-dlp、ffmpeg、写真系 Tool 実行
- `apps/backend-rs/src/ai_chat/searxng.rs`: 公開 web 検索 Tool
- `apps/backend-rs/src/ai_chat/operations.rs`: pending_operation の実行
- `apps/backend-rs/src/ai_chat/prompt.rs`: system prompt と Tool 使用方針
- `apps/backend-rs/src/ai_chat/approval.rs`: 権限モード (ask / full / 常に許可) と確認待ち操作の即実行
- `apps/backend-rs/src/ai_chat/edit_match.rs` / `text_diff.rs`: 編集の一致回復と差分プレビュー
- `apps/backend-rs/src/ai_chat/grep_tool.rs` / `subagent.rs` / `todo_tool.rs`: 本文検索・サブエージェント・作業リスト
- `apps/backend-rs/src/ai_chat/run_code.rs`: Python のサンドボックス実行 (`run_code`)
- `apps/backend-rs/src/ai_chat/media.rs` / `uploads.rs`: 音声・動画の文字起こしとフレーム (`media_transcript` / `video_frames`)、チャットへの音声・動画の添付

## 実行フロー

現在の AI worker は、単発のプラン実行ではなく反復型の Tool ループで動作します。
Ollama と OpenAI 互換 API (エンドポイント表の LLM 行。リクエストの `model_id` か `chat_default` の行を `ai_chat/provider.rs` が選び、ワイヤ形式は `common/openai_compat.rs`) のどちらでも、Tool は API の `tools` パラメータとして渡され、モデルの `tool_calls` を実行します。OpenAI 互換では送信時にメッセージを写像します (user / tool の `images` → `image_url` part、tool 結果の画像は直後の user メッセージに、ツール引数はオブジェクト → JSON 文字列)。
Tool は毎回渡し、呼ぶかどうかはモデルが決めます (JSON プロンプト方式へのフォールバックは無い)。

1. LLM が本文 (`content`) と native の `tool_calls` を返す
2. AI worker が `tool_calls` を先頭から順に実行する
3. Tool の実行結果を LLM に返す
4. 実行結果に `pending_operation` が含まれる場合、権限モードが `ask` (既定) ならその時点で Tool ループを止めてユーザーの承認待ちにする。`full` (入力欄の「フルアクセス」) か、その種別を「常に許可」済みなら、その場で実行して結果を Tool 結果として返し、ループを続ける (後述「承認の 2 段」)
5. LLM が次の Tool 呼び出し、または最終回答を返す
6. `tool_calls` が空になるまで繰り返す

`tool_calls` は配列形式で、1 回の LLM 応答に含まれる呼び出しは先頭から順にすべて実行します。途中の呼び出しが確認待ち (`ask` モードの `pending_operation`) になったときは、そこでターンを止め、同じ応答の残りの呼び出しは実行しません。

LLM の応答 (Ollama / OpenAI 互換の応答から読み取った形):

```json
{
  "content": "ユーザーに見せてもよい短い進捗、または最終回答",
  "tool_calls": [
    {
      "id": "call_1",
      "name": "tool_name",
      "arguments": {
        "key": "value"
      }
    }
  ]
}
```

上限:

- 最大ステップ数: `AI_AGENT_MAX_STEPS`、既定値 `40` (`0` 以下で無制限)
- 1 ステップあたりの Tool 呼び出し数: 上限なし (確認待ちが出たところで打ち切り)
- LLM に返す Tool 結果の長さ: `content` は 24,000 文字、`error` / `hint` は各 4,000 文字で切り詰める (固定。設定は無い)
- Tool は常に native tool calling (Ollama の `/api/chat` / OpenAI 互換の `chat/completions` の `tools`) で渡す。JSON 形式への切り替えの設定は無い
- 各ステップの本文は `draft_token` として流し、そのステップが Tool を呼んだときは `assistant_text` で回答欄から外してトレースに移す (設定は無い。後述)
- SSE の粒度は、モデルのストリームの 1 チャンクが 1 イベント (分け直さない)

## MCP Host

AI worker は MCP Host として外部 MCP server に接続できます。
transport は `stdio`、`streamable_http`、legacy `sse` に対応します。
設定された MCP server に対して `tools/list` を実行し、見つかった Tool を `mcp__server__tool` という名前で LLM に公開します。
呼び出し時は `tools/call` を実行し、結果を通常の Tool 実行結果として agent loop に返します。
`resources/list` / `resources/read` と `prompts/list` / `prompts/get` も、サーバーごとのメタ Tool として公開します。
サーバーが client roots を要求する場合は、`AI_MCP_ROOTS_JSON` で明示した root だけを返します。

設定:

- `AI_MCP_ENABLED`: 既定値 `true`
- `AI_MCP_CONFIG_JSON`: `{"mcpServers":{"name":{"command":"...","args":[],"env":{}}}}`、または `{"mcpServers":{"name":{"transport":"streamable_http","url":"http://127.0.0.1:8000/mcp"}}}` 形式
- `AI_MCP_CONFIG_PATH`: 同じ形式の JSON ファイルパス
- `AI_MCP_ROOTS_JSON`: `[{"uri":"file:///srv/project","name":"project"}]` または `[{"path":"/srv/project","name":"project"}]`
- `AI_MCP_TOOL_CACHE_SECONDS`: `tools/list` 結果のキャッシュ秒数。既定値 `60`
- `AI_MCP_TIMEOUT_SECONDS`: MCP 操作のタイムアウト秒数。既定値 `20`

server 設定では `allowTools` / `denyTools` / `exposeResources` / `exposePrompts` / `requireApproval` を指定できます。
`requireApproval=true` の tool は現時点では実行せず、明示承認が必要なエラーとして返します。

`async-setup.sh` は既定でローカルの SearXNG を Docker で起動し、Rust backend が `mcp__searxng__web_search` として公開します。
これにより、AIChat から最新情報や一般のネット検索を行えます。

MCP は外部コマンドを起動できるため、信頼できる server だけを設定してください。

## 共通仕様

Tool 実行結果は概ね次の形で LLM に戻されます。

```json
{
  "tool_call_id": "call_1",
  "tool": "tool_name",
  "status": "ok",
  "content": "LLM が読むための結果本文",
  "data": {},
  "sources": []
}
```

失敗時:

```json
{
  "tool_call_id": "call_1",
  "tool": "tool_name",
  "status": "error",
  "error": "失敗内容",
  "retryable": true,
  "hint": "再試行のヒント",
  "sources": []
}
```

同じ Tool と同じ引数で 2 回失敗した場合、3 回目からは実行せず、前回のエラーを添えて「これ以上同じ引数では実行しません」を返します。LLM は `error`、`retryable`、`hint` を見て、検索語・URL・path・Tool を変えて再試行します。

- 「同じ引数」は書き込む中身を除いて比べます (`write_file` の `content`、`edit_file_replace` の `replace`、`edit_file_lines` の `replacement`)。中身だけ書き直した再試行は、場所が同じなら同じ失敗になるためです。
- 確認なしで操作が実行されたとき (フルアクセス・常に許可) は数え直します。フォルダを作った後など、前に失敗した呼び出しが通るようになっていることがあるためです。

モデルが Tool を呼ばずに最終回答を返したとき、次のどちらかがあれば**1 ターンに 1 回だけ**回答を差し戻し、続けるか、できなかったことをそのまま答えるよう求めます (`ai_chat/loop_guard.rs`)。

- 失敗したまま、後で成功していないファイル操作 (`write_file` / 編集 / `move_file` / `delete_file` / `create_directory`)。同じ path か、その中のファイルへの同じ種類の操作が成功すれば解消したとみなします (`write_file` 同士・編集系は互いに代わりになる)
- `todo_write` の作業リストに `pending` / `in_progress` の項目が残っている

2 回目の回答はそのまま受け取ります。最大ステップの最後の 1 手では差し戻しません。

回答はモデルが書くそばから回答欄に流れます (`draft_token`)。そのステップが Tool を呼んだとき、または上の差し戻しに当たったときは、流した文章を回答欄から外してトレースに移します (`assistant_text`)。差し戻したものは点線の枠に理由を添えて表示し、読み込み直しても残ります。

## Tool 一覧

| Tool | 分類 | 主な用途 |
| --- | --- | --- |
| `search_rag` | RAG検索 | Qdrant のベクトル検索で関連チャンクやファイル候補を探す |
| `search_files` | 一般ファイル検索 | ファイル名/パス/ワイルドカードで仮想ファイルを探す |
| `list_files` | 一般ファイル操作 | 仮想ディレクトリの中身を一覧する |
| `read_file` | 一般ファイル操作 | 仮想ファイル本文を読む (音声/動画は概要を返す) |
| `open_original_file` | 一般ファイル操作 | 画像をモデルに直接見せる。音声/動画は長さ・チャプター・文字起こしの有無の概要を返す |
| `media_transcript` | 音声・動画 | 時刻付きの文字起こしを範囲・語で絞って読む。無ければ字幕か Whisper でその場で作る |
| `video_frames` | 音声・動画 | 動画の指定時刻 / 均等 / 映っている内容に近い場面のフレームをモデルに見せ、画面にも出す |
| `inspect_file` | 一般ファイル操作 | ファイル/ディレクトリのメタデータを見る |
| `grep_files` | 一般ファイル検索 | 本文を正規表現で検索する (grep 相当)。結果の行番号は `read_file` / `edit_file_lines` にそのまま渡せる |
| `present_files` | UI表示 | ユーザーに提示すべきファイルだけをチャットカードとして表示する |
| `edit_file_replace` | ファイル編集 | SEARCH/REPLACE または search/replace で部分置換する |
| `edit_file_lines` | ファイル編集 | 指定行範囲を置換する |
| `write_file` | ファイル編集 | テキストファイルを新規作成、または全体上書きする |
| `move_file` | ファイル操作 | ファイル/ディレクトリを移動またはリネームする |
| `delete_file` | ファイル操作 | ファイル/ディレクトリを削除する |
| `create_directory` | ファイル操作 | フォルダを作成する (途中のフォルダもまとめて作る) |
| `yt_dlp_search` | yt-dlp | 動画候補を検索する |
| `yt_dlp_info` | yt-dlp | URL の動画情報を取得する |
| `yt_dlp_download` | yt-dlp | 動画/音声を取得してストレージへ保存する |
| `yt_dlp_download_search` | yt-dlp | 検索語を直接 yt-dlp に渡して動画/音声を保存する |
| `photo_search` | 統合写真検索 | RAG画像内容、カメラ、登録人物/顔、場所、撮影日を組み合わせて写真を探す |
| `ffmpeg_convert` | ffmpeg | 保存済みメディアを変換しストレージへ保存する |
| `todo_write` | エージェント | 作業リストを作り、進捗を UI のチェックリストに見せる |
| `task` | エージェント | 別の LLM 行でサブエージェントを回す (LLM 行が 2 本以上のときだけ公開) |
| `run_code` | コード実行 | Python を使い捨てコンテナで実行し、標準出力と図を返す (`code_sandbox_enabled` のときだけ公開) |

`image_upscale` について:

- `model_id` は `/api/fs/ai/image-upscale/capabilities` の `models` に返る ID を使います。
- `output_path` は `/` から始まる仮想パスで、`save_to_storage=true` のときだけ有効です。
- `parent_path` だけを指定した場合は、そのディレクトリに自動生成名の PNG として保存します。

## RAG検索 Tool

### `search_rag`

RAG/Qdrant のベクトル検索を行います。RAG検索は一般ファイル名検索とは別の Tool です。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `query` | Yes | 検索語 |
| `top_k` | No | 返す候補数。既定値は会話側の `top_k`、最大 `10` |

できること:

- Qdrant に登録された文書チャンクをベクトル検索する
- 写真の人物名検索が有効な場合、人物タグを検索語に展開する
- 検索結果の `sources[].path` を `read_file`、`open_original_file`、`ffmpeg_convert` に渡せる
- 検索結果、ファイル候補、統計情報、写真人物マッチを `data` に返す

主な戻り値:

- `content`: LLM が読む検索コンテキスト
- `data.sources`: RAG検索で見つかった source
- `data.files`: 関連ファイル候補
- `data.stats`: 検索統計
- `data.photo_people_matches`: 写真人物検索で展開された人物情報
- `data.review_targets`: 確認推奨の候補ファイル

## 一般ファイル Tool

一般ファイル Tool は backend API 経由で仮想ファイルシステムを操作します。AI worker はストレージ実体やローカル保存パスを直接扱いません。

AI-facing Tool の対象指定は、ストレージ抽象化上の絶対 path だけを使います。

- `/path/to/file.txt`

UUID、inode、`file_uuid`、`source_uuid`、`job_id` は内部実装用です。モデルに渡す Tool 結果・workflow state では非表示にし、Tool 引数としても受け付けません。path が不明な場合は `search_files` または `list_files` で path を確認してから次の Tool を呼びます。
検索・一覧・読み取りで触れただけのファイルはチャット末尾へ自動表示しません。ユーザーが次に開くべき成果物や候補は、積極的に `present_files` で明示します。

### `search_files`

ファイル名/パス検索を行います。RAG検索とは別で、ファイルシステム上の名前やパスを直接探します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `query` | Yes | ファイル名、パス、またはワイルドカード |
| `max_results` | No | 最大件数。既定値 `12`、最大 `25` |

できること:

- ファイル名の部分一致検索
- 仮想パスの部分一致検索
- `*`、`?`、`[]` を使ったワイルドカード検索
- ディレクトリも検索対象に含める

制限:

- 走査ディレクトリ数の既定上限は `500`
- 深さの既定上限は `8`
- 上限に達した場合、結果は一部になる

### `list_files`

仮想ディレクトリの中身を一覧します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | No | `/` から始まるストレージ抽象化 path。省略時 `/` |
| `max_entries` | No | 最大表示件数。既定値 `80`、最大 `200` |

できること:

- ディレクトリ配下のファイル/ディレクトリ一覧を返す
- ファイルを指定した場合、その親ディレクトリを一覧する
- 各項目の path、サイズ、種別を返す

### `read_file`

テキスト中心の仮想ファイル本文を読みます。画像の確認は `open_original_file`、音声/動画の中身は `media_transcript` / `video_frames` を使います。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | `/` から始まるストレージ抽象化 path |
| `query` | No | 関連箇所抽出に使う検索語 |
| `start_line` | No | 1-based の開始行。指定すると範囲を**行番号付き** (`番号| 内容`) で返す。別名 `offset` |
| `end_line` | No | 終了行 (inclusive)。`limit` (行数) でも指定できる |
| `line_numbers` | No | 範囲指定なしでも行番号を付ける |
| `max_chars` | No | 最大文字数。既定値 `16000` (LLM に返すときは上の 24,000 文字でも切る)。範囲読みで超えた場合は「続きは start_line=N」と打ち切り位置を返す |

できること:

- テキストファイルの本文を backend API から取得する
- 行範囲を行番号付きで読む。行頭の `番号|` は表示用でファイルの内容ではない (system prompt でモデルにも伝えている)。`grep_files` の `path:行番号` をそのまま `start_line` に使える
- 音声/動画はバイト列を読まず、`open_original_file` と同じ概要 (長さ・チャプター・文字起こしの有無・フレームキャプション) と、`media_transcript` / `video_frames` への案内を返す
- 対象がディレクトリならエラーを返す (`list_files` を使う)
- その他の非テキスト形式は、バイト列を UTF-8 として読める範囲で返す (PDF / Office の本文抽出はしない)

制限:

- 読み取りバイト数の上限は `AI_READ_TOOL_MAX_FILE_BYTES`、既定値 16 MiB。超えた部分は読まない
- 本文を展開できるのは、`apps/backend-rs/src/ai_chat/util.rs` の `is_text_extension` が挙げるテキストの拡張子 (と `.log` / `.json`)
- 同名候補が複数ある場合は曖昧さを返し、LLM に対象特定を促す

### `open_original_file`

画像と音声/動画を、モデルが確認できる形で開きます。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | `/` から始まるストレージ抽象化 path |
| `query` | No | 確認したい観点や検索語 |
| `max_chars` | No | 最大文字数。既定値 `16000` |

できること:

- 画像は、チャットモデルが画像入力対応なら画像本体を base64 で tool 結果メッセージに直接添付し、モデル自身が確認できる(RAG 検索でヒットした画像がユーザーの探しているものかの確認などに使える)
- チャットモデルが画像非対応の場合は、ビジョンモデルによるキャプションと OCR のテキストにフォールバックする
- 音声/動画は概要を返す: 長さ・解像度・コーデック、チャプター、保存済み文字起こしの有無 (区間数・字数・冒頭)、インデックスのフレームキャプション (時刻付き、最大 12 件)、`media_transcript` / `video_frames` への案内。中身そのものはこの 2 つで読む
- 対象がディレクトリならエラーを返す
- その他の形式 (PDF / Office を含む) はバイト列を UTF-8 として読める範囲で返す。本文抽出はしない

画像の直接添付の制御:

- `AI_CHAT_DIRECT_IMAGE_INPUT=0` で無効化(常にキャプション方式になる。`video_frames` のフレームも同じ)
- `AI_CHAT_DIRECT_IMAGE_MAX_BYTES` で直接添付する最大バイト数を指定(既定 20MB。超えた画像はキャプション方式にフォールバック。64MB とこの値の大きい方を超える画像はエラーにする)
- 直接添付した base64 画像は SSE イベントやフロントエンドには送られず、LLM への tool メッセージにだけ含まれる

### `inspect_file`

ファイルまたはディレクトリのメタデータを確認します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | `/` から始まるストレージ抽象化 path |

できること:

- 名前、種類、仮想パス、サイズを返す
- 本文を読まずに対象の存在確認や変換対象確認ができる

### `grep_files`

ファイル本文を正規表現で検索します (grep 相当)。`search_rag` (意味検索) と `search_files` (名前検索) の間を埋めるもので、識別子・設定キー・固定の文言など字句が分かっているとき、またはインデックス未完のファイルを探すときに使います。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `pattern` | Yes | 正規表現 (Rust regex)。無効な正規表現は文字列として検索し、結果にその旨を書く |
| `path` | No | 検索起点 (ディレクトリまたはファイル)。省略時 `/` |
| `glob` | No | ファイル名のワイルドカード (例: `*.md`) |
| `case_sensitive` | No | 既定 `false` |
| `max_results` | No | 一致行の上限。既定 `50`、最大 `200` |
| `max_files` | No | 走査ファイル数の上限。既定 `1500`、最大 `5000` |
| `max_depth` | No | 既定 `16` |
| `context_lines` | No | 一致行の前後に付ける行数 (0〜3) |

結果は `path:行番号: 行` (文脈行は `path-行番号- 行`) で返り、走査したディレクトリ / ファイル数と打ち切りの有無を先頭に書きます。

制限:

- 走査は `search_files` と同じ BFS で、`check_visible` を通った項目だけを見る
- 対象はテキスト拡張子 (`is_text_extension`) と `Dockerfile` / `Makefile` 等の拡張子なし定番、サイズは `AI_EDIT_TOOL_MAX_FILE_BYTES` (既定 2MB) まで
- 1 回の走査は `AI_GREP_TOOL_TIME_BUDGET_MS` (既定 8000) で打ち切り、「一部の結果」として返す
- 実装は `apps/backend-rs/src/ai_chat/grep_tool.rs`

### `present_files`

ユーザーにチャット上でファイルカードとして提示すべきファイルだけを明示します。
探索中に見ただけのファイルには使わず、ユーザーが開くべき成果物・候補・確認対象にだけ使います。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `path` | 条件付き | 1件の絶対 path |
| `paths` | 条件付き | 複数の絶対 path |
| `note` | No | 表示カードに添える短い説明 |

`path` または `paths` のどちらかが必要です。UUID、inode、job_id は受け付けません。

## ファイル編集/破壊的操作 Tool

これらの Tool も backend API 経由で仮想ファイルシステムを操作します。AI worker はストレージ実体を直接編集しません。

Tool 呼び出し時点では実行せず、`pending_operation` と差分/操作プレビューを返します。フロントエンドの確認ボタンから `/api/fs/ai/operations/execute` を呼んだ時点で実行されます。

### 承認の 2 段 (ask / full) と「常に許可」

入力欄のチップで権限モードを切り替えます (`ChatRequest.permission_mode`。実装は `apps/backend-rs/src/ai_chat/approval.rs`)。

| モード | 破壊的 Tool の振る舞い |
| --- | --- |
| `ask` (既定・「許可を求める」) | `pending_operation` を返してターンを終える。ユーザーが承認カードの「実行」を押すと `/api/fs/ai/operations/execute` が走り、フロントが「続けてください」で次のターンを開く |
| `full` (「フルアクセス」) | 同じ操作を**その場で** `execute_pending_operation` に通し、`operation_result` と `auto_approved="full_access"` を付けた Tool 結果をモデルに返してループを続ける。1 ターンで複数の編集・削除が完結する |

`ask` の承認カードには「常に許可」もあります。押した操作種別 (`kind`) はそのブラウザのページを開いている間 `auto_approve_kinds` としてリクエストに載り、サーバーは同じ即実行経路 (`auto_approved="always"`) で処理します。

どちらの経路も `execute_pending_operation` を通るので、後述の SHA-256 照合・read 強制・編集/削除前バックアップはそのまま効きます。飛ばしているのはクリックだけです。

管理者は設定「AI チャット › チャットの『フルアクセス』を許可」(`FS_AI_CHAT_FULL_ACCESS_ENABLED`、既定 true) で `full` を無効化できます。無効のときはリクエストの `full` を `ask` として扱い、UI のチップは無効表示になります。

承認カードには `preview.diff` (unified 形式、文脈 3 行、最大 160 行) と `added_lines` / `removed_lines` が入り、承認前に変更内容を確認できます。

確認待ち操作はサーバー側にも保存されます。承認エンドポイントはクライアントが送る operation JSON を実行内容としては信頼せず、`operation_id` でサーバー側に登録済みの内容を照合・実行します(改変防止・ワンショット実行。失敗時は再承認可能)。登録の有効期限は `AI_PENDING_OPERATION_TTL_SECS`(既定 6 時間)です。

既存ファイルの編集/上書きは、確認待ち作成時の SHA-256 を保持します。確認までの間に対象ファイルが変更されていた場合、実行時に stale conflict として止めます。

編集系 Tool 共通の安全機構:

- **read 強制**: `edit_file_replace` / `edit_file_lines` / 既存ファイルへの `write_file` は、事前に `read_file`(または `open_original_file`)で対象を読んでいないと提案自体が失敗します。読んだ後に対象が変更された場合も再読込を要求します。`delete_file` もファイル対象なら事前の read を要求します(ハッシュ比較なし、ディレクトリは対象外)。`move_file` は要求しません(内容を変えず戻せる操作で、動画や画像など `read_file` できないファイルが主な対象のため)。`AI_EDIT_REQUIRE_READ=0` で無効化できます。
- **非 UTF-8 拒否**: UTF-8 として読めないファイル(バイナリや別エンコーディング)への編集は、内容破壊を防ぐため拒否します。
- **編集/削除前バックアップ**: 上書き・削除の直前に物理ファイルを `AI_EDIT_BACKUP_DIR`(未指定なら最初のストレージプールの `ai_backups/`)へコピーします。uuid ごとに直近 `AI_EDIT_BACKUP_KEEP`(既定 5)世代を保持し、`index.jsonl` に記録します。1 ファイルが `AI_EDIT_BACKUP_MAX_FILE_BYTES`(既定 100MB)を超えるとバックアップしません。ディレクトリ削除時は合計 `AI_EDIT_BACKUP_MAX_TOTAL_BYTES`(既定 500MB)まで再帰的にバックアップします。`AI_EDIT_BACKUP_ENABLED=0` で無効化できます。

### `edit_file_replace`

SEARCH/REPLACE 形式、または `search` / `replace` で部分置換します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | `/` から始まるストレージ抽象化 path |
| `search` | 条件付き | 置換前のテキスト。別名 `old` / `oldString` / `old_string` |
| `replace` | 条件付き | 置換後テキスト。別名 `new` / `newString` / `new_string` |
| `patch` | 条件付き | `<<<<<<< SEARCH` / `=======` / `>>>>>>> REPLACE` 形式。複数ブロック可 |
| `replace_all` | No | 同じ SEARCH が複数一致した場合に全置換する。既定値 `false`。別名 `replaceAll` |

一致の自動回復 (`apps/backend-rs/src/ai_chat/edit_match.rs`。OpenCode の `edit` ツールの順に倣う):

| 順 | 戦略 | 何を許すか |
| --- | --- | --- |
| 1 | `exact` | バイト一致 |
| 2 | `indentation` | 両側の共通インデントを剥がして一致。置換後のテキストは**ファイル側の深さに揃え直す** (OpenCode はここまでしない) |
| 3 | `line_trimmed` | 各行の行頭・行末の空白を無視 |
| 4 | `whitespace` | 各行の空白の並びを 1 つに潰して比較 |
| 5 | `anchor` | 3 行以上のブロックで、先頭行と末尾行が一致し、中間行の類似度 (Levenshtein) が平均 0.65 以上 |

最初に当たった戦略で決まり、`exact` 以外で当たったときは summary に「インデントを合わせて一致」等の注記が付きます (`preview.strategies` / 実行結果の `strategies`)。

制限:

- 対象はテキストファイルのみ
- 対象サイズ上限は `AI_EDIT_TOOL_MAX_FILE_BYTES`、既定値 `2MB`
- `replace_all=false` で同じ戦略が複数箇所に一致した場合は、一致した行番号を列挙して失敗する (前後の行を足して一意にするか `replace_all=true`)
- どの戦略でも 0 件の場合、ファイル内の最も近い箇所(類似行)を行番号つきでエラーに含めて返し、AI の自己修正を促す
- 確認待ちには `preview.diff` (unified 形式) が入る

### `edit_file_lines`

1-based inclusive の行範囲を置換します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | `/` から始まるストレージ抽象化 path |
| `start_line` | Yes | 置換開始行 |
| `end_line` | Yes | 置換終了行 |
| `replacement` | No | 置換後テキスト。空なら範囲削除 |
| `expected_text` | No | 置換対象範囲の現内容。指定すると照合し、行番号ズレによる誤編集を防ぐ(推奨) |

### `write_file`

テキストファイルを新規作成、または既存ファイルを全文上書きします。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | 作成/上書きするファイルの、ファイル名まで含めた完全な path (`/サイト/index.html`) |
| `content` | Yes | 書き込むテキスト全文 |
| `overwrite` | No | 既存ファイルの上書きを許可する。既定値 `false`(明示した場合のみ全文上書き可) |

スキーマに載せている場所の引数は `target` だけです。モデルが `target` と `filename` を並べて送ってきたときは、`target` をフォルダ、`filename` をその中のファイル名として読みます (以前は `filename` を捨てて「target is a directory」で失敗していた)。

| 送られた引数 | 書き込み先 |
| --- | --- |
| `target=/サイト/index.html` | `/サイト/index.html` |
| `target=/サイト`, `filename=index.html` | `/サイト/index.html` |
| `target=/サイト/index.html`, `filename=index.html` (名前の重複) | `/サイト/index.html` |
| `target=/サイト`, `filename=/サイト/index.html` | `/サイト/index.html` |
| `filename=/サイト/index.html` だけ | `/サイト/index.html` |
| `filename=index.html` だけ | **拒否**。保存先が分からないので完全な path を求める (以前はルートの `/index.html` と読んでいた) |
| `target=/サイト` だけ (既存のフォルダ) | **拒否**。`/サイト/index.html` のようにファイル名まで含めるよう返す |
| `target` と `filename` が別の場所 (`/a` と `/b/c.txt`)、`filename` にフォルダを含む (`css/site.css`) | **拒否** |

書き込み先は確認待ちを作るときに決め、承認カードの `arguments.target` に書き戻します (`filename` は残さない)。承認後も同じ関数 (`write_file_destination`) を通るので、カードの path と実際に書かれる path は一致します。

制限:

- テキストのみ
- `content` の大きさの上限は無い。既存のファイルを上書きするときは、その既存のファイルが `AI_EDIT_TOOL_MAX_FILE_BYTES` (既定 2MB) を超えると失敗する (差分と照合のために読むため)
- 新規作成のときは保存先フォルダを提案の時点で確かめる。無ければ「先に `create_directory` で作成してください」で失敗する (承認してから失敗するカードは出さない)
- 既存ファイルを `overwrite=true` で指したのに読んでいないときは、「既にあるファイルです」と「新しいファイルを作るつもりなら、まだ無い path を」を添えて失敗する

### `move_file`

ファイルまたはディレクトリを移動/リネームします。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | 移動元のストレージ抽象化 path |
| `destination` | 条件付き | 移動先ディレクトリ、または存在しない移動先パス (移動と同時に名前を変える) |
| `new_name` | No | リネーム後の名前 (フォルダは含めない)。移動なしリネームにも使える |

`destination` の読み方:

| `destination` | 結果 |
| --- | --- |
| 既存のフォルダ | その中へ移動 (`new_name` があればその名前で) |
| 存在しないパス `/a/b.mp4` | `/a` の中へ `b.mp4` という名前で移動 |
| 存在しないパスで、末尾が `/`・`new_name` と併用・移動元の拡張子が消える名前 (`/a/2026`) のどれか | **拒否**。フォルダのつもりと読めるので、`create_directory` で先に作るよう返す (以前はファイルが `2026` にリネームされていた) |

制限:

- 事前の `read_file` は不要 (動画・画像・アーカイブなど読めないファイルもそのまま移動できる)
- 行き先は提案の時点で解決し、承認カードに移動後のフルパスを出す (`preview.destination`)。失敗する移動はカードを出す前に失敗する
- 既定では必ず確認待ち

### `delete_file`

ファイルまたはディレクトリを削除します。ディレクトリは backend の再帰削除を使います。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | 削除対象のストレージ抽象化 path |

制限:

- root directory は削除不可
- ファイル対象は事前に `read_file`(または `open_original_file`)で読んでいないと提案が失敗する(`AI_EDIT_REQUIRE_READ=0` で無効化)。ディレクトリは対象外
- 削除前にバックアップ機構(前述)で物理ファイルを退避し、実行結果に `backed_up` / `skipped` 件数を返す
- 既定では必ず確認待ち

### `create_directory`

フォルダを作成します。途中のフォルダが無ければまとめて作ります (`mkdir -p`)。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | 作成するフォルダのストレージ抽象化 path。別名 `path` / `directory` / `dir` |

動作:

- 作るフォルダが無い (全部既にある) ときは確認待ちにせず、「既に存在します」を普通の結果で返す
- 作るものがあれば確認待ち。カードの summary と `preview.directories` に作成するパスを上から順に全部並べる
- 途中または末端が同名のファイルなら拒否。名前は `validate_component_name` を通す (`.` / `..` / 区切り文字は不可)
- 書き込み権限は、既にある一番深いフォルダに対して提案時と実行時の両方で確かめ、作った各段でも確かめ直す
- 所有者・グループ・モード・ACL は Web のフォルダ作成・フォルダのアップロードと同じ規則 (ACL 継承、`inherit_owner`、親の SGID で `0o2755`)。作るごとに `DirectoryCreated` を送る
- read 強制・バックアップの対象外 (何も上書き・削除しない)

## エージェント Tool

### `todo_write`

複数手順の依頼で、モデル自身が作業リストを持つための Tool です (OpenCode の `todowrite` に倣う)。毎回リスト全体を送り (差分ではない)、サーバーはそのターンの `ChatSessionState.todos` を置き換えて `{"type":"todo","items":[...]}` を SSE で流します。UI は吹き出しの上にチェックリストとして表示し、以後の Tool 結果の `workflow_state.todos` にも入ります。

引数: `todos` — `{id?, content, status: pending|in_progress|completed|cancelled, priority?}` の配列 (最大 30 件)。実装は `apps/backend-rs/src/ai_chat/todo_tool.rs`。

### `task` (サブエージェント)

エンドポイント表の LLM 行が **2 本以上**あるときだけ公開されます。別の行 (別 GPU グループ / 別 API) で独立した文脈のループを回し、最終報告だけが親の Tool 結果として返ります (OpenCode の `task` と `explore` / `general` エージェントに倣う)。実装は `apps/backend-rs/src/ai_chat/subagent.rs`。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `prompt` | Yes | 子への依頼。前提・対象 path・期待する報告の形を具体的に |
| `description` | No | UI に出る短い見出し |
| `agent` | No | `explore` (既定・読み取り専用: 検索 / 一覧 / 読み取り / grep / web 検索) または `general` (編集を含む全 Tool。`task` / `todo_write` / `present_files` は除く) |
| `model_id` | No | 使う LLM 行の id。省略時は親と**別グループ**の行 → 親以外の行 → 親の行の順で選ぶ |
| `tasks` | No | 上の 4 項目を持つオブジェクトの配列。最大 4 件を**並列**に実行する |

振る舞い:

- 子はその行のグループに GPU 優先クレーム (`ChatGpuPriorityGuard`) を立てるので、別グループの行なら親と同時に走る
- 子のステップ上限は `AI_SUBAGENT_MAX_STEPS` (既定 12)
- 子の破壊的 Tool は親と同じ権限モードに従う。`full` なら即実行、`ask` なら**最初の確認待ちで子を止め**、その `pending_operation` を親の Tool 結果 (`task` の確認待ち) として持ち上げる。ユーザーが承認するといつもの流れで親が再開する
- 子の Tool イベントは親と同じ SSE に `agent_id` / `agent_label` 付きで流れ、`subagent_start` / `subagent_done` で囲まれる。UI はこれを 1 枚のカードに畳む
- 親への戻り値は task ごとの「見出し — モデル [グループ] (agent, steps, tool calls, ms)」と報告本文。全件失敗のときだけ `tool_error`

## yt-dlp Tool

yt-dlp Tool は動画検索、情報取得、ダウンロードを行います。ダウンロード結果は必ず backend API 経由でシステムのストレージへ保存されます。

### `yt_dlp_search`

yt-dlp の検索機能で動画候補を探します。YouTube だけでなく、yt-dlp が対応している検索プレフィックスや検索URLも使えます。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `query` | No | 検索語。`search_source` が検索URLの場合は空でもよい |
| `search_source` | No | `ytsearch`、`nicosearch`、`nicosearchdate`、`gvsearch` などの検索プレフィックス、または検索URL |
| `limit` | No | 最大候補数。既定値 `5`、最大 `20` |

できること:

- `ytsearchN:<query>` を使って動画候補を取得する
- `nicosearchN:<query>` や `nicosearchdateN:<query>` など、サイト別の検索プレフィックスも使える
- 検索URLを直接渡して、そのサイトの検索結果一覧を取得できる
- 候補のタイトル、URL、投稿者、長さ、extractor を返す
- 返った `data.meta.candidates[].url` を `yt_dlp_info` や `yt_dlp_download` に渡せる

### `yt_dlp_info`

URL のメディア情報を取得します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `url` | Yes | `http` または `https` の完全な URL |

できること:

- タイトル、投稿者、URL、抽出元、長さ、公開日、説明を取得する
- 利用可能フォーマット数を確認する
- ダウンロード前の確認に使える

### `yt_dlp_download`

動画または音声を取得し、システムのストレージへ保存します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `url` | 条件付き | 1件の URL |
| `urls` | 条件付き | 複数 URL の配列 |
| `query` | 条件付き | URL がない場合の検索語 |
| `queries` | 条件付き | 複数検索語の配列 |
| `search_source` | No | `ytsearch`、`nicosearch`、`nicosearchdate` などの検索プレフィックス |
| `limit` | No | 検索語を指定した場合の候補数。既定値 `5`、最大 `20` |
| `format` | No | `best`、`audio`、`video` など。既定値 `best` |
| `target_format` | No | `mp3`、`m4a`、`wav`、`flac`、`opus`、`mp4`、`webm`、`mkv` など |
| `path` | No | 保存先のストレージ抽象化 path、またはファイル名 |

`url`、`urls`、`query`、`queries` のいずれかが必要です。
この Tool は確認待ち操作を作ります。Tool 呼び出しだけでは実行せず、`pending_operation` を返します。

できること:

- `urls` / `queries` に複数を渡しても、確認待ちに載るのは先頭の 1 件だけ (承認後に処理するのもその 1 件)
- 検索語から取得する場合は `search_source` で `nicosearch` などのサイト別検索を使える
- 音声抽出を行える
- 形式変換または merge output format を指定できる
- ダウンロード後、`/fs/upload` API 経由で保存する
- 保存されたファイルの `path` を source として返す
- 保存ファイルのうち、ユーザーがすぐ開けると役立つものは積極的に `present_files` を呼ぶ。提示するとは `present_files` ツールを呼び出すことです。

制限:

- `yt-dlp` は backend が動くノードの PATH 上に必要。`async-setup.sh` が apt ではなく pip で専用 venv (`/var/lib/rag-system/yt-dlp-venv`) に入れ、`/usr/local/bin/yt-dlp` へリンクする
- `rag-ytdlp-update.timer` が毎日 04:00 (±30 分) に `pip install -U yt-dlp` を実行して最新に保つ。手動更新は `systemctl start rag-ytdlp-update.service`
- 情報取得・検索・ダウンロードに時間の上限は無い (yt-dlp の終了を待つ)。ダウンロードは承認のリクエストとは別のタスクで走り、タブを閉じても止まらない
- 最大ファイルサイズ既定値は `AI_YTDLP_MAX_FILE_MB=2048`
- `save_to_storage=false` のような使い方は不可。保存前提

### `yt_dlp_download_search`

検索語句を直接 yt-dlp に渡し、URL検索Toolを挟まずに上位候補をストレージへ保存します。`search_source` を使うと、YouTube 以外の検索プレフィックスも使えます。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `query` | 条件付き | 保存したい動画/音声の検索語 |
| `queries` | 条件付き | 複数検索語の配列 |
| `search_source` | No | `ytsearch`、`nicosearch`、`nicosearchdate` などの検索プレフィックス |
| `limit` | No | 各検索語の候補数。既定値 `1`、最大 `20` |
| `format` | No | `best`、`audio`、`video` など。既定値 `best` |
| `target_format` | No | `mp3`、`m4a`、`wav`、`flac`、`opus`、`mp4`、`webm`、`mkv` など |
| `path` | No | 保存先のストレージ抽象化 path、またはファイル名 |

`query` または `queries` のどちらかが必要です。
この Tool も確認待ち操作を作ります。Tool 呼び出しだけでは実行せず、`pending_operation` を返します。

使い分け:

- URL が既にある場合は `yt_dlp_download`
- 検索候補をユーザーに確認したい場合は `yt_dlp_search`
- 「この曲をmp3で保存して」のように検索語から直接保存したい場合は `yt_dlp_download_search`
- 保存したファイルのうち、ユーザーにすぐ見せると役立つものは積極的に `present_files` を呼ぶ。提示するとは `present_files` ツールを呼び出すことです。

## 統合写真検索 Tool

写真検索 Tool は backend の Photo Explorer とRAG検索を組み合わせ、写真機能が有効な場合に画像内容とメタデータ条件を同時に絞り込みます。
AI-facing の検索条件と結果は、ストレージ抽象化上の `path`、カメラ名、登録人物/顔、場所、撮影日時などの人間が読める情報を中心に返します。
ファイル指定に UUID や inode は使いません。
一般文書など写真以外も含むRAG検索には独立した `search_rag`、ファイル名/pathを探す場合は `search_files` を使います。

### `photo_search`

RAG上の画像キャプション/OCR/要約によるベクトル検索と、カメラ、登録人物/顔、場所、撮影日の絞り込みを1回で行います。異なるカテゴリ間は常にANDです。同じカテゴリ内は `*_match` でOR/ANDを選択できます。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `query` | 条件付き | 画像内容、被写体、行動、OCRなどを探す自然言語 |
| `queries` | 条件付き | 複数の画像内容条件 |
| `query_match` | No | `any` (OR、既定) または `all` (AND) |
| `camera` / `cameras` | 条件付き | カメラのメーカー名や機種名。部分一致 |
| `camera_match` | No | カメラ条件内の `any` / `all` |
| `person` / `people` | 条件付き | 登録済み人物名またはalias。完全一致を優先し、候補がなければ部分一致 |
| `people_match` | No | 人物条件内の `any` / `all` |
| `place` / `places` | 条件付き | 都道府県、市区町村、施設名など。`place_label` とpathに部分一致 |
| `place_match` | No | 場所条件内の `any` / `all` |
| `date_from` | 条件付き | 撮影日時の開始。日付だけの指定も可能 |
| `date_to` | 条件付き | 撮影日時の終了。日付だけならその日の終端を含む |
| `media_type` | No | `image` または `video` |
| `dir_prefix` | No | 検索対象を絞るストレージ抽象化上のディレクトリpath |
| `limit` | No | 最大件数。既定値 `20`、最大 `80` |

`query`/`queries`、カメラ、人物、場所、撮影日のいずれかが必要です。`media_type`、`dir_prefix` は補助条件です。
配列と `*_match` の代わりに、単一文字列の `千葉県or神奈川県`、`佐藤 and 鈴木`、`||`、`&&`、`または`、`かつ` も解釈します。曖昧さを避けるには配列と `*_match` を推奨します。

できること:

- `queries=["船の前", "ピースしている"]`, `query_match=all` で複数の画像内容を満たすRAG候補を探す
- `cameras=["nubia Z80 Ultra", "iPhone 16 Pro"]`, `camera_match=any` でカメラのOR検索を行う
- `people=["佐藤", "鈴木"]`, `people_match=all` で両者が同じ写真に写ることを要求する
- `places=["千葉県", "神奈川県"]`, `place_match=any` で地名・施設名の部分一致OR検索を行う
- `date_from` / `date_to` で撮影日時範囲を指定する
- 結果の `path` を `read_file` や `present_files` に渡せる

例の「nubia Z80 Ultraで千葉県で撮影した、佐藤と鈴木が船の前でピースしている画像」は、`people=["佐藤","鈴木"]`, `people_match=all`, `cameras=["nubia Z80 Ultra"]`, `places=["千葉県"]`, `queries=["船の前","ピースしている"]`, `query_match=all` として検索します。

## 音声・動画 Tool

ストレージの音声・動画と、チャットに添付した音声・動画の中身をモデルに渡します
(`docs/AI/plan/` の chat-media-input-2026-09-25.md)。どちらも読み取り専用で、確認待ちにはなりません。
読み取り専用のサブエージェント (`agent=explore`) からも使えます。

`target` には次のどれかを渡します。

| 形 | 対象 |
| --- | --- |
| `/` から始まる path、`uuid:<id>`、素の uuid | ストレージのファイル (`check_visible` を通る) |
| `attachment:<id>` | チャットに添付した音声・動画 (添付の説明に書かれている id。会話の持ち主だけが引ける) |

### `media_transcript`

時刻付きの文字起こし (`[分:秒–分:秒] 発話`) を返します。

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | 上の表のとおり |
| `start` / `end` | No | 読む範囲。秒数 (`83.5`) か `分:秒` / `時:分:秒` |
| `query` | No | この語を含む区間と、その前後 1 区間だけを返す (空白区切りはいずれか) |
| `max_chars` | No | 既定 `8000`。溢れた分は落とし、続きの `start` を返す |

文字起こしを取る順:

1. 保存済み (インデックスが作ったもの。内容の指紋 `(size, mtime)` が今のファイルと一致するときだけ)
2. 埋め込みのテキスト字幕 (subrip / ass / webvtt / mov_text など)
3. Whisper でその場で起こす

Whisper で全編を起こした結果は、ストレージのファイルなら `media_transcriptions` に指紋付きで書き戻します。
インデックスはそれを再利用します。添付の場合は、添付の隣に置きます。

長さが `AI_CHAT_TRANSCRIBE_MAX_SECONDS` (既定 3600 秒) を超えるファイルは、全編を一度に起こしません。
`start` / `end` で指定した区間だけを起こし (1 回にこの長さまで)、結果は保存しません。

Whisper を動かすときは、インデックスのバッチと同じ GPU の規約に従います。

1. Whisper の行のグループに優先権を立て、インデックスを止める。
2. グループの他のモデルを降ろす。チャットモデルが同じグループにいれば、それも降ろす。
3. 起こし終わったら Whisper も降ろす。

降ろしたチャットモデルは次のステップで読み直されるので、数秒かかります。
実測では、RTX 2060 で 25 分の音声が約 54 秒でした。
待っている間は、実行中のツールカードに進捗 (`tool_progress` イベント) を出します。

### `video_frames`

動画のフレームを JPEG (長辺 `AI_CHAT_VIDEO_FRAME_EDGE`、既定 1024) で取り出して、モデルに渡します。
画面にもフレームの一覧として出します。

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `target` | Yes | 上の表のとおり |
| `timestamps` | No | 取り出す時刻の一覧 (秒数か `分:秒`) |
| `start` / `end` / `count` | No | 範囲を `count` 枚 (既定 4) に均等に分けて取る |
| `query` | No | 映っている内容で場面を探す (索引済みのストレージの動画だけ) |

- 1 回で取れる枚数は `AI_CHAT_VIDEO_FRAMES_MAX` (既定 8) まで。
- `query` は、その動画のキーフレームごとの SigLIP 2 ベクトルとクエリの cosine で場面を選ぶ。
  - 残すのは、スコアが「その動画の中央値の 2 倍 (ただし 0.06 以上)」か「0.12」の低い方以上の場面だけ。
  - どの場面も届かなければ「見つからない」と返す (エラーではない)。
- ビジョン対応のチャットモデルには、画像をそのまま tool 結果に添付する。
  - 非対応のモデル、または `AI_CHAT_DIRECT_IMAGE_INPUT=0` のときは、画像モデルで 1 枚ずつ説明文にする (最大 4 枚)。
- フレームは会話の添付ストアに置き、trace には id と時刻だけを載せる (`run_code` の図と同じ)。
  - ストレージの動画のフレームをクリックすると、その時刻で動画ビューアが開く。

### チャットへの音声・動画の添付

画像・文書は data URL でリクエストに入れますが、音声・動画は別の経路を通ります (12 MB の上限に収まらないため)。

1. 入力欄に添付すると、`POST /api/fs/ai/chat/uploads` にストリームで送る
   (上限 `AI_CHAT_MEDIA_ATTACHMENT_MAX_BYTES`、既定 2 GiB)。
   ファイルは `<pool>/ai-chat-uploads/<uid>/<id>` に仮置きされる。
2. アップロードが済んだ時点で、サーバーが文字起こしを始める。
   入力欄のチップが `GET /api/fs/ai/chat/uploads/:id` を見て、「文字起こし中 → 文字起こし済み」を出す。
3. 送信すると、リクエストは `upload_id` だけを持つ。
   サーバーは文字起こしを待ち (吹き出しに「文字起こし中」を出す)、
   次の内容をユーザーメッセージに入れる。
   - 添付の概要と `attachment:<id>`
   - 文字起こし (6,000 字まで。それを超えたら冒頭と、続きの読み方)
4. ターンが始まると、ファイルは同じ id のまま会話 (`ai-chat-attachments/<session>/<id>`) に移る。
   吹き出しではプレーヤーで再生できる (添付の配信は Range 対応)。
5. 送られなかった仮置きは 24 時間を過ぎると消える (全ユーザーの分を 1 時間ごとに掃除するほか、同じユーザーの次のアップロードのときにも掃除する)。

メッセージを編集しても、音声・動画の添付は入力欄に戻りません。もう一度添付してください。

## ffmpeg Tool

ffmpeg Tool は保存済みメディアを backend の変換 API 経由で変換します。変換結果はストレージへ保存されます。

### `ffmpeg_convert`

保存済みメディアを指定形式へ変換します。

引数:

| 引数 | 必須 | 説明 |
| --- | --- | --- |
| `source` | 条件付き | 1件のストレージ抽象化 path |
| `sources` | 条件付き | 複数 path の配列 |
| `target_format` | Yes | 変換先形式 |
| `quality` | No | `high`、`medium`、`low` |

`source` または `sources` のどちらかが必要です。
この Tool は確認待ち操作を作ります。Tool 呼び出しだけでは実行せず、`pending_operation` を返します。

対応形式:

- `mp3`
- `wav`
- `flac`
- `mp4`
- `webm`
- `gif`
- `jpg`
- `png`
- `webp`

別名:

- `jpeg` は `jpg` として扱う

できること:

- 1回の Tool 呼び出しで複数 path を変換ジョブ化できる
- backend へ渡す内部ID解決は AI worker 内だけで行う
- backend の `/convert` API に `save_to_storage=true` でジョブを作る
- AI には source path と変換先形式だけを返し、`job_id` や状態確認URLはUIが内部的に進捗追跡へ使う

## 内部補助コンポーネント

### `BackendClient`

`BackendClient` は LLM が直接呼ぶ Tool ではありません。各 Tool が backend API を呼ぶための共通クライアントです。

主な機能:

- `get_metadata_by_uuid`
- `get_metadata_by_ino`
- `get_children`
- `get_file`
- `download_file_to_temp`
- `upload_file`
- `start_conversion`
- `get_conversion_job`
- `get_conversion_activity`
- `push_summary_event`
- `list_photo_people`
- `search_photo_assets`
- `post_photo_index_result`

目的:

- AI worker 側にストレージ実装を持たせない
- ファイル読み書き、アップロード、変換、写真情報取得を backend API 境界へ寄せる
- ACL や保存先の判断を backend 側に集約する

## 生ログと詳細表示

チャットメッセージの詳細表示では、`raw_outputs` に以下が入ります。

- `architecture`: 現在は `iterative_tool_loop`
- `flow`: LLM応答、Tool実行、Tool結果追加、再実行の流れ
- `paused_for_confirmation`: `pending_operation` を受けてループを止めたかどうか
- `pause_tool`: 承認待ちに入った Tool 名
- `available_tools`: LLM に提示された Tool 定義
- `transcript`: 各ステップの LLM request、LLM raw response、parse 結果、Tool calls、Tool results
- `final_answer`: 最終回答
- `workflow_state`: 発見済み source、保存済みファイル、ffmpeg job、失敗呼び出しなど

秘密情報らしいキーや高エントロピー文字列は Rust 側の AIChat runtime で redaction されます。

## 現在の注意点

- Tool は backend API を通してファイル操作しますが、最終的に各ストレージバックエンドで正しく動くかは backend API 側のストレージ抽象化実装に依存します。
- `yt-dlp` と `ffmpeg` は保存前提です。機能有効化の boolean フラグで検索/保存を切り替える設計ではありません。
- `yt-dlp` のダウンロード系 Tool と `ffmpeg_convert` は `pending_operation` を返します。`pending_operation` が返ったら AI worker は続きを生成せず、ユーザーの承認を待ちます。
- `yt-dlp` は外部サイトへアクセスするため、運用時は URL 制限、サイズ制限、タイムアウト、ACL、監査ログを確認する必要があります。
- `ffmpeg_convert` は非同期ジョブを返します。ジョブの進捗確認は LLM Tool ではなく、フロントエンドが backend の変換ジョブAPIをポーリングしてユーザーに表示します。
