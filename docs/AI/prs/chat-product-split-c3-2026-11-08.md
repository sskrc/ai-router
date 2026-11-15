# チャットサーバーの組み込みツール (メディア・生成・Web 検索・yt-dlp) を AI-Router の公開の API で動かす (段 C3、2026-11-08)

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §1 (「今 AI-Router にあるもの」の表のメディア・生成・Web 検索・yt-dlp の行き先、「AI-Router に残るもの」)・§2 (「メディアの道具は…HTTP API と同じ道」「`web_search` も `/v1/search`」)・§3 (提供元の表と 4 段)・§4 (チャットのファイル・仮置き) と C3 の行 (C2b・C4 の注記)。元の調査は [harness-placement-2026-11-07.md](../research/done/harness-placement-2026-11-07.md)・[web-search-for-callers-2026-11-07.md](../research/done/web-search-for-callers-2026-11-07.md)。先に済んだ段は [chat-product-split-c1-2026-11-07.md](chat-product-split-c1-2026-11-07.md)・[chat-product-split-c2a-2026-11-08.md](chat-product-split-c2a-2026-11-08.md)・[chat-product-split-c2b-2026-11-08.md](chat-product-split-c2b-2026-11-08.md) (`ToolSpec::refusal`・`Reachability::router_service`・`router_offers`)・[chat-product-split-c4-2026-11-08.md](chat-product-split-c4-2026-11-08.md) (`Files` の内部の口)・[ai-router-web-search-w1-2026-11-07.md](ai-router-web-search-w1-2026-11-07.md) (`/v1/search`)。写した元は AI-Router の `apps/backend-rs/router/src/turns/media.rs`・`ytdlp.rs` と、その試験 (`turns/tests.rs` のメディアと yt-dlp の分)。読むだけで、`apps/` は変えていない。

★ の段。読むだけの子のレビュー (13 の変異試験・実物の ffmpeg 8.0.1 でチャットと同じ引数の形を確かめ、concat・HLS・lavfi・`movie=`・subfile・DASH の入力が全部断られる・試験 3 回揺れなし) の指摘を直してからコミットした (下の「レビューで直したこと」)。

## 道具の一覧

C2a の時点で、チャットサーバーの自分の道具 (`ChatOwn::tools`) は無かった。ハーネスにあったのは `web_search`・`http_request`・`create_simulation` (と `run_code` ほか) で、メディアと生成と yt-dlp は AI-Router の `turns/media.rs`・`ytdlp.rs` だけにあった。チャットサーバーの `server/src/turns/media.rs`・`ytdlp.rs` に写した。

| 道具 | 提供元 | どこから | 呼ぶもの | 種類 (`ToolClass`) |
| --- | --- | --- | --- | --- |
| `media_transcript` | `builtin:media` | AI-Router の `media.rs` | `POST /v1/files` (仮置きへ) → `POST /v1/audio/transcriptions` (`file_id`) → `DELETE /v1/files/{id}` | Read |
| `view_image` | `builtin:media` | 同上 | 画像を作り直す子 (`Turns::pictures`) | Read |
| `video_frames` | `builtin:media` | 同上 | この機械の ffmpeg | Read |
| `ffmpeg_convert` | `builtin:media` | 同上 | この機械の ffmpeg | Bookkeeping (`job: conversion`) |
| `image_upscale` | `builtin:media` | 同上 | `/v1/files` → `POST /v1/jobs` (`upscale`) → `GET /v1/jobs/{id}` → `GET /v1/files/{out}/content` → `DELETE /v1/jobs/{id}` | Bookkeeping (`upscale`) |
| `separate_audio` | `builtin:media` | 同上 | 同上 (`separation`) | Bookkeeping (`separation`) |
| `generate_image` | `builtin:generate` | 同上 | `POST /v1/images/generations` (画像は答えの中の base64) | Bookkeeping (`generation`) |
| `generate_music` | `builtin:generate` | 同上 (エンジンを名指すのは新しい) | `/v1/jobs` (`music`、`engine: music-gen`) | Bookkeeping (`generation`) |
| `generate_music_turbo` | `builtin:generate` | 新しい (§3 の表。RAG-System のときの道具) | `/v1/jobs` (`music`、`engine: yue2-turbo`、`candidates`・`seed`) | Bookkeeping (`generation`) |
| `cover_music` | `builtin:generate` | AI-Router の `media.rs` (提供元は §3 の表に合わせた。AI-Router では `builtin:media`) | `/v1/files` → `/v1/jobs` (`cover`、`engine: yue2-turbo`) | Bookkeeping (`generation`) |
| `yt_dlp_info`・`yt_dlp_search` | `builtin:web` | AI-Router の `ytdlp.rs` | この機械の yt-dlp | Outbound (`yt_dlp`) |
| `yt_dlp_download` | `builtin:web` | 同上 | 同上 | Outbound (`yt_dlp`) |
| `yt_dlp_download_search` | `builtin:web` | 新しい (§3 の表) | 同上 (`ytsearch1:<語>` などをダウンロード) | Outbound (`yt_dlp`) |
| `web_search` | `builtin:web` | ハーネス (`harness/src/searxng.rs`) のまま | `[harness] searxng_url` があれば直に SearXNG、無ければ `POST /v1/search` | WebSearch |
| `http_request` | `builtin:web` | ハーネスのまま (変えていない) | egress proxy | HttpRequest |
| `create_simulation` | `builtin:generate` | ハーネスのまま (変えていない) | — | Bookkeeping |

- 種類は AI-Router の `media.rs` に倣った。読む道具 (結果に会話のファイルの中身が入る) は Read で、`confirm_reads` の行では読み取りのカードになる (SR-25)。作る道具はカードにしない (AI-Router と同じ: トークンの方針・同時数・量で縛る)。yt-dlp だけは、外へモデルの URL か語を送るので、AI-Router と同じカード (調べる・検索するは何かを読んだ後、ダウンロードはいつも) にし、種類を Outbound にした (AI-Router は Read だったので、`confirm_reads` の行では「ファイルを読んだ結果を渡す前に確かめる」読み取りのカードにもなっていた。yt-dlp の結果は利用者のファイルでない)。
- 生成した型 `chatTools.generated.ts` は、サーバー自身の道具の表 (`media::table`) とハーネスの表から作るようにした (前はサーバーの道具の 13 行を試験に手で書いていた)。差分: `view_image` が増えた・作る道具の `class` が `outbound` から `bookkeeping` に (カードにならないので。画面では終わった行の印が変わるだけで、走っている間の `job` の表示は同じ)・並びが表の順。chat-ui の言葉に `view_image` (ja「画像を見る」・en「View an image」) を足した (`traceTimeline.test.ts` が全部の道具の名前を見る)。

## `ai-router-client` に足した口

無い。要る口は全部あった: `upload_file_body` (ディスクから流して上げる)・`transcribe` (`Upload::Stored`)・`generate_images`・`create_job`・`job`・`delete_job`・`file_content_response` (出力を流して取る)・`delete_file`・`search`・`capabilities` (`engine_answers` も)。`apps/` は何も変えていない。

## 道具の出し方 (§3 の 4 段)

| 段 | 何で決めるか |
| --- | --- |
| 1. 機械 | 行の `Switch`: AI-Router のサービスを呼ぶ道具は `router_offers(ServiceKind)` (`whisper`・`upscale`・`separation`・`image-gen`・`music`)。ほかは常に。加えて `media::Needs` と持ち主の量 (`ChatMedia::has`): 曲のエンジン (`capabilities.engine_answers("music-gen" / "yue2-turbo")`)・AI-Router の仮置きの量 (結び付けたトークンの `files_bytes` が 0 でない。入力か出力が仮置きを通る道具)・`[turns] yt_dlp`・ffmpeg と yt-dlp を封じ込めて動かせること (`Turns::confines_children`: サーバーが root)・画像を作り直す子 (`Turns::sees_pictures`)・作る道具は持ち主の量 (`room_for_one` が 0 でない)。`web_search` の `Switch` は「運用者のスイッチ `[harness] web_search` が入っていて、`searxng_url` があるか `router_offers(Search)`」 |
| 2〜4 | ターンの `ToolPolicy` (トークンの `tools`・短いトークン・`builtin`)。`ToolSpec::refusal(offer, true)` |

- **AI-Router が言うこと。** ターンの初めに、結び付けた AI-Router のトークンで `GET /v1/capabilities` を 1 回読む (`upstream::router_for`)。読むのは、そのターンが AI-Router を使いうるとき (`run::uses_router`: トークンの接続に AI-Router のものがある・ターンの方針が AI-Router のサービスを呼ぶ道具を出しうる (`media::asks_router`)・Web 検索が AI-Router を通る) だけ。外部 API のターンで AI-Router の道具を 1 つも出せないトークンは読まない (AI-Router が黙っていても待たない)。読めなければ AI-Router の道具を出さずに進む (AI-Router の行で動くターンは前と同じコードで断る)。`ChatReach::router_service(kind)` は `Capabilities::answers(kind)` (トークンが使えて、上か、まだ聞いていない: AI-Router 自身の読み方 `Availability::answers`。巡回の 15 秒の間に道具が消えないため)。トークンに無い・`unavailable`・`down` は出さない。
- **出すときと呼ぶとき。** `ChatMedia::refusal` (`ToolSpec::refusal` と `has`) を、`HostTools::tools` (出す組) と `call` (呼び出し。クリックしたカードを動かすときも) の両方で通す。`ChatOwn::build` は出した道具の行だけをループに渡す (プロンプトの「確認待ちになる道具」の一覧に、出していない yt-dlp が並ばないため)。要求の `builtin` が名指せる名前は、出すかによらず全部の道具 (`ChatOwn::specs`)。
- **アプリのツールの名前。** アプリが、サーバー自身の道具と同じ名前のツールを渡すと、出しているかどうかによらず `400 host_tool_name_taken` (ハーネスの表の名前と同じ扱い。出していないターンだけ通ると、同じ名前が 2 つの道具を指す)。

## ファイル

- **入力 (a)。** `chat:<id>` は `TurnFiles::input` (`Files::get_now(holder.key, id)`) で、ターンの持ち主のファイルだけを見つける。別のトークン・別の利用者のものは「見つかりません」で、AI-Router には何も送らない (試験)。`view_image` は `TurnFiles::read_input` (`Files::read(owner, …)`)。
- **AI-Router の仮置き (§4)。** 道具を動かす直前に、持ち主のファイルを `POST /v1/files` へディスクから流して上げ (`RouterSide::lend`。メモリに載せない)、`services::Lent` が落ちると (呼び出しが終わった・失敗した・ターンが止まった) `DELETE /v1/files/{id}`。ジョブは `services::JobLease` が落ちると `DELETE /v1/jobs/{id}` (走っていれば止め、出力ごと消す)。消し損ねたものは AI-Router のトークンの期限で消える。生成の画像は答えの中の base64 で、仮置きを使わない。
- **結果 (C4 の注記)。** `TurnFiles::scratch` が置き場の一時の場所 (`Scratch`) を渡し、道具はそこへ書く (ffmpeg の出力・AI-Router の出力を流して取る・yt-dlp の作業場所から写す)。`Scratch` は落ちると消える (失敗した道でも、止めたターンでも)。`TurnFiles::keep` が名前を替えて取り込み (`Files::adopt`、読み直さない)、`made` に記録する (ターンの `files` に出る)。上限は `room_for_one` (持ち主の量・トークンの量・1 つのファイルの上限の小さい方) で、書いている間から守り、超えたものは取り込まずに消す。生成の画像のようにバイトで持つものは `keep_bytes`。
- **読んだと数える。** 会話のファイルを入力にする作る道具 (`ffmpeg_convert`・`image_upscale`・`separate_audio`・`cover_music`) は、ハーネスの `ToolSpec` に足した欄 `reads_args` (`["target"]`) で、`tool_reads` に数える (`run_code_reads_inputs` と同じく、呼ぶ前に)。続く `web_search`・`http_request` はカードになる (SC-51)。読み取りのカード (SR-25) にはしない (モデルに渡るのは新しいファイルで、元の中身ではない)。読む道具 (Read) は前から `reads_storage` で数える。
- **画面。** 作ったファイルは、道具の結果の `generated` (G11 と同じ欄。chat-ui が描く) と、ターンの `files`。モデルには `"名前" (型, 大きさ bytes) chat:<id>` (名前は JSON の文字列、C4 と同じ)。

## Web 検索

- **道の選び方。** 運用者のスイッチ `[harness] web_search` が上で、切ればどの道も無い (`SearchConfig::enabled` はスイッチだけ、URL は `url`。`asks_searxng` は両方)。入っていれば、`[harness] searxng_url` を書いた機械は、いつもその SearXNG を直に呼ぶ (AI-Router を使わない構成、今のハーネスの `searxng.rs`)。書いていなければ、結び付けた AI-Router のトークンが `search` を使えて答えるとき、AI-Router の `POST /v1/search` (`searxng::search_way`)。ハーネスに口 `RouterSearch` を足し (`ChatContext::router_search`)、チャットサーバーの `RouterSide` が `ai-router-client` の `search` で答える (AI-Router のトークンの席とターンのクラスで)。定義は道で変わる: AI-Router を通すときは `page`・`safesearch` の欄が無い (AI-Router の検索にそれが無い)。
- **結果。** AI-Router の答えを SearXNG の形の値にして (`thumbnail_src`・`img_src` も)、前と同じ要約・画像の並び・サムネイルにする。画像の結果が 12 に満たず分類に `images` が無ければ、`images` の分類でもう一度検索する (直のときと同じ)。
- **W1 の「C3 が決めること」(`answers`・`infoboxes`・`suggestions`)。** 足さない。AI-Router を通す検索の要約には、SearXNG の答え・情報の箱・候補・訂正・答えなかったエンジンが出ない (`router_search_payload` の注釈・README)。足すには AI-Router の `router` (`/v1/search` の応答) と `ai-router-client` を変える (W の段) ことになり、C3 の範囲を超える。要約の答えの行 (「Answer:」) が要るかは、ai-chat の使い手の声を聞いて決めればよく、無くても結果の並びで答えられる。必要なら方針の web-search に W の行として足す (親が決める)。
- **サムネイル (b)。** AI-Router は結果の URL に取りに行かない (W1)。サムネイルはチャットサーバーが egress proxy (公開アドレスの 80/443 だけ) で取る (`attach_thumbnails`、前のまま)。試験で、AI-Router が答えたループバックのサムネイルが取りに行かれないことを見た。
- **`thumbnail_src` (W1 の気づき)。** ハーネスの `parse_result`・`parse_image_result` が `thumbnail_src` を読んでおらず、画像の結果のサムネイルの代わりに元の画像 (大きい) を取りに行っていた。先に読むよう直した。W1 の `a_searxng_answer_is_read_and_tidied` をハーネスにも置いた (2 つの写しの同じ試験)。
- **誤りの文 (g)。** AI-Router の答えは `web search failed: AI-Router answered <code>` だけ。直の SearXNG の `reqwest` の誤りの文から URL を外した (`without_url`。運用者の SearXNG の URL に認証の情報や秘密のパスが入りうる、SE-76 と同じ)。

## yt-dlp の封じ込め (f)

AI-Router の `ytdlp.rs` のまま写した:

- 変換の子として動く (`Converter::with_network`): 変換の利用者 (uid の束)・空の環境・自分の作業場所。外へは egress proxy (公開アドレスの 80/443) だけ (`--proxy`)。利用者 `rag-yt-dlp` (`ai-mcp` でもない) は使わない (G5 の注記)。
- URL は先に `parse_http_url` と `refuse_non_public_url` (スキーム・認証の情報・ポート・プライベートのアドレス)。`-` で始まる値は URL にならない。
- モデルの URL と語は、`--` の後の 1 つの引数 (シェルを通さない引数の配列)。語は空白を 1 つにまとめ (改行で 2 行にならない)、300 文字まで。試験で、`-o /etc/passwd 灯台` が `--` の後の 1 つの引数 `ytsearch1:-o /etc/passwd 灯台` のまま渡り、オプションにならないことを見た。
- ダウンロードは yt-dlp が自分で HTTP(S) か HLS で取る形式だけ (`--downloader native`。ほかのプログラムが proxy を通らずにつなぐのを防ぐ)。大きさは `--max-filesize` (持ち主の上限) と、走っている間の作業場所の大きさの見張り (上限の 2 倍と 16 MiB。映像と音声を別に取ってから合わせるため) と、写すときの上限 (`Workspace::copy_out`)。時間は 1 時間 (調べる・検索するは 2 分)、標準出力は 16 MiB。
- ログは終わりのコードだけ (前は yt-dlp の出力の 300 文字をログに出していた。URL や語が入りうる)。
- カードは AI-Router と同じ (`approval_key` は `yt_dlp_info:<host>`・`yt_dlp_search:<検索元>`・`yt_dlp_download:<host>`・`yt_dlp_download_search:<検索元>`)。調べる・検索するのカードは `outside_data` を付けた (結果は外のデータで、クリックの後はカードの行にだけ渡る、SE-33)。

## ffmpeg の封じ込め (f)

AI-Router の `media.rs` のまま、変換の子 (`Converter::new("ffmpeg")`。自分の利用者・ネットワーク無し・入力と出力は記述子・入力は `Converter::ffmpeg_input` の守り (決まった demuxer と `fd` の protocol だけ)) で動かす。ffmpeg を名指すのは `media::run_ffmpeg` の 1 か所 (サーバーの番人 `ffmpeg_starts_in_one_place_through_the_input_guard`)。**変換の子が封じ込められる (専用の利用者・空のネットワークの名前空間・データの置き場が見えない) のは、チャットサーバーが root のときだけ** (`ai-router-core` の `converter`: root でなければ `Identity::Keep` でサーバー自身の利用者のまま)。root でないサーバーは、ffmpeg と yt-dlp の道具を出さない (`Turns::confines_children`。封じ込められない子を動かさない側に倒した。試験は root でないので、`Turns::for_tests` が言う)。AI-Router の `ai_router_core::ffmpeg` は番人の基盤 (`FOUNDATIONS`) に無いので名指さず、出力の muxer の表 (`output_format_args` の写し) を変換の形式の表 (`CONVERT_FORMATS`) に持った。`run_media` (AI-Router の `arbiter::media` の順番待ち) は使わず、`Converter::run` と、チャットの数 (`[turns] media_runs`・`media_runs_per_token`、`Turns::media_run`) で同時に動かす数を抑える。時間は 30 分。出力は `-fs` で上限を伝え、超えて書けば止める (`media::run_watched`: 200 ms ごとに出力の大きさを見て、超えたら走りを落とす = プロセスの群れを殺す)。上限に届いた出力は切れているので取り込まない。

## セキュリティの決め

| | 決め |
| --- | --- |
| (a) 入力の持ち主 | `TurnFiles::input`・`read_input` (持ち主の `Files::get_now`・`Files::read`) だけで探す。試験: 別の利用者のファイルは見つからず、AI-Router に何も送らない |
| (b) AI-Router へ送るもの | 持ち主のファイル (道具を動かす直前)・プロンプト・パラメータ・検索語。結果の URL・サムネイル・yt-dlp・`http_request` はチャットサーバーが egress proxy で取る |
| (c) 上限 | 出力の大きさ (書く間から。AI-Router が言う大きさは信じず、`Content-Length` で先に、流れの途中でも数えて断る)・ジョブの出力は 16 まで・生成の画像は 4 枚まで (答えの側でも頼んだ数で切る。1 枚 32 MiB まで)・フレームは 6・ジョブは 0.7 秒ごとに 1 時間まで・止めると `DELETE /v1/jobs`・仮置きは呼び出しの後に消す |
| (d) トークンの隔たり | `RouterSide` はターンのチャットのトークンに結び付けた AI-Router のトークンだけで作る (C2a のまま)。試験: AI-Router に来た鍵は結び付けたものだけ |
| (e) ログ | AI-Router の状態とコード、終わりのコード、ffmpeg の失敗の段だけ。ファイルの名前・中身・URL・語は出さない |
| (f) 子プロセス | 上の 2 節 |
| (g) モデルへの文 | AI-Router の失敗は `AI-Router でできませんでした (<code>)`。ジョブの失敗も `error.code` だけ (AI-Router の `message` は読まない)。コードは `ai_harness::plain_code` (小文字・数字・`_` の 1〜64 文字) に合うものだけを採り、合わなければ `http_<status>` か `job_failed` (モデルにもログにも。Web 検索の道もこれを通る)。ジョブの `warnings` の文は渡さず、件数だけ。試験: 出来事のどこにも `127.0.0.1`・`http://` が無い |

AI-Router を呼ぶ道具は、ターンのモデルの呼び出しと同じ、結び付けた AI-Router のトークンの席 (`Turns::router_places`) を取る。AI-Router は、走っているジョブもトークンの同時数に数えるので、ジョブの席は終わるまで持つ (C2a の「途中の 429 を出さない」を道具にも)。

## 番人

- 足した番人は無い。今の番人を全部通す: ハーネスの `the_harness_says_nothing_of_the_app` (道具の名前はサーバーにだけある)・`the_chat_names_none_of_ai_routers_queue` (サーバーが名指す `ai_router_core` の部品は `converter`・`egress_proxy`・`process` で、どれも `FOUNDATIONS`)・`the_chat_reads_the_tool_policy_of_its_own_contract` (提供元は `ai_harness::tool_policy`)・`the_chat_reads_only_the_crates_it_is_allowed_of_ai_router` (ハーネスに足した依存は `ai-router-client`。恒久に許したもの)、サーバーの `the_server_is_not_ai_routers`・`the_server_reads_no_environment_variable`・`the_server_says_nothing_of_the_app_that_calls_it`・`the_server_prints_only_in_its_command_line`。
- 表の形を見る試験 `media::tests::the_table_says_what_each_tool_is` (ハーネスの表と名前が重ならない・`target` を取る道具は読む・カードは yt-dlp だけで種類が Outbound・作る道具は `job` を言う)。

## 試験

| クレート | 前 (C4 の後) | 後 |
| --- | --- | --- |
| `ai-chat-server` | 134 | 163 (レビューの前は 154) |
| `ai-harness` | 210 (ignore 2) | 215 (ignore 2。レビューの前は 214) |
| `ai-host-contract` (`--all-features`) | 15 | 15 |

- サーバーに足した 20: `turns/tests/media.rs` 15 (模擬の AI-Router に `/v1/files`・`/v1/jobs`・`/v1/audio/transcriptions`・`/v1/images/generations`・`/v1/search` を足した。出し方 (サービスの上・下・トークンに無い・エンジンごと・AI-Router の仮置きの量・持ち主の量・提供元・名前だけの `builtin`・作ったばかりのトークン)・アプリのツールの名前と知らない `builtin`・文字起こし (仮置きに上げて消す・別の利用者のファイル)・ジョブ (クラス・出力を取り込む・`generated`・`files`・AI-Router に何も残らない)・曲のエンジンと画像 (答えの中で返る)・止めたターンがジョブを取り消す・AI-Router の失敗はコードだけ・AI-Router を通す Web 検索 (語・数・分類・画像の検索・ループバックのサムネイルを取らない・定義)・機械の SearXNG・ffmpeg の変換とフレーム・ffmpeg の上限・変換は読み取り・yt-dlp (動く・カード・`outside_data` の付くカード・全部を許すと動く・プライベートのアドレス・引数の注入・切ると出ない)・yt-dlp の上限・読み取りのカード (落ちている間にクリックすると動かず、もう一度押せる))、`media.rs` 2 (走りの見張り: 上限を超えて書くと止まる・時間で止まる / 表の形)、`ports.rs` 2 (`Scratch` と `keep` と `input` / `ChatReach`)、`config.rs` 1 (`yt_dlp`・`media_runs`)。前からの `config` の試験の「`yt_dlp` は知らない鍵」は、`yt_dlp_program` の相対パスと `media_runs = 0` などに替えた。
- ハーネスに足した 4: `searxng.rs` 3 (W1 と同じ `a_searxng_answer_is_read_and_tidied`・`thumbnail_src`・AI-Router を通す検索 (要求の形・コードだけの誤り・AI-Router が言わない/使えないときは無い・定義))、`approval.rs` 1 (`reads_args`)。
- レビューの後に足した 10: サーバー 9 (`tests/media.rs` 6: 運用者のスイッチで Web 検索が出ない・呼べない / カードから動いた道具 (いつもカードのダウンロード・読み取りのカードの文字起こし) が止めると 5 秒以内に止まり一時の置き場も仮置きも残らない / コードでないものを渡さない / ジョブの出力を流しながら上限で切る (長さを言う大きい本文・終わらない本文、どちらも大きさを偽るジョブ) / root でない機械では ffmpeg と yt-dlp の道具が出ない / AI-Router を使えないターンは AI-Router に聞かない。`media.rs` 2: ffmpeg の入力の守り (`concat_list_beside_a_blob` の concat の一覧は、名指したファイルを読まない) / 12 形式を全部記述子に書いて読み戻す。番人 1: `ffmpeg_starts_in_one_place_through_the_input_guard`)、ハーネス 1 (`plain_code`)。前からの試験は、`warnings` の文を渡さないこと・画像の答えが頼んだ数より 1 多いこと・設定の `web_search` の既定の読み方に合わせた。
- ミューテーション (確かめて戻した): 呼ぶときの `refusal` を外すと `a_read_of_a_media_tool_waits_for_its_click` が、`reads_args` を外すと `a_conversion_of_the_conversations_file_is_a_read` が、`JobLease` の削除を外すとジョブの 5 つの試験が落ちる。レビューの後に 6 つを一度に入れて、それぞれの試験が落ちることを見た: `web_search` のスイッチを外す (`the_operators_switch_takes_the_web_search_away` とハーネスの `a_search_goes_through_ai_router_when_it_says_so`)・`unless_turn_stopped` の 2 つを外す (`a_card_run_without_a_click_stops_with_the_turn`)・`ffmpeg_input` を `-i` にする (番人と `ffmpeg_reads_a_file_through_the_input_guard`)・`fetch` の `Content-Length` と流しながらの数えを外す (`a_jobs_output_is_held_to_the_room_as_it_comes`)・`plain_code` を素通しにする (`what_is_no_code_is_not_passed_on` と `a_code_is_said_only_when_it_is_one`)・画像の `.take` を外す (`a_song_is_its_engines_and_a_picture_comes_back_whole`)。

## 確かめたこと

重いコマンドはどれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0` で包んだ。

- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features --no-fail-fast` を 3 回: 3 回とも server 163・harness 215 (ignore 2)・host-contract 15、失敗 0、揺れなし (レビューの前も 3 回: server 154・harness 214)。
- `cargo clippy --workspace --all-targets --no-deps --locked --all-features -- -D warnings`: 警告 0。
- 型: `AI_ROUTER_WRITE_GENERATED=1 cargo test --locked --all-features -p ai-host-contract -p ai-chat-server -- the_frontend` で作り直した (差分は `chatTools.generated.ts` だけ)。
- `Cargo.lock` の差分は 2 行 (ハーネスの依存に `ai-router-client`、サーバーの依存に `reqwest`。どちらも lock に前からある版)。サーバーの試験の依存に `ai-router-core` の `test-support` を足した (同じクレート。lock は変わらない)。
- `cargo build -p ai-chat-server --release --locked` の実行ファイルを `ai-router-dev` に置き、`127.0.0.1:8700` の AI-Router (W7 の入ったもの) と、`search` を使えるアプリの AI-Router のトークン (値は書かない。`./ai-router-setup.sh tokens <名前> --dev` からコンテナの 0600 のファイルへ流した) を結び付けたチャットのトークンで確かめた。確かめた後、置いたものは全部消した。
  - `web_search` (`w5-qwen3`): `searxng_url` の無い設定で、AI-Router の `/v1/search` を通って 2 件の結果 (URL つき) を返し、モデルが答えた。レビューの後に作り直した実行ファイルでも 1 回流し、`/v1/search` を通って結果 (`https://searxng.org/`) が返った。
  - `media_transcript`: AI-Router の `/v1/audio/speech` で作った日本語の WAV をチャットのファイルにして (利用者 `さくら`)、ターンで文字起こし (`[00:00] こんにちは今日は東大の話をします`。「灯台」を Whisper が聞き違えた)。後で AI-Router の `/v1/files` は 0 件 (上げたファイルは消えた)。
  - 出ない道具とその理由: この dev の AI-Router のトークンでは `image-gen`・`music` が `unavailable` (行が無い) なので `generate_image`・`generate_music*`・`cover_music` は出ず、`tool_search` も見つけない。`whisper`・`upscale`・`separation`・`search` は上で、`image_upscale`・`separate_audio` は出た。`yt_dlp_*` は `[turns] yt_dlp` が無ければ出ない。
  - root のチャットサーバーで: `[turns] yt_dlp = true` と模擬の yt-dlp (`/opt` の 0755 の場所。変換の子が実行できる所) で `yt_dlp_info` が答えた。`ffmpeg_convert` が変換の子 (AI-Router の変換の利用者と uid の束) として WAV を FLAC にし、`generated` と `files` に出て、置き場の一時の場所は空だった。
  - ログ (`serve.log`) には起動の 2 行だけで、ファイルの名前・URL・語は出ていない。
- `cd chat && corepack pnpm install --frozen-lockfile` (変わらず)、chat-types の `tsc`、chat-ui の ESLint・`tsc`・vitest (44 ファイル 317 件)・`build`・`build:bundle`、SDK の ESLint・`tsc`・vitest (74)・`build`、最小の例の ESLint・`tsc`: 全部通過 (`NODE_OPTIONS=--max-old-space-size=7000`)。chat-ui の `check:example` (ヘッドレスの Chrome) は流していない (変えたのは型の表の行と言葉の 2 行)。
- `python3 -P scripts/check-doc-links.py` (切れたリンク 0)・`python3 -P scripts/check-code-doc-refs.py` (通過。`git ls-files` を読むので、まだ追跡していない `media.rs`・`services.rs`・`ytdlp.rs`・`tests/media.rs` は、同じ検査をそれらを足して流した)・`python3 -m unittest discover -s scripts/tests` (24 件): 通過。
- `apps/` を変えていないので、`cd apps/backend-rs && cargo test --workspace --locked` と `scripts/check-pack-crates.sh` は流していない。

## C6・C7・I1・G5 に送ること (方針の各行にも書いた)

- **C6**: `ChatReach::router_service` は今、ターンの初めに読んだ `capabilities` で答える。巡回で持つ形に替えるときも、道具が呼ぶ `RouterSide` (席とクラス) は要る。`/v1/capabilities` の `tools.names` には、サーバー自身の道具の出す組 (`ChatMedia::offered`) を入れる。
- **C7**: 模擬の AI-Router のサービスは `server/src/turns/tests/media.rs` の `services`。AI-Router の `tests.rs` のメディアと yt-dlp の試験は写した (重ねない)。
- **I1**: ffmpeg と yt-dlp の venv を入れ、`[turns] yt_dlp`・`yt_dlp_program` を書く。変換の子の利用者と uid の束・作業場所を、チャットの機械にも作る。画像を作り直す子を `Turns::new(..., Some(..))` で渡すと `view_image` が出る。`media_runs` の既定。
- **G5**: yt-dlp は利用者 `rag-yt-dlp` でなく変換の子で動く。B1 で写す基盤の変換の利用者の名前を ai-chat の名前に。

## レビューで直したこと

| 指摘 | 直したこと | 試験 |
| --- | --- | --- |
| A1 (`[harness] web_search = false` が効かない: `enabled` が「スイッチ と URL」の値で、AI-Router を通す道はスイッチを見ていなかった) | `SearchConfig::enabled` を運用者のスイッチだけにし (設定の `web_search`)、URL は `url` (`asks_searxng` が両方)。`Switch::WEB_SEARCH` は「スイッチ かつ (`searxng_url` か `router_offers(Search)`)」、`search_way` もスイッチが切れていれば無し。方針 §3 の段 1 と「実装で決めたこと (C3)」に書いた | `the_operators_switch_takes_the_web_search_away`・ハーネスの `a_search_goes_through_ai_router_when_it_says_so` に切ったときを足した・設定の試験 |
| A2 (カードから動いたサーバー自身の道具が、止めても止まらない) | ハーネスの `execute_pending_operation_in` で、サーバー自身の道具のカード (`execute_own_operation`) と読み取りのカード (`execute_read_tool_operation`) を `unless_turn_stopped` で包んだ (アプリのツールと MCP は前から)。止めると走りを落とし、`Scratch`・`JobLease`・`Lent` が落ちて消える・AI-Router に DELETE を送る | `a_card_run_without_a_click_stops_with_the_turn` (60 秒眠る yt-dlp のダウンロードと、答えない文字起こしを `approval_mode: full` で動かし、止めてから 5 秒以内に流れが終わる・一時の置き場が空・仮置きが消える) |
| B1 (ffmpeg の入力の守りを見る試験と番人が無い) | ffmpeg を動かす所を `media::run_ffmpeg` の 1 つの関数にした。サーバーの番人 `ffmpeg_starts_in_one_place_through_the_input_guard` (本番のコードで `"ffmpeg"`・`"ffprobe"`・`"-i"` を書くのは `run_ffmpeg` の `Converter::new("ffmpeg")` の 1 行だけで、`run_ffmpeg` は `.ffmpeg_input(input)` を通す)。ハーネスの番人の `FOUNDATIONS` に `ffmpeg` を足した (外れる段 B1。方針の B1 の行に「`ffmpeg.rs` の入力の守りを `converter` と一緒に試験ごと写す」) | `ffmpeg_reads_a_file_through_the_input_guard` (`concat_list_beside_a_blob` の一覧は変換できず、名指したファイルそのものは変換できる。サーバーの試験の依存に `ai-router-core` の `test-support`) |
| B2 (`CONVERT_FORMATS` が写しの表に無い) | [repo-split-2026-11-02.md](repo-split-2026-11-02.md) の「ずれの恐れがある写し」に行を足し、SearXNG の行の「今はこちらにだけ」を直した。`CONVERT_FORMATS` の注釈に写しであることを書いた | `every_conversion_target_is_written_through_a_descriptor` (12 形式を全部書いて ffprobe で読み戻す。ffmpeg が無ければ `skipped` で戻る) |
| B3 (AI-Router から取る出力の上限を試験が見ていない) | (コードは前のまま) | `a_jobs_output_is_held_to_the_room_as_it_comes` (ジョブが大きさを偽り、長さを言う 2 MiB の本文と、終わらない本文: どちらも `output_too_large` で、20 秒以内に終わり、何も残さない) |
| B4 (AI-Router の `code` を検めずにモデルとログへ) | `ai_harness::plain_code` (小文字・数字・`_` の 1〜64 文字) を足し、`RouterFailure::of` (状態のコード)・ジョブの失敗 (`job_failed`)・ハーネスの Web 検索の文が通る。ジョブの `warnings` は件数だけを伝える | `what_is_no_code_is_not_passed_on`・`a_code_is_said_only_when_it_is_one`・ジョブの試験 (`warnings` の文が渡らない) |
| B5 (生成の画像を答えの数だけ取り込む) | `RouterSide::pictures` で頼んだ数 (`count`) で切る | 模擬の AI-Router が頼んだ数より 1 多く答え、`a_song_is_its_engines_and_a_picture_comes_back_whole` が 2 枚だけを見る |
| B6 (変換の子が封じ込められるのは root のときだけ) | `Turns::confines_children` (`geteuid() == 0`)。偽なら `Needs::Ffmpeg`・`Needs::YtDlp` を満たさず、ffmpeg と yt-dlp の道具を出さない。README に条件を書き、I1 の行に決めること (root で動かすか・変換の uid の束と作業場所を AI-Router と分けるか・`sweep_workspaces` を呼ぶ所・yt-dlp の実行ファイルの置き場) を書いた | `the_media_programs_run_only_where_they_are_confined` (試験は root でないので `Env::unconfined`) |
| C1 (外部 API のターンでも毎ターン `capabilities` を読む) | `run::uses_router` が真のときだけ読む (上の「出し方」) | `ai_router_is_asked_only_by_a_turn_that_may_use_it` (道具の無いトークン・`builtin: []` は聞かない、`builtin:media` のトークンは 1 回聞く) |
| D (文書) | 方針 §3 の段 1・`builtin:media` の表 (`view_image`)・C2b の `ChatReach` の文・「実装で決めたこと (C3)」(スイッチ・`class` の変化と、ハーネスの「`job` があれば Outbound」はハーネスの行だけの決め)、V1・G5 (`rag-yt-dlp` は uv のプロジェクトの名前)・B1・I1 の行、web-search の方針に W9 (`/v1/search` に `answers` ほか)、README | |

## 残したこと・親が決めること

- **`answers`・`infoboxes`・`suggestions` (W1)**: 足さなかった (上の「Web 検索」)。web-search の方針に W9 として足した。
- **作る道具の種類**: カードにしないので Bookkeeping にし、画面の型の `class` が `outbound` から `bookkeeping` に替わった (終わった行の印だけ)。RAG-System のときのように重いジョブをカードにするなら、アプリが自分のツールで包む (AI-Router の文書の決めと同じ)。
- **V1 に送ったこと** (方針の V1 の行): yt-dlp の「常に許可」の鍵が行を含まない (AI-Router のまま。直すにはハーネスの `own_card` に `seen_by` を渡す)・`Scratch` がアップロードの spool の上限の外 (同時の道具の数 × `room_for_one`)・yt-dlp に playlist の URL を渡したときの扱い (`--playlist-items 1`・`--ignore-config`)。
- **yt-dlp の調べる・検索するの `reads: true`**: 固定できない公開 API の束で、何かを読んだ後のカードは `UNHELD_READ` で断られる (AI-Router と同じ。結果を渡せる行が決まらないため)。
- **ffmpeg が無い機械**: ffmpeg の有無は見ていない (root のサーバーでは、変換とフレームは出て、失敗する)。I1 が入れる。
- **`[turns] media_runs` の数え方**: ffmpeg と yt-dlp を合わせて数える (どちらもこの機械の CPU とディスクを使う)。走りの見張りは 200 ms ごとの大きさの確かめで、その間に書ける分 (数十 MB) は超えうる。
- **変換の子の名前**: 今は `ai-router-core` の `setup_constants` (AI-Router の変換の利用者) を読む (B1・G5)。
- **AI-Router の席 (C6・I1 で見る)**: ファイルを AI-Router の仮置きに貸すのは、席を取る前 (`media.rs` の文字起こしとジョブ)。席を待つ間、ファイルは AI-Router の仮置きにあり、その `files_bytes` に数えられる。`RouterSearch` も席を取るので (`/v1/search` は AI-Router では回数だけを見る)、Web 検索が同じ AI-Router のトークンの長いジョブの後ろで待つことがある。
- **ハーネスの `router_call` の誤りの文**: LLM のステップの AI-Router のコードは、前から文字を抜いて作る (`code_in`: `<script>http://x/` は `scripthttpx`)。`plain_code` には揃えていない (C3 の道具の外)。
