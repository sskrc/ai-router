# チャットのファイルの置き場と、アプリのツールが会話にファイルを渡す口 (段 C4・G11、2026-11-08)

方針は [chat-product-split-2026-11-07.md](../plan/open/chat-product-split-2026-11-07.md) の §1 (「アプリ固有のツール」と「run_code」の G11 の段落)・§4 (「チャットのファイル」)・§7 の G11・§9 の C4・G11・P2・C7。元の調査は [harness-placement-2026-11-07.md](../research/open/harness-placement-2026-11-07.md)。先に済んだ段は [chat-product-split-c1-2026-11-07.md](chat-product-split-c1-2026-11-07.md) (`501 not_yet` にした道・`TurnFiles::settle` の `not_kept`・`write_bytes` の容量の検査の競合)・[chat-product-split-c2a-2026-11-08.md](chat-product-split-c2a-2026-11-08.md)・[chat-product-split-c2b-2026-11-08.md](chat-product-split-c2b-2026-11-08.md)・[chat-product-split-p-2026-11-08.md](chat-product-split-p-2026-11-08.md) (チャットの型 `chat/apps/chat-types`)。写した元は AI-Router の `apps/backend-rs/router/src/files.rs`・`file_api.rs`・`sniff.rs`・`turns/ports.rs`・`turns/run.rs` (読むだけ。`apps/` は変えていない)。

★ の段。読むだけの子のレビュー (持ち主の隔たりをコードの読みと 13 のミューテーション試験で確認 (M5 だけ生き残った)・試験 4 回揺れなし・multipart の実測の再現) の指摘を直してからコミットした (下の「レビューで直したこと」)。親の判断で承認: `input.files` はアプリ自身のファイルに落ちない・見出しの percent-encode・`FileObject.kind` の共用体。

## 何を写し、何を直したか

| AI-Router | チャットサーバー | 直したこと |
| --- | --- | --- |
| `router/src/files.rs` (`FileStore`) | `server/src/files.rs` (`Files`) | 持ち主は `Holder` (トークンと、名指した利用者)。量はトークンの利用者全部を合わせたものと持ち主のものの 2 つ。同じ中身は持ち主の中だけでまとめる (`blob_of`)。どんなファイルも受ける (AI-Router はメディアだけ)。数の上限 (`files_per_token`)。消える行の中身はコミットの後に消す。起動のとき、行の無い中身と中身の無い行を消し、権限を合わせる。memo (文字起こしの覚え) は写していない (C3 で要れば足す) |
| `router/src/sniff.rs` | `server/src/files/sniff.rs` | 画像・音・動画の表はそのまま (HEIC・AVIF は画像にした: 写しを作る子が読む)。PDF・文字 (UTF-8 で制御文字の無いもの、名前の拡張子でどの文字か)・そのほか (`application/octet-stream`)。道具の型は `clean_mime` で 1 つの型に |
| `router/src/file_api.rs` | `server/src/file_api.rs` | 持ち主の見出し `X-AI-End-User` (percent-encode)。`Range` (1 つ)。`Content-Disposition` に `filename*` (UTF-8) |
| `router/src/turns/ports.rs` の `TurnFiles` | `server/src/turns/ports.rs` の `TurnFiles` | 道具のファイルはバイトが来たときに置き場へ (AI-Router はターンの終わりに)。このターンが作っていない id には書かない。`settle` は作ったファイルと `not_kept` |
| `router/src/turns/run.rs` の `input.files` | `server/src/turns/run.rs` | ターンの持ち主のものだけ (AI-Router はアプリ自身のファイルにも落ちた)。画像は写しだけをモデルに |

C1 の `turn-files/` (ターンの間だけの置き場) と `turns::SCRATCH_DIR`・`TurnFiles::prepare_place` は消した。

## API

形と誤りのコードは AI-Router の `/v1/files` と同じ (SDK はどちらも同じに読む)。

| 道 | 中身 |
| --- | --- |
| `POST /v1/files` | multipart の `file` (ほかの部分は 16 まで、読まない)。答えは `FileObject` (`id`・`object: "file"`・`bytes`・`created_at`・`expires_at`・`filename`・`purpose` (`input`・`output`)・`mime_type`・`kind` (`image`・`audio`・`video`・`text`・`document`)・`sha256`) |
| `GET /v1/files` | 持ち主のファイル (新しい順、200 件まで)。`{"object": "list", "data": [...], "has_more": <200 件より多いか>}` |
| `GET /v1/files/{id}` | 1 つの `FileObject` |
| `GET /v1/files/{id}/content` | 中身。`Range: bytes=a-b`・`a-`・`-n` (1 つ) なら `206` と `Content-Range`。終わりの先は `416` と `Content-Range: bytes */<長さ>`。2 つ以上・読めないものは全体 (`200`) |
| `DELETE /v1/files/{id}` | `{"id", "object": "file", "deleted": true}` |

| コード | 状態 | いつ |
| --- | --- | --- |
| `file_not_found` | 404 | 無い・期限切れ・別の持ち主のもの (どれも同じ答え) |
| `files_not_allowed` | 403 | `files_bytes` が 0 |
| `files_full` | 507 | 持ち主の量・トークンの量・トークンの数・置き場全体 |
| `file_too_large` | 413 | `[files] max_file_mb` を超えた |
| `uploads_busy` | 429 (`Retry-After: 5`) | `uploads_per_token`・`spool_mb`・トークンの送られている途中の量 (`files_bytes`) |
| `upload_idle` | 408 | `[files] upload_idle_seconds` の間なにも来ない |
| `invalid_end_user` | 400 | `X-AI-End-User` が名前でない |
| `invalid_multipart`・`file_twice`・`file_missing`・`too_many_parts` | 400 | multipart の形 (見出しを探す間に読み手が 1 MiB を超えて持つ、も) |
| `range_not_satisfiable` | 416 | 終わりの先の範囲 |

ターン: `input.files` (32 まで、`chat:<id>` でもよい) はターンの持ち主のもの。ほかは何も始める前に `404 file_not_found` (AI-Router にも聞かない)。前は `501 not_yet`。

## 置き場の形と設定

```toml
[files]                        # どれも任意。下は既定
dir = "/var/lib/ai-chat/files" # 既定は [server] data_dir の files
total_mb = 10240               # 置き場全体: 超えると置こうとした持ち主自身の古いファイルから消す
max_file_mb = 512              # 1 つのファイル
files_per_token = 10000        # 1 つのトークンのファイルの数 (利用者全部で)
uploads_per_token = 4          # 1 つのトークンが同時に送れる数
# spool_mb = 2048              # 送られている途中のもの全部 (既定は max_file_mb の 4 つ分)
upload_idle_seconds = 60       # なにも来ないアップロードを終えるまで
sweep_seconds = 60             # 期限の切れたものを消す間隔
```

方針の欄: `files_bytes` (トークンの利用者全部で)・`files_bytes_per_user` (名指した 1 人の利用者。既定は `files_bytes`、それ以下でなければ断る)・`files_ttl_seconds`。

- 行は `chat.db` の `files` (`id`・`owner` (持ち主)・`token`・`blob`・`sha256`・`bytes`・`name`・`mime`・`kind`・`origin`・`created_at`・`expires_at`)。中身の写しは `blobs` (`blob`・`owner`・`token`・`bytes`・`refs` (持っている行の数))、置き場全体の量は 1 行の `files_held` (`bytes`)。行を足す・消すトランザクションの中で `refs` と合計を足し引きし、`refs` が 0 になった写しは、コミットの後にファイルを消す。起動のときに `files` から数え直す。スキーマが変わったので、前の `chat.db` は開かない (`SchemaMismatch`。作り直す)。
- `[files] dir` には印のファイル `.ai-chat-files` (0600) を置く。中身があって印の無いディレクトリは、mode も中身も変えずに起動を断る (`$HOME` などを書き間違えたとき、その下の `tmp/`・`blobs/` を消さないため)。空か無いディレクトリは、置き場にして印を置く。
- 中身は `<dir>/blobs/<blob の先頭 2 文字>/<blob>`。`blob` は `SHA-256("ai-chat file\0" + 持ち主 + "\0" + 中身の SHA-256)`。一時のものは `<dir>/tmp/<乱数>`。ディレクトリは 0700、ファイルは 0600 (`db::make_private_dir`・`hold_private`。ほかの利用者の持ち物なら起動を断る)。
- `dir` がデータの置き場の外なら、変換の子と MCP の子から隠す場所に足す (`server::prepare_converters`)。
- 掃除は `sweep_seconds` ごと (`server::sweep_files`)。読むときはいつも期限の来ていないものだけを聞くので、掃除の前でも期限切れは誰も読めない。

## 判断

- **持ち主 (a)。** `files::Holder::of(トークン, 利用者)` の 1 か所で作る。キーは C1 の `tokens::holder_of` (トークンの id と利用者を `/` でつないだもの)。ファイルの道の利用者は見出し `X-AI-End-User` で、名前を UTF-8 で percent-encode する (`encodeURIComponent`): チャットの利用者の名前はどの文字でもよく (`tokens::end_user_name`)、見出しは ASCII だけなので。`%` の無い ASCII の名前はそのまま。`%` の後が 16 進 2 桁でない・UTF-8 でない・名前の決まりに合わない、は `400 invalid_end_user`。CORS で許す見出しには足していない (画面から直に呼ぶのは短いトークンで、利用者はトークンが決める)。
- **別の持ち主のファイル (a)。** 見る・読む・消す・一覧のどれも、`id` と `owner` を同じ 1 つの問い合わせで探す (`get_now`・`delete`)。別の持ち主のものと無い id は、同じ問い合わせ・同じ答え (`404 file_not_found`) で、時間でも分けられない。
- **ターンの `input.files` に、アプリ自身のファイルへ落ちる道を持たない。** AI-Router のターンは、利用者のファイルに無ければトークン自身のファイルを探した。アプリが利用者に渡すファイルは、利用者のファイルとして置く (SDK の `ChatBackend.uploadFile`・`context.files.upload`)。1 人の利用者のターンが、アプリが別の利用者のために置いたファイルを id で読める道を作らないため。
- **利用者ごとの上限 (§4 の「トークン (と利用者) ごと」)。** `files_bytes` は、トークンの利用者全部を合わせた量 (`token_room`)。利用者を名指し替えても量は増えない (`run_code` の `concurrent_per_token` と同じ考え)。名指した 1 人の利用者 (`room`) は方針の `files_bytes_per_user` まで (既定は `files_bytes`、それより大きい方針は断る。レビューの 7: アプリのトークンと `end_user` の道は C5 の後も短いトークンの絞りが効かないので、欄にした)。C5 の短いトークンは、`narrow.files_bytes` でさらに狭める。
- **同じ中身 (f)。** 1 人の持ち主の同じ中身は 1 つだけ置き、量も 1 回だけ数える (同じファイルを 2 回上げる・道具が添付と同じものを作る)。行は上げるごとに別 (名前と id が別)。持ち主が違えば別に置く。AI-Router は持ち主の間で写しを分け、置き場全体の量に 1 回だけ数えるので、置き場が満ちかけているときに「同じ中身なら通る」ことから、ほかの持ち主が同じ中身を持っているかを当てられる。チャットは分けないので、量・上限・時間のどれからも分からない。`sha256` (中身のハッシュ) は答えに出すが、それは持ち主が自分で送った中身のもの。
- **容量の検査と書き込み (C1 の指摘)。** 持ち主とトークンの量 (`blobs` の `owner`・`token` の索引で足す)・トークンの数・置き場全体の上限 (`files_held` の 1 行) を、行を記録するのと同じ `IMMEDIATE` のトランザクションで数える。中身は先に置き場の一時の場所に書き (アップロードは送られるそばから、道具はバイトのまま)、そのトランザクションの中で名前を替えて取り込む。断るときは一時のファイルを消すので、何も取らない。同時に書いても超えない (試験: 量 100 に 30 バイトを 16 本同時に書いて 3 本だけ)。「予約してから書く」は、予約の行を置く形でなく、この「書いてから、数えると取り込みを 1 つのトランザクションで」にした: 予約の行は、書き込みが失敗したときに戻し忘れる道を作るため。一時の場所の大きさは、アップロードは `uploads_per_token`・`spool_mb`、道具は持ち主の量と 1 つのファイルの上限で抑える。
- **消える行の中身はコミットの後。** 期限切れ・書き直し・置き場全体の上限で消える行の中身は、トランザクションをコミットしてから、どの行も持っていないものだけを消す (`let_go`)。断って巻き戻すトランザクションは、行も中身もそのまま。AI-Router の `commit_in` は、置き場全体の上限で行を消すとき中身をトランザクションの中で消し、最後に `Full` で断ると行だけが戻る (中身の無い行が残る)。範囲外なので直していない (下の「気づいたこと」)。
- **大きさ (c)。** アップロードは、送られた長さ (`Content-Length`・multipart) を信じず、来たバイトを数え、1 つのファイルの上限か持ち主の量を超えたバイトで切る (`Spool::write`)。道の本体の上限 (`DefaultBodyLimit`) は 1 つのファイルの上限と 1 MiB。数 (`files_per_token`) は、同じ中身を量に数えないので、行が積み上がらないための上限。
- **multipart の読み手 (レビューの 1)。** axum 0.7.9 の `Multipart` は multer を制約なしで使い、multer は届いている本文を全部バッファに取り込んでから、パートの見出しの終わりや境界を探す。見出しの終わらない本文は、道の本体の上限 (既定 513 MiB) までメモリに積まれた。そこで本文を包み (`file_api::Gauged`)、読み手に 64 KiB ずつ渡し、「渡した量 − アップロードがパートから読んだ量」が 1 MiB を超えたら: パートを読んでいる間は、アップロードが読むまで次を渡さない (読み手の `Waker` を、読んだときに起こす)。見出しを探している間は、一度だけ持っているものを見させ (読み手は取り込めるだけ取り込んでから探すので)、もう一度求められたら誤り (`400 invalid_multipart`) にする。`file` 以外のパートも読んで捨て、読んだ量に数える。トークンの席 (`Files::begin`) は multipart を読む前に取る。
- **送られている途中の置き場 (レビューの 5)。** 1 つのトークンの送られている途中のものは、合わせてそのトークンの `files_bytes` まで (`Hold::grow`)。全体の `spool_mb` は別に見る。`upload_idle_seconds` (既定 60) の間なにも来ないアップロード (見出しを待つ・次のパートを待つ・パートの続きを待つ) は `408 upload_idle` で終え、席と量を返す。
- **パスと名前 (b)。** 中身は持ち主と中身のハッシュの名前で置き、名前を道にしない。名前は表示のためだけで、最後の部分・制御文字と文字の向きを変える印 (U+202E ほか) を除く・200 文字まで・空や `.`・`..` は `file` (`clean_name`)。道具が付ける id は英数字と `-`・`_` の 64 文字まで。
- **返し方 (d)。** いつもダウンロード (`attachment`。ASCII の `filename` と UTF-8 の `filename*`)、`X-Content-Type-Options: nosniff`、`Content-Security-Policy: sandbox` (AI-Router と同じ)。アップロードの型は中身で決め、名前の拡張子は文字のときにどの文字かを決めるだけ。HTML と SVG のアップロードは `text/plain`。道具が付けた型 (`run_code` の SVG・`create_simulation` の HTML) は、1 つの型の形に限って (`clean_mime`) そのまま返す。開いても sandbox で何も動かない。
- **期限と掃除 (e)。** 読むときは期限の来ていないものだけ。掃除は `sweep_seconds` ごとと、書くときに先に。途中で止まった場合は、起動のときに一時のファイル・行の無い中身・中身の無い行を消す (`Files::open`、`reconcile`)。
- **id (g)。** `file_` と 128 ビットの乱数 (`OsRng`)。主キーで重ならない。道具の id (UUID v4 など) は、このターンが作ったものか誰も持っていないものだけ書ける (`TurnFiles::writable`・`Files::is_free`)。誰も持っていないかは内部でだけ聞き、API には出さない。
- **ログ (h)。** ファイルの名前・中身・利用者の名前をログに出さない。出すのは誤りのコード (`a tool's file was not kept`、`code`) と数 (掃除・起動の食い違い)。
- **モデルに渡す名前。** ユーザーのメッセージの添付の行とアプリのツールが渡したファイルの行は、名前を JSON の文字列 (引用符つき) で書く (`1. "表.csv" (text/csv, 12 bytes) chat:<id>`)。名前の中の指示と区別しやすくするため。
- **名前の文字。** 制御文字と向きを変える印に加え、行と段落の区切り (U+2028・U+2029) も除く。
- **道具のファイルはバイトが来たときに置く。** AI-Router はターンの終わりにまとめて置いた (`settle`)。チャットでは、同じターンの後の道具も、ターンが止まった後も、アプリも、すぐに id で読める。`append` (名前・型・種類) と `write_bytes` はどちらが先でもよい (`run_code`・`create_simulation` は名前が先、検索のサムネイル・MCP の道具はバイトが先)。名前が後なら、行の名前と型を書き直す (`Files::describe`)。
- **画像 (`NoPictures` の扱い)。** `input.files` の画像は、モデルが画像を読めて (`turn_takes_images`)、`[harness] direct_image_input` が真で、`direct_image_max_bytes` 以下なら、画像を作り直す子 (`ImageCopies::copy_bytes`) の写しだけをユーザーのメッセージに付ける (8 枚まで)。送られたバイトのままは見せない (SC-25)。この子はインストーラが入れるまで無い (I1) ので、今のサーバーは `NoPictures` で、モデルには「直接は見せていない。道具に `chat:<id>` を渡して」と伝える。子は `Turns::new` が受ける (`Turns::pictures`) ので、I1 は `NoPictures` を替えるだけ。写しはそのターンのメッセージだけに付け、`transcript_append` には入れない (アプリが保存する会話に base64 を積まない)。ハーネスの `TurnInput` に `user_images` を足した。
- **C3 が使う内部の口。** `files::Files` の `put(holder, id, bytes, name, mime, kind)` (バイトのまま)・`adopt(holder, id, path, name, mime, kind)` (`temp_path()` に流し込んだファイル。AI-Router から取ってきた結果)・`read(owner, id, max) -> (FileRecord, Vec<u8>)`・`get`・`get_now`・`path_of`・`describe`・`is_free`。持ち主は `TurnFiles::holder()`。道具がターンの会話のファイルとして書くときは、今どおり `ChatFiles` (`append`・`write_bytes`) でよい。

## G11: アプリのツールが会話にファイルを渡す口

- **取り決め (host-contract)。** `HostToolOutcome::Done` に `files: Vec<String>` (チャットのファイルの id、`chat:<id>` でもよい。空なら JSON に出ない)。TypeScript は `files?: Array<string>` (`hostTools.generated.ts`)。
- **ループ (harness)。** `done()` が id を結果に載せ (`ToolResult::given_files`、送らない欄)、`hand_over_files` が会話のものにする: 1 つずつ `ChatFiles::find` (ターンの持ち主のものだけを見つける) で探し、中身があり、検索のサムネイルでないものだけ (同じ id は 1 回、32 まで)。モデルには結果の言葉の後に `1. "名前" (型, 大きさ bytes) chat:<id>` の行と、渡さなかった数。画面には結果の `generated` (MCP の道具や生成が会話に置いたファイルと同じ欄)。アプリが `data` に自分の欄を持っていれば、そこに `generated` を足す (`presented_files` もそのまま。`presented_files()` は欄の中のものも読むようにした)。`hand_over_files` を呼ぶのは、1 つの呼び出し (`AgentLoop::run_host_call`)・並べて走らせる読み取り (`ReadRun::dispatch`、レビューの 3)・サーバー自身の道具 (`ChatOwn::run_named`)。
- **承認したカードの `Execute`。** `execute_host_operation` は `with_handed_files` で、渡したファイルをモデルが読む言葉 (本文、アプリが自分の欄を返したときは `data.handed_files`) にだけ足す。画面の `generated` には出ない (続きのターンの `operation_done` は状態だけで、カードの結果の欄を画面に運ぶ道が無い。足すなら `operation_done` に欄を足し、chat-ui が読む。小さくないので、この段ではしなかった)。
- **「読んだ」と数える (レビューの 4)。** ファイルを 1 件でも渡した結果 (`ToolResult::brings_files`) は、道具が `reads` でなくても `has_read` を立てる。ファイルの名前・型・大きさ (名前は第三者が付けたものでありうる) がモデルに入るので、続く `web_search`・`http_request` (SC-51)・`after_read` の確認が効くように。承認したカードの続きのターンは、前から `followup.reads` で読んだと数えている。
- **アクセス権。** 利用者がそのファイルを持ってよいか (アプリの置き場のどのファイルを会話に出すか) はアプリが確かめる。チャットサーバーが確かめるのは、そのファイルがターンの持ち主 (トークンと利用者) のものであることだけ。
- **TypeScript の SDK (`chat/apps/chat-sdk-ts`)。**
  - `HostToolContext.files: HostToolFiles` — `upload(data: FileData, options: { filename: string; contentType?: string; signal?: AbortSignal }): Promise<FileObject>`。ターンの利用者のファイルとして置く (`ChatBackend` は、利用者の短いトークンか、アプリのトークンと `endUser` で)。
  - `HostToolResult` (オブジェクトの形) に `files?: ReadonlyArray<string | Pick<FileObject, 'id'>>`。線の上では id の一覧。
  - `filesOf(client: AiRouterClient, endUser?: string): HostToolFiles` — `ChatBackend` を使わずに `HostTools.answer` を呼ぶアプリのため。
  - `AiRouterClient` のファイルの道に `endUser` (`FileOwner`、見出し `x-ai-end-user` を `encodeURIComponent`)、`fileContent` に `range`。`END_USER_HEADER` を出した。
  - `ChatBackend.uploadFile(owner, data, options)` (`ScreenTurnRequest.files` に書く id)・`ChatBackend.fileContent(owner, id, { range })` (アプリが画面の `attachmentUrl` に返す道のため。答えをそのまま渡す)。
  - `onFiles(files, { owner, sessionId, notKept })` — `files` の出来事の `not_kept` を捨てていた (C1 の指摘) のを直した。`files` か `notKept` のどちらかがあれば呼ぶ。
  - 試験の模擬 (`testing/fakeRouter.ts`) に、置いたファイルの持ち主 (`endUser`) と `GET /v1/files/{id}/content` (持ち主でなければ `file_not_found`)。
- **chat-ui。** 変えたのは試験だけ。chat-ui は道具の結果の `generated` を、どの道具でも会話のファイルとして描く (`ToolTraceView` の `renderGeneratedFiles`。中身はアプリの `transport.attachmentUrl(id)`)。アプリは、その道で `ChatBackend.fileContent` を返す。`ChatHost` (G9 の範囲) には触れていない。
- **Python の SDK** の同じ補助は G7。

## レビューで直したこと

| 指摘 | 直したこと | 試験 |
| --- | --- | --- |
| 1 (multipart の見出しが本文の上限までメモリに積まれる) | 上の「multipart の読み手」。席を先に取る | `a_head_that_never_ends_is_not_held` (32 MiB の終わらない見出しで、サーバーが取ったのは 3 MiB 未満・3 MiB の `file` でないパートは読んで捨てて通る)・`an_upload_holds_its_place_from_the_start_and_not_for_ever` (まだ何も送っていないアップロードが席を持つ・1 秒で `408 upload_idle`・席が返る)。release の実行ファイルで、見出しの終わらない 200 MiB の本文の前後で RSS を測った (下の「確かめたこと」) |
| 2 (M5 が生き残る) | 試験を足した | `a_users_turn_is_not_given_the_apps_own_files` (アプリ自身のファイルを利用者のターンに書くと 404、AI-Router に聞かない。アプリ自身のターンには渡る)。M5 (`run.rs` に AI-Router と同じフォールバックを戻す) で落ちることを確かめた |
| 3 (`ReadRun::dispatch` で渡したファイルが消える) | `hand_over_files` を呼ぶ | ハーネスの `a_read_run_together_hands_its_files_over` |
| 4 (渡したファイルを「読んだ」と数えない) | `brings_files` | ハーネスの `a_result_that_hands_files_is_read` (渡さない・持ち主のものでないだけは読まない、渡せば読む) |
| 5 (spool をトークン 1 つが全部取れ、時間の上限が無い) | 上の「送られている途中の置き場」。`upload_idle_seconds` | `one_tokens_uploads_hold_no_more_than_its_room`・上の 1 の 2 つ目。`Hold::grow` のトークンの検査を外すと落ちることを確かめた |
| 6 (`held_bytes` を書くたびに全部の行から数える) | `blobs` と `files_held` (上の「置き場の形」) | `what_the_copies_hold_is_kept_with_them` (置く・同じ中身・書き直し・削除・置き場全体の上限の追い出しと断り・期限切れ・起動の数え直しの後で、合計と `refs` が行から数え直したものと同じ)。合計の行を足さないと落ちることを確かめた |
| 7 (利用者ごとの上限) | `files_bytes_per_user` (方針の検査・`Holder::of`・CLI の `token create` と `token list` の `FILES (ALL/USER)`・README) | `an_end_users_room_is_the_policys_for_one_user`・`an_end_user_keeps_no_more_than_their_room`・HTTP の `an_end_user_keeps_no_more_than_the_room_for_one`・方針と CLI の試験 |
| 8 (文書) | 上の「承認したカードの `Execute`」。方針の C3・C5・P2・I1・V1 の行に C4 の注記。C4・G11 の行に ✅ | |
| 9 (a) U+2028・U+2029 | `clean_name` で除く | `a_name_is_a_name_and_never_a_path` |
| 9 (b) `files_ttl_seconds as i64` | `i64::try_from(..).unwrap_or(i64::MAX)` | `an_end_users_room_is_the_policys_for_one_user` |
| 9 (c) `[files] dir` に既存のディレクトリ | 印のファイル (上の「置き場の形」) | `a_directory_that_is_not_a_store_is_not_touched` |
| 9 (d) `has_more` | 1 件多く読んで決める | `what_ran_out_is_read_by_nobody_and_swept`・HTTP |
| 9 (e) モデルに渡す名前 | JSON の文字列 | 既存の試験を合わせた |
| 10 (記録) | `NoPictures` (I1)・`X-AI-End-User` の綴りの 2 種 (P2、README)・AI-Router の `/v1/files` の `has_more` (V1 の行) | |

## 番人

- `server/src/guards.rs` の番人 (AI-Router でない・環境変数を読まない・アプリの名前を言わない・`println!` は CLI だけ・試験の項目だけを飛ばす) はそのまま通る。新しい `files.rs`・`file_api.rs`・`files/sniff.rs` も読む。
- ハーネスの番人 (`chat/` が `apps/` から読むもの・順番待ちの部品を名指さない・`ToolPolicy` を自分の契約から読む・アプリのことを言わない) もそのまま通る。依存は足していない (`axum` の `multipart` は lock に前からある)。

## 試験の件数

| クレート・パッケージ | 前 (C2b と L2a の後) | 後 |
| --- | --- | --- |
| `ai-chat-server` | 100 | 134 (レビューの前は 125) |
| `ai-harness` | 207 (と ignore 2) | 210 (と ignore 2。レビューの前は 208) |
| `ai-host-contract` (`--all-features`) | 15 | 15 |
| SDK (vitest) | 71 | 74 |
| chat-ui (vitest) | 316 | 317 |

- サーバーに足した 25:
  - `files/sniff.rs` 4 (画像・音・動画と PDF・文字は中身で、名前は文字のどれかだけ (HTML と SVG は `text/plain`、名前で zip を表にしない)・道具の型を 1 つの型に・種類の綴り)。
  - `files/tests.rs` 9 (1 人の持ち主の同じ中身は 1 つ・別の持ち主のものは別に置き、見る・読む・消す・一覧のどれでも見えない・利用者を名指し替えても量は増えない、と数の上限・アップロードは上限を超えたバイトで切る、と同時の数・置き場全体の上限は持ち主自身の古いものだけを消し、断ると何も消さない・期限切れは誰も読めず掃除で消える・道具の id (書き直し・別の持ち主の id・id でないもの・名前と型の書き直し)・起動のときに一時のファイル・行の無い中身・中身の無い行を消し権限を合わせる・名前は道にならない)。
  - `file_api/tests.rs` 6 (置く・言う・一覧・読む・消す と返し方の見出し・ページと画像の名前で中身は変わらない・持ち主 (percent-encode の名前・別の利用者・アプリ自身・別のトークン・無い id が同じ答え・読めない名前は 400)・Range・断るもの (2 つのファイル・無い・multipart でない・量・1 つの上限・量の無いトークン、一時の置き場に何も残らない)・トークンが要る)。
  - `turns/ports.rs`: 消した 2 (ターンの間だけの置き場の 2 つ)、足した 4 (道具のファイルは持ち主のもので、バイトが来たときから置き場に・バイトと名前はどちらが先でもよく、バイトの来なかったものと検索のサムネイル・作っていないファイルに書かない (持ち主のほかのファイルも、別の持ち主の id も)・同時に書いても量を超えない (100 に 30 を 16 本で 3 本))。
  - `turns/tests.rs` 4 (`input.files` は利用者のもの (別の利用者・アプリ自身のターンは何も聞かずに 404)・道具のファイルはターンの後も利用者が期限まで読める (ほかは読めない)・量の無いトークンの道具は `not_kept`・アプリのツールが渡すファイル (G11: 利用者のものだけ・数をモデルに・`generated`)・画像は写しだけ (写しを作る子があれば付け、無ければ見せずに伝える。送られたバイトは付けない。`transcript_append` には無い))。前からの `what_is_refused_is_refused_by_code` の `input.files` は `501 not_yet` から `404 file_not_found` に。`api.rs` の `the_places_of_the_later_steps_say_not_yet` からファイルの道を外した。
- ハーネスに 1 (`host_tools.rs` の `the_files_an_apps_tool_hands_are_the_users_own`: 渡すもの・渡さないもの・32 まで・承認したカードの答えの言葉と欄)。`a_host_call_and_its_outcome_are_the_wire` に `files` の JSON を足した。
- SDK に 3 (`hostTools.test.ts`: 道具が `context.files.upload` で置いたものと id を `files` で渡す、空なら欄が無い・`client.test.ts`: `x-ai-end-user` の percent-encode・`range`・持ち主の違う中身は `file_not_found`・`chat.test.ts`: 道具が利用者の短いトークンで、またはアプリのトークンと利用者の名で置き、結果の `files`・`onFiles` の `notKept`・`ChatBackend.fileContent` と `uploadFile`)。
- chat-ui に 1 (`genericCard.test.tsx`: アプリのツールの結果の `generated` が、アプリの `attachmentUrl` の画像とファイルとして描かれる)。
- レビューの後に足したもの: サーバー 9 (`files/tests.rs` 5: トークンの送られている途中の量・写しの合計と `refs`・印の無いディレクトリ・利用者ごとの量と期限の数・利用者の量で断る。`file_api/tests.rs` 3: 終わらない見出し・先に取る席と止まったアップロード・HTTP の利用者の量。`turns/tests.rs` 1: 利用者のターンにアプリ自身のファイルを渡さない)、ハーネス 2 (`ReadRun` で渡す・渡した結果は読んだ)。既存の試験を、`begin` と `receive`・`list` の `has_more`・方針と CLI の `files_bytes_per_user`・名前の引用符に合わせた。

## 確かめたこと

重いコマンドは、どれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0` で包んだ。作業ツリーで流した (L2a は 6ce8063 で入り、`the_readers_of_the_stream_agree` は ignore)。

- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features --no-fail-fast` を 3 回: server 134・harness 210 (ignore 2)・host-contract 15、失敗 0、揺れなし。
- ミューテーション (確かめて戻した): M5 (`run.rs` の `input.files` に、アプリ自身のファイルへ落ちる道を戻す) で `a_users_turn_is_not_given_the_apps_own_files` が、`Hold::grow` のトークンの量の検査を外すと `one_tokens_uploads_hold_no_more_than_its_room` が、写しを足すときに合計の行を足さないと `what_the_copies_hold_is_kept_with_them` が落ちる。
- `cargo clippy --workspace --all-targets --no-deps --locked --all-features -- -D warnings`: 警告 0。`Cargo.lock` は変わらない (`axum` の `multipart` は前から lock にある)。
- 型: `AI_ROUTER_WRITE_GENERATED=1 cargo test --locked --all-features -p ai-host-contract -p ai-chat-server -- the_frontend` で作り直した。差分は `hostTools.generated.ts` の `Done` の `files?: Array<string>` と、`turn.generated.ts` の `FileObject` の注釈と `kind` (`"image" | "audio" | "video" | "text" | "document"`)。
- `cargo build -p ai-chat-server --release --locked` の実行ファイルを、手元の模擬の AI-Router (Python の stdlib。capabilities と `/v1/messages`) につないで確かめた (`[files] sweep_seconds = 1`、トークンの `files_ttl_seconds` 4):
  - 利用者 `さくら` (`X-AI-End-User: %E3%81%95%E3%81%8F%E3%82%89`) で `表.csv` を、部分の型を `image/png` と偽って上げた: `kind: text`・`mime_type: text/csv`・`filename: 表.csv`。
  - その利用者で読むと 200・同じバイト・`content-type: text/csv`・`nosniff`・`sandbox`・`attachment; filename="_.csv"; filename*=UTF-8''%E8%A1%A8.csv`。`Range: bytes=0-3` は `t,x\n`。
  - アプリ自身 (見出しなし)・利用者 `bob`・別のトークンは、どれも `404 file_not_found`。`bob` のターンの `input.files` にその id を書くと、流れを開く前に `404 file_not_found`。
  - `さくら` のターン (`input.files: ["chat:<id>"]`) は `turn_end` まで流れ、模擬に届いたユーザーのメッセージは `1. 表.csv (text/csv, 12 bytes) chat:<id>` を含んだ。
  - 期限の後は `404`、掃除のログ (`swept=1`) が出て、中身の置き場は空になった。置き場のディレクトリは 0700。
  - レビューの後に作り直した実行ファイルで: `token create` は「its files: 1048576 bytes in all its end users, 524288 for one of them, each kept 4 s.」、`token list` の `FILES (ALL/USER)` は `1048576/524288`。模擬に届いたユーザーのメッセージは `1. "表.csv" (text/csv, 12 bytes) chat:<id>`。`さくら` の 600 KiB は `files_full` (1 人の量 512 KiB)。置き場に `.ai-chat-files`。
  - 見出しの終わらない 200 MiB の本文 (`Content-Length` は 200 MiB、道の上限 513 MiB の内): サーバーは約 5 MiB を受けたところで `400` を返して閉じ、ピークの RSS (`VmHWM`) は 15,624 kB → 17,196 kB (直す前はレビューの実測で 201 MiB 増えた)。
- `cd chat && corepack pnpm install --frozen-lockfile`、chat-types の `tsc`、SDK の ESLint・`tsc`・vitest (74)・`build`、chat-ui の ESLint・`tsc`・vitest (317)・`build`・`build:bundle`・`check:example` (8 件、ヘッドレスの Chrome)、最小の例の ESLint・`tsc`。最小の例の `check:example` は流していない (AI-Router の凍結した `turns` につなぐもので、この段は触れていない。C2b と同じ)。
- `cd apps/backend-rs && cargo check --workspace --locked --all-targets`: 通過 (`apps/` は変えていない)。
- `python3 -P scripts/check-doc-links.py` (切れたリンク 0)・`python3 -P scripts/check-code-doc-refs.py` (通過。`git ls-files` を読むので、まだ追跡していない `files.rs`・`file_api.rs` の名指す文書 (`chat-product-split-2026-11-07.md`) は手で確かめた)・`python3 -m unittest discover -s scripts/tests` (24 件)。

## 残したこと

- **短いトークン (C5、方針の C5 の行)。** 短いトークンの利用者は、見出しによらずトークンの利用者に決める (食い違えば断る)。`narrow.files_bytes` は `Holder::room` に入れる。CORS の `EXPOSED` に `content-range` を足すか。
- **SDK の名前とつなぎ先 (P2、方針の P2 の行)。** SDK はまだ `AiRouterClient` (AI-Router を指す) の名前。新しいコード (`file_id_taken`・`invalid_end_user`・`range_not_satisfiable`・`upload_idle`) を `errors.ts` と文書に入れる。`ChatBackend.fileContent` の答えの見出しを落とさずに返す補助。AI-Router の `/v1/files` は `X-AI-End-User` を読まない (トークンだけ) ので、SDK が今の AI-Router に向いている間は、`endUser` は効かない。
- **C3 (方針の C3 の行)。** `TurnFiles` にパスで取り込む口・`temp_path()` の一時のファイルの扱い・`chat:<id>` を読むメディアの道具を読み取りに数える・文字起こしの覚え (AI-Router の memo)。
- **画像を作り直す子 (I1、方針の I1 の行)。** `Turns::new` の `pictures` を `NoPictures` から替える。誤りの文のログ・ユニットのメモリの上限。
- **承認したカードの `generated`。** 上の G11 の「承認したカードの `Execute`」。
- **`docs/ai-router.md`・`docs/AI_Chat.md`。** この束では触っていない (W7 の子が同じ時間に書いている)。チャットのファイルの節は `chat/README.md` に書いた。V2 で移す。

## 気づいたこと (範囲外)

- **AI-Router の置き場 (`router/src/files.rs` の `commit_in` と `remove_row`)。** 置き場全体の上限で持ち主の古い行を消すとき、`remove_row` が中身をトランザクションの中で消す。そのあと消せる行が尽きて `Full` で断ると、トランザクションは巻き戻って行だけが戻る (中身の無い行が残り、その id の `content` は `file_not_found` なのに、量には数え続ける。起動のときも、行の無い中身は消すが、中身の無い行は消さない)。チャットでは、中身をコミットの後に消し、起動のときに中身の無い行も消す形にした。
- **AI-Router の置き場の、持ち主の間で写しを分ける形。** 置き場全体が満ちかけているとき、同じ中身の上げ直しだけが通ることから、ほかの持ち主が同じ中身を持っているかが分かりうる (上の「同じ中身」)。
