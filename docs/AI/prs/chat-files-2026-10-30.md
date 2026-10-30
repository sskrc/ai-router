# 会話のファイルを 1 つにまとめた (2026-10-30)

方針は [chat-ui-feedback-remaining-2026-10-29.md](../plan/done/chat-ui-feedback-remaining-2026-10-29.md) の U6a〜U6d。
元の事実は [chat-ui-feedback-remaining-2026-10-29.md](../research/done/chat-ui-feedback-remaining-2026-10-29.md) の 1。
形は 10-30 にユーザーが (A) に決めた。

## 何が困っていたか

利用者の添付と、AI が作ったものは、置き場所は同じ添付の表なのに、モデルへの見え方が違った。

- 利用者の添付には id が無く、あとで道具に渡せなかった。`save_chat_files` も使えなかった。
- AI が作ったもの (`output=chat` の生成・`run_code` の図) は、結果の文に id があった。ただし、媒体の道具は本 FS のパスしか受けず、高解像度化・変換・分離には渡せなかった。
- 音声・動画だけ `attachment:<id>` で渡せた (`media_transcript`・`video_frames`)。

## 変えたこと

### モデルが会話のファイルを知る (U6a)

- 利用者のメッセージの添付に、`chat:<id>` を付けて伝える (`prompt.rs` の `request_message_content`)。
  - id は、ターンの頭に決める (`attachments.rs` の `plan_attachment_ids`)。行を作る前に決めるので、プロンプトに書ける。行は、その id で作る (`persistence.rs` の `record_attachments`、store の `add_attachment_as`)。先にアップロードした録音は、これまでどおりアップロードの id。
  - 履歴は `model_content` を使うので、あとのターンも id を知っている。
- ターンの頭に、それ以前の最近のファイル (12 件まで。名前・種類・id) を、別のメッセージで渡す (`chat_files::recent_note`、`runtime.rs`)。履歴には残さない。前のメッセージを書き換えないので、Anthropic の思考の署名に触れない。
- 新しい道具 `list_chat_files` (名前・種類・大きさ・利用者の添付か AI が作ったか・id)。`tool_spec` の表に 1 行、生成した型 `chatTools.generated.ts` も作り直した。
- Web 検索のサムネイル (`search-thumbnail-<n>.webp`) とカメラの印は、会話のファイルに入れない (一覧にも、`chat:<id>` にも)。名前の頭は `chat_files::SEARCH_THUMBNAIL_PREFIX` の 1 か所で、`searxng.rs` も同じ定数で付ける。

### `chat:<id>` の口 (U6b)

- 口は `ai_chat/chat_files.rs` の `resolve` 1 か所。読むだけ。
  - 見つかるのは、呼び出しの会話のファイルだけ。別の利用者のもの (見つからない)・同じ利用者の別の会話のもの・会話の無い呼び出し (ターンの無いテストなど) からのものは断る。
  - 会話は `dispatch_tool` が持つ `TurnRecord` の `session_id`。サブエージェントは親のターンを持つので、同じ会話を見る。
  - 送信前の録音 (まだ行が無い) だけは、会話が無くても、その利用者のアップロードとして見つかる。
- `attachment:<id>` はやめて `chat:<id>` にした (媒体の道具も同じ口を通る。`media.rs` の `resolve_media_source`)。
- 使う道具:

  | 道具 | 渡し方 |
  | --- | --- |
  | `read_file`・`inspect_file`・`open_original_file` | `target`。文は読み、録音は `media_transcript` へ案内し、画像は `open_original_file` で見る (縮小コピーを渡す) |
  | `media_transcript`・`video_frames` | `target` (これまでの `attachment:` を置き換え) |
  | `run_code` | `input_files` (サンドボックスの作業場所へコピー) |
  | `image_upscale`・`ffmpeg_convert`・`separate_audio` | `source` (`sources`) |

  `open_original_file` は方針の一覧に無かったが、利用者が貼った画像を後のターンでもう一度見るのに要るので、同じ口に足した (画像の部分を `fs_helpers.rs` の `analyze_image_at` に切り出して、本 FS のファイルと共有)。
- 入力が `chat:<id>` で、保存先を言われていない `image_upscale`・`ffmpeg_convert`・`separate_audio` は、出力も会話のファイルにする。
  - ストレージには何も書かないので、確認 (カード) は出さない。`output=chat` の生成と同じく、ターンの中でジョブを走らせて待つ。停止でジョブも取り消される (`generation::wait_for_job`)。できたファイルは、そのターンのメッセージの添付に置く (`chat_file_jobs.rs`)。
  - ジョブの入口を分けた: `services::user_jobs::start_job_on` が、開いたファイル (`JobInput`) から始める。`start_job` (本 FS のファイル) は、見える・フォルダではないを確かめてから、これを呼ぶ。会話のファイルは、元のフォルダが無いので、保存するときは出力のフォルダを言う必要がある。
  - `image_upscale` に `output_path` を付けたときだけ、フォルダへの保存のカード。カードには `chat:<id>` と会話の id を持たせ、クリックで同じ口から読み直す。
  - `chat:<id>` と `/` から始まる path は、1 回の呼び出しに混ぜられない。
- `save_chat_files` は、利用者の添付も受ける (`get_attachment(id, uid)` はもともと両方を引ける。説明と案内の文を直した)。`chat:<id>` の形でも受ける。コピーは `chat_files::save_into` の 1 か所 (カードのクリックと画面の「フォルダに保存」が使う)。
- 完成したファイルの MIME は、名前から広く引く (`generation::mime_of`。変換・分離の出力が `application/octet-stream` にならない)。

### 画面 (U6c)

- 会話の各ファイル (画像・音声・動画・そのほか) に、「フォルダに保存」のボタン (`AttachmentActions.tsx`)。`PathPickerModal` でフォルダを選び、`POST /api/fs/ai/chat/attachments/:id/save` (`{parent_path}`) を呼ぶ。
  - 結果はボタンの横に言う (どこへ保存したか・なぜできなかったか)。`aria-label` と `title` を付けた。
  - サーバーが持っているファイル (会話を読み込んだもの・先に送った録音・道具が作ったもの) だけに出す。入力欄にまだあるもの・本 FS のファイルの行・カメラの印には出さない (`chatAttachments.ts` の `serverFileId`)。
- サーバーの側 (`api/ai_chat.rs` の `save_attachment`): 持ち主を確かめ、フォルダは利用者が書けるものだけ (404・400・403)。会話のファイルは会話に残る。同じ名前があれば、番号付きの別の名前。
- `lib/api/routes.ts` に `aiChatAttachmentSave`。ツールの表示名に `list_chat_files`。ja・en の訳。

## どう確かめたか

- バックエンド (`cargo test -p fs --lib`):
  - `chat_files` の 6 件: id で引ける・`chat:` の有無・別の利用者/別の会話/会話の無い呼び出しを断る・一覧に両方の作り手が出て、サムネイルが出ない・最近の一覧が今のターンのファイルを除く・文は読み録音は案内・画面の保存 (持ち主だけ・名前が取られていれば番号・フォルダでない/無いは断る)。
  - `chat_file_jobs` の 2 件: `read_file`・`inspect_file`・`open_original_file`・`list_chat_files` が `chat:<id>` を受け、ほかの会話・ほかの利用者・会話の無い呼び出しを断る。混ぜた呼び出しを断る。
  - `separation` の 1 件: 会話の録音が、カードなしで分けられ、ステムが会話のファイルになり、ストレージには何も無い。別の会話・別の利用者の録音を断る。
  - `run_code` の 1 件: `input_files` が `chat:<id>` を受け、ほかの会話・ほかの利用者・会話なしを断る。
  - `persistence` の 1 件: プロンプトに書いた id で行ができる (録音はアップロードの id、カメラの印は無し)。`prompt` の既存の試験は、id の行を確かめるように直した。
  - `ai_chat` の試験 345 件が通る (上の新しい試験を含む)。`cargo test -p fs --lib` の全件は 1562 件が通り、ホストで前から落ちる 2 件 (`child::a_child_cannot_read_the_workers_environment`・`pdftotext_and_soffice`) だけが落ちる。
  - clippy は、触っていない `services/subtitle_translate.rs` の `await_holding_lock` (テストの中、ホストの clippy 1.93 の指摘) 以外に指摘が無い。
- フロント: tsc・eslint・vitest (`src/components/AIChat`・`src/lib/api` の 262 件。`messageAttachments` に、保存のボタンが出るもの/出ないものの試験を足した)。
- e2e (API を模擬、`e2e/checks/chat.mjs`): 既存の `presented-thumbnail-arrives`・`file-draft-card`・`approvals`・`picker-and-paste`・`panels-per-conversation` が通る。新しい `file-saves-into-a-folder`: ボタンが出る・フォルダを選ぶと `parent_path` が `/docs` で POST される・結果が「/docs/街.jpg に保存しました」と出る・403 で「保存できませんでした」と出る。

## 残したこと

- `image_upscale` の実行 (realesrgan-ncnn-vulkan) と `ffmpeg_convert` の会話のファイルの経路は、このホストでは走らせていない。ジョブの入口 (`start_job_on`) は、既存のジョブの試験と、分離の試験が通っている。変換の中身は、本 FS のファイルと同じ `Work::Conversion` を使う。
- ストレージのファイルを会話のファイルにする向き (本 FS → 会話) は作っていない。本 FS のパスはそのまま道具に渡せる。
- 古い会話の履歴に残る `attachment:<id>` の文は、読み替えない (移行のコードは書かない)。
- 「フォルダに保存」のあとの本 FS の一覧の更新は、いつもどおり、ファイルの変更の通知で行う。
