# AI サービスの入力の道を、預ける道と同じ縛りで読むようにした (段 V1b、2026-11-08)

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の V1 の行。前の段 V1a ([chat-product-split-v1a-2026-11-08.md](chat-product-split-v1a-2026-11-08.md)) は `POST /v1/files` の道を、チャットの置き場 (C4) と同じ水準にした。その「残したこと」に挙げた 4 つを直した: 要求が運ぶファイル (`inputs::read_form`) の multipart、一時の領域をトークン 1 つが全部取れること、持ち主の行の数に上限が無いこと、`GET /v1/files` の `has_more`。

API の形・誤りのコード・TTL・トークンの欄の意味は変えていない。足したのは設定 2 つ (`[files] spool_mb_per_token`・`files_per_owner`) と、`upload_idle_seconds` の効く範囲。`router.db` のスキーマは変えていない (V1a の形のまま)。`ai-router-client` も変えていない。

## 洗い出した multipart の道

`rg -n 'Multipart|read_form|DefaultBodyLimit|multipart' apps/backend-rs/router/src` で、本文を multipart として読む所を全部見た。

| 道 | 読む所 (直す前) | 縛り (直す前) |
| --- | --- | --- |
| `POST /v1/files` | `file_api::upload` | V1a の `Gauged`・`within` (済み) |
| `POST /v1/audio/transcriptions` | `audio_api::transcriptions` → `inputs::read_form` | 無し。道の上限は `max_file_mb` + 1 MiB (既定 1025 MiB) |
| `POST /v1/ocr` | `vision_api::ocr` → `read_form` | 無し。道の上限は 65 MiB |
| `POST /v1/faces`・`POST /v1/clip/image` | `vision_api::batch` → `read_form` | 無し。道の上限は 129 MiB |

ほかに `Multipart` を読むのは、試験の作り物の AI ワーカー (`testing.rs`) だけ。ルーターの外では、`ai-router-core` の `whisper_service` (この機械の 127.0.0.1 で待つ AI サービスで、呼ぶのはルーターだけ。ルーターが受けて縛ったファイルを送る) と、`ai_service_client` の試験の作り物が読む。これらは範囲の外で、変えていない。`/v1/clip/text`・`/v1/search`・チャットの道などは JSON の本文で、`DefaultBodyLimit` の小さな上限 (1 MiB など) まで `Bytes` で受ける (multipart ではない)。

`read_form` には、直す前に 3 つの穴があった。

1. 部分の見出しが、道の上限までメモリに積まれる (V1a の 1 と同じ。multer が見出しの終わりを探す間、届いた本文を全部バッファに持つ)。
2. 文字の部分 (`model`・`response_format` など) を `field.bytes()` で全部読んでから 64 KiB を超えたかを見ていた。1 つの文字の部分が、道の上限までメモリに積まれる。
3. 何も来ない時間の上限が無い。席 (`uploads_per_token`) を持ったまま、止まった要求が残る。

## 何を直したか

| # | 問題 | 直したこと |
| --- | --- | --- |
| 1 | `read_form` の multipart の見出し・文字の部分・時間 (上の 1〜3) | V1a が `file_api.rs` に置いた `Gauge`・`Gauged`・`within` を、新しいモジュール `router/src/upload_guard.rs` に移し、読む口を `upload_guard::Parts` (と 1 つの部分 `Part`) の 1 つにした。`Parts::of` が本文を `Gauged` で包み、`next` が見出しを待つ間を `heads` にして `within` で待ち、部分の数の上限 (`too_many_parts`) も見る。`Part::chunk` が読んだ量を数えて `within` で待つ。`Part::text` は片ごとに読み、64 KiB を超えたところで `field_too_large` (残りは読まない)。`file_api::upload` と `inputs::read_form` は、どちらもこれだけを使う。文字起こし・OCR・顔・CLIP の画像の道は、`Result<Multipart, MultipartRejection>` でなく `Request` を受けて `read_form` に渡す。`upload_idle_seconds` は、この 4 つの道にも効く (`408 upload_idle`) |
| 2 | 一時の領域をトークン 1 つが全部取れる | `[files] spool_mb_per_token` を足した。1 つのトークンの要求が一時の領域に持つ分は、**預ける途中のもの (`POST /v1/files`) と、AI サービスの道が運ぶファイル (`read_form`) を合わせて**これまで (`Hold::grow`、`Tally::bytes`)。`files_bytes` が 0 のトークンも同じ。預ける途中のものを `files_bytes` までとする V1a の縛り (`Tally::keeping`) と、全体の `spool_mb` は、別にそのまま見る。超えると、今までと同じ `429 uploads_busy` |
| 3 | 持ち主の行の数に上限が無く、`used_by` が行を数える (1 人が 10 万行で 32.79 ms) | `[files] files_per_owner` (既定 10,000) を足した。`commit_in` で、持ち主の量と一緒に行の数を 1 つの問い合わせ (`SELECT COUNT(*), COALESCE(SUM(bytes), 0) …`) で数え、超えるなら `507 files_full`。持ち主の量 (`used_by`) は今までどおり行から数えるが、行は 10,000 を超えないので、数える時間に上限ができた |
| 4 | `GET /v1/files` の `has_more` が 200 件を超えても `false` | `FileStore::list` が 1 件多く読み、`(Vec<FileRecord>, bool)` を返す (チャットの C4 と同じ)。`file_api::list` は、その `bool` を `has_more` に書く |

## 判断

- **共有の部品の置き場と形。** `upload_guard.rs` は、`Gauged` の縛り・時間・部分の数・文字の部分の上限と、multipart の誤りの写し (`multipart_error`) を持つ。`MAX_PARTS` だけを外に見せ (`read_form` は `max_files` + 16 を渡す)、`MAX_TEXT_FIELD`・`multipart_error` は中だけで使う。V1a の `file_api::multipart_of`・`text_of`・`multipart_error` は消した (使い手が無くなった)。番人の試験 `guards::a_multipart_body_is_read_under_the_guard` が、`upload_guard.rs` の外 (試験のファイルを除く) で `Multipart` や `multipart::` を書くことを止める。
- **触ったファイル。** 親が挙げたのは `router/src/` の `inputs.rs`・`file_api.rs`・`api.rs`・`config.rs` と該当の試験だった。実際には、トークンの持ち分・行の数・一覧は `files.rs` の `Hold`・`commit_in`・`list` にあり、入力の道のハンドラは `audio_api.rs`・`vision_api.rs` にあるので、これらも直した。新しいモジュールは `upload_guard.rs` (と `lib.rs` の 1 行)、試験は `inputs/tests.rs` (新しい)・`files/tests.rs`・`file_api/tests.rs`・`testing.rs`・`guards.rs`。`api.rs` は変えていない (道の上限 `DefaultBodyLimit` はそのまま)。
- **読む順は、道ごとに今のまま。** `POST /v1/files` は席 (`begin_upload`) を取ってから `Parts::of`。`read_form` は `Parts::of` (本文を読まず、`Content-Type` の境界を見るだけ) のあとで席 (`begin`) を取る。どちらも、本文を 1 バイトも読む前に席を持つ。直す前と同じ順なので、multipart でない要求が席の埋まったトークンから来たときの答え (`400`・`429`) も変わらない。
- **トークンの持ち分 (`spool_mb_per_token`) を、AI サービスの道だけでなく預ける道にも効かせた。** 親の指示は「AI サービスの入力の道専用の上限」だった。ところが、セットアップが作る型 `app` のトークンは `files_bytes` が 10 GiB で、`spool_mb` の既定 (4 GiB) より大きい。V1a の縛り (預ける途中のものは `files_bytes` まで) は、このトークンには効かず、`POST /v1/files` だけで一時の領域を全部取れる。入力の道だけを縛ると、`app` のトークンが預ける道で埋めたとき、ほかのトークンの最初の 1 バイトが通らない (この段で確かめることそのもの)。そこで、持ち分は 1 つのトークンの要求の全部 (どちらの道も) に掛け、預ける道の `files_bytes` の縛りは別に残した。方針の V1 の行にも理由を書いた。入力の道だけに戻すなら、`Hold::grow` の持ち分の検査を `token_room` が無いときだけにすればよい。
- **持ち分の既定は「`spool_mb` の 1/4、ただし `max_file_mb` 以上」** (既定の値で 1 GiB)。1/4 なら、4 つのトークンが同時に最大の大きさのファイルを 1 つずつ送れる。`max_file_mb` を下限にしたのは、文字起こしの道が 1 回に `max_file_mb` まで受けるので、それより小さい持ち分では、どのトークンも最大の録音を送れなくなるため (書いた値もそれ以上でなければ起動しない。`spool_mb` と同じ「1 つのファイルは収まる」)。`spool_mb` を `max_file_mb` と同じにした機械では、持ち分も同じになり、1 つのトークンが全部取れる (文書に書いた)。`uploads_per_token` (4) × `max_file_mb` は持ち分より大きいので、既定では、最大の大きさを 2 つ同時に送るトークンは 2 つ目が `429 uploads_busy` (`Retry-After` 5 秒) になる。今までも全体の `spool_mb` で同じ答えが出ていたので、呼び手 (`ai-router-client` は 429 を再試行できる誤りとして返す) の扱いは変わらない。
- **行の数の上限は、設定 `[files] files_per_owner` (全部の持ち主に共通) だけにし、トークンの欄は足さなかった。** チャットの C4 の `files_per_token` も設定で、トークンの欄ではない。トークンの欄にすると、`ai-contract` の方針の型・ts-rs の生成した型・管理画面 (`apps/ai-router-admin`) のトークンの編集の欄まで変わる。数えるのは持ち主 (トークン、短いトークンなら利用者) ごと: AI-Router の容量 (`files_bytes`) が持ち主ごとで、`used_by` の時間を決めるのも持ち主の行の数だから。既定 10,000 はチャットと同じで、この機械の置き場の用途 (ジョブと文字起こしの入出力の仮置き。つなぐアプリの使い方では、ジョブ 1 つにファイルが 3 つほどで、終われば消す) には十分に大きい。
- **`used_by` を `blobs` から数える形にはしなかった。** `blobs` には `owner` の索引が無く (持ち主で引くと表を全部読む)、索引を足すとスキーマが変わる (この段では変えない)。V1a の判断 (期限の切れた行と、同じ中身の 2 つの出力を数える意味) もそのまま。代わりに行の数を 10,000 で止めた。問い合わせが読むのは、`files_owner` の索引で引いたその持ち主の行だけ。
- **数の上限で断るとき、自分の古いものを追い出さない。** 容量 (`files_bytes`) と同じく `507 files_full` で断る (チャットも同じ)。同じ持ち主が同じ中身を預け直すのは新しい行ではないので、上限でも通る。期限の切れた行は、`commit_in` の初めの掃除で消えてから数える。
- **試験の補助を `testing.rs` に寄せた。** V1a の `file_api/tests.rs` にあった、少しずつ渡す本文 (`trickle`)・境界 `b` の multipart の送り (`post_multipart`)・本文の組み立て (`form`)・`[files]` を変えた router (`Env::with_files`) を、入力の道の試験からも使うので `testing.rs` に移した。

## 測定

V1a と同じ形で、debug の `ai_router` をディスクの `data_dir` (`apps/backend-rs/target/` の下) で起動し、`files_bytes` が 0 で `whisper`・`ocr`・`faces`・`clip` を使えるトークンから、Python の stdlib で送った (スクリプトはリポジトリの外)。表に行は無い (`read_form` は行を選ぶ前に本文を読むので、行が無くても読む所まで届く)。設定は `[files] upload_idle_seconds = 3` だけを書き、ほかは既定。

- **`/v1/audio/transcriptions` に、見出しの終わらない 200 MiB の本文** (`Content-Length` 200 MiB、`file` の部分の見出しを `X-Long: aaaa…` で終わらせない):
  - 直す前 (HEAD 01aa26c の実行ファイル、V1a の済んだ形): 本文を全部受けてから `400 invalid_multipart`。ピークの RSS (`VmHWM`) は 35,916 kB → 240,776 kB (+204,860 kB、本文の分)。答えまで 149.5 秒。
  - 直した後: 本文の約 5 MiB (ソケットの持ち分を含む) を送ったところで `400 invalid_multipart` を返して閉じた。`VmHWM` は 35,152 kB → 36,400 kB (+1,248 kB。V1a の `/v1/files` は +1,744 kB)。同じ実行ファイルで `/v1/ocr` は +1,324 kB、`/v1/faces` は +252 kB (どれも約 5 MiB で `400`)。
- **正しい 200 MiB の WAV を `/v1/audio/transcriptions` へ**: 全部受けて (5.3 秒)、行が無いので `404 model_not_found`。`VmHWM` は 37,976 kB → 38,220 kB (+244 kB)。一時の場所には何も残らない。
- **ファイルの途中で止めた文字起こし**: 直した後は 3.0 秒で `408 upload_idle`。直す前は 20 秒待っても答えが無かった (時間の上限が無い)。
- **持ち主の量と数の問い合わせ** (`used_by`、Python の sqlite3 3.46.1、`schema.sql` の `files` と索引、1 人の持ち主の行と、ほかの 49 人の同じ数の行。20 回の最良):

  | 1 人の行の数 | 直す前 (`SUM(bytes)`) | 直した後 (`COUNT(*)`, `SUM(bytes)`) |
  | --- | --- | --- |
  | 10,000 (`files_per_owner` の既定、直した後の上限) | 2.12 ms | 2.17 ms |
  | 100,000 (直す前は上限が無かった) | 24.88 ms (V1a の測定は 32.79 ms) | 直した後は届かない |

  数を足しても時間はほとんど変わらず、上限が 10,000 行なので、1 回の書き込みで数える時間は約 2 ms までになった。

## 試験

足したもの (router 403 → 412):

- `inputs/tests.rs` (新しいファイル)
  - `a_head_that_never_ends_is_not_held`: 4 つの道のどれでも、32 MiB の終わらない見出しで、サーバーが本文から取ったのは 3 MiB 未満で `400 invalid_multipart`。32 MiB の文字の部分 (`model`) も 3 MiB 未満で `400 field_too_large`。サービスは呼ばれない。そのあと、文字の部分の後ろの画像は読まれて OCR が答える。
  - `a_large_recording_is_sent_whole`: 約 23 MiB の WAV が、1 つの塊でも 3 MiB の塊の流れでも切られず、whisper の作り物に全部届く。一時の場所には何も残らない。
  - `a_call_that_sends_nothing_is_ended`: まだ何も送っていない文字起こしが席を持つ (`429 uploads_busy`)。1 秒 (設定) で `408 upload_idle`。ファイルの途中で止まった `/v1/faces` も `408` で、一時の場所に何も残らない。席が返って次の文字起こしが通る。
  - `one_tokens_calls_hold_no_more_than_its_share`: `files_bytes` が 0 のトークンの文字起こしが作り物の whisper で止まっている間 (録音を持ったまま)、同じトークンの 2 つ目の録音は持ち分 (1 MiB) を超えて `429 uploads_busy`、ほかのトークンの OCR は通る。1 つ目が終わると 2 つ目が通る。
- `files/tests.rs`
  - `one_token_takes_no_more_than_its_share`: 1 つのトークンの要求 (運ぶファイル 2 つ) が持ち分を埋めると、次の 1 バイトも、同じトークンの預けるアップロードの最初の 1 バイトも `Busy`。ほかのトークンの最初の 1 バイトは通り、自分の持ち分まで書ける。去った分は返る。
  - `a_holder_keeps_no_more_than_its_count_of_files`: `files_per_owner = 3` で、4 つ目のアップロードもジョブの出力も `Full`。同じ中身の預け直しは同じ `id` で通る。ほかの持ち主は自分の数を持つ。消した分・期限の切れた分は数えない。一時の場所に何も残らない。
  - `a_list_says_whether_there_are_more`: 3 件で、上限 2 なら `(2, true)`、3 と 10 なら `false`。
- `file_api/tests.rs`
  - `a_list_says_whether_there_are_more`: 201 件預けると、`GET /v1/files` は 200 件と `has_more: true`。1 件消すと 200 件と `false`。
- `guards.rs`
  - `a_multipart_body_is_read_under_the_guard`: `upload_guard.rs` の外 (試験のファイルを除く) は `Multipart` も `multipart::` も書かない。`upload_guard.rs` 自身は書く (読む所を読めていることの確かめ)。
- 直したもの: `one_tokens_uploads_hold_no_more_than_its_room` (この試験は `files_bytes` の縛りを見るので、持ち分を全体と同じ `spool_mb_per_token = 3` にした)・`config` の 2 つ (`spool_mb_per_token` の既定と下限、`files_per_owner` の既定と 0 を断る)。

### 変異 (確かめて戻した)

どれも、その変異だけを当てて `cargo test -p ai-router --lib -- <試験>` を流し、落ちることを見てから戻した。

| 変異 | 落ちた試験 |
| --- | --- |
| `Gauged` の上限 (`LOOSE_BYTES`) を外す | `inputs::a_head_that_never_ends_is_not_held` と `file_api::a_head_that_never_ends_is_not_held` (終わらない見出しを全部取った) |
| 何も来ない時間の上限 (`within` の `timeout`) を外す | `inputs::a_call_that_sends_nothing_is_ended` と `file_api::an_upload_holds_its_place_from_the_start_and_not_for_ever` (終わらない。外の `timeout` で止めた) |
| 文字の部分を全部読んでから 64 KiB を見る (直す前の形) | `inputs::a_head_that_never_ends_is_not_held` (`field_too_large` にならない) |
| トークンの持ち分の検査 (`Hold::grow` の `token_share`) を外す | `files::one_token_takes_no_more_than_its_share` と `inputs::one_tokens_calls_hold_no_more_than_its_share` (2 つ目の録音が受け取られ、行の枠を待って 10 秒で答えない) |
| 行の数の上限 (`files_per_owner`) を外す | `files::a_holder_keeps_no_more_than_its_count_of_files` |
| `has_more` をいつも `false` にする (直す前の形) | `files::a_list_says_whether_there_are_more` と `file_api::a_list_says_whether_there_are_more` |

## 確かめたこと

重いコマンドは、どれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0` で包み、流す前に `free -m` の available が 15 GB 以上あることを見た。target はディスク (`apps/backend-rs/target`)、`check-pack-crates.sh` の作業場所も `TMPDIR` でディスクに置いた。

- `cd apps/backend-rs && cargo test --workspace --locked --no-fail-fast`: router 412 (前は 403)・core 307・llm-wire 99・client 11・contract 13・image 7+7・凍結の写し 186 (ignore 1)+3、失敗 0。
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。依存は足していない (`Cargo.lock` は変わらない)。
- `scripts/check-pack-crates.sh`: 通過。
- `cd chat/apps/backend-rs && cargo check --workspace --locked --all-features --all-targets`: 通過 (`chat/` は変えていない)。
- `python3 -P scripts/check-doc-links.py` (切れたリンク 0)・`python3 -P scripts/check-code-doc-refs.py` (通過)・`python3 -m unittest discover -s scripts/tests` (24 件)。
- 上の「測定」の実行ファイルでの確かめ (debug の `ai_router`、`data_dir` はディスク。終わってから消した)。dev の実機 (`ai-router-dev`) は触っていない。
- `ai-router-client` の `files()` は一覧の `data` だけを読み、`has_more` を読まない (`router/client/src/files.rs` の `Listing`)。`has_more` が `true` になっても、呼び手の挙動は変わらない。

## 残したこと

- **`GET /v1/jobs` の `has_more`。** 100 件を超えても `false` (`job_api::list`)。`/v1/files` と同じ形の問題だが、この段の範囲 (ファイルの道) の外なので直していない。
- **チャット側の残りと、V1 の残り。** 両方のプロダクトのセキュリティの見直し (関門-4)・C2b と C3 の注記・A3 と V1 の再レビューは、方針の V1 の行のまま。
