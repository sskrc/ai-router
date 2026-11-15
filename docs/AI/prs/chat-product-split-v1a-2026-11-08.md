# AI-Router の仮置きのファイルを、チャットの置き場と同じ水準にした (段 V1a、2026-11-08)

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の V1 の行 (C4 の注記) と §4 の「チャットのファイル」。手本は C4 でチャットサーバーが作り直し、レビューを経て直した置き場 (`chat/apps/backend-rs/server/src/{files.rs,file_api.rs,schema.sql}`、記録 [chat-product-split-c4-2026-11-08.md](chat-product-split-c4-2026-11-08.md))。C4 のレビュー (読むだけの子) が、AI-Router の `router/src/files.rs` にも同じ形の問題を見つけたので、チャットで直した方法を AI-Router の置き場に当てた。

AI-Router の置き場の用途は、ジョブと文字起こしの入出力の仮置きだけ (§4)。それでも、持ち主の間の隔たり・容量・期限は、チャットの置き場と同じ水準にした。`/v1/files` の API の形・誤りのコード・TTL の既定・方針の欄 (`files_bytes`・`files_ttl_seconds`) の意味は変えていない。`ai-router-client` も変えていない。

## 何を直したか

| # | 問題 (C4 のレビュー・V1 の行) | 直したこと | チャットの C4 との対応 |
| --- | --- | --- | --- |
| 1 | multipart の部分の見出しがメモリに積まれる。axum 0.7.9 の `Multipart` は multer を制約なしで使い、multer は届いた本文を全部バッファに取り込んでから見出しの終わりと境界を探す。見出しの終わらない本文は、道の上限 (既定 1025 MiB) までメモリに積まれた。トークンごとの席は `file` の見出しを読み終えてからしか効かなかった | `file_api::upload` が本文を `Gauged` で包む。読み手には 64 KiB 以下の片で渡し、「渡した量 − アップロードが部分から読んだ量」が 1 MiB を超えたら、部分を読んでいる間は読むまで次を渡さない (読み手の `Waker` を、読んだときに起こす)。見出しを探している間は、1 度だけ手元を見させ、また求められたら誤り (`400 invalid_multipart`)。`file` 以外の部分も読んで捨て、読んだ量に数える。席 (`FileStore::begin_upload`) は multipart を読む前に取る | `file_api::Gauged` をそのまま写した |
| 2 | 受け取りの途中 (spool) の置き場をトークン 1 つが全部取れ、時間の上限も無い | 1 つのトークンの預ける途中のもの (`POST /v1/files`) は、合わせてそのトークンの `files_bytes` まで (`Hold::grow`)。全体の `spool_mb` は別に見る。`[files] upload_idle_seconds` (既定 60) の間なにも来ないアップロード (見出しを待つ・次の部分を待つ・部分の続きを待つ) は `408 upload_idle` で終え、席と量を返す | `Hold::grow`・`upload_idle_seconds`・`within` |
| 3 | 置き場全体の量を、書くたびに全部の行から数え直す (`held_bytes` と追い出しのループ。10 万行で約 60〜90 ms、DB の鍵を持ったまま) | `blobs` 表 (`blob`・`owner`・`bytes`・`refs`) と合計の 1 行 (`files_held`) を、行を足す・消すのと同じトランザクションで足し引きする。追い出しのループは合計の 1 行を読むだけ | `blobs`・`files_held`・`remove_row` |
| 4 | 追い出しのループが、トランザクションの中で中身を消す。消せる行が尽きて `Full` を返すとロールバックで行だけが戻り、中身は戻らない (行は容量に数えられるが 404。起動時の整理は行の無い中身しか消さない) | 消える行の中身は、トランザクションが commit した後に消す (`let_go`)。断って巻き戻すトランザクションは、行も中身もそのまま。起動のとき、行の無い中身と、中身の無い行を消し、合計を行から数え直す (`reconcile`) | `let_go`・`reconcile` |
| 5 | 別の持ち主の同じ中身を、実体 1 つで共有していた (`let shared = blob.exists()`)。置き場が満ちかけているとき、同じ中身なら追い出しも `Full` も起きずに通るので、当て推量した中身をほかの持ち主が持っているかが分かった | 実体の名前を `SHA-256("ai-router file\0" + 持ち主 + "\0" + 中身の SHA-256)` (`blob_of`) にし、共有は同じ持ち主の中だけにする。別の持ち主の同じ中身は別の実体で、置き場全体の量にもそれぞれ数える | `blob_of` (接頭辞だけ `ai-router file`) |

## 判断

- **触ったファイル。** 親が挙げたのは `router/src/{files.rs,api.rs,schema.sql,db.rs}` だったが、`/v1/files` のハンドラは `api.rs` でなく `file_api.rs` にあり、`upload_idle_seconds` は `config.rs` の `FilesConfig` の欄なので、この 2 つも直した。`api.rs` と `db.rs` は変えていない (道の登録と `SchemaMismatch` の扱いは今のまま)。
- **`blobs` に `token` の列を置かなかった。** 親の指示は `blob`・`owner`・`token`・`bytes`・`refs` だった。チャットはトークンの利用者全部を合わせた量 (`token_room`) を `blobs` の `token` で足すが、AI-Router の `files_bytes` は持ち主 (トークン、または短いトークンの利用者) ごとの量で、トークン全体の量は無い (意味を変えない)。読む所の無い列は置かない。
- **持ち主の量は、今までどおり行から数える** (`used_by`。期限の来ていない行の合計)。同じ持ち主の同じ中身のジョブの出力が 2 つあれば 2 回数える、という今の意味のまま。`blobs` の `owner` から数える形 (チャット) にすると、期限が切れて掃除の前の行が `room_left` に数えられ、意味が変わるため。
- **何を「途中の量」に数えるか。** トークンの量 (`files_bytes`) で縛るのは、預けるアップロード (`begin_upload`) だけ。文字起こしなどの要求が運ぶファイル (`inputs::read_form`、`begin`) は、`files_bytes` が 0 のトークンも使うので、トークンの量では縛らず、数え合わせもしない (全体の `spool_mb` と、トークンごとの席の数には今までどおり数える)。
- **同じ持ち主の同じ中身。** アップロードは今までどおり 1 つの行 (同じ `id` が返り、期限が延びる。`files_owner_upload`)。ジョブの出力が同じ中身なら、別の行で同じ実体を持つ (`refs` が 2)。
- **合計の行が無いとき。** `files_held` の 1 行は `schema.sql` が作る。`ensure_schema` は表の形しか見ないので、行が消えた `router.db` も開くが、起動の `reconcile` が `INSERT OR REPLACE` で作り直す。

## スキーマの変化 (`router.db`)

- `files` に `blob` (TEXT NOT NULL) を足し、索引 `files_sha` を `files_blob` に替えた。`files_owner_upload` (持ち主と中身の SHA-256 のアップロードは 1 つ) はそのまま。
- 表 `blobs` (`blob` PRIMARY KEY・`owner`・`bytes`・`refs`、WITHOUT ROWID) と `files_held` (`one` = 1 の 1 行・`bytes`) を足した。
- 移すコードは書いていない。前の形の `router.db` は、開くときに `SchemaMismatch` で止まる (`db.rs` のまま)。**dev (`ai-router-dev`) と本番の `router.db` (と `-wal`・`-shm`) は消して作り直す** (トークン・エンドポイントの表・束も作り直し)。前の `<data_dir>/files/blobs/` の実体は、次の起動で行が無いので消える。`docs/ai-router.md` の「仮置きのファイル」に書いた。

## 測定

- **見出しの終わらない 200 MiB の本文** (`Content-Length` 200 MiB、`file` の部分の見出しを `X-Long: aaaa…` で終わらせない。debug の `ai_router` をディスクの `data_dir` で起動し、Python の stdlib で送った。スクリプトはリポジトリの外):
  - 直す前 (HEAD b763908 の実行ファイル): 本文を全部受けてから `400 invalid_multipart`。ピークの RSS (`VmHWM`) は 35,192 kB → 240,572 kB (+205,380 kB、本文の分)。multer が届くたびにバッファ全体を探し直すので、debug では答えまで約 2 分半かかった。
  - 直した後: 本文の約 4.5 MiB (ソケットの持ち分を含む) を受けたところで `400 invalid_multipart` を返して閉じた。`VmHWM` は 34,888 kB → 36,632 kB (+1,744 kB。チャットの C4 は release で約 1.5 MiB)。
  - 同じ実行ファイルで、正しい 200 MiB の WAV を預けると `200`・`sha256` が合い、`VmHWM` は 35,032 kB → 36,788 kB (+1,756 kB)。`upload_idle_seconds = 3` で、ファイルの途中で止めた要求は 3.0 秒で `408 upload_idle`。
- **置き場全体の量の問い合わせ** (Python の sqlite3 3.46.1、10 万行・持ち主 50。20 回の最良):
  - 直す前の `SELECT COALESCE(SUM(bytes), 0) FROM (SELECT DISTINCT sha256, bytes FROM files)`: 60.83 ms (C4 のレビューの実測は 90 ms)。追い出しのループは、これを 1 回の書き込みで少なくとも 1 回、追い出す行ごとにもう 1 回流した。
  - 直した後の `SELECT bytes FROM files_held WHERE one = 1`: 0.0097 ms。
  - 残り: 持ち主の量 (`used_by`) は、その持ち主の行を数える。1 人の持ち主が 10 万行を持つと 32.79 ms (下の「残したこと」)。

## 試験

足したもの (router 396 → 403):

- `files/tests.rs`
  - `a_holder_learns_nothing_of_anothers_files`: 置き場が満ちかけているとき、ほかの持ち主が持つ中身と、誰も持たない中身は、同じに `Full` で断られ、何も残らない。余地があれば、同じ中身でも持ち主ごとの実体で、全体の量に 2 回数え、1 つの実体を 2 人の持ち主が持つことは無い。
  - `one_tokens_uploads_hold_no_more_than_its_room`: トークン A が席と量を埋めても、トークン B の最初の 1 バイトは通る。全体の `spool_mb` は別に効く。去った分は返る。要求が運ぶファイル (`begin`) はトークンの量に縛られず、数え合わせもしない。
  - `what_the_copies_hold_is_kept_with_them`: 保存・同じ中身の上げ直し (期限の延長)・同じ中身のジョブの出力 (同じ実体)・別の持ち主の同じ中身・削除・ジョブの出力の削除・置き場全体の上限での追い出し・追い出しの途中の `Full`・期限切れと掃除・再オープン (合計と `refs` を壊してから) の後で、合計と各実体の持ち主と `refs` が、行から数え直したものと同じ。
  - `a_refusal_takes_nothing_away`: 追い出しの途中で `Full` になったとき、追い出されかけた行も中身も元のまま読める。
- `file_api/tests.rs`
  - `a_head_that_never_ends_is_not_held`: 32 MiB の終わらない見出しで、サーバーが本文から取ったのは 3 MiB 未満で `400 invalid_multipart`。3 MiB の `file` でない部分は読んで捨て、アップロードは通る。
  - `a_large_upload_is_kept_whole`: 約 23 MiB のファイルが、1 つの塊でも 3 MiB の塊の流れでも切られず、`sha256` が合う。
  - `an_upload_holds_its_place_from_the_start_and_not_for_ever`: まだ何も送っていないアップロードが席を持つ (`429 uploads_busy`)。1 秒 (設定) で `408 upload_idle`。ファイルの途中で止まったものも `408` で、一時の場所に何も残らない。席が返って次が通る。
- 直したもの: `another_holder_cannot_read_list_or_delete_a_file` (別の持ち主の同じ中身は実体 2 つ)・`a_start_removes_what_a_killed_run_left` (中身の無い行も消え、合計に数えない)・`past_the_stores_limit_the_holders_own_oldest_go` (追い出した行の実体の数)・`files_being_received_are_limited_by_token_and_in_all` (`spool_for` を消したので、試験の中の補助に)・`config` の 2 つ (`upload_idle_seconds` の既定と 0 を断る)。

### 変異 (確かめて戻した)

どれも、その変異だけを当てて `cargo test -p ai-router -- <試験>` を流し、落ちることを見てから戻した。

| 変異 | 落ちた試験 |
| --- | --- |
| 実体を足すときに合計の行 (`files_held`) を足さない | `what_the_copies_hold_is_kept_with_them` (合計が行と合わない) |
| 実体の名前 (`blob_of`) から持ち主を外す | `a_holder_learns_nothing_of_anothers_files` (ほかの持ち主の中身が `Full` にならずに通る) |
| 追い出しで、commit の前に中身を消す (直す前の形) | `a_refusal_takes_nothing_away` (巻き戻った行の中身が読めない) |
| `Gauged` の上限 (`LOOSE_BYTES`) を外す | `a_head_that_never_ends_is_not_held` (終わらない見出しを全部取った) |
| `Hold::grow` のトークンの量の検査を外す | `one_tokens_uploads_hold_no_more_than_its_room` |

## 確かめたこと

重いコマンドは、どれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0` で包んだ。target はディスク (`apps/backend-rs/target`)、`check-pack-crates.sh` の作業場所も `TMPDIR` でディスクに置いた。

- `cd apps/backend-rs && cargo test --workspace --locked --no-fail-fast`: router 403 (前は 396)・core 307・llm-wire 99・client 11・contract 13・image 7+7・凍結の写し 186 (ignore 1)+3、失敗 0。`router/src/turns` の試験 (凍結の写しのハーネスが置き場のファイルを読む・書く道) も通る。
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。依存は足していない (`Cargo.lock` は変わらない)。
- `scripts/check-pack-crates.sh`: 通過。
- `cd chat/apps/backend-rs && cargo check --workspace --locked --all-features --all-targets`: 通過 (`chat/` は変えていない)。
- `python3 -P scripts/check-doc-links.py` (切れたリンク 0)・`python3 -P scripts/check-code-doc-refs.py` (通過)・`python3 -m unittest discover -s scripts/tests` (24 件)。
- 上の「測定」の実行ファイルでの確かめ (debug の `ai_router`、`data_dir` はディスク)。dev の実機 (`ai-router-dev`) は触っていない。

## 残したこと

- **要求が運ぶファイル (`inputs::read_form`) の multipart。** `/v1/audio/transcriptions`・`/v1/ocr`・`/v1/faces`・`/v1/clip/image` などは、まだ `Multipart` を `Gauged` なしで読む。見出しの終わらない本文が、その道の上限 (文字起こしは `max_file_mb` + 1 MiB) までメモリに積まれる。何も来ない時間の上限も無い。トークンごとの量の縛りも無い (既定では `uploads_per_token` 4 × `max_file_mb` が `spool_mb` の既定と同じなので、1 つのトークンが一時の領域を全部取れる)。V1a の範囲 (`/v1/files`) の外なので直していない。`Gauged` と `within` を `read_form` に当てれば同じ形で直る (V1 の残り)。
- **持ち主の量の数え方。** `used_by` は持ち主の行を数える (1 人が 10 万行で 32.79 ms)。AI-Router には、チャットの `files_per_token` に当たる数の上限が無いので、小さなファイルを積めば 1 人の行は `files_bytes` の範囲で増える (V1 の残り)。
- **`GET /v1/files` の `has_more`。** 200 件を超えても `false` (V1 の行の注記のまま。チャットは 1 件多く読んで決める)。
- **ファイルの権限を起動で合わせる (`hold_private`)・置き場の印のファイル。** チャットにはあるが、AI-Router の置き場は `data_dir` の下に決まっていて、運用者が場所を選ばないので写していない。
