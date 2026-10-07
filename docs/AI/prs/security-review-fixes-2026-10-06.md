# セキュリティの精査の修正 (2026-10-06〜)

[security-review-2026-10-06.md](../research/done/security-review-2026-10-06.md) の SR-n を直した記録。
方針と進捗は [security-review-fixes-2026-10-06.md](../plan/done/security-review-fixes-2026-10-06.md)。
段ごとに節を足す。

## 段 1: 未認証で届く口 (2026-10-06)

SR-2・SR-3・SR-83・SR-7・SR-11 を直した。
前の 3 件は同じ型で、認証の前に本文を読んでいた (axum の `Bytes`・multipart の `field.text()`・FastAPI のモデル引数)。
どれも「断る判定を全部済ませてから、上限つきで読む」形にそろえた。

| SR | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SR-2 | c9946dc5 | WOPI の PutFile を `Request` で受ける。share_ の判定・トークン・inode・`check_writable`・競合 (PA-80) を本文に触れずに済ませ、Content-Length が `BODY_LIMIT_FILE` を超えれば読まずに 413。本文は `StagedBody` でストリームのまま一時ファイルへ書き、上限を超えたら 413 で捨てる。差し替えは `replace_file_contents_from_file` を spawn_blocking で呼ぶ。Caddy の /api/wopi に `1GiB` の上限 | `api/wopi.rs`、`api/upload.rs` (`StagedBody` を WebDAV から移して上限の引数を足した)、`api/webdav.rs`、`api/mod.rs`、`async-setup.sh` |
| SR-3 | 128ec8ca | 共有へのアップロードは、multipart を読む前に `load_public_share_record` (共有の機能・存在・期限・パスワードの Cookie) と allow_write を確かめる。制御の欄は `read_control_field` で 8 KiB (`UPLOAD_CONTROL_FIELD_LIMIT`) まで読み、超えたら 413。認証つきの `upload_file` も同じ関数で読む | `api/shares.rs`、`api/upload.rs` |
| SR-83 | af46286a | encode-text を `Request` で受け、トークンとモードを確かめてから `_read_capped_body` で 1 MiB まで読む (Content-Length の超過は読まずに 413、chunked は上限で 413)。JSON でない・形が違う本文は 400 | `apps/ai-worker/main.py` |
| SR-7 | a4a6e5f0 | セットアップサーバーが起動時に 32 バイトの乱数のトークンを、設定 DB の隣の `setup-token` に 0600 で書く。POST の 3 つ (/api/setup・/api/setup/favicon・/api/google-drive/oauth/start) は `X-Setup-Token` が合わなければ 403。Caddy の /api/setup は、送信元が 127.0.0.1 / ::1 でなければ 403。ウィザードにトークンの欄を足した | `bootstrap/setup.rs`、`bootstrap/google_oauth.rs`、`main.rs`、`async-setup.sh`、`SetupWizard.tsx`、`configService.ts`、翻訳 2 つ |
| SR-11 | 6637c1d1 | cool.html の data-host を決める処理を `public_socket_origin` にまとめた。`app_ws_origin` は、そのホストが要求の X-Forwarded-Host (無ければ Host) と同じときだけ使う。大文字・小文字と、スキームの既定のポートの違いは無視する | `api/system.rs` |

### 方針の表と違うところ

- **SR-2: ルートの `DefaultBodyLimit` を外した**。`Request` で受けると axum の抽出の上限は効かない。上限は `put_file` が `BODY_LIMIT_FILE` を自分で数える。ルートの層を残すと、効いているように読めてしまうので、外して理由をコメントに書いた。
- **SR-3: 「数 KB」は 8 KiB にした**。フォルダごとのアップロードの `path` は深い相対パスになり、PATH_MAX は 4096 バイトなので、その 2 倍にした。読み取りの失敗を黙って捨てていた (`if let Ok`) のもやめ、400 / 413 で返す。
- **SR-7: Caddy のループバックの制限は /api/setup だけ**。Drive の OAuth の開始 (/api/google-drive/oauth/start) は、通常の稼働中も管理者の設定画面が同じ経路を使う。Caddy からはセットアップ中かどうかが見えないので、こちらはトークンだけで守る。
- **SR-7: status と defaults はトークン無しで読める**。ウィザードはトークンの入力より前にこれを読むため。defaults は前から秘密を返さない (PA の修正)。外からは Caddy が 403 にする。status はトークンのファイルの場所を返し、ウィザードのヒントに出す。
- **SR-7: ログにはトークンを出さない**。journal を読める人に渡らないよう、出すのはファイルの場所だけにした。

### テスト

- SR-2: `a_put_file_is_refused_before_its_body_is_read` (`api/wopi.rs`)。実のルーターに、読まれたら印を付ける本文で PutFile を送る。トークン無し・偽のトークン・share_・書けない利用者・Content-Length の超過のどれも、本文を読まずに断ることを確かめる。`a_put_file_replaces_the_contents_in_place` は通る保存が同じ inode と uuid のまま中身を差し替えること、`a_staged_body_past_its_limit_is_refused` (`api/upload.rs`) は上限ちょうどは通して 1 バイト超えを 413 にすること。
- SR-3: `a_share_upload_checks_the_share_before_reading_the_body` (`api/shares.rs`)。無い共有 (404)・読み取り専用 (403)・パスワードの Cookie 無し (401) は本文を読まずに断り、Cookie があれば読み進めること。上限を 1 バイト超えた path が 413 になること。`a_control_field_past_its_limit_is_refused` (`api/upload.rs`) は欄の読み取りの境目。
- SR-83: `tests/test_encode_text_api.py` に 3 本。トークン無しの JSON でない本文が 422 ではなく 403 になること (本文より先にトークンを見ている)、上限を超えた本文が Content-Length 付きでも chunked でも 413 になりモデルを呼ばないこと、形の違う本文が 400 になること。dev のコンテナの ai-worker の venv (`/var/lib/rag-system/dev/ai-worker-venv`) に pytest は無いので、`python -m unittest discover -s tests` で回した (108 件)。
- SR-7: `setup_changes_need_the_one_time_token` (`bootstrap/setup.rs`)。トークンのファイルが 0600 で中身が一致すること、トークン無し・誤りでは 3 つの POST が 403 で設定が main に渡らないこと、status は開いていること、正しいトークンなら設定が渡ること、起動し直すとトークンが変わること。フロントは `configService.test.ts` に 3 本 (ウィザードの 3 つの要求にトークンが付き、runtime では付かない。status からファイルの場所を受け取る)。Caddy の断片は、関数で生成したものを dev のコンテナの `caddy validate` に通し、`respond` が `reverse_proxy` より前に並ぶことを `caddy adapt` で見た。
- SR-11: `app_ws_origin_is_used_only_for_the_requests_own_host` (`api/system.rs`)。同じホストなら (大文字・:443 付きでも) app_ws_origin のスキームで組み、外部のホスト・後ろに別のドメインを付けたもの・別のポートは捨てること。X-Forwarded-Host が無ければ Host と突き合わせること。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (786 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、フロントの `pnpm lint` (エラー 0)・vitest 全件 (1291 件)・`tsc -b`、`bash -n async-setup.sh` とコンテナ側のヒアドキュメント、`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`。settings_table は触っていないので、settings-reference.toml の再生成は要らない。

### 次のセットアップで確かめること

dev のサービスは再起動していない。バックエンドの release バイナリ・ai-worker・Caddy は、どれも次のセットアップ (か再ビルドと再起動) で新しいものになる。

- **SR-2**: Collabora で文書を開いて保存し、PutFile が 200 で返って中身が変わること。大きめの文書 (数十 MB) も保存できること。Caddyfile の `handle /api/wopi*` に `max_size 1GiB` が入っていること。
- **SR-3**: 書き込みを許した共有へのアップロード (フォルダごとのアップロードを含む) が通ること。パスワード付きの共有で、解錠の前は 401 になること。
- **SR-83**: 写真の意味検索 (encode-text を呼ぶ) が今までどおり返ること。
- **SR-7**: 設定を欠いてセットアップモードで起動したとき、設定 DB の隣に root の 0600 の `setup-token` ができ、ログにその場所が出ること。LAN の別の機械から開くと /api/setup が Caddy で 403 になること。SSH のトンネルで 127.0.0.1 から開き、トークンを入れれば完了でき、完了後にファイルが消えること。LXD の proxy が PROXY protocol を送らない構成だと全員が 127.0.0.1 に見えるので、そのときはトークンだけが守りになる。
- **SR-11**: dev (Caddy → Vite → バックエンド) で Collabora の文書が開き、WebSocket がつながること。外側に TLS の終端がある構成では、data-host が wss になること。外側のプロキシが Host を書き換える構成では、app_ws_origin が一致せず転送ヘッダの値になる。そこで ws / wss がずれたら、外側のプロキシに X-Forwarded-Proto を渡させる。

## 段 2 (フロント) (2026-10-06)

段 2 のうち、フロントだけで閉じる SR-1・SR-6・SR-40・SR-77・SR-78・SR-79 を直した。
SR-39・SR-14 (バックエンド) は別に直す。
どれも「ファイルや相手やモデルが決めた値を、アプリのオリジンで解釈させない」直しで、値の行き先を許可リストか、解釈されない形 (テキストのノード・`data:`・octet-stream) に変えた。

| SR | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SR-1 | 132beaca | クエリの検査を `public/emulator-params.js` の `resolveEmulatorParams` に切り出し、emulator.html はその結果だけを EmulatorJS に渡す。system は既知のコア名と別名の固定の集合だけ (`Object.prototype` の名前も通さない)。rom は同じオリジンの `/api/fs/files/` と `/api/v1/public/shares/` だけで、URL として解いた後の path と query を渡す。外れたら起動しない | `public/emulator-params.js` (新規)、`public/emulator.html`、`utils/fileUtils.ts` (`ROM_SYSTEMS` を export) |
| SR-6 | 0af7a7af | `GrowiMarkdownPreview` に `allowImageSrc` を足し、チャットの 3 か所 (回答・途中の回答・サブエージェントの報告) が `isLocalImageSrc` (同じオリジン・`data:`・このオリジンの `blob:`) を渡す。拒まれた画像はその URL へのリンク (文字は alt か URL) で出し、リンクの中では文字だけにする。同じ判定を回答の中の PlantUML と Mermaid にも掛けた | `Markdown/imagePolicy.ts` (新規)、`Markdown/GrowiMarkdownPreview.tsx`、`AIChat/AIChat.tsx`、`AIChat/ToolTraceView.tsx`、翻訳 2 つ |
| SR-40 | b514d535 | `blobType.ts` を足した。blob: に付けてよい型はラスター画像 (jpeg・png・gif・webp・bmp) だけで、ほかは `application/octet-stream`。.eml の添付は常に octet-stream (表示しないので型は要らない)。.svg.gz は `data:` URL で `<img>` に渡す | `utils/blobType.ts` (新規)、`EmailPreview.tsx`、`MsgPreview.tsx`、`GzipPreview.tsx` |
| SR-77 | 6d40f0e4 | `htmlPreviewSrcDoc.ts` の「文書の先頭 (先頭の doctype の直後) に置く」処理を `withLeadingMeta` に切り出し、メールの srcDoc も使う。doctype・html・head・body のどれも無い断片だけは、今までどおり標準モードの殻で包む | `utils/mailSrcDoc.ts`、`utils/htmlPreviewSrcDoc.ts` |
| SR-78 | 780e579d | 名前札を Monaco のコンテンツウィジェットにし、名前はノードの `textContent` に入れる。位置は y-monaco と同じ読み方 (awareness の `selection.head`) で、awareness の変化と編集のたびに置き直す。`<style>` に入るのは選択とキャレットの規則だけで、許可リストを通った色とクライアントの id から作る。`escapeCssContent` は消した | `Code/collabCursors.ts` (新規)、`Code/CollaborativeMonacoEditor.tsx`、`index.css` (`.collab-name-tag`) |
| SR-79 | d0c0933d | `svgSanitize` の href・xlink:href・src は、リンク (`<a>`) 以外では `#` で始まる文書内の参照だけを残す。style 属性や fill などの `url()` も、`#` 以外を指すものは属性ごと落とす (@import・image-set・CSS のエスケープも)。この CSS の判定 `cssFetchesOutside` は SR-6 の Mermaid の掃除と共有 | `utils/svgSanitize.ts`、`Markdown/imagePolicy.ts` |

### 方針の表と違うところ

- **SR-1: rom は「/api/ の経路」より狭くした**。アプリが渡す rom は、ファイルの内容 (`/api/fs/files/<uuid>/<名前>`) と共有の内容 (`/api/v1/public/shares/<token>/content`) の 2 つだけなので、その 2 つの接頭辞に絞った。emulator.html に meta の CSP は足していない。EmulatorJS はコアを `blob:` のスクリプトとして動かすので、CSP で `blob:` を許すほかなく、この経路の守りにならない。
- **SR-6: チャットの PlantUML と Mermaid にも同じ判定を掛けた**。どちらも回答の中で自動で外へ取りに行く画像で、表の「チャットの回答の画像」に入ると判断した。
  - PlantUML は図の本文がそのまま URL になる。既定のサーバーは plantuml.com で、モデルが書いた本文が開いただけで外へ出る。そこで、サーバーが別のオリジンなら自動で描かず、本文と「PlantUML 図を開く」リンクを出す。チャットの PlantUML の図は、同じオリジンに PlantUML を置いた構成でないと、その場では描かれなくなった。ファイルのプレビューは今までどおり描く。
  - Mermaid は `A@{ img: "https://..." }` を `<image href>` に描き、`style`・`classDef` の値を style 属性と図の `<style>` に入れる。チャットでは、`#` 以外を指す参照を外し、外へ取りに行く `<style>` は丸ごと落とす。Mermaid が自分で書く `<style>` は `url(#...)` しか使わないので、落ちるのは URL を書かせた図の色だけ。
- **SR-40: SVG は「許可リストの型」ではなく `data:` URL にした**。`image/svg+xml` はそれ自体が文書の型なので、blob: で許せる型に入れられない。`<img>` で SVG を描くには型が要るので、オリジンを持たない `data:` URL で渡す。
- **SR-79: リンクは `#` 以外も残した**。`<a>` は押すまで何も取りに行かないので、`#`・`/`・http(s) を残した (調査の判断と同じ)。前は通していた `blob:` は、リンクでも落とした。

### テスト

- SR-1: `utils/__tests__/emulatorParams.test.ts`。`emulator-params.js` を node の vm で、ブラウザが渡すもの (URL・URLSearchParams) だけを与えて動かす。アプリが渡す全部のコア (`ROM_SYSTEMS` の値と `mame2003_plus`) が通ること、`../` で遡る system・未知の名前・`__proto__` などを拒むこと、別のオリジン・`//host`・`javascript:`・`/pages/`・`..` と `%2e%2e` で遡る rom を拒むこと、emulator.html がこの関数を通してクエリを読むこと。
- SR-6: `Markdown/__tests__/imagePolicy.test.tsx` (react-dom/server で描く)。外部の画像と raw HTML の `<img>` が `<img>` にならずリンクになること、リンクの中では文字だけになること、同じオリジンの画像は描くこと、`allowImageSrc` 無し (ファイルのプレビュー) は今までどおりであること、PlantUML が別のオリジンなら `<img>` を出さず同じオリジンなら描くこと、`isLocalImageSrc` が `//host`・`\\host`・別のオリジンの `blob:` などを拒むこと。`Markdown/__tests__/svgResourcePolicy.test.ts` (jsdom) は Mermaid の SVG から外部の image・style 属性・`<style>` が消え、`url(#...)` とリンクは残ること。
- SR-40: `utils/__tests__/blobType.test.ts`。SVG・HTML・XML・JS などが型を持たないこと、SVG の `data:` URL が元のバイトに戻ること、EmailPreview と GzipPreview がメールの型や `image/svg+xml` を Blob に渡さないこと。
- SR-77: `utils/__tests__/mailSrcDoc.test.ts` に 3 本 (jsdom で解く)。`<head>` より前の画像・コメントや属性の中の `<head`・先頭の doctype のどれでも、meta が head の中で画像より前にあること。直す前の実装では 3 本とも落ちる形にした。
- SR-78: `Code/__tests__/collabCursors.test.ts` (jsdom)。キャレットの CSS に `content` が無いこと、改ページと `}` を含む名前が `textContent` にそのまま入って head に何も足さないこと、エディタのソースが名前をスタイルシートに書かないこと。
- SR-79: `utils/__tests__/svgSanitize.test.ts` に 3 本。外部の image・feImage・use と `blob:` が消え `#pad` は残ること、外へ取りに行く CSS (エスケープを含む) が消え `url(#m)` の mask と clip は残ること、リンクは web の住所を残し image は残さないこと。
- 段の終わりに dev のコンテナで `pnpm test` (123 ファイル・1,294 件) と `pnpm lint` (エラー 0)、ホストで `tsc -p tsconfig.app.json --noEmit` を通した。

### 確かめていないこと

ブラウザでは動かしていない。dev のサービスも再起動していない (フロントは Vite の dev サーバーなので、ページを開き直せば新しいコードになる)。

- **SR-1**: ROM (.nes など) と、ZIP の ROM を共有リンクからも開いて、エミュレータが今までどおり起動すること。`/emulator.html?rom=/api/fs/files/x/a.nes&system=../x` が「Missing or unsupported」の表示で止まること。本番の構成では `/emulator-params.js` が Caddy の file_server から配られること (`@app_page` の CSP が付くが、スクリプトの応答なので関係しない)。
- **SR-6**: チャットで外部の画像を含む回答がリンクで出ること、run_code の図など同じオリジンの画像は今までどおり出ること。Mermaid の図の見た目が変わらないこと (掃除は HTML として解き直して書き戻すので、図の SVG の中身は変わらないはず)。
- **SR-78**: 2 つのブラウザで同じファイルを開き、名前札がキャレットの上に出ること、1 行目では下に回ること、相手の編集と移動に付いて動くこと、相手が抜けたら消えること。見た目は前の `::after` に寄せたが、寸法は目盛り (`--space-1`/`--space-3`・`--radius-1`・`--text-2`) にそろえたので、少し変わる。

## 段 4 (と段 2 のバックエンド) (2026-10-06)

段 4 の 8 件 (SR-5・SR-71・SR-32・SR-29・SR-28・SR-33・SR-30・SR-31) と、段 2 のうちバックエンドの SR-39・SR-14 を直した。
段 4 には型が 2 つあった。ほかのファイルを読みに行く入力 (SR-5) と、上限の無い入力 (残りの 7 件) である。
SR-5 と SR-33 は前回の監査の型にならい、入口を 1 つにまとめ (`common/ffmpeg.rs`・`common/zip_open.rs`)、ほかのコードがそこを通らずに呼んでいないことをソースを読むテストで突き合わせた。

| SR | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SR-5 | fe8f25cd | ffmpeg・ffprobe の起動を `common/ffmpeg.rs` だけにした。ファイルの入力は `input_args` で `-format_whitelist <DEMUXERS> -protocol_whitelist file -i <path>` にする。ffprobe は `ffprobe(path)` が入力を受け取って作る。`DEMUXERS` は ffmpeg 6.1 と 8.0 の demuxer から、ほかのファイルや URL を開くもの (concat・hls・dash・imf・mlv・vobsub・dvdvideo)、ネットワーク (rtp・rtsp・sdp・sap)、スクリプト、デバイスと lavfi を除いた 350 個。変換・サムネイル・字幕・メタデータの ffprobe・チャットのメディア・写真の索引とプレビュー・顔の切り抜き・索引ワーカーのフレームと Whisper の前処理・起動時のベンチマーク・HW アクセラレーションの探査を、全部この入口に寄せた | `common/ffmpeg.rs` (新規)、`media_probe.rs`・`subtitles.rs`・`transcription.rs`・`metadata_extractor.rs`・`hwaccel.rs`、`api/files.rs`、`api/photos/preview.rs`、`ffmpeg_worker.rs`、`photo_index_worker.rs`、`rag_index_worker/{video,whisper}.rs`、`startup_benchmarks.rs` |
| SR-71 | 1681aa21 | 写真のプレビューの変換 (NVENC の試行と VP9 の予備で 60 分を分け合う)、apng・avif の予備と顔の切り抜きのフレーム (120 秒)、フレームレートの probe (60 秒)、exiftool の向きの読み書き (60 秒)、索引ワーカーの ffprobe (60 秒) とフレーム (120 秒) を、`common::process` のランナーに通した。HW の探査 (30 秒) と起動時の Whisper のベンチマークの前処理 (10 分) も同じ形にした | `api/photos/preview.rs`、`exif_orientation.rs`、`rag_index_worker/video.rs`、`hwaccel.rs`、`startup_benchmarks.rs`、`process.rs` (テスト) |
| SR-32 | 58bb7f0a | キーフレームの書き出し先を `$RAG_DATA_DIR/tmp/photo-index` にし、ワーカーの起動時に空にする。`select` の式で、最後に残したフレームから `1/max_fps` 秒以上空いたキーフレームだけを書く (`thin_by_rate` と同じ規則)。1 回の書き出しは 28,800 枚 (既定のレートで 4 時間分) で打ち切る。scale は幅 256 を上限にし、小さなフレームを拡大しない | `photo_index_worker.rs` |
| SR-29 | 835b5366 | policy.xml の読める coder から EPS・EPI・EPSF・PS を外し、Ghostscript の coder (PS・PS2・PS3・EPS・EPI・EPSF・EPSI・EPT・EPT2・EPT3・EPDF・PDFA・AI) を none で名指しした。`coder_for_extension` から eps・ps を消し、写真・変換・サムネイルの表からも eps を外した | `async-setup.sh`、`imagemagick.rs`、`media_types.rs`、`photo_index_worker.rs`、`api/files.rs` |
| SR-28・SR-33 | 0dc36cb2 | ZIP を開くのを `common/zip_open.rs` だけにした。末尾の EOCD と、ZIP64 の locator が指す範囲の EOCD64 を先に読み、どの候補の件数も、ファイルの大きさ / 76 バイト (ローカルと中央のヘッダの最小) と 200,000 件を超えないときだけ zip crate に渡す。アーカイブの一覧は `list_archive` に切り出し、10,000 件・名前の合計 8 MiB・名前 1 つ 4096 バイト・tar を展開して読む量 256 MiB で止める。止めたら `X-Archive-Truncated: true` を付ける。素の .tar はデータを seek で飛ばす。一覧は同時に 2 本まで | `common/zip_open.rs` (新規)、`api/files.rs`、`metadata_extractor.rs`、`rag_index_worker/documents.rs` |
| SR-30 | c29e5e38 | OOXML・ODF の部品は 1 つ 32 MiB、合計 64 MiB まで展開して読み、超えた部品は警告を残して飛ばす。`BackendClient::get_bytes` に上限を足し、Content-Length か流れてくる量で超えたら `Fetched::TooLarge` を返す。文書の原本は 256 MiB を超えたら名前だけで索引し、画像の原本は 256 MiB を超えたらバックエンドのサムネイルで説明する | `rag_index_worker/{documents,backend,ingestion,units}.rs` |
| SR-31 | 29476469 | `common::thumbnail` に `read_for_decode` (256 MiB を超える原本は読まない) と `decode_image` (1 辺 32K ピクセル・画素 512 MiB の Limits 付きの ImageReader) を足した。サムネイルの直接の復号・顔の切り抜き・写真の索引の解析用の読み込みを前者に、サムネイル・写真のプレビュー・顔の切り抜きの復号を後者にした | `common/thumbnail.rs`、`api/files.rs`、`api/photos/preview.rs`、`photo_index_worker.rs` |
| SR-39 | 4d8649dc | `/pages` は、`Sec-Fetch-Site: same-origin` で `Sec-Fetch-Dest` が script・worker・sharedworker・serviceworker・audioworklet・paintworklet・xslt の要求を、ページを引く前に 403 で断る。公開ページの応答に `Vary: Sec-Fetch-Site, Sec-Fetch-Dest` を付けた | `api/pages.rs` |
| SR-14 | 82714307 | cool.html の中継の応答ヘッダを `cool_html_response_headers` に切り出した。上流の CSP は `cool_html_csp` で `frame-ancestors` の指示だけを除き、`frame-ancestors 'self'` を足す。上流に CSP が無ければ今までどおり `frame-ancestors 'self'` だけ | `api/system.rs`、`remaining.md` (38) |

### 方針の表と違うところ

- **SR-5: dev のコンテナの ffmpeg は 8.0.1 だった**。依頼では dev の ffmpeg を 6.1.1 としていたが、6.1.1 はホスト (Ubuntu 24.04) と CI のランナーのもので、バックエンドが動く `rag-system-dev` (Ubuntu 26.04) は 8.0.1 である。`DEMUXERS` は両方の demuxer の和から作った。どちらの表にも無い demuxer (今後の ffmpeg のもの) は実行時に断る。インストール済みの ffmpeg の demuxer が全部どちらかの表に入っていることを、テスト `every_installed_demuxer_is_sorted` が確かめる。
- **SR-5: `protocol_whitelist file` も付けた**。file の入力の既定の許可 (file・crypto・data) から、さらに data と crypto を外した。
- **SR-5: image2 と mov は残した**。image2 が連番を読むのは、ファイル名に `%d` があるときで、読む先は入力と同じフォルダに限られる。プールのブロブは uuid の名前で拡張子も無いので、image2 にそもそも渡らない。名前の付いたファイルを持つ fs バックエンドでも、隣は同じバックエンドの同じフォルダになる。mov がデータ参照を辿るのは `enable_drefs` を立てたときだけで、既定では切れている。
- **SR-71: 表の 4 つに加え、HW の探査と起動時のベンチマークの前処理も寄せた**。ffmpeg・ffprobe・exiftool・ImageMagick のコマンドを作る関数が、自分で `.output()`・`.status()`・`.spawn()`・`wait_with_output` を呼ばないことを、関数ごとにソースを読むテストで確かめる。この規則に合わせるため、ベンチマークの前処理は `normalize_whisper_sample` に切り出した。変換ジョブ (`ffmpeg_worker` の `execute_ffmpeg`) は、取り消せる長い処理なので時間の上限は付けていない。
- **SR-32: 間引きに加え、枚数の上限と拡大しない scale も足した**。キーフレームの上限レートを 0 (無制限) にした構成では、間引きが効かない。そこで、1 回の書き出しに 28,800 枚の上限を付けた。後段の `thin_by_rate` は残した (同じ規則なので、ほとんど何も落とさない)。
- **SR-28: 「truncated で返す」は応答ヘッダにした**。フロントは一覧の本文を配列として読むので、本文の形を変えると壊れる。そこで、本文は配列のまま `X-Archive-Truncated: true` を付けた。フロントはまだこのヘッダを読まない (段 2 のフロントは別のセッションが触っていたので、今回は手を入れていない)。名前の長さと合計の上限、同時に 2 本までの制限も足した。tar の GNU の長い名前は tar crate が丸ごとメモリに読むので、1 本の要求で読む量の上限 (256 MiB) まで膨らみうる。同時の本数で全体を抑えた。
- **SR-33: 比だけでなく、200,000 件の上限も付けた**。zip crate は 1 件あたり約 200 バイトを先に確保する。比 (76 バイト/件) だけだと、確保はファイルの大きさの 2.6 倍まで許されてしまう。また、zip crate の EOCD の探し方 (後ろから候補を探し、locator が指す範囲で EOCD64 を探す) は複製していない。末尾の約 130 KB にある全候補と、locator が指す範囲 (4 MiB まで) にある全 EOCD64 を読み、その最大の件数で決める。zip crate が使う件数より小さく見積もることは無い。末尾の約 130 KB に EOCD が無い ZIP (コメントの後に大量のごみを付けたもの) は、zip crate なら開けても、ここでは断る。
- **SR-31: 写真の索引の解析用の読み込みも含めた**。`photo_index_worker` の `load_image_bytes_for_analysis` も、同じバックエンドのプロセスで原本を丸ごと読んでいた。
- **SR-39: `Vary` を足した**。応答の可否が fetch metadata で変わるので、ページとして取った写しをブラウザーのキャッシュがスクリプトの要求に返さないようにした。fetch metadata を送らないブラウザー (古い Safari など) は断らない。
- **SR-14: 別のオリジンへの分離は remaining.md 38 に置いた** (方針の決めたこと 2)。

### テスト

- SR-5: `common/ffmpeg.rs` に 6 本。`a_concat_list_naming_another_blob_is_refused` は、同じフォルダに uuid の名前で置いた Matroska と、それを指す `ffconcat` のリストで、素の `-i` なら中身を読めること (見本が本物であること)、入口を通すと ffmpeg も ffprobe も断ること、元のブロブは読めること。`the_media_helpers_refuse_a_concat_list` は、チャットの probe と音声の切り出し・字幕の文字起こし・サムネイルが、リストからは何も読まず、元のブロブは読めること (字幕は元のブロブから文字を取り出せることも確かめる)。`ordinary_media_still_opens` は拡張子の無い動画・mp3・PNG・字幕と `.jpg` が開けること。`the_list_leaves_out_the_demuxers_that_open_other_files`・`every_installed_demuxer_is_sorted`・`no_media_command_bypasses_the_input_guard` (ほかのコードが ffmpeg・ffprobe の名前も `-i` も書かないこと。`-i` を使うほかの道具 JxrDecApp と realesrgan は名指しで除く)。`ffmpeg_worker.rs` の `a_concat_list_converts_nothing` は、変換のコマンドがリストからは何も出さず、元のブロブは変換できること。
- SR-71: `process.rs` の `no_media_tool_is_waited_on_without_a_limit` (上の規則)。最初に流したときに、起動時のベンチマークの関数を見つけた。
- SR-32: `the_keyframe_pass_writes_only_what_it_keeps`。全フレームがキーフレームの 4 秒の動画 (100 枚) から、2 枚/秒で 8 枚だけが書かれること、間隔が 500 ms 以上で `thin_by_rate` と一致すること、32×24 のフレームが拡大されないこと、間引きを切っても上限で止まること。
- SR-29: `imagemagick.rs` の `postscript_has_no_way_to_ghostscript`。eps・ps などに coder も、サムネイルも、写真の種類も無いこと。setup の policy が Ghostscript の coder を名指しで切り、読める側に無いこと。policy の読み取りは既存のテストと共通の関数にした。policy.xml は dev のコンテナの ImageMagick 7.1.2 に `MAGICK_CONFIGURE_PATH` で読ませ、`eps:` 付きでも拡張子だけでも EPS が policy で断られ、PNG は読めることを確かめた。
- SR-28: `archive_listing_limit_tests` に 4 本。10,001 件の tar.gz が 10,000 件で truncated になること。1 MiB のゼロを含む tar.gz を読む量の上限 64 KiB で読むと、その手前の 2 件で truncated になり、上限を戻すと 3 件とも読めること。素の tar は大きなエントリを読まずに飛ばすこと。長い名前を切ること。
- SR-33: `zip_open.rs` に 6 本。普通の ZIP は開くこと。1 MiB のごみの後に 47 バイトごとに 1 件を名乗る ZIP64 の EOCD64 (zip crate の検査は通る) を断ること。疎なファイルで 200,001 件を名乗るものを断ること。locator が指す位置にある大きな件数の記録も数えること。EOCD の無いファイルを断ること。ほかのコードが `ZipArchive::new` を呼ばないこと。
- SR-30: `documents.rs` に 2 本 (上限を 1 バイト超えた部品が飛ばされ、ほかの部品は読まれること。2 つの部品で合計の上限の大半を使うと、3 つめが飛ばされること)。`backend.rs` の `a_whole_body_past_the_limit_is_not_read` は、Content-Length 付きでもストリームでも、上限を超えた本文が `TooLarge` になり、小さな本文は返ること。
- SR-31: `thumbnail.rs` に 2 本。上限を 1 バイト超えた疎な `.png` を読まず、サムネイルも作らないこと、小さな `.png` は読めること。ヘッダが幅 33,000 を名乗る BMP を、image crate の既定の上限なら復号できるのに、`decode_image` は Limits で断ること。
- SR-39: `pages.rs` の `an_app_page_cannot_load_a_published_file_as_a_script`。same-origin の 7 種の宛先が 403、cross-site の script・same-origin の document と iframe・none の document・ヘッダ無しが 200 で、`Vary` が付くこと。
- SR-14: `system.rs` の `cool_html_keeps_collaboras_csp_but_frames_only_in_the_app`。coolwsd が dev で返した CSP をそのまま入れ、ほかの指示が残り、`frame-ancestors` が 1 つで `'self'` になり、X-Frame-Options と Content-Length が落ちること。CSP が無いときと、指示の名前の大文字・小文字が違うとき。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (813 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings` (どれも dev のコンテナで)、`bash -n async-setup.sh` とコンテナ側のヒアドキュメント、`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`。settings_table は触っていないので、settings-reference.toml の再生成は要らない。

### 次のセットアップで確かめること

dev のサービスは再起動していない。バックエンドの release バイナリと policy.xml は、どれも次のセットアップ (か再ビルドと再起動) で新しいものになる。

- **SR-5**: 普通のメディアが今までどおり動くこと。変換 (動画→mp4/webm/gif、音声→mp3)、動画・音声のサムネイル、字幕の索引、チャットの音声・動画、写真の動画のプレビューとキーフレーム。iPhone の MOV と、Matroska の字幕付きの動画も見る。断られたときの変換の失敗の文言は stderr の最後の行 ("Error opening input files: Invalid argument") になる。ffmpeg の stderr の全体 (デバッグログに出るもの) には demuxer の表 (約 2 KB) がそのまま出る。
- **SR-71**: 長い動画 (1 時間超) の写真のプレビューが、60 分以内に終わるか、終わらなければプレビュー無しになること。
- **SR-32**: 動画の索引の間、`$RAG_DATA_DIR/tmp/photo-index/video-frames-*` にフレームが書かれ、終わると消えること。`/tmp` に `rag-video-frames-*` が増えないこと。
- **SR-29**: `/etc/ImageMagick-7/policy.xml` に `{PS,PS2,PS3,EPS,...}` の none の行が入り、`magick eps:a.eps out.png` が policy で断られること。.eps は写真にもサムネイルの対象にもならなくなった。前に作った .eps のサムネイルは、ファイルが変わるまで残る。
- **SR-28**: 大きな tar.gz の一覧に `X-Archive-Truncated: true` が付き、フロントには切れた一覧がそのまま出ること (切れたことの表示は、フロントで別に足す)。
- **SR-30・SR-31**: 256 MiB を超える PNG にサムネイルが作られず (否定のマーカーが残る)、画像の索引はサムネイルで説明されること。256 MiB を超える docx は名前だけで索引されること。
- **SR-39**: スクリプトを含む公開ページ (index.html と同じフォルダの .js) が今までどおり動くこと。DevTools で、その .js の要求が `Sec-Fetch-Site: cross-site` で届いていること (sandbox の不透明なオリジンから)。same-origin で届くブラウザーがあれば、公開ページのスクリプトが 403 になる。
- **SR-14**: Collabora で文書を開いて編集・保存できること。DevTools のコンソールに CSP の違反が出ないこと (特に `connect-src` の WebSocket、`img-src` の blob:)。dev では上流の CSP が `https://`・`wss://` のホストを名乗るが、`'self'` で平文 HTTP の自分のオリジンも通るはず。違反が出たら、その指示を上流の設定で直すか、`cool_html_csp` で足すかを決める。

## 段 3: AI チャットの外向きの経路と確認待ち (2026-10-07)

段 3 の 13 件 (SR-4・SR-23・SR-24・SR-25・SR-26・SR-45・SR-64・SR-65・SR-66・SR-67・SR-68・SR-69・SR-75) を直した。
中心は、くり返し出た型 2「確認待ちを通らない外向きの経路」である。
yt-dlp の事前取得、サブエージェントの委任先、MCP の「常に許可」、別のノードのモデルへの読み取りの結果。
どれも、利用者の決めていない宛先へ、読んだ内容を運べる経路だった。
直し方は 2 つに分かれる。確認待ちのカードに載せる (SR-4・SR-25・SR-26・SR-66) か、宛先をこちらで絞る (SR-23・SR-45・SR-67・SR-69) かである。

| SR | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SR-4 | 30f14972 | `yt_dlp_info`・`yt_dlp_search` は yt-dlp を起動せず、同名の kind の確認待ちのカードを返す。「実行」の後に `execute_yt_dlp_info_operation`・`execute_yt_dlp_search_operation` が取りに行き、結果を `context` で返す。ダウンロードのカードの前のタイトルの取得はやめ、カードには URL か検索式を出す。カードを作る時点の検査は形だけにし、ホスト名の解決は「実行」の後に移した。管理者の設定 `ai_chat_ytdlp_enabled` (`FS_AI_CHAT_YTDLP_ENABLED`、既定 true) でツールを一覧から外せ、オフにする前のカードも実行しない。承認後の follow-up の結果は 700 → 4,000 文字 | `ai_chat/{tools,schema,operations,fs_helpers,prompt,config}.rs`、設定の鎖 (`common/{config,app_config}.rs`・`config_store.rs`・`api/config.rs`・`bootstrap/setup.rs`・`main.rs`・`async-setup.sh`・`settings-reference.toml`)、`AIChat.tsx`・`operationFollowUp.ts` (新規)・`UnifiedConfigForm.tsx`・`types/config.ts`・翻訳 2 つ・`AI_Chat.md` |
| SR-23 | c154716c | yt-dlp に渡せるのは、許可した接頭辞の検索式か、url crate で解いた http/https の URL (正規の形) だけ (`ytdlp_target`)。スキーム無し・`//host`・大文字のスキーム・認証情報・10 進や 16 進の IPv4 も断る。`common/egress_proxy.rs` (新規) の中継を yt-dlp の起動ごとに立て、`--proxy` で渡す。中継は接続のたびにポート (80/443) と、名前を引いた全アドレスが公開のものかを確かめ、確かめたアドレスへつなぐ。私設のアドレスの判定は `is_public_address` 1 か所 | `common/egress_proxy.rs`、`ai_chat/{util,fs_helpers,tools,operations}.rs`、`async-setup.sh` (`AI_YTDLP_ALLOW_PRIVATE_URLS` の説明)、`AI_Chat.md` |
| SR-24 | 6993aa5a | MCP の状態を `status_value` に切り出し、一般ユーザーには名前・件数・エラー (中の URL は `<url>`) だけを返す。`config`・`capabilities`・組み込みの web 検索の URL は管理者だけ。`/internal/ai/status` は呼び手が管理者かを見る。チャットの metadata は誰にも一般ユーザーの形 | `ai_chat/{mcp,searxng,runtime,status_payload}.rs` |
| SR-26・SR-66 | 6905c3e2 | MCP のカード (`mcp_pending_operation`) の `preview.arguments` に送る引数を出す (秘密らしいキーは長さだけ、20,000 文字で切る)。ToolTraceView は「送る引数」として 8 行か 800 文字で畳む。カードに `approval_key` (`mcp_call:<サーバー>/<ツール>`) を持たせ、「常に許可」はそれで覚える。`approval_key` の無い `mcp_call` は即実行しない | `ai_chat/{mcp,approval}.rs`、`ToolTraceView.tsx`・`operationFollowUp.ts`・翻訳 2 つ・`AI_Chat.md` |
| SR-69 | e30e5c92 | stdio の MCP サーバーを `/usr/bin/env -u NAME ... -- <command> <args>` で起動し、`PATH`・`HOME`・`LANG` と定義の `env` 以外を外す (`stdio_launch`)。コマンドラインに載るのは名前だけ。`common/env.rs` に `environment_names` | `ai_chat/mcp.rs`、`common/env.rs`、`AI_Chat.md` |
| SR-64 | 0fc91698 | `POST /ai/chat` は `session_id` の持ち主を最初に確かめ、違えば (存在しない id も) 錠と中継表に触る前に 404 `session_not_found` | `ai_chat/runtime.rs` |
| SR-65 | 6a756619 | 確認待ちの件数と削除を `owner_uid` で絞り、上限を利用者ごとに 200 件にした | `stores/ai_chat_store.rs`、`ai_chat/safety.rs` |
| SR-67 | 7e3e6568 | `ai_client_builder` に `redirect::Policy::none()`。バックエンド・写真の索引・RAG の索引のクライアントがこれを使う | `common/http.rs` |
| SR-75 | 059e72da | `search_rag` の queries を重複を除いて 8 件に切り (`rag_queries`)、外した件数を結果に注記する。スキーマに `maxItems: 8` | `ai_chat/{rag_search,schema}.rs`、`AI_Chat.md` |
| SR-68 | c0bb7fce | GPU グループごとに、チャットのクレームが切れ目なく続いた時間を数え (`PriorityRun`)、10 分で 60 秒の休みを入れる。休みの間は立ても更新もせず、ターンのガードは自分のクレームを外す。`/ai/chat/activity` は 1 人 3 秒に 1 回まで (429)、ホルダーは利用者ごと | `ai_chat/runtime.rs`、`ai-features.md` |
| SR-45 | 457ffd95 | `RowReach` (この機械 / ほかのノード / 外部の API) を行の URL から決める。子を走らせてよい行 (`delegable_rows`) は、この機械とほかのノードの行と、会話のモデルが外部の API のときに限り同じ API の行。モデルが外部の API の行を名指ししても断る。task の公開の条件と説明の行もこれで数える | `common/config.rs`、`ai_chat/{subagent,schema,runtime}.rs`、`AI_Chat.md` |
| SR-25 | 3e252715 | LLM 行に `confirm_reads` (未設定ならほかのノードの行だけ有効)。有効な行では、ファイルを読む・探す 12 のツールと `input_files` 付きの `run_code` が kind `read_tool` のカードになる (`read_confirmation_card`、親のループと子のループの両方)。親の行が有効なら子も確かめる。承認後は `execute_read_tool_operation` が読み、16,000 文字まで渡す。設定画面の LLM 行に「読み取りの確認」(自動 / 確認する / 確認しない) | `common/config.rs`、`ai_chat/{approval,subagent,operations}.rs`、`UnifiedConfigForm.tsx`・`types/config.ts`・`operationFollowUp.ts`・翻訳 2 つ・`AI_Chat.md` |

### 方針の表と違うところ

- **SR-4: カードを作る時点では名前も引かない**。表は「確認待ちにする」だけだった。前の検査 (`validate_public_http_url`) は、カードの前にホスト名を DNS で引いていた。名前を引くだけで、モデルが名前に埋めたもの (`<読んだ内容>.attacker.example`) は相手の DNS サーバーに届く。そこで、カードの前は形だけを見て、名前は「実行」の後に引く。
- **SR-4: 承認後にモデルへ渡す結果を 700 → 4,000 文字にした**。クリックの経路では、結果がフロントの follow-up の文に乗ってモデルへ届く。700 文字では、検索の候補が数件しか入らない。ターンの中の経路 (`settle_pending_result`) と同じ 4,000 文字にそろえた。読み取りのカード (SR-25) だけは 16,000 文字 (読むツールの上限と同じ)。
- **SR-23: 検査するプロキシは入れた**。大きすぎる場合の代わりの手 (渡す前の検査だけ) にはしなかった。yt-dlp の汎用抽出器は 302 を別のホスト・別のポートへ辿る。手元の yt-dlp 2026.08.19 で、中継なしでは別のポートのサーバーに届き、中継を通すと届かないことをテストで確かめた (`ytdlp_reaches_a_redirect_target_only_without_the_proxy`)。yt-dlp は `--proxy` があると環境の `NO_PROXY` を見ず (`{'all': proxy}`、requests の `trust_env = False`)、ffmpeg にも `HTTP_PROXY` で同じ中継を渡す。中継に資格は付けていない。走っている間に同じ機械の別の利用者がポートを見つけても、通れるのは公開の web (80/443) だけで、それは中継が無くても届く先である。
- **SR-23: 検索の接頭辞は 7 つに絞った**。`ytsearch`・`ytsearchdate`・`nicosearch`・`nicosearchdate`・`gvsearch`・`scsearch`・`bilisearch`。件数は 1〜20 に丸め、`all` は断る。ほかのサイトの検索は、検索ページの URL で渡せる (中継を通る)。
- **SR-25: 既定で有効なのは「ほかのノード」の行だけ**。外部の API の行は既定で無効にした。決めたこと 5 の対象は別ノード (AI ゲートウェイ経由) で、外部の API の提供元の乗っ取りまでは前提にしていない。外部の API にも確認を掛けたい管理者は、行ごとに「確認する」を選べる。行の場所は URL だけで決め、名前は引かない (`row_reach`)。ドットの無い名前・`.local`・`.lan`・`.internal`・`.home.arpa`・`.localdomain`・`.ts.net` はほかのノード、それ以外のドット付きの名前は外部の API とみなす。
- **SR-25: フルアクセスと「常に許可」は読み取りのカードにも効く**。権限の分岐を `ApprovalPolicy` 1 か所に置く設計 (chat-agent-upgrade-2026-09-20.md) に合わせた。フルアクセスを選んだ利用者は、この守りも外したことになる。管理者は `ai_chat_full_access_enabled` でフルアクセスそのものを消せる。
- **SR-25: `task` の子は親の設定を受け継ぐ**。表には無い。親が確認の要る行で、子がこの機械の行なら、子は確認なしに読み、報告に中身を書いて親 (別のノード) に返せる。そこで、親の行が有効なら、子はどの行で走っていても読み取りを確かめる。
- **SR-26: 秘密らしいキーの値は伏せ字にするが、長さは見せる**。伏せ字だけだと、プロンプトインジェクションで読んだ中身を `token` のキーの下に入れれば、カードから隠せる。長さが見えれば、長い「トークン」に気づける。
- **SR-45: 「利用者が明示する」は、チャットのモデルにその行を選ぶこと**。表の「利用者が明示しない限り」を、新しい UI を作らずに満たした。外部の API へ委任したいときは、その API の行を会話のモデルに選ぶ。モデルが `model_id` で名指ししただけでは断る (プロンプトインジェクションでも名指しできるため)。
- **SR-65: 1 人あたりの上限を 1,000 から 200 に下げた**。利用者ごとに数えると、表の大きさは人数に比例する。1 人が抱えるカードは、普通の使い方では数件である。
- **SR-68: 休みの長さと間隔は定数にした** (10 分続いたら 60 秒、入力中の通知は 1 人 3 秒に 1 回)。設定の表には足していない。
- **SR-69: `env -i` ではなく `env -u NAME` にした**。`env -i` は環境を全部消すので、定義の `env` の値をコマンドラインで渡すほかなくなり、`ps` で読める。`-u` なら、コマンドラインに載るのは変数の名前だけで、値は rust-mcp-transport の `envs` で環境に乗る。UTF-8 でない名前の変数は外せない (rust-mcp-transport が `String` の引数しか取らない)。

### テスト

- SR-4: `tools.rs` の `yt_dlp_card_tests` に 4 本。4 つのツールが `.invalid` のホスト (引けば失敗する名前) でもカードを返し、ask ではカードのまま残ること。実行の時点で名前を引くこと。私設のアドレス・別のポート・オプションの形 (と SR-23 の書き方) はカードにならないこと。設定のオフで一覧から消え、呼び出しも既存のカードも断られること。フロントは `operationFollowUp.test.ts` (承認された結果は 4,000 文字まで、エラーは 700 文字) と `UnifiedConfigForm.test.tsx` (スイッチの描画)。
- SR-23: `util.rs` の `ytdlp_target_tests` に 3 本。断る値・通す値とその正規の形、search_source の形、本物の yt-dlp で中継の有無による 302 の行き先 (yt-dlp が無ければ飛ばす。`logging.rs` の許可リストにその 1 行を足した)。`egress_proxy.rs` に 5 本: 公開のアドレスの判定、公開の方針が loopback・別のポート・loopback に解決される名前・https の absolute-form をつなぐ前に断ること、許した宛先のトンネルと平文 HTTP (origin-form への書き換えと `Connection: close`)、302 で許さない宛先へ行けないこと (reqwest で)、手放すと止まること。
- SR-24: `mcp.rs` の `status_tests` に 3 本。args・env・URL に資格情報を書いた定義で、一般ユーザーの形に資格情報も command も出ず、URL を伏せたエラーは出ること。管理者の形には定義が残ること。組み込みの web 検索の URL。
- SR-26・SR-66: `mcp.rs` の `card_tests` に 3 本 (引数の表示と伏せ字の長さ、大きな引数の切り方、「常に許可」が 1 つのサーバーの 1 つのツールにだけ効き、素の `mcp_call` は効かないこと)。フロントは `approvalCard.test.tsx` (カードの描画・畳み・開いたとき、`collapsedArguments`、`alwaysAllowKey`)。
- SR-69: `mcp.rs` の `stdio_env_tests`。rust-mcp-transport と同じ起動 (継承 + `envs` + 引数) で `env` を表示する子を動かし、テストが置いた秘密が届かず、定義の `env` と `PATH` は届き、起動の時点にあったほかの変数が残っていないこと。値が引数に出ないこと。
- SR-64: `runtime.rs` の `session_owner_tests`。他人の会話への要求が 404 になり、中継表に何も残らず、持ち主が錠を取れること。存在しない id も 404。
- SR-65: `ai_chat_store.rs` の `one_users_cards_do_not_push_out_anothers`。
- SR-67: `http.rs` の `the_ai_client_does_not_follow_a_redirect` (307 を辿らず、転送先に要求が届かない)。
- SR-75: `rag_search.rs` の `query_cap_tests`。
- SR-68: `runtime.rs` の `chat_priority_tests` に 4 本 (10 分で休み・休みの後に戻る、リースより長い切れ目で数え直す、利用者ごとの間隔、ハンドラの 429)。
- SR-45: `subagent.rs` の `a_task_stays_on_rows_the_user_already_sends_to` と `config.rs` の `row_reach_tests`。
- SR-25: `approval.rs` の `read_confirmation_tests` に 3 本 (行ごとの既定・上書き・往復、読むツールだけがカードになり方針が効くこと、別のノードの行では親のループがカードを返して読まず、承認後に読み、この機械の行ではすぐ読むこと)。フロントは `aiEndpoints.test.ts` (`confirm_reads` の往復)・`operationFollowUp.test.ts` (読み取りは 16,000 文字まで)・`UnifiedConfigForm.test.tsx` (LLM 行だけに選択肢)。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (845 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings` (dev のコンテナで)、フロントの `pnpm lint` (エラー 0)・`pnpm test` (126 ファイル・1,304 件)・`pnpm exec tsc -b`、`bash -n async-setup.sh` とコンテナ側のヒアドキュメント、`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`、`settings-reference.toml` の再生成の差分 (無し)。

### 次のセットアップで確かめること

dev のサービスは再起動していない。バックエンドの release バイナリと backend.env は、次のセットアップ (か再ビルドと再起動) で新しいものになる。フロントは Vite なので、ページを開き直せば新しいコードになる。

- **SR-4**: チャットで「この動画の情報を調べて」「〜を検索して」がカードになり、「実行」で結果が次の返答に入ること。フルアクセスではカード無しで続くこと。ダウンロードのカードに URL か検索式が出ること。backend.env に `FS_AI_CHAT_YTDLP_ENABLED='true'` が入り、設定画面のスイッチを切るとツールが消えること。
- **SR-23**: 中継を通した yt-dlp で、YouTube の動画 (https、CONNECT) と、HLS / DASH を ffmpeg で結合する動画がダウンロードできること。ニコニコ動画の検索 (`nicosearch`)。journal に `egress proxy refused` が出たら、その宛先が正当なものかを見る (CDN が私設のアドレスに解決される構成などは、`AI_YTDLP_ALLOW_PRIVATE_URLS` でしか通せない)。
- **SR-25**: dev の P40 の行 (`100.119.12.1`) は既定で読み取りを確かめるようになった。read_file などがカードになり、「実行」で結果が次の返答に入ること。「常に許可」を押すと、そのツールはページを開いている間カード無しで走ること。信頼できるノードなら、行の「読み取りの確認」を「確認しない」にする。公開の名前 (ドット付き) で登録した AI ノードは外部の API とみなされ、既定では確かめない。そういう行は「確認する」を選ぶ。
- **SR-45**: ローカルの行で話しているとき、外部の API の行がある構成で task が出ない (ほかに委任できる行が無ければ) か、ローカルとほかのノードの行にだけ委任すること。
- **SR-68**: 長いチャットの間 (10 分を超える)、索引の進み具合がときどき戻ること。入力中に `/ai/chat/activity` の 429 がコンソールを埋めないこと (ページは 4 秒に 1 回しか送らない)。
- **SR-69**: stdio の MCP サーバー (npx で起動するものなど) が、`PATH`・`HOME`・`LANG` と定義の `env` だけで起動し、ツールの一覧が取れること。npm のキャッシュなどの変数が要るサーバーは、定義の `env` に足す。

### 気づいた別の問題

- `photo_search` の queries (と query) の件数にも上限が無い。`ranked_assets` を件数分、直列に回す (`tools.rs` の `unified_photo_records` の `per_term`)。SR-75 と同じ形だが、SR の表に無いので今回は触っていない。

## 段 5: 認証とセッション (2026-10-07)

段 5 の 6 件のうち、SR-8・SR-9・SR-47・SR-48・SR-49 を直し、SR-10 はバックエンドの部分を直した。
SR-10 のバックエンドの部分は済んだ。セットアップの完了表示は別の作業 (756071ea、async-setup.sh) の担当で、方針の表の SR-10 はこの段では ⬜ のままにしてある。
この段の欠陥は、どれも「ログインした誰か」の確かめ方にあった。
名前で引いた uid をそのまま信じる (SR-8)。失敗を数えない (SR-9)。表が空なら認証を外す (SR-47)。発行した Cookie を覚えていない (SR-48)。どのページからの接続かを見ない (SR-49)。

| SR | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SR-8 | 4f671f18 | `directory_uid_allowed` を足した。名前で引いた uid は、Authentik の LDAP の範囲 (`AUTHENTIK_LDAP_UID_START`、既定 10000、1000 未満には下げられない) の中で、0・65534・65535・4294967294・`u32::MAX` でないものだけを通す。OIDC の callback は `host_uid_for_login` で 403、WebDAV は bind が通っても `Rejected` | `api/auth.rs`、`api/mod.rs` |
| SR-9 | 4f671f18 | `webdav_login` が、送信元 (Caddy の最後のホップ、無ければ TCP の相手) で 5 分に 10 回、名前 (前後の空白を除いて小文字) で 5 分に 30 回の失敗を数える。超えたら LDAP にもキャッシュにも行かずに 429 と `Retry-After`。成功は送信元の数を消す。LDAP に届かない・遅いときは `Unavailable` で数えない。LDAP の接続・bind・search に 5 秒のタイムアウト。SMB の有効化のパスワードの確認も同じ関数を通す | `api/mod.rs`、`api/smb.rs` |
| SR-47 | 68468387 | `auth_middleware` は設定の表が空 (`Ok(None)`) なら認証を有効として扱い、一度だけ error を出す。main は起動時の `config_store.save` の失敗で exit(1) | `api/mod.rs`、`main.rs` |
| SR-48 | 8463ec0c | `auth_sessions` の表 (0001_init.sql) と `stores/session_store.rs` (新規)。Cookie の値は `v3:{32 バイトの乱数}` で、表には id の SHA-256・uid・管理者か・発行時刻・世代・IdP の `sid` を置く。`issue_session`・`resolve_session`・`end_session`。期限と世代は読むたびに今の設定で判定する。ログインのたびに期限切れの行と、利用者ごとに新しい 32 件より古い行を消す。ログアウトは行を消して管理者の付与を取り消す。フロントチャネルログアウトは、届いた Cookie の行と、`iss` が設定の issuer と同じときは `sid` の行を全部消し、付与を取り消す | `api/auth.rs`、`api/mod.rs`、`stores/{session_store,mod}.rs`、`stores/migrations/0001_init.sql`、`api/test_support.rs`、`main.rs` |
| SR-10 (バックエンド) | 410446de | `cookie_secure` は APP_PUBLIC_URL が https なら常に true (`FS_COOKIE_SECURE=false` は無視して WARN)、それ以外は今までどおり `FS_COOKIE_SECURE`。認証の Cookie 6 つを `AuthCookie` にまとめ、Secure のときは `__Host-` を付ける (`auth_cookie` が名前と Secure を一度に決める)。認証が有効で Secure でないとき、起動時に WARN。モバイルアプリは `__Host-rag_session` と `rag_session` のどちらも受け取り、保存した名前のまま WebView に注入する | `api/auth.rs`、`api/mod.rs`、`apps/mobile-app/lib/{screens/webview_login_screen,screens/server_web_screen,services/session_store,state/app_state}.dart`、`apps/mobile-app/README.md` |
| SR-49 | 56cc97e6 | `origin_is_this_site`: Origin の (ホスト, ポート) が APP_PUBLIC_URL か、要求の X-Forwarded-Host か Host (ポートが無ければ X-Forwarded-Proto の既定のポート) と同じときだけ通す。Origin の無い要求は通し、`null` は通さない。`require_same_origin` を共同編集の WebSocket のルートに掛け、upgrade の前に 403 | `api/util.rs`、`api/mod.rs` |

### 方針の表と違うところ

- **SR-8: 範囲の下限は `AUTHENTIK_LDAP_UID_START` から読むが、今は backend.env に書かれない**。settings_table のこの行の書き込み先は `c` だけで、backend は未設定として表の既定と同じ 10000 を使う。書き込み先に `b` を足すまでの間、`check-settings-registry.sh` の (e) は `scripts/settings-registry-allow.txt` の `@env-exempt` の行で外した (async-setup.sh は段 11 の作業中で触っていない)。`b` を足したらその行を消す。開始値を 10000 より下げた構成では、`b` が入るまでログインが 403 になる。
- **SR-8: WebDAV は NSS の名前を先に見る順のまま、結果の uid を範囲で切った**。順を LDAP の uidNumber 先に変えると、NSS (FUSE・SMB と同じ見方) と食い違う uid でログインできてしまう。名前がローカルのアカウントに当たるなら、パスワードが正しくても断る。
- **SR-9: 数える前にキャッシュを見ない**。キャッシュは成功した組だけを持つので、予算を使い切った後もキャッシュの組だけ通すと、当たりの推測だけが 200 になり、推測が続けられる。同じ送信元 (NAT) の正しい利用者も 5 分は 429 になるが、その方を選んだ。
- **SR-9: 名前ごとの予算は 30 回にした**。共有のパスワード (リンクあたり 200 回) より低い。WebDAV のパスワードは SSO のパスワードで、当たれば全ファイルと SMB に届くため。上限に届くと、その利用者は 5 分の間 WebDAV だけ使えない (Web の画面は使える)。
- **SR-9: SMB の有効化のフォームも数える**。表には無い。このフォームも SSO のパスワードを LDAP で確かめるので、盗んだセッションで推測に使えた。429 は画面では「有効化に失敗」の汎用の文言になる (専用の文言は足していない)。
- **SR-10: https の APP_PUBLIC_URL では `FS_COOKIE_SECURE=false` を無視する**。ログインは APP_PUBLIC_URL に戻るので、Cookie を持つブラウザは https にいる。Secure を外して効くのは、同じホストへの平文の要求に Cookie が乗ることだけで、それが SR-10 の欠陥そのものだった。
- **SR-10: `__Host-` はセッションの Cookie だけでなく、ログインの途中の Cookie (csrf・nonce・pkce・return_to) と id_token にも付けた**。別のポートのページが平文で植えられないのは、どれにも効くため。共有と公開ページのパスワードの Cookie (`share_<token>` など) は名前を変えていない (Secure は `cookie_secure` に従う)。値は HMAC で、植えても通らない。
- **SR-48: id そのものは表に置かない**。SHA-256 だけを置き、DB を読めても Cookie を作れないようにした。IdP の `sid` を ID トークンから読んで行に残し、Cookie の付かない (別サイトの iframe からの) フロントチャネルログアウトでも消せるようにした。`sid` は `iss` が設定の issuer と同じときだけ見る (OIDC Front-Channel Logout の仕様では 2 つは組で来る)。
- **SR-48: 移行は書かず 0001_init.sql を書き換えた**。今の dev の DB には `auth_sessions` が無い。dev は `FS_AUTH_ENABLED=false` で、表を使うのはログインだけなので、今は困らない。dev で認証を有効にするなら、DB を作り直すか、新しいバックエンドを起動する前に次を流す:

  ```sql
  CREATE TABLE auth_sessions (
      id_hash    TEXT    PRIMARY KEY,
      uid        INTEGER NOT NULL,
      oidc_admin INTEGER NOT NULL CHECK (oidc_admin IN (0, 1)),
      issued_at  INTEGER NOT NULL,
      generation TEXT    NOT NULL,
      oidc_sid   TEXT
  );
  CREATE INDEX idx_auth_sessions_uid ON auth_sessions(uid, issued_at);
  CREATE INDEX idx_auth_sessions_issued ON auth_sessions(issued_at);
  CREATE INDEX idx_auth_sessions_oidc_sid ON auth_sessions(oidc_sid);
  ```

- **SR-49: 検査はハンドラの中ではなく、ルートのミドルウェアにした**。`WebSocketUpgrade` の抽出はハンドラの本体より前に走るので、そこより前で断るため。Host と X-Forwarded-Host のどちらと合っても通す。dev の Caddy は X-Forwarded-Host を公開のアドレスに固定で書くので、SSH のトンネル (localhost) から開いた画面は Host の側で通る。スキームは比べない。同じホストとポートで http と https の両方を待つことはできず、プロキシの X-Forwarded-Proto は外側の TLS を知らないことがあるため。

### テスト

- SR-8: `api/auth.rs` の `only_directory_uids_can_be_logged_in_as` (範囲の境目、`AUTHENTIK_LDAP_UID_START` の上げ下げと下限、実の NSS の root・nobody・daemon が 403)。`api/mod.rs` の `a_directory_bind_only_logs_in_as_a_directory_uid`。BER を手で組んだ偽の LDAP サーバーに bind を通させ、root・nobody・daemon と、uidNumber が 0・999・65534 のものは拒み、範囲の uidNumber だけが通ること。
- SR-9: `api/mod.rs` の `webdav_login_tests` に 3 本。`a_silent_directory_times_out` (答えない LDAP が 300 ms のタイムアウトで `Unavailable`、待つ相手のいないポートも)。`failed_logins_are_throttled_before_the_directory_is_asked` (送信元の予算・名前の予算 (大文字と空白をそろえる)・障害は数えない・成功で送信元の数が消える・空の資格は LDAP に行かない)。`dav_answers_429_without_asking_the_directory` (middleware と偽の LDAP で、10 回の 401 の後は 429 と Retry-After で、LDAP への接続が増えない)。
- SR-47: `auth_middleware_tests` の `an_empty_settings_table_requires_authentication` (空の表で /api と /dav が資格なしで 401)。
- SR-48: `stores/session_store.rs` に 3 本 (引けて消える、`sid` でまとめて消える、期限切れと利用者ごとの上限の掃除)。`api/auth.rs` の `a_logout_ends_every_copy_of_the_session` (表に id そのものは無い、消した後は同じ値が通らない、旧形式の偽造は通らない、別の issuer や `iss` 無しの `sid` では消えない) と `the_front_channel_ends_the_cookies_session_and_its_admin_grant`。`auth_middleware_tests` の `a_logged_out_cookie_is_refused` (実のルーターで /api/auth/logout の後、同じ Cookie が 401)。期限と世代の既存のテストは `claims_from_row` に移した。
- SR-10: `api/auth.rs` の `https_deployments_get_secure_host_only_cookies` (https の APP_PUBLIC_URL では `FS_COOKIE_SECURE` によらず Secure、6 つの Cookie が `__Host-`・Secure・Path=/・Domain 無し・HttpOnly)。`auth_middleware_tests` の `the_session_is_read_under_the_name_in_use_only` (同じ値でも、使っていない方の名前の Cookie は 401)。モバイルの `test/session_store_test.dart` に 1 本 (名前と値の分け方)。
- SR-49: `api/util.rs` の `only_this_sites_pages_pass_the_origin_check` (別のポート・別のホスト・後ろにドメインを付けたもの・`null`・既定のポートの違い・プロキシの後ろ・トンネル)。`auth_middleware_tests` の `the_collab_websocket_refuses_other_origins_before_the_upgrade` (実のルーターを TCP で立て、手で組んだハンドシェイクで、このサイトの Origin と Origin 無しは 101、別のポート・別のホスト・`null` は 403)。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (861 件、無視 1)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings` (dev のコンテナで)、`check-settings-registry.sh` (上の `@env-exempt` の行を足した後)・`check-doc-links.py`。モバイルアプリはホストの flutter で `flutter test test/session_store_test.dart test/origin_test.dart` と `flutter analyze lib test` (問題 0)。Web のフロントは触っていない。settings_table も触っていないので、settings-reference.toml の再生成は要らない。

### 次のセットアップで確かめること

dev のサービスは再起動していない。バックエンドの release バイナリは、次のセットアップ (か再ビルドと再起動) で新しいものになる。

- **SR-8**: Authentik のふつうの利用者 (uid 10000 以上) で Web と WebDAV にログインできること。
- **SR-9**: WebDAV のクライアントに誤ったパスワードを入れると、10 回目の後は 429 と Retry-After になり、5 分たつと正しいパスワードで入れること。Authentik の LDAP outpost を止めると journal に `the directory did not answer` が出て、再開後に 429 が残っていないこと。
- **SR-10**: https の構成では Cookie の名前が `__Host-rag_session` などになり、全員が一度ログインし直すこと。モバイルアプリが https と http のどちらのサーバーにもログインでき、ギャラリーのタブが開くこと。http で認証が有効な構成では、バックエンドの起動時に `the session cookie is sent without Secure` の WARN が出ること (dev は認証が無効なので出ない)。
- **SR-47**: 設定 DB に書けない状態で起動すると、バックエンドが止まり journal に `failed to persist the system configuration; not starting` が出ること (systemd が再起動を繰り返す)。
- **SR-48**: 旧形式の Cookie は通らないので、全員が一度ログインし直すこと。ブラウザでログアウトした後、同じ Cookie を写した curl が 401 になること。Authentik でログアウトしたとき (フロントチャネル) にアプリのセッションも切れること。Authentik が ID トークンに `sid` を入れ、フロントチャネルの URL に `iss` と `sid` を付けるかは確かめていない。付けない版でも、同一サイトの構成 (既定の同じ IP の別ポート、兄弟のサブドメイン) では iframe に Cookie が付くので、その行は消える。dev で認証を有効にするなら、上の SQL か DB の作り直しが先。
- **SR-49**: dev の共同編集 (テキストファイルを 2 つのタブで開く) がつながること。SSH のトンネル (localhost) から開いた画面でもつながること。journal に `refused a WebSocket handshake from another origin` が普段の操作で出ないこと。

### 気づいた別の問題

- `AUTHENTIK_LDAP_UID_START` が backend.env に書かれない (settings_table の書き込み先が `c` だけ)。SR-8 の範囲の下限に使うので、書き込み先を `cb` にし、`scripts/settings-registry-allow.txt` の `@env-exempt AUTHENTIK_LDAP_UID_START` の行を消す。
- 同一サイトの別オリジン (同じ IP の別ポート、兄弟のサブドメイン) からの、Cookie 付きの状態を変える要求を止めるものが無い。SameSite=Lax の Cookie は同一サイトの POST にも付き、`multipart/form-data` と `application/x-www-form-urlencoded` は CORS の事前確認が無いので届く (アップロードなど、`Json` で受けないルート)。SR-49 は WebSocket だけを塞いだ。auth_middleware で、Cookie で認証した GET 以外の要求に Origin (か `Sec-Fetch-Site: same-origin`) を求める形が考えられる。SR の表に無いので今回は触っていない。

## 段 11 (構築のスクリプト) (2026-10-07)

段 11 のうち、構築のスクリプトだけで閉じる SR-41・SR-42・SR-80・SR-81・SR-82 を直し、SR-10 のセットアップ側 (完了の表示) を足した。
SR-10 はバックエンドの部分 (410446de、段 5) と合わせて両方が入ったが、方針の表の ✅ は段 5 の担当が付ける件として、ここでは付けていない。
SR-16・SR-37・SR-43・SR-44 (Rust とユニットの設計が絡む) は別に直す。
この 5 件の根は 1 つで、セットアップが root で作るものを、root 以外が読み書きできる形で置いていた。
ホストのデータディレクトリ (SR-41)、Caddy の管理 API (SR-42)、/opt/rag-system の持ち主 (SR-82)、curl の引数のトークン (SR-81)。
SR-80 はその逆向きで、root で実行するものを、確かめずに外から取っていた。

| SR | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SR-81 | 8d68af99 | `ensure_auth_header_file` が mktemp (0600) の一時ファイルに `Authorization: Bearer …` を printf (bash の組み込み) で書き、curl には `-H @<ファイル>` だけを渡す。ファイルは EXIT の trap で消す | `scripts/native-stack-dist.sh`、`scripts/web-assets-dist.sh` |
| SR-82 | 567c46dc | `unpack_repo` の tar に `--no-same-owner --no-same-permissions` を付け、umask 022 で展開する。前の木から持ち越す native-stack は、root 以外の持ち主の項目を `chown -h 0:0` で直す。作る側も `--owner=0 --group=0 --numeric-owner` で詰める | `async-setup.sh` |
| SR-41 | 620c38ef | ホスト側: `data_dir_unsafe_ancestors` が RAG_DATA_DIR の上のディレクトリ (書いたパスと、シンボリックリンクを解いたパスの両方を / まで) を見て、root と実行者以外の持ち主か、グループ・他人の書き込みがあれば止める。`claim_data_mount_root` がマウントの後にコンテナの root で `chown 0:0` する (モードはまだ変えない)。shift=true が使えず取れなければ、`volatile.idmap.current` から引いたコンテナの root の uid で `sudo chown` の行を出して止める。コンテナ側: `secure_data_mount_top` (ユニットを書いた後) が、マウント点なら 0700 にし、`setfacl -k --set` で rag-ai と ollama にだけ x を与える。ACL の無いファイルシステムでは 0711 にして警告。`acl` を基本のパッケージに足した | `async-setup.sh`、`docs/setup.md` |
| SR-42 | b67458f7 | global options に `admin unix//run/caddy/admin.sock`。caddy.service の drop-in (`admin-socket.conf`) で `RuntimeDirectory=caddy`・`RuntimeDirectoryMode=0700`。Caddyfile は root:caddy の 0640 で書く (`write_caddyfile_contents`)。reload は `reload_caddy` 1 か所 | `async-setup.sh`、`docs/setup.md` |
| SR-10 (セットアップ側) | 756071ea | `print_plain_http_warning`: APP_PUBLIC_URL が http なら、フルノードの完了の表示 (dev と本番) の最後に、Cookie が平文で流れ同じホストの別のポートにも送られる危険と、https にする手順 (TLS を終端するプロキシを前に置き、APP_PUBLIC_URL と AUTHENTIK_PUBLIC_URL を https にして流し直す) を出す | `async-setup.sh`、`docs/setup.md` (「HTTPS で公開する」) |
| SR-80 | b9b0391a | Ollama は v0.34.2 のリリースの tarball (amd64・arm64、AMD の GPU があれば amd64-rocm) を `PINNED_OLLAMA_SHA256` で照合して /usr/local に展開し、install.sh がしていた利用者・グループ・ユニットを自分で書く。yt-dlp は依存まで固定した `scripts/setup/yt-dlp-requirements.txt` (pip-compile のハッシュ付き) を `--require-hashes --only-binary :all:` で入れ、毎日の `rag-ytdlp-update.timer` を外す。Docker のイメージの既定値を `<タグ>@sha256:<索引のダイジェスト>` にし、ダイジェストの無い設定値を警告する。Docker と apt-fast の鍵を指紋で照合し (`install_apt_key`)、前に置いた鍵輪も照合する (`check_installed_apt_key`)。rustup-init 1.29.1 を sha256 で照合して動かす。run_code の像の FROM もダイジェストで固定 | `async-setup.sh`、`scripts/setup/yt-dlp-requirements.{in,txt}` (新規)、`deploy/code-sandbox/Dockerfile`、`docs/setup.md` (「固定した版とハッシュの更新」)、`docs/architecture.md`、`docs/AI_Chat.md`、`docs/settings-reference.toml` |
| (SR-8 の残り) | 6ae16a48 | `AUTHENTIK_LDAP_UID_START` の書き込み先を `cb` にし、段 5 が足した `@env-exempt` の行を消した (段 5 の「気づいた別の問題」の 1 つめ) | `async-setup.sh`、`scripts/settings-registry-allow.txt`、`docs/settings-reference.toml` |

### 方針の表と違うところ

- **SR-41: 0700 だけにはしなかった。0700 に、rag-ai と ollama の x の ACL を足した** (`ls -l` では 0710 に見える)。ホストの RAG_DATA_DIR とコンテナのマウント点は同じ inode なので、ホストで 0700 にすると、データディレクトリの下のパスを直に開く ollama (モデル) と rag-ai (tmp/index・tmp/whisper・logs/native) も入れなくなる。Docker のサービスは bind mount で自分のディレクトリだけを受け取るので、このディレクトリを辿らない。ACL の uid はコンテナの中と同じ番号でホストに見える (shift=true の idmap)。dev では ollama の 997 がホストの `lxd` (システムの利用者) と同じ番号なので、ホストの `lxd` も通れる (一覧はできない)。ログインできる利用者の uid (1000 以上) とは重ならない。
- **SR-41: 手を入れるのはホストからのマウント点だけ**。データを LXD のストレージに置く構成 (RAG_DATA_DIR が空) は、ホストの利用者から届かない。コンテナの中のモードは SR-16 で直す。
- **SR-41: 上のディレクトリの検査は OpenSSH の StrictModes と同じ厳しさにした**。グループの書き込みも、スティッキービットのある他人の書き込み (/tmp など) も止める。持ち主は root か実行者だけを通す。
- **SR-41: モードを絞るのはコンテナの install の終わり**。ホストの段 (configure_lxd_data_mount) では持ち主だけを root にする。先に 0700 にすると、前のセットアップから動いている ollama と rag-ai が、install の間 (数十分) データディレクトリに入れない。ACL を付ける利用者も、最初のセットアップでは install の途中で作られる。
- **SR-42: Caddyfile も 0640 にした**。表には無い。AI ゲートウェイを有効にすると、Caddyfile に `FS_AI_INTERNAL_API_TOKEN` を直に書く。前は 0644 で、管理 API を塞いでもコンテナのどの利用者もファイルから読めた。
- **SR-42: ソケットのモードではなく、ディレクトリ (0700) で絞った**。Caddy の `unix//path|0600` の書き方は版によって違う。Caddy 2.11.7 が作るソケットは既定で 0200 (持ち主だけが接続できる) で、ディレクトリと二重になる。
- **SR-80: 固定した版は、dev で動いている版に合わせた**。Ollama 0.34.2 (最新は 0.35.1)、Qdrant v1.19.1、Collabora 26.04.4.1.1、SearXNG 2026.9.20-2e624bed4、rustup 1.29.1、yt-dlp 2026.8.19。Valkey 9.1.2-alpine と PostgreSQL 16.15-alpine は、同じ版のタグが dev の像の後に作り直されていたので、今のタグのダイジェストにした。yt-dlp の依存は pip-compile がその時点の最新を選んだ (charset-normalizer 3.5.2・pycryptodomex 3.24.0・websockets 17.2。dev は 3.5.1・3.23.0・17.1)。Authentik の既定は 2026.5.2 のまま (dev は設定で 2026.5.6 を書いている)。
- **SR-80: yt-dlp の毎日の更新はやめた**。版を固定すると、毎日上げる仕組みと両立しない。サイトの仕様変更で古い yt-dlp が動かなくなったら、一覧を作り直してセットアップを流す (docs/setup.md の手順)。
- **SR-80: `AUTHENTIK_OUTPOST_IMAGE` はタグのまま**。LDAP のアウトポストは Authentik の worker が自分で pull する。Authentik の docker のコントローラ (`authentik/outposts/controllers/docker.py` の `up`) は、この値が動いているイメージのタグに無いとコンテナを作り直すので、ダイジェスト付きの値では作り直し続けるおそれがある。pull に失敗すると Authentik 自身の版のタグに落ちるので、ここで固定しても効き目が薄い。worker のイメージ (`AUTHENTIK_IMAGE`) はダイジェストで固定した。
- **SR-80: rustup も直した**。表には無いが、調査の本文が `sh.rustup.rs` の `curl | sh` を挙げていた。toolchain そのものは、rustup がチャンネルのマニフェストの sha256 で照合する (同じ配布元から取る値なので、配布元の侵害には効かない)。`rustup update stable` の自己更新も同じ扱いで、ここは固定していない。
- **SR-80: Caddy の鍵の照合も強めた**。前の照合は最初の `fpr` しか見ず、固定した鍵の後ろに別の鍵を足したファイルを通した。signed-by の鍵輪は中の全部の鍵を信じるので、3 つとも「固定した鍵 1 つだけ」を求める関数にした。前のセットアップが置いた鍵輪も、毎回照合する。
- **SR-80: Ollama の JetPack の runner は入れない**。install.sh は Jetson で追加の tarball を入れていたが、ハッシュを固定していないので、警告だけを出す。install.sh がしていた NVIDIA のドライバの導入もしない (コンテナではホストのドライバを使う)。
- **SR-80: 設定にダイジェストの無いイメージを書いても止めない**。管理者が選んだ値なので、警告に留めた (dev の `AUTHENTIK_IMAGE = "ghcr.io/goauthentik/server:2026.5.6"` は警告になる)。`OLLAMA_VERSION` に固定した版と違う版を書くと止まる (ハッシュを持たない版を入れる道を残さないため)。
- **SR-82: 持ち主に加えて、モードも umask 022 で絞った**。root の tar は既定でアーカイブのモードもそのまま戻すので、ホストの木にグループや他人の書き込みがあると、root の持ち物でも書けた。
- **SR-81: 標準入力ではなく 0600 の一時ファイルにした**。1 つめの curl は標準出力を python に渡しているが、標準入力は空いている。それでも、`-H @file` なら 2 つの curl とリダイレクトの扱いが今までと同じになる (curl は別のホストへのリダイレクトに `-H` の Authorization を送らない)。

### 確かめたこと

async-setup.sh 全体は流していない (dev のコンテナを作り直すため)。関数を取り出して、一時のディレクトリ・dev のコンテナの /tmp・置き換えた関数で動かした。dev の Caddy・Ollama・データディレクトリと稼働中のサービスには触れていない (一時の Caddy は別のポートと /tmp の下のソケットと XDG の場所で動かし、終わった後に止まっていることを確かめた)。

- SR-81: 両方のスクリプトの関数をそのまま読み、ローカルの HTTP サーバーへ同じ形で curl を流した。curl の `/proc/<pid>/cmdline` にトークンが無く、サーバーには Authorization が届き、ファイルが 0600 で、終了時に消えること。
- SR-82: dev のコンテナの /tmp で、ホストの uid 1000 と 0666 の項目を持つアーカイブを、前の手順と新しい手順で展開した。前は 1000:1000 の 0666、新しい手順は 0:0 の 0644 になり、持ち越した native-stack にも root 以外の持ち主が残らないこと。
- SR-41: `data_dir_unsafe_ancestors` が 0777 と 0775 の親、/tmp (1777) を含むパス、/tmp の下を指すシンボリックリンクで止まり、dev の /data/rag-system と /home/riichi の下は通ること。`secure_data_mount_top` を、マウントの判定と chown だけ置き換えて動かし、0710 と `user:ollama:--x`・`mask::--x` になること、古い ACL の項目とホストで足した既定の ACL が消えること、setfacl が使えないと 0711 と警告になること、マウント点でなければ触らないこと。dev のコンテナの tmpfs で、同じ ACL のもとで ollama が自分のサブディレクトリに書け、一番上は一覧できず、ubuntu (ホストの利用者の代わり) は中のファイルを読めないこと (0777 のときは読めた)。`volatile.idmap.current` から dev のコンテナの root の uid (1000000) を引けること。
- SR-42: Caddy 2.11.7 (GitHub のリリース、digest で照合) を dev のコンテナの /tmp に置き、関数が出す global options で: validate が通る、待ち受けは Unix ソケットとサイトだけ、caddy の利用者は管理 API を使え ollama と ubuntu は接続できない (今の dev の 2019 番には ollama から `GET /config/` が 200 で届く)、caddy の利用者の `caddy reload` で設定が変わる、TCP の管理 API で動く Caddy にソケットの設定で reload すると失敗してサイトは前のまま。一時の systemd ユニット (User=caddy・RuntimeDirectory・ExecReload) で `systemctl reload` が通り、止めるとディレクトリが消えること。`write_caddyfile` を書き込み先と reload だけ置き換えて動かし、フルノード (ゲートウェイ付き) と AI ノードの Caddyfile が validate を通り、`caddy adapt` の `admin.listen` がソケットであること。
- SR-10: 関数を取り出して、http の URL (IPv4・IPv6・ポート無し・大文字のスキーム) でホストの表示が合うこと、https では何も出さないこと。
- SR-80: 鍵: 3 つの鍵を取り、指紋が固定値と合うこと。別の鍵を足したファイル・別の鍵・前に置いた鍵輪の食い違いで止まり、偽のファイルは書かないこと。armored と binary の書き分け。dev の今の 3 つの鍵輪は固定値と合う (次のセットアップで止まらない)。Ollama: 固定値をリリースの digest と `sha256sum.txt` の 2 か所で突き合わせ、tarball の先頭の `bin/ollama` が dev の 0.34.2 と同じ大きさであること、3 つの URL が取れることを見た (1.4 GB の本体は取っていない)。`install_ollama_tarballs` を偽の tarball で、/usr/local と /var/tmp を差し替えた名前空間で動かし、古い runner が消えて新しいものと rocm が入ること、ハッシュが違えば今のものに触れずに止まり、作業場所が残らないこと。rustup: rustup-init を取って照合し、動くこと、ハッシュが違えば止まること。yt-dlp: 一覧を dev のコンテナ (Python 3.14、同梱の pip 25.1.1) の一時の venv に入れ、yt-dlp 2026.08.19 が動くこと。1 つの依存のハッシュを全部変えると、何も入れずに止まること。`install_yt_dlp` が 2 回目は作り直さず、一覧が変わると固定の外のパッケージごと作り直し、一覧が無ければ止まること。イメージ: ダイジェストはレジストリの索引で取り、amd64 と arm64 を含むこと。Qdrant・Collabora・SearXNG は dev の手元の像と同じダイジェストであること。`docker compose config` が全部の参照を受け付け、`warn_unpinned_images` が既定値では黙り、dev の Authentik の値では警告すること。
- 検査: `bash -n async-setup.sh` とコンテナ側のヒアドキュメント、`check-settings-registry.sh` ((a)〜(f) すべて OK)、`check-proxy-routes.sh`、`check-doc-links.py`、`settings-reference.toml` の再生成 (SR-80 と SR-8 の残りで既定値と説明が変わった)。

### 次のセットアップで確かめること

dev のサービスもセットアップも流していない。どれも次のセットアップで効く。

- **SR-41**: ホストで `stat /data/rag-system` が root:root の 0710、`getfacl /data/rag-system` に ollama (997) と rag-ai の uid の `--x` と `mask::--x` があること。ホストの riichi で `ls /data/rag-system` が Permission denied になること。コンテナで Ollama がモデルを読めること、rag-ai のサービス (索引ワーカー・whisper・埋め込み) が tmp/index・tmp/whisper・logs/native に書けること、Docker のサービス (Qdrant・PostgreSQL・SearXNG と Valkey・Authentik) が起動すること。journal に Permission denied が出ないこと。中を見る手順 (sqlite3 の代わりの python3 など) は `lxc exec` の中なので変わらない。
- **SR-42**: コンテナで `ss -lx` に `/run/caddy/admin.sock` があり、`ss -lnt` に 127.0.0.1:2019 が無いこと。`/etc/caddy/Caddyfile` が root:caddy の 0640 で、`/etc/systemd/system/caddy.service.d/admin-socket.conf` があること。セットアップのログで、最初の reload が失敗して restart で移ること (2 回目のセットアップからは reload で通ること)。手で `systemctl reload caddy` が通ること。
- **SR-80**: Ollama が 1 回だけ取り直され (印が無いので、1.4 GB)、`ollama --version` が 0.34.2、`/usr/local/lib/ollama/.rag-system-tarballs` に版とハッシュがあり、チャットとキャプションが動くこと。yt-dlp の venv が作り直され、`yt-dlp --version` が 2026.08.19、`systemctl list-timers` に rag-ytdlp-update が無いこと。YouTube の動画の情報・検索・ダウンロード (段 3 の中継つき) が動くこと。Qdrant・Collabora・SearXNG は手元の像を使い、Valkey と PostgreSQL は同じ版の新しいビルドを pull すること。dev の `AUTHENTIK_IMAGE` は警告になるので、固定するなら rag-dev.toml に `AUTHENTIK_IMAGE = "ghcr.io/goauthentik/server:2026.5.6@sha256:ed120caf710ccf82ef0026f0bc74e51615bc95ebff228a7a2d6fc60c441c3868"` と書く (このダイジェストはレジストリと dev の手元の像の両方で確かめた。`AUTHENTIK_OUTPOST_IMAGE` はタグのまま)。鍵の照合で止まらないこと。dev は cargo があるので rustup-init は走らない (新しいコンテナで確かめる)。
- **SR-82**: dev では、セットアップの最後に dev のソースのマウント (ホストのリポジトリ、uid 1000) が /opt/rag-system に戻る。dev のマウントを外した状態か本番の構成で、`find /opt/rag-system \( ! -uid 0 -o ! -gid 0 \) -print -quit` が何も出さないこと。
- **SR-81**: gh が無い (か未ログインの) ホストで GITHUB_TOKEN を設定して native-stack と web-assets を取れること。
- **SR-10**: http の構成で、完了の表示の最後に WARNING の節が出ること。

### 気づいた別の問題

- ai-worker の venv の構築 (`pip install --upgrade pip wheel setuptools` と `install_worker_requirements.py` が入れる torch など) と、dev の段のヒアドキュメントの同じ処理は、PyPI から版を固定した範囲でハッシュなしに root で入れる。run_code の像の `pip install` も版だけでハッシュが無い。SR-80 の表に無いので触っていない。torch は GPU ごとに wheel のインデックスを選ぶので、yt-dlp と同じ形 (pip-compile のハッシュ付き) にするには、インデックスごとの一覧が要る。
- dev のモードでは、/opt/rag-system がホストのリポジトリのマウント (コンテナの ubuntu、uid 1000 の持ち物) になる。SR-82 と同じ形だが、dev がソースを書き換える前提の作りなので触っていない。
- 8d68af99 (SR-81) のコミットメッセージは、件名と本文の間の空行が抜け、本文が件名に続いている。push 済みなので直していない。

## 段 6: ファイル API と共同編集 (2026-10-07)

段 6 の 11 件 (SR-12・SR-13・SR-50〜SR-56・SR-73・SR-87) を全部直した。
この段の欠陥は、どれも「一度見た権限を信じ続ける」か「見えないものと書けないものを分けない」形だった。
共同編集の接続と要約の SSE は、接続のときにしか権限を見なかった (SR-52・SR-73)。
/relative は所有者を作者とみなした (SR-12)。
見えない inode に 403 を返し、存在を教えた (SR-54)。
Cookie の付いた要求は、どのページから来たかを見なかった (SR-87)。

| SR | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SR-13 | 641dd954 | `get_audit_logs` に uid の引数を足し、SQLite が `WHERE uid = ?` で絞る。limit は i64 に収まらなければ `i64::MAX` にした (usize::MAX が -1 = 無制限になっていた)。GET /logs と logs/events は limit を 1〜1000 に切り、`spawn_blocking` で読み、失敗は 500 で返す。`idx_audit_uid (uid, id)` を足した | `api/logs.rs`、`common/metadata.rs`、`stores/metadata_store_sqlite.rs`、`storage/{routing_metadata_store,object_storage_backend,google_drive_backend,local_fs_backend}.rs`、`stores/migrations/0001_init.sql` |
| SR-51 | 46665654 | ルートのミドルウェア `util::require_admin` を足し、system/stats・system/services・system/office-status に掛けた。ai/status は一般ユーザーに `user_status_payload` を返す。チャットの切り替えの行 (url を除く)・既定のモデル・MCP (SR-24 の公開部分)・写真の有効だけで、探りは走らせない。フロントの `ChatModelOption.url` は任意にした | `api/util.rs`、`api/mod.rs`、`ai_chat/status_payload.rs`、`ai_chat/provider.rs`、`AIChat/AIChat.tsx` |
| SR-50・SR-53・SR-54 | 0ca627e2 | SR-54: `util::write_denial` (書けるなら None、見えて書けないなら 403、見えないなら 404) を足し、書き込みの検査を置き換えた。link-status・サムネイル・アーカイブの取り出し・update_acl は、見えないものに 404。SR-50: `parent_id = 0` の DELETE は管理者だけ (見えなければ 404、見えても 403)。SR-53: `inode_for_viewer` が、子孫からだけ見えるフォルダ (`util::seen_only_through_descendants`) の ACL と xattr を空にする | `api/files.rs`、`api/util.rs`、`api/{upload,convert,ai,pages,editor_collab}.rs` |
| SR-55 | 4ca45b68 | shares.rs の `attachment_disposition` を util に移し、変換結果のダウンロードも使う (ASCII の filename と元の名前の `filename*`)。値が作れなくても panic せず `attachment` だけにする | `api/convert.rs`、`api/util.rs`、`api/shares.rs` |
| SR-73 | b97d19ab | `stream_summary_events` は、そのファイルの SummaryUpdate が来るたびに inode を引いて `check_visible` をやり直し、見えなければ `map_while` で流れを終える | `api/system.rs` |
| SR-52・SR-56 | 6a56ad05 | SR-52: `CollabBroadcastEvent::AccessChanged` (クライアントには送らない) を足した。FsEvent の見張りが AclUpdated・AttributesChanged・FileDeleted を受けると、そのファイルのセッションに流す。各接続は、それを受けたとき・取りこぼしのとき・60 秒ごとに `check_writable` をやり直し、外れたら close コード 4403 で閉じる。SR-56: 接続は upgrade の前に uid とアカウント名 (`CollabIdentity`) を持つ。`stamp_awareness` が awareness の各状態の `user` を、セッションの name・uid と、クライアントが選んだ color・clientId だけにしてから保存・中継する。フロントは 4403 で `revoked` になって再接続せず読み取り専用にし、名前札は `peerName` で `user.name` だけを読む | `api/editor_collab.rs`、`api/mod.rs`、`Code/{collabSession,collabCursors}.ts`、`Code/CollaborativeMonacoEditor.tsx`、翻訳 2 つ |
| SR-87 | c0cb84fa | `util::request_is_from_this_site`: `Sec-Fetch-Site: same-origin` なら通し、そうでなければ Origin を `origin_is_this_site` (SR-49 と同じ。Origin の無い要求は通す) と `FS_CORS_ALLOWED_ORIGINS` で見る。`auth_middleware` の `refuse_cross_site_change` が、GET・HEAD・OPTIONS 以外で外れた要求をハンドラの前に 403 にする。セッションの Cookie の分岐と無認証モードの分岐に掛けた | `api/util.rs`、`api/mod.rs` |
| SR-12 | 00a45bd3 | inodes に `content_writer_uid` を足し、`MetadataStore::get_content_writer` / `note_content_writer` を足した。/relative の 2 人目の主体を、最後に中身を書いた uid (記録が無ければ所有者) にした。中身を書く入口 (PUT・アップロード・WebDAV・WOPI・共同編集・AI チャットの編集・複製・FUSE) で記録する | `api/{files,upload,webdav,wopi,shares,editor_collab,util}.rs`、`ai_chat/operations.rs`、`common/metadata.rs`、`stores/metadata_store_sqlite.rs`、`storage/{routing_metadata_store,object_storage_backend}.rs`、`vfs/{file,attr,def}.rs`、`stores/migrations/0001_init.sql` |

### 方針の表と違うところ

- **SR-13: logs/events の流れも SQL で絞った**。前は全員の行を 200 件読んでから自分の行を残し、カーソルを全員の行で進めていた。SQL で絞るので見えない行は読まず、カーソルは自分の行で進む。
- **SR-51: ai/status は「URL とエラー文を消す」ではなく、一般ユーザーに要るものだけを組む形にした**。一般ユーザーの画面 (チャット) が読むのは `models.chat` だけだった。消す方式だと、探りの結果に新しい欄が増えるたびに漏れる。一般ユーザーの要求では Qdrant・AI ワーカー・Ollama を探らないので、外への要求も減る。チャットの行の `group` は残した (切り替えの一覧に出している)。MCP は SR-24 の公開部分のまま (エラー文は URL を伏せて返す)。
- **SR-53: 部分木の合計の大きさも出さない**。調査の本文が挙げていた。子孫からだけ見えるフォルダでは、行の大きさのまま返す。
- **SR-54: 表の 5 つの経路より広く直した**。連番の inode 番号を取る経路 (create_directory の親・batch-move と batch-copy の行き先・update_acl・アップロードの親) で同じ形が残っていた。uuid の経路 (変換と高解像度化の出力先・公開ページの作成・共同編集の接続と保存) も、同じ関数に寄せた。
  - 書き込みの検査を先にした。Write だけで Read の無い ACL (投函箱) は、今までどおり書ける。
  - 親の種類の検査 (「ディレクトリでない」の 400) は可視の検査の後に移した。前に置くと、見えないファイルの存在が分かる。
  - batch-move・batch-copy の見えない行き先は、無い行き先と同じ 400 にした。
  - WebDAV (段 7) と AI チャットのツール (モデルへの文言) は触っていない。
- **SR-50: 持ち主も消せない**。表のとおり管理者だけにした。名前の無い inode は、FUSE と SMB で開いたまま消されたもので、最後のハンドルが閉じれば消える。Web から持ち主が消す必要は無い。
- **SR-52: 60 秒ごとの見直しと、取りこぼしのときの見直しを足した**。表は「ACL・属性の変更と削除」だけだった。OIDC の管理者の付与が切れたときはイベントが無い。ブロードキャストの取りこぼしでは、AccessChanged が抜けうる。
  - フロントには `revoked` の状態を足した。4403 のまま再接続すると、upgrade が 403/404 で断られ続け、15 秒ごとに再接続していた (PA-82 の 4400 と同じ理由)。
- **SR-56: awareness として読めない更新は拒む**。名前を書き換えるには解かないといけない。件数 0・65 以上・JSON でない状態・後ろに余りのあるものは、エラーで返して中継しない。クライアントは自分の状態を 1 件ずつ送るので、ふだんの更新は通る。
- **SR-87: 無認証モードの分岐にも掛けた**。Cookie が要らないので、同じサイトどころか、どのサイトのページからでも、アップロードやフォームの POST が管理者として通っていた。dev はこのモードで動いているので、dev の普段の操作がこの検査を通ることも確かめる (下の「次のセットアップ」)。
  - `FS_CORS_ALLOWED_ORIGINS` に書いたオリジンは通す。管理者が明示したクロスオリジンで、無認証モードで使っている構成を壊さないため。
  - `Sec-Fetch-Site: same-origin` だけで通す。Vite の dev サーバーの proxy は `changeOrigin` で Host を書き換えるので、Origin と Host が合わない。ページはこのヘッダーを作れない。
- **SR-12: 「2 人目の主体」は所有者の代わりに、最後に書いた人にした**。所有者は 3 人目に足していない。所有者が書いたなら所有者で、別人が書いたならその人が作者になる。
  - 所有者が後から書き直すと、作者は所有者に戻る。中身をエディタで開いて保存した人が、その中身を引き受けたものとみなす (最後に書いた人の意味どおり)。
  - 共同編集は、ひとつの保存に何人もの編集が入る。セッションの間に編集を送った人と、外から合流した書き込みの作者を持ち、所有者以外がひとりならその人、ふたり以上なら `NOBODY_UID` (どの参照も解かない) にした。3 人で同時に編集した Markdown は、誰かがひとりで保存し直すまで相対参照の画像が出ない。
  - FUSE は書き込みのたびではなく、書き込みで開いたときに記録する。何も書かないハンドルでもその人が作者になるが、それは参照が解ける範囲を狭めるだけ。同じ人の 2 回目からは reader で読むだけで書かない。
  - 複製 (Web と WebDAV の COPY) は、複製した人ではなく元のファイルの作者を引き継ぐ。中身はその人が書いたものだから。
  - 共有への匿名のアップロードは `NOBODY_UID` にした。表には無いが、受け手が作成者のフォルダに置いた HTML を作成者が開くと、作成者だけで参照が解けた (SR-12 と同じ形で、攻撃者はアカウントも要らない)。
  - 変換・高解像度化の出力、EXIF の回転、run_code の成果物は記録しない。どれもメディアか、所有者が呼び手と同じ。
- **0001_init.sql を書き換えた (SR-12 の列、SR-13 の索引)**。今の dev の DB には無い。新しいバックエンドは列が無くても落ちない。`get_content_writer` の失敗は「記録なし」(所有者) になり、`note_content_writer` の失敗はログに出るだけ。ただし SR-12 の守りが効かず、書き込みのたびに ERROR が出るので、新しいバックエンドを起動する前に次を流すか、DB を作り直す:

  ```sql
  ALTER TABLE inodes ADD COLUMN content_writer_uid INTEGER;
  CREATE INDEX idx_audit_uid ON audit_logs(uid, id);
  ```

### テスト

- SR-13: `stores/metadata_store_sqlite.rs` の `audit_rows_are_filtered_and_limited_by_the_query` (uid の絞り込み・since_id・usize::MAX の limit)。`api/logs.rs` の `an_ordinary_users_log_request_is_limited_and_filtered` (ハンドラが自分の行だけを返し、limit が 1〜1000 に切られる)。
- SR-51: `auth_middleware_tests` の `the_system_status_routes_are_admin_only` (実のルーターで、一般ユーザーは 3 つとも 403、disk-usage は通る、管理者は 200)。`ai_chat/status_payload.rs` の `an_ordinary_user_is_not_told_the_services_addresses` (行の URL・base_url・error・探りの欄が無い)。
- SR-50・SR-53・SR-54: `api/files.rs` の `unseen_inode_tests` に 3 本。見えないものは link-status・PUT・create_directory・update_acl・サムネイルで 404 で、見えて書けないものは 403。名前の無い inode は、見えない人に 404・持ち主にも 403 で、管理者は消せる。子孫からだけ見えるフォルダは、get_metadata と一覧で ACL と xattr が空で、持ち主には見える。pages のテストの seed に可視性の索引の更新を足した (ROOT を子孫から見える状態にして、403 を確かめる)。
- SR-55: `api/convert.rs` の `a_result_name_from_any_source_makes_a_valid_header` (引用符・改行・制御文字・日本語の名前)。
- SR-73: `api/system.rs` の `the_summary_stream_ends_when_the_file_is_taken_away` (共有中の要約は届き、ACL を外した後の要約は届かずに流れが終わる)。
- SR-52・SR-56: `auth_middleware_tests` の `a_collab_connection_is_closed_when_its_write_access_goes` (実のルーターを TCP で立て、手で組んだハンドシェイクとフレームの読み取りで、ACL を外した利用者の接続が 4403 で閉じ、持ち主の接続は残る)。`api/editor_collab.rs` の `a_participant_is_shown_under_its_sessions_name`。フロントの `collabRefused.test.ts` (4403 で再接続しない) と `collabCursors.test.ts` (名前札は `user.name` だけ)。
- SR-87: `api/util.rs` の `a_change_must_come_from_this_sites_pages`。`auth_middleware_tests` の `a_change_from_another_origin_with_the_cookie_is_refused` (実のルーターで、同じホストの別のポート・別のホスト・`null` からの POST と DELETE は 403、このサイトの Origin・`Sec-Fetch-Site: same-origin`・Origin 無しの POST と、別のポートからの GET は通る) と `a_cross_origin_change_is_refused_whatever_the_route` (関数の判定と、無認証とセッションの 2 つの分岐が同じ関数を通ること)。無認証モードは実のルーターでは確かめていない。プロセス全体の旗を切り替え、ほかのテストで uid 1000 が管理者になるため。
- SR-12: `api/files.rs` の `a_reference_resolves_only_to_what_its_last_writer_can_read_too` (実のハンドラで、1002 が PUT した後は 1002 の見えない参照が 404、見える参照は 200、1001 が書き直すと 200。inherit_owner のフォルダへのアップロードは送り手を記録)。`api/editor_collab.rs` の `a_shared_documents_author_is_the_one_other_writer`。`stores/metadata_store_sqlite.rs` の `the_content_writer_is_recorded_and_survives_a_save`。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (878 件、無視 1)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings` (dev のコンテナで)、フロントの `pnpm lint` (エラー 0)・`pnpm test` (126 ファイル・1,306 件)・`pnpm exec tsc -b`、`check-doc-links.py`・`check-settings-registry.sh`。settings_table は触っていないので、settings-reference.toml の再生成は要らない。

### 次のセットアップで確かめること

dev のサービスは再起動していない。バックエンドの release バイナリは、次のセットアップ (か再ビルドと再起動) で新しいものになる。フロントは Vite の dev サーバーなので、ページを開き直せば新しいコードになる。

- **DB**: 新しいバックエンドを起動する前に、上の SQL を流すか DB を作り直す。流さずに起動すると、FUSE の書き込みのたびに journal に `could not record who wrote the content` が出る。
- **SR-87**: dev は無認証モードなので、普段の操作がこの検査を通る。ブラウザからアップロード・保存・削除・名前の変更・チャットの送信が通ること。SSH のトンネル (localhost) から開いた画面でも通ること。モバイルアプリの写真の同期 (Origin を送らない) が通ること。journal に `refused a state-changing request from another origin` が普段の操作で出ないこと。
- **SR-51**: 管理者のダッシュボードが今までどおり出ること。一般ユーザーのチャットで、モデルの切り替えの一覧にラベルとモデル名が出ること。
- **SR-52・SR-56**: 2 つのブラウザで同じファイルを開き、名前札がアカウント名で出ること。片方の利用者の ACL を外すと、その画面が「編集する権限がなくなった」を出して読み取り専用になり、持ち主の画面はつながったままであること。
- **SR-12**: 共有フォルダの HTML (相対参照の画像入り) を別の利用者が書き換えた後、持ち主のプレビューで、書き換えた人に見えない参照が出ないこと。SMB か FUSE で書いた場合も同じであること。Markdown の相対参照の画像が、ひとりで編集・保存したファイルで今までどおり出ること。
- **SR-73**: 要約の流れを開いたまま ACL を外すと、次の要約で流れが閉じること。

### 気づいた別の問題

- `PUT files/:uuid` (`update_file_content`) は `Bytes` で受けるので、権限の検査の前に本文を最大 1 GiB 読む。SR-2 の型 1 と同じ形で、認証済みの利用者に限られる。表に無いので触っていない。
- 共同編集の `client_id` はクライアントが選ぶ。別の利用者が同じ `client_id` で接続すると、接続の数え方と awareness の鍵を共有し、相手のカーソルを消したり、セッションを空に見せなかったりできる。影響はカーソルの表示とセッションの寿命に限られる。
- logs/events は `since_id` の後を `ORDER BY id DESC LIMIT 200` で読むので、1 秒に 200 行より多く増えると古い方を飛ばす (前からの動き)。

## 段 11 (データの権限と env の分割) (2026-10-07)

段 11 のうち SR-37 を直し、SR-16 のセットアップの側を入れた。
SR-16 は rag-backend の `UMask=0077` だけが残る。付けると run_code が壊れるので、コードの変更が先になる (下の「コードで要る変更」)。方針の表の ✅ は SR-37 だけに付けた。
2 件の根は 1 つで、PA-178 で rag-ai に分けたプロセスが、分ける前と同じものを持っていた。環境 (backend.env を丸ごと) と、ファイル (0755/0644 のデータディレクトリ) の両方。

| SR | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SR-37 | db1dbc2a | ユニットごとの env ファイル (`index-worker.env`・`whisper.env`・`embedding.env`) を足し、`ai-worker.env` も絞った。中身は `settings_table` の書き込み先の新しい文字 (i / w / l。a は Python が読む名前だけに付け直した) と、各関数が直に書く行。秘密の行き先は、全権のトークン・`QDRANT_API_KEY`・`OPENAI_API_KEY` が索引ワーカー、AI 用のトークンが索引ワーカー・whisper・AI サービス、埋め込みサーバーは鍵なし。`FS_COOKIE_KEY`・`FS_WOPI_TOKEN_SECRET`・`FS_SHARE_COOKIE_SECRET`・OIDC の秘密・`FS_BACKENDS` (Drive の資格情報を含みうる) はバックエンドだけ。索引ワーカーを新しい利用者 rag-index (HOME `/var/lib/rag-index`) で動かし、`tmp/index` と whisper.cpp のログ (`logs/native-index`) を rag-index の 0700 にする。env ファイルは mktemp で 0600 のまま書いて差し替える (`write_env_file`)。`check-settings-registry.sh` の (e) を env ファイルごとにした | `async-setup.sh`、`scripts/check-settings-registry.sh`、`scripts/settings-registry-allow.txt`、`docs/setup.md`、`docs/architecture.md`、`rag-deploy.toml.example`、`docs/settings-reference.toml` |
| SR-16 (セットアップ側) | db1dbc2a | `prepare_data_dirs` が `files`・`metadata`・`system`・`qdrant`・`search`・`identity`・`tmp/uploads` を root の 0700 にし、`metadata/` と `system/` の直下のファイルから group と other の権限を落とす (前のセットアップの分も)。`tmp` と `logs` は、ユニットを書き直した後に 0700 にする (`secure_data_work_dirs`)。rag-ai と rag-index のユニットは `ai_unit_sandbox_lines` で、`ProtectSystem=strict`・`ProtectProc=invisible`・`TemporaryFileSystem=<データディレクトリ>:ro` に、要る作業場所だけの `BindPaths=` (whisper は `tmp/whisper` と `logs/native`、索引ワーカーは `tmp/index` と `logs/native-index:logs/native`)。書けるのは HOME と、whisper・埋め込みの `/run/rag-system/native-backends/*` だけ。FUSE のマウントの親 (`/mnt`) も `TemporaryFileSystem` で空にし、データディレクトリの外にある `FS_BACKENDS`・`FS_SYSTEM_CONFIG_DB` の場所は `InaccessiblePaths=` で隠す。データディレクトリの一番上の ACL は ollama だけにした | `async-setup.sh`、`docs/setup.md` |

### 方針の表と違うところ

- **SR-16: `UMask=0077` は付けていない**。rag-backend の umask は、run_code がサンドボックスに渡すファイルに効く。`common/code_sandbox.rs` は main.py と入力を `std::fs::write` で書き、サンドボックスは uid 65534 で動く。0077 では 0600 になって読めない。ほかに umask で壊れるものは見つからなかった。Caddy が配るのはセットアップが作るフロントの `dist/` だけ、ollama のモデルは ollama 自身が書き、rag-ai と rag-index の作業場所はそのユニットが書く。fs バックエンドはファイルのモードを inode から付け直す。代わりに、データディレクトリの中はディレクトリのモードで閉じた。残るのは、バックエンドが 0700 のディレクトリの外 (`/tmp` の写真のプレビューの予備の置き場など) に置くもの。rag-backend には名前空間の設定も足せない。FUSE のマウントがユニットの中に閉じて、Samba とホストから見えなくなる。理由は rag-backend のユニットの上にコメントで書いた
- **SR-16: データディレクトリは `InaccessiblePaths=` ではなく、`TemporaryFileSystem=` で空にした**。`InaccessiblePaths=` の中には `ReadWritePaths=`・`BindPaths=` を入れ子にできない (systemd.exec(5))。隠すものを並べる形だと、後から増えたディレクトリ (バックエンドが作る `tmp/<種類>`、運用者が足したもの) が漏れる。空の tmpfs に要るものだけを結び付ける形にした。`InaccessiblePaths=` は、データディレクトリの外の場所だけに使う
- **SR-16: FUSE のマウントは、マウント点ではなく親を隠した**。rag-ai の uid でも、ACL が `*` のファイルはマウント越しに読める (SR-61)。マウント点に `InaccessiblePaths=` を置くと、バックエンドが再起動でマウントし直したとき、新しいマウントがユニットの中に見えてしまう (dev で tmpfs のマウントし直しで確かめた)。親に `TemporaryFileSystem=` を置けば、マウントし直しても見えない (同じく確かめた)
- **SR-16: 一番上の ACL から rag-ai を外した** (SR-41 の判断を改めた)。rag-ai と rag-index のユニットは、systemd (root) が名前空間を作るときに作業場所を結び付けるので、自分では一番上を通らない。`setfacl --set` で前のセットアップの rag-ai の項目も消える
- **SR-16: `tmp` と `logs` を絞るのはセットアップの終わり**。前のセットアップのユニット (名前空間の無い rag-ai) は、それを通って作業場所へ行く。本番はユニットの書き直しの直後に再起動するので、絞る時点で新しいユニットが動いている。SR-41 と同じ考え方
- **SR-16: ブロブのモードは直していない**。`files/` の下は数が多く、ディレクトリの 0700 で閉じている。データベース (`*.db`・`-wal`・`-shm`) と `system/` の直下だけ 0600 にした
- **SR-16: `ProtectSystem=strict` と `ProtectProc=invisible` は表に無い**。「書ける場所を絞る」は `ProtectSystem=full` では効かない (`/usr`・`/etc` 以外は権限だけで決まる)。`ProtectProc=invisible` は LXD の中でも効く (ほかの利用者のプロセスが `/proc` から消える) ことを確かめて足した。同じ uid の間には効かない
- **SR-37: `ai-worker.env` も絞った**。Python が読まない `SEARXNG_SECRET`・`AI_MCP_*` (MCP の設定に接続文字列が入りうる)・`OLLAMA_*`・`AI_CHAT_TRACE_*` などが、書き込み先の a で入っていた。a は Python が実際に読む名前だけに付け直した
- **SR-37: 索引ワーカーの whisper.cpp のログは別のディレクトリにした**。whisper の CLI の予備の経路で、索引ワーカーも `$RAG_DATA_DIR/logs/native/whisper-cpp/whisper-cpp.log` に書く。rag-ai と共有すると、rag-ai がそこにシンボリックリンクを置き、rag-index に好きなファイルへ追記させられる。ユニットで `logs/native-index` を `logs/native` に結び付けたので、コードはそのまま
- **SR-37: 索引ワーカーには `OPENAI_API_KEY` を渡す**。キャプションの openai の行に鍵が無いとき、索引ワーカーは `AiEndpoint::bearer_token` でこれを読む (env だけの構成の後方互換)
- **SR-37: `[env]` (`RAG_EXTRA_ENV_VARS`) は、どの env ファイルにも書く**。運用者が足した名前で、どのプロセスが読むかセットアップには分からない。GPU や proxy の指定が届かなくなるのを避けた。鍵を入れないよう docs/setup.md に書いた
- **SR-37: 設定レジストリの検査 (e) を env ファイルごとにした** (表に無い)。各プロセスの env ファイルに、そのプロセスの読む名前があるかを見る。索引ワーカー・whisper・埋め込みサーバーの読む名前は、許可リストの `@reads-file` (ファイル) と `@reads-name` (共有のモジュールの読み口) で決める。ファイルだけで決めると、`common/config.rs` を通る索引ワーカーに、バックエンドの鍵まで要ることになるため。`@env-exempt` には env ファイルの文字を足した (`FS_INTERNAL_API_TOKEN` は ai-worker.env だけ免除)

### 確かめたこと

async-setup.sh 全体は流していない。dev のユニット・サービス・データディレクトリには触れていない (一時のユニットは `systemd-run` の transient、場所は `/tmp/sr37`・`/var/lib/sr*test` で、終わった後に消した)。

- 各プロセスが読む env: `common/env.rs` の読み口を呼ぶ箇所と、索引ワーカーが使うモジュール (`common/config.rs` は `default_ai_endpoints` と `bearer_token` だけ) を読んだ。dev の release バイナリ (10-06 のビルド) に名前の文字列があるかで突き合わせた。リンクされない関数の名前はバイナリに残らない。たとえば `FS_COOKIE_KEY`・`FS_SHARE_COOKIE_SECRET`・`FS_OIDC_CLIENT_SECRET` は `fs` だけにあり、`RAG_NATIVE_BUILD_ROOT` はどのバイナリにも無い。コードの読みと一致した。Python は `os.getenv` を全部見た
- 検査: `check-settings-registry.sh` が (a)〜(f) とも OK。逆向きにも試した。表から i・w・l・a を 1 つずつ外す、whisper.env の直書きの行を消す、`@reads-file` のパスを間違える、免除の文字を変える、の 8 通りで、どれも NG になって env ファイルと文字を出す
- 生成: コンテナの関数を dev の `/tmp` で動かし (書き込み先を差し替え、systemctl と利用者の作成は止めた)、env ファイルとユニットを作った。秘密の入り方が上の表のとおりであること (目印の値を入れた)。`systemd-analyze verify` は、無関係なシステムのユニットの警告のほかに指摘なし。AI ノードの構成 (index-worker.env と embedding.env を作らない) と、`FS_BACKENDS` に外の場所 (fs・プール・別の DB・Drive のキャッシュ・空白入り・`/opt`) を入れた構成も。隠せない場所は警告を 1 回だけ出す
- systemd の挙動 (dev の systemd 259): `TemporaryFileSystem=:ro` の中の `BindPaths=` (`src:dst` を含む) に書けること、tmpfs の残りは読み取り専用で元のファイルは見えないこと、`ProtectSystem=strict` で HOME と指定の場所だけ書けること、`InaccessiblePaths=-` のファイルが読めず無い場所は無視されること、tmpfs の中の `InaccessiblePaths=` で失敗しないこと、`ProtectProc=invisible` でほかの利用者のプロセスが見えないこと、マウントし直しの 2 通り (上の「方針の表と違うところ」)
- 本物のバイナリを、新しいユニットと同じ設定の transient ユニットで動かした (rag-ai の代わりに nobody、rag-index の代わりに daemon、データディレクトリは一時の場所)。`llama-native-launcher` は CUDA の候補がプローブを通り、起動の記録を状態ディレクトリに書き、別のポートで埋め込みを返した。`whisper_service` は status を返し、トークン無しを 403 にし、3 秒の音を whisper-cli (CUDA) で文字にした。作業場所は空に戻った。`rag_index_worker` は、届かないバックエンドの URL で起動し、作業場所を片付けてキューを待つところまで進んだ。動いている索引ワーカーの `/proc/<pid>/environ` は、別の uid からは Permission denied、`ProtectProc=invisible` の下ではプロセスごと見えない
- データディレクトリの関数: 前のセットアップの形 (0755 のディレクトリ、0644 のデータベース、rag-ai の `tmp/index`) を一時の場所に作って動かした。0700 になること、データベースが 0600 になりブロブは触らないこと、`tmp/index` と `logs/native-index` の持ち主が替わること、ollama はモデルに届き metadata.db は読めないこと。dev のコンテナには `setfacl` が無い (`acl` は SR-41 で基本のパッケージに足した) ので、ACL の無いときの 0711 と警告の経路だけを通した。ACL の書式は SR-41 で確かめたものから rag-ai の項目を消しただけ
- 検査: `bash -n async-setup.sh` とコンテナ側のヒアドキュメント、`check-settings-registry.sh`、`check-proxy-routes.sh`、`check-doc-links.py`、`settings-reference.toml` の作り直し (`[env]` の説明が変わった)
- 確かめていないこと: Python の AI サービスを新しいサンドボックスで動かすこと (モデルの取得が要る)。書くのは HOME と PrivateTmp の `/tmp` だけのはずで、PA-178 の確認と同じ前提

### 次のセットアップで確かめること

dev のサービスもセットアップも流していない。dev はまだ PA-178 の前の構成 (サービスが root) なので、次のセットアップで rag-ai と rag-index に同時に移る。

- `id rag-index`、`systemctl show -p User rag-index-worker` が rag-index、ほかの 5 つが rag-ai。全部のユニットが起動し、journal に `Permission denied`・`Read-only file system`・`226/NAMESPACE` が出ないこと
- `/etc/rag-system/` に 5 つの env ファイルが root の 0600 であること。`grep -l FS_COOKIE_KEY /etc/rag-system/*.env` が backend.env だけ、`grep -l '^FS_INTERNAL_API_TOKEN=' ...` が backend.env と index-worker.env だけ、embedding.env に `TOKEN`・`KEY` が無いこと。`tr '\0' '\n' </proc/$(systemctl show -p MainPID --value rag-whisper)/environ | grep -c COOKIE` が 0
- `runuser -u rag-ai -- cat /proc/$(systemctl show -p MainPID --value rag-index-worker)/environ` が失敗すること
- `ls /proc/$(systemctl show -p MainPID --value rag-whisper)/root/srv/rag-data` が `logs tmp` だけ、`.../root/mnt` が空であること
- `stat -c '%a %U' /srv/rag-data/{files,metadata,system,qdrant,tmp,logs}` が 700 root、`tmp/index` と `logs/native-index` が rag-index、`tmp/whisper` と `logs/native` が rag-ai。metadata.db が 0600。データディレクトリをホストにマウントした構成では、`getfacl` に ollama の項目だけがあること
- 索引: PDF と DOCX (soffice は rag-index の HOME に新しいプロファイルを作るので、最初の 1 件は遅い)、動画 (フレームのキャプションと whisper)、音声。OCR・写真の意味検索・顔・埋め込みの検索が今までどおり動くこと。Docker のサービス (Qdrant・PostgreSQL・SearXNG と Valkey・Authentik) が起動すること
- run_code が動くこと (UMask は付けていないので変わらないはず)
- 古い backend.env を読む前提のもの (手で足した行など) があれば、index-worker.env などには入らない。dev の backend.env の `FS_UPLOAD_TEMP_DIR='/tmp/rag-system-uploads'` は前の setup のもので、次から `tmp/uploads` (0700) になる

### コードで要る変更

- **SR-16 の残り**: `common/code_sandbox.rs` の `run_python` で、main.py と入力を書いた後に 0644 にする (`std::fs::set_permissions`。`OpenOptionsExt::mode` は umask で削られるので使えない)。ほかに uid 65534 が読むファイルがあれば同じ。そのうえで async-setup.sh の rag-backend.service に `UMask=0077` を足し (ユニットの上のコメントも直す)、SR-16 を済みにする。`/tmp` の写真のプレビューの予備の置き場と HEIC の置き場は、umask で 0700 / 0600 になる

### 気づいた別の問題

- **SR-38 (段 9)** は残る。索引ワーカーの子 (pdftotext・soffice・ffmpeg・whisper-cli) は rag-index のまま動き、環境を継ぐ。子の環境を空にしても、同じ uid なので `/proc/<親の pid>/environ` から全権のトークンを読める。子を rag-index とは別の uid で動かす必要がある (rag-ai に落とすか、もう 1 つ利用者を作る)
- **SR-61・SR-17 (段 7)**: rag-ai と rag-index のユニットからは `/mnt` ごと隠したが、ほかのローカルの利用者 (ollama など) は FUSE のマウント越しに ACL `*` のファイルを読める
- 管理画面から後で足したストレージ (データディレクトリの外の fs バックエンドなど) は、セットアップが知らないので、名前では隠れない (`/mnt` の下なら隠れる)
- 索引ワーカーは、rag-ai が書ける `/run/rag-system/native-backends/llama` の起動の記録を `fs::read_to_string` で読む (SR-84 と同じ形。JSON として読めなければ捨てるだけ)
- データのマウント (LXD のディスク) を、ユニットが動いている間に付け直すと、新しいマウントが `TemporaryFileSystem` の上に見える (`/mnt` と同じ仕組み)。付け直しはセットアップの中だけで、その後にサービスは起動し直す
- AI ノードでは、もう backend.env を読むユニットが無い (rag-whisper も whisper.env に移った)。セットアップは今も書いている

## 段 7: WebDAV・FUSE・ストレージのバックエンド (と SR-88・SR-89) (2026-10-07)

段 7 の 11 件 (SR-15・SR-17〜SR-20・SR-46・SR-59〜SR-61・SR-88・SR-89) を全部直した。
欠陥は 2 つの形に分かれた。
1 つは、入口ごとに判定が違うこと。WebDAV の MOVE だけがスティッキービットを見ず (SR-15)、FUSE の setxattr だけが個数を数えず (SR-20)、FUSE の getxattr だけが可視性を見なかった (SR-60)。WebDAV はハードリンクの最初の名前を、要求の名前と取り違えた (SR-59)。
もう 1 つは、バックエンドの外にあるものを信じたこと。fs と gdrive は既定で全員に開き (SR-17)、fs は root のまま symlink を辿り (SR-18)、Drive のキャッシュは共有の /tmp に置いた (SR-46)。FUSE は ACL の `*` をローカルの全アカウントに当てた (SR-61)。
DB の列や表は足していないので、dev に流す SQL は無い。

| SR | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SR-19 | 9f1176d7 | `common/xml_depth.rs` (新規) の `nesting_within` が、再帰せずに入れ子を数える (コメント・CDATA・処理命令・宣言と、引用符の中の `>` は読み飛ばす)。上限 `MAX_XML_NESTING` は 64。WebDAV の PROPFIND・PROPPATCH は `parse_body_xml` を通し、超えたら解析せずに 400。保存済みの dead property は、超えたら文字列として返す。索引ワーカーの OOXML・XML の取り出しも、超えた部分を空にする | `common/xml_depth.rs`、`api/webdav.rs`、`workers/rag_index_worker/documents.rs` |
| SR-15・SR-59 | 5eca37ea | SR-15: MOVE の移動元の検査を `authorize_unlink(移動元の親, 移動元, with_contents=false)` に置き換えた。SR-59: `resolve_with_parent` で要求のパスの親と名前を引き、DELETE・MOVE はその親で確かめてその名前を消す・移す。FUSE の `link` は `authorize_link` (元のファイルが見えて、所有者か Read と Write の両方) を通す | `api/webdav.rs`、`vfs/def.rs`、`vfs/link.rs` |
| SR-20・SR-60 | 3385fbf7 | SR-20: `common/inode.rs` に上限の定数 (名前 255・値 64 KiB・inode あたり 64 個・合計 256 KiB) と `Inode::xattr_fits` を足した。FUSE の setxattr は権限の後にこれを通し、個数と合計の超過は ENOSPC。WebDAV の PROPPATCH も同じ関数で数える (507)。SR-60: `VirtualFS::xattr_view` を足した。getxattr・listxattr は、見えない inode に ENOENT、子孫からだけ見えるフォルダには ACL も xattr も無いと答える | `common/inode.rs`、`vfs/xattr.rs`、`vfs/def.rs`、`api/webdav.rs` |
| SR-61 | 8bf929f3 | 段 5 の `directory_uid_allowed` を `common/directory_accounts.rs` に移した。`Inode::check_acl_as`・`is_visible_by_owner_or_acl_as` (`*` を数えるかの引数) と、`*` を数えない `MetadataStore::is_visible_via_descendants_named` を足した。`VirtualFS` の `is_visible`・`check_acl`・`sees_only_through_descendants` は、uid が範囲の外なら `*` を数えない | `common/{directory_accounts,inode,metadata}.rs`、`api/auth.rs`、`vfs/def.rs`、`stores/metadata_store_sqlite.rs`、`storage/{object_storage_backend,routing_metadata_store}.rs` |
| SR-88 | d9871fae | `update_file_content` を `Request` で受ける。inode の引き当て・`write_denial`・Content-Length の超過を本文に触れずに済ませ、`StagedBody` で `BODY_LIMIT_FILE` まで一時ファイルへ読む。生の本文は `replace_file_contents_from_file`、JSON の形は一時ファイルから解析する (どちらも spawn_blocking)。ルートの `DefaultBodyLimit` は外した | `api/files.rs`、`api/mod.rs` |
| SR-89 | adb7b736 | `CollabSessionInner.client_owners` (client_id → uid) を足した。接続を数えるときに id を uid に結び付け、最後の接続が切れたら外す。別の uid が今つないでいる id は upgrade の前に 409、確かめてから数えるまでに取られたら数えずに 4409 で閉じる。保存の `merge_client_state` も別の uid の id は 409 | `api/editor_collab.rs` |
| SR-17 | 0832eb87、a5df1bb9 | `storage/backend_access.rs` (新規、`BackendAccess`) が、バックエンドの定義の `owner_uid`・`owner_gid`・`acl` から所有者と ACL を作る。未設定は root の所有で ACL は空。`BackendConfig` の `google_owner_uid`・`google_owner_gid`・`google_acl` を、fs と gdrive に共通のこの 3 つにした。fs は設定の所有者と ACL を付け、mode は実ファイルのもの、chmod は set-user-ID と set-group-ID を付けない。fs と gdrive の `update_inode` は、所有者と ACL を変える更新を断る。設定画面に `BackendAccessFields` (所有者の UID・GID と ACL の行) を足した。docs/backends.md に書き方と既定を書いた | `storage/{backend_access,local_fs_backend,google_drive_backend}.rs`、`common/{config,metadata}.rs`、`main.rs`、`Config/{BackendAccessFields,UnifiedConfigForm}.tsx`、`types/config.ts`、`services/configService.ts`、翻訳 2 つ、`docs/backends.md` |
| SR-18 | 7891201f | `open_beneath` が root の下のパスを 1 段ずつ `openat` で開く (途中は O_PATH・O_DIRECTORY・O_NOFOLLOW、最後は O_NOFOLLOW)。get_inode・lookup・readdir・open・truncate・get_recursive_size はこれで開く。chmod と xattr は `/proc/self/fd/N` を通してその inode に掛ける。作成・mkdir・改名 (`renameat2` の RENAME_NOREPLACE)・削除は、親の記述子の下の名前で行う。symlink は `Symlink` として返す。`durable::replace_user_file` は symlink を差し替えない | `storage/local_fs_backend.rs`、`storage/durable.rs` |
| SR-46 | bca91456 | 既定のキャッシュを `$RAG_DATA_DIR/cache/gdrive/<名前>` にした (無ければユーザーのデータディレクトリの下)。`prepare_cache_dir` は、このプロセスの所有のディレクトリ (symlink でない) を 0700 にし、上のディレクトリが root かこのプロセスの所有で、他人が書けるならスティッキーであることを求める。満たさなければバックエンドは空のまま起動する。写しと版の記録は `cache_file_options` (O_NOFOLLOW、作るときは 0600) で開く | `storage/google_drive_backend.rs`、`stores/config_store.rs` |

### 方針の表と違うところ

- **SR-19: 上限は 64 段にした**。最初は 256 段にしたが、最適化なしのビルドのテストで、roxmltree が 256 段で 2 MiB のスタックをあふれた。WebDAV の本文は 4 段と dead property の値、OOXML の部分は数十段に収まる。
  - 索引ワーカーの OOXML・XML の取り出しも同じ関数で守った (表に無い)。利用者が上げた深い docx で、ワーカーが再試行のたびに落ちる同じ形だった。
- **SR-15: 移動元そのものの Write は求めなくなった**。前は移動元の親と移動元の両方に Write を求めた。表のとおり `authorize_unlink` に置き換えたので、FUSE の rename・Web の rename と同じく、親の Write とスティッキーの判定だけになる。スティッキーでない共有フォルダで他人のファイルを動かせるのは、DELETE が前からできたことと同じ。
- **SR-59: FUSE の link の条件は、カーネルの protected_hardlinks と同じにした**。所有者か、Read と Write の両方。表の「書き込み権 (か所有者)」に Read も足した。見えないファイルは ENOENT、条件を満たさなければ EPERM。
- **SR-20: WebDAV も、dead property だけでなく inode のすべての xattr を数える**。共通の定数にしたので、上限は 1 つになった。合計の上限 256 KiB は表に無い。値 64 KiB を 64 個で 4 MiB まで積めたので足した。FUSE は並列 (変える側 4 本) なので、同時の setxattr で数個まで上限を越えうる (数えて書くのを 1 つの取引にはしていない)。
- **SR-60: 子孫からだけ見えるフォルダは、ACL と xattr を空にした** (表に無い)。Web の SR-53 と同じ判断。
- **SR-61: 範囲の外でも、ACL が名指しする uid と所有者は今までどおり**。表は「`*` を当てる相手を範囲に限る」で、名指しの項目は変えていない。Web と WebDAV は変えていない。ログインできるのが範囲の uid だけなので、`*` の意味は変わらない。
- **SR-88: JSON の形は、一時ファイルから読んでメモリで解析する**。書き込み権を確かめた後なので、型 1 (認証の前に読む) ではない。生の本文はメモリに載せない。
- **SR-89: サーバーが id を振るのではなく、別の uid の同じ id を断る形にした**。クライアントは自分のこだまを id で捨てるので、id を振ると collabSession.ts の変更が要る。断る形はフロントを変えずに済む。id は UUID の乱数で、ふつうは重ならない。相手が切れた直後に id を取られると、相手の再接続は 15 秒ごとに断られ続ける。ただ、それには相手が切れた瞬間を当てる必要がある。
- **SR-17: 設定の項目の名前を変えた**。`google_owner_uid`・`google_owner_gid`・`google_acl` を、fs と gdrive に共通の `owner_uid`・`owner_gid`・`acl` にした。移行は書いていない (稼働系は dev だけで、dev の設定にはこの 3 つの値が無い)。
  - gid の既定は所有者の uid (利用者ごとのグループ) にした。表に無い。
  - fs の mode は実ファイルのものにした (表に無い)。作った 0755 を返していたので、xattr を 1 つ変えるだけで、実ファイルの mode が 0755 に書き戻されていた。
  - ACL の鍵の誤りは、gdrive は前と同じく空のまま起動し、fs は管理者だけにして起動する。fs には空のまま起動する仕組みが無い。どちらも全員には開かない。
  - 所有者と ACL を変える更新は Err で断る。Web の ACL の編集は 500 (理由の文言つき)、FUSE の setxattr(system.acl) は EIO、chown は何も変えずに返る。fs の chmod は実ファイルに書き、gdrive の chmod は前と同じく何も変えない。
  - gdrive の作成 (import_file・create_directory) は、作った人の所有者と ACL ではなく設定のものを返す。後の読み出しと食い違っていた。
- **SR-18: 方針の「ルートの下かの確認」は、確認ではなく開き方で守った**。確かめてから開くと、その間に差し替えられる。1 段ずつ O_NOFOLLOW で開けば、途中で symlink に替わった段で止まる。openat2 (RESOLVE_NO_SYMLINKS) は使わなかった。1 段ずつの openat なら、どのカーネルでも同じに動く。
  - get_local_path (呼び手がパスで開き直す) だけは、確認しかできない。下の「気づいた別の問題」。
- **SR-46: 置き場所は、設定の行を足さずにコードの既定で決めた** (指示どおり)。`google_cache_dir` を設定したときも同じ検査を通す。

### テスト

- SR-19: `common::xml_depth` の 3 本 (開始と終了のタグで数える、コメント・CDATA・宣言・引用符の中は数えない、30 万段は解析の前に捕まり 64 段は解析できる)。`api::webdav` の `a_deeply_nested_body_is_refused_before_it_is_parsed` (30 万段の PROPFIND・PROPPATCH が 400、上限の中の値は 207 で保存される、FUSE で置ける 1 万 6 千段の値は文字列として返る)。`documents` の `a_part_nested_too_deep_is_skipped`。直す前のコードでは、30 万段の本文でテストのプロセスごと落ちる。
- SR-15: `api::webdav` の `a_move_out_of_a_sticky_folder_needs_an_owner` (1777 で全員に Write のフォルダで、Write を継いだ他人のファイルは移せず改名もできない。持ち主は移せる)。
- SR-59: `api::webdav` の `a_hard_links_own_name_is_the_one_deleted_or_moved` (他人のフォルダの最初の名前は残り、自分のフォルダの名前だけが移り、消える)。`vfs::def` の `a_file_is_linked_only_by_whoever_may_read_and_write_it`。
- SR-20: `common::inode` の `attributes_are_capped_in_number_and_in_total` (64 個目の次と、合計の超過で止まり、上限でも書き直しは通る)。WebDAV の既存の `oversized_or_too_many_dead_properties_are_refused` は共通の定数で通る。
- SR-60: `vfs::def` の `attributes_are_read_only_by_whoever_sees_the_inode` (持ち主と共有相手は全部、子孫からだけ見えるフォルダは空、見えない人は Hidden)。
- SR-61: `vfs::def` の `the_wildcard_does_not_reach_local_accounts`。範囲の外の uid (999・500・65534・65535) は `*` で読めず書けず辿れず、公開ファイルの上の非公開のフォルダも見えない。範囲の uid・名指しの uid・所有者・root は通る。uid は、認証のテストが同時に変える開始値 (1000〜20000) のどれでも同じ側に来るものを選んだ。`*` を前提にした既存の 2 本 (`test_wildcard_acl`・`a_sticky_folder_keeps_other_users_names`) は範囲の uid に直した。
- SR-88: `api::files` の `a_put_is_refused_before_its_body_is_read`。無い uuid・見えないファイル・書けないファイル・上限を超える Content-Length は、本文を読まずに断る。所有者の生の本文と JSON は同じ inode のまま差し替わり、壊れた JSON は 400。
- SR-89: `editor_collab` の `a_client_id_belongs_to_the_uid_connected_under_it`。`auth_middleware_tests` の `another_user_cannot_join_under_a_connected_client_id` は、実のルーターを TCP で立て、手で組んだハンドシェイクで確かめる。別の uid は 409、自分の id と同じ uid の 2 つ目のタブは 101、持ち主のカーソルは消えない。共同編集のテストの `open_collab_socket` から、101 を確かめない `collab_handshake` を分けた。
- SR-17: `storage::backend_access` の 2 本 (未設定は root で ACL が空、gid は所有者に従う、鍵の誤りは Err、所有者と ACL の変更は断り同じ値は通す)。`local_fs_backend` の `entries_carry_the_settings_access_and_keep_it` (未設定では誰にも見えない、設定の `*` で読める、ACL と所有者の変更は Err、chmod 4755 は実ファイルに 0755)。`google_drive_backend` の既存の 2 本を新しい既定に直した。フロントは `UnifiedConfigForm.test.tsx` (fs と gdrive にだけ欄が出て、値とチェックが入る) と `configService.test.ts` の 2 本 (鍵と UID の検査、保存の前に止まる)。
- SR-18: `local_fs_backend` の `a_symlink_leads_nowhere_outside_the_root`。外のファイルを指す symlink は `Symlink` として見え、先が読める。読み・O_TRUNC・truncate・差し替え・chmod で外のファイルは変わらない。get_local_path は渡さない。ディレクトリを指す symlink は一覧も辿りも大きさも 0。宙に浮いた symlink の名前への作成と改名は失敗し、外に何もできない。途中で symlink に差し替えたディレクトリの下のファイルは、見えず開けず消せない。本当に下にあるものは今までどおり。
- SR-46: `google_drive_backend` の 2 本。`a_cache_directory_is_the_backends_own_and_private` は、既定が /tmp でないこと、新しく作れば 0700、緩いものは 0700 に直すこと、symlink・他人の所有・スティッキーでない書ける親の下は断ることを見る。`cached_copies_are_private_and_not_written_through_a_symlink` は、写しと版の記録が 0600 で、写しの場所に置いた symlink の先が O_TRUNC で開いても変わらないことを見る。
- SR-17 のコミットで、PA-86 の `save_inode_is_only_called_where_inodes_are_made` (save_inode を呼んでよい場所の表) に 2 つのファイルを足し忘れ、そのコミットではこのテストが落ちていた。段の終わりの全件のテストで見つけ、a5df1bb9 で足した。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (898 件、無視 1)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings` (dev のコンテナで)、フロントの `pnpm lint` (エラー 0)・`pnpm test` (126 ファイル・1,309 件)・`pnpm exec tsc -b`、`check-doc-links.py`。settings_table は触っていないので、settings-reference.toml の作り直しは要らない。

### 次の起動で変わること

dev のサービスは再起動していない。バックエンドの release バイナリは、次のセットアップ (か再ビルドと再起動) で新しいものになる。フロントは Vite の dev サーバーなので、ページを開き直せば新しいコードになる。

- **SR-17**: dev の FS_BACKENDS と設定 DB の `backends` は object の 1 つだけ (設定 DB は読むだけで確かめた) なので、見え方は変わらない。設定 DB の `backends` の行に残る `google_acl`・`google_owner_uid`・`google_owner_gid` (どれも null) は読まずに捨て、次に設定を保存すると `owner_uid`・`owner_gid`・`acl` に替わる。これから fs か gdrive を足すと、設定画面の「アクセス」で所有者か ACL を書くまで、管理者だけに見える。
- **SR-61**: dev は無認証で、運用者 (uid 1000) は管理者として扱われるので変わらない。uid 1000 以外のローカルのアカウント (サービス用の利用者など) が `/mnt/rag` を見ると、ACL `*` のものが見えなくなる。ルートも `*` に Read と Execute なので、ルートの一覧から先へ進めない。SMB の利用者は LDAP の範囲なので変わらない。段 11 の記録の「気づいた別の問題」の SR-61・SR-17 (ollama などがマウント越しに `*` のファイルを読める) は、これで塞がる。
- **SR-46**: Drive のバックエンドを `google_cache_dir` 無しで使うと、キャッシュは `$RAG_DATA_DIR/cache/gdrive/<名前>` に移り、最初の open でダウンロードし直す。/tmp に残る古いキャッシュは消してよい。dev に Drive のバックエンドは無い。段 11 の rag-ai のサンドボックスはデータディレクトリを空の tmpfs にするので、このキャッシュも rag-ai からは見えない。
- **SR-18**: fs バックエンドの中の symlink は、リンクとして見える。FUSE では readlink で先が読め (先は読む人の権限で開く)、Web では開けない。前は先のファイルとして見え、root の権限で開けた。
- **SR-19・SR-20**: WebDAV に 64 段より深い XML を送ると 400、1 つのファイルに 64 個か合計 256 KiB を超える xattr を付けようとすると ENOSPC (WebDAV は 507)。ふつうのクライアント (Windows・macOS・Samba の DOS 属性) は届かない。
- **SR-89**: 同じ利用者の 2 つのタブは今までどおり。

### 次のセットアップで確かめること

- WebDAV のクライアント (Windows のエクスプローラーか davfs2) で、一覧・アップロード・改名・移動・削除が今までどおりできること。スティッキーな共有フォルダでは、他人のファイルの移動が 403 になること。
- FUSE か SMB で `setfattr -n user.x -v 1` が通り、65 個目が `No space left on device` になること。ACL を外された後に、開いたままのシェルの cwd から `getfattr -d .` が失敗すること。
- 別のローカルのアカウント (`runuser -u nobody -- ls /mnt/rag`) で、ACL `*` のフォルダが見えないこと。運用者 (uid 1000) と SMB の利用者は今までどおり見えること。
- テキストエディタの保存 (JSON の形) と Scratch の保存 (生の本文) が通り、journal にエラーが出ないこと。
- 2 つのブラウザで同じファイルを共同編集し、名前札とカーソルが今までどおり出ること。
- fs と gdrive のバックエンドは、dev の設定を変えないと確かめられない (指示どおり設定 DB には書いていない)。足すときは、未設定で管理者だけに見えること、「アクセス」で ACL を書くと共有相手に見えること、Drive のキャッシュが `$RAG_DATA_DIR/cache/gdrive/` に root の 0700 でできることを見る。

### 気づいた別の問題

- `POST files/:uuid/editor/save` (`save_document`) は `Json` で受けるので、`write_denial` より前に本文をルートの上限 (1 GiB) まで読む。SR-88 と同じ形で、届くのは認証済みの利用者だけ。表に無いので触っていない。
- **SR-18 の残り**: `get_local_path` の呼び手 (ダウンロード・プレビュー・索引) はパスで開き直す。確かめてから開くまでの間に、途中のディレクトリを symlink に差し替える競合は、バックエンドの側では防げない。防ぐには、呼び手に開いた `File` を渡す口 (`MetadataStore` に `open_local` のようなもの) を足し、fs バックエンドは `open_beneath` で開いて渡す。
- **SR-61 の残り**: FUSE の dentry と属性のキャッシュ (`util::ttl_for`) は、`*` に Read のあるものを全員が見るものとして 1 秒キャッシュする。アプリの利用者が引いた直後の 1 秒は、ローカルのアカウントも名前を当てれば stat できる (大きさと時刻)。open と一覧は FUSE に届くので断る。
- fs と gdrive で所有者や ACL の変更を断ると、Web の ACL の編集は 500 で返る。409 か 400 で、理由を画面に出す方がよい。

## 段 8: 写真と共有 (と SR-90〜SR-92) (2026-10-07)

段 8 の 12 件 (SR-21・SR-22・SR-57・SR-58・SR-62・SR-63・SR-72・SR-85・SR-86・SR-90・SR-91・SR-92) を全部直した。表に無い 1 件 (fs と gdrive の ACL の編集が 500 で返る) も直した。
欠陥は 3 つの形に分かれた。
1 つは、見えないものを数えること。写真の一覧の next_offset は他人の行を数え (SR-21)、人物とクラスタの一覧は全員の写真から数えた件数と隠れたクラスタを返し (SR-63)、写真の SSE は見えない写真の削除を流した (SR-62)。
もう 1 つは、「読めるなら許す」の再発 (くり返し出た型 4)。人物・クラスタ・顔は写真を 1 枚見られるだけで変えられ (SR-22)、アルバムの共有は読めるだけの写真を公開リンクにできた (SR-57)。
残りは、境界の外へ出るもの。公開共有の要約が作成者の絶対パスと ACL を返し (SR-72)、写真の座標は止める手段なしに外部へ送られ (SR-85)、fs バックエンドは確かめたパスを開き直させた (SR-91)。

| SR | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SR-86 | 8945e07d | `PhotoMediaFilters` が queries を重複を畳んだ後に `MAX_RAG_QUERIES` (8 件、SR-75 と共通) で切り、切った件数を `dropped_queries` に持つ。結果の本文に search_rag と同じ注記を出す。スキーマの queries に `maxItems: 8` | `ai_chat/{tools,rag_search,schema}.rs` |
| SR-90 | 6fd4f3a3 | `save_document` を `Request` で受ける。inode・`write_denial`・Content-Length の超過を本文に触れずに済ませ、`collab_save_body_limit` (`FS_EDITOR_COLLAB_MAX_BYTES` の 4 倍、16 MiB を下回らない。既定で 32 MiB) まで `to_bytes` で読んで解析する。壊れた JSON と空の client_id は 400。ルートの `DefaultBodyLimit` は外した | `api/editor_collab.rs`、`api/mod.rs` |
| SR-92 | b3b48b50 | `ttl_for` は、認証のある構成では `*` に Read のある inode もキャッシュさせない (`kernel_may_cache`)。無認証の構成と `FS_ATTR_CACHE_PRIVATE` は今までどおり。`FS_ATTR_CACHE_PRIVATE` の説明を合わせた | `util.rs`、`async-setup.sh`、`docs/settings-reference.toml` |
| (ACL の 500) | 5ca8ef3d | `BackendAccess::refusal` が型付きの `AccessFixedBySettings` を返す。`update_acl` は対象がそれで断られたら 409 と `{"error": "backend_access_fixed", "detail"}`。再帰の更新で下にそのバックエンド (マウント) があれば、そこから下を skipped に数えて続ける。フロントの ACL エディタは、このコードなら「設定画面のバックエンドの『アクセス』で変える」と出す (`aclSaveFailure.ts`) | `storage/backend_access.rs`、`api/files.rs`、`api/test_support.rs`、`Modals/{AclEditor.tsx,aclSaveFailure.ts}`、翻訳 2 つ |
| SR-72 | 69e323cc | `summary_response`・`transcript_response` に `ReportAudience` (Owner か Share) を足した。Share では、パスを共有のルートからの相対 (`share_relative_path`) にし、各点の payload の `path`・`indexed_path` をそれに置き換え、`owner_uid`・`acl_principals` を消してから units を組む。共有の 2 本は `resolve_public_share_report_target` で対象と共有のルートを引く | `api/ai.rs`、`api/shares.rs` |
| SR-85 | e956dc9e | 外部サービスの設定 (`FS_EXTERNAL_SERVICES` の JSON) に `geocoding` を足した。`reverse_geocoding_endpoint` が一括の `enabled`・`services.geocoding`・`geocodingUrl` (既定は今までの Nominatim、空欄で止まる) を読み、止まっていれば起動時と 30 分ごとの掃引も `/places` も送らず、`pending_geocode` にも数えない。待ち行列の各要求は送る直前に設定を見直す。座標は小数 5 桁で送る。公開の shell 設定からは `geocodingUrl` を落とす。設定画面の「外部送信が発生する機能」に行と URL の欄を足した | `api/photos/places.rs`、`api/config.rs`、`common/config.rs`、`config/externalServices.ts`、`Config/ExternalServicesSection.tsx`、`common/ExternalServiceUnavailable.tsx`、翻訳 2 つ、`async-setup.sh`、`docs/settings-reference.toml` |
| SR-62 | 445bc319 | `FsEvent::FileDeleted` に `readers` (`Inode::readers_for_event`: 所有者と ACL で Read を持つ主体) を足し、Web・FUSE の unlink と上書きの rename で詰める。写真のワーカーは `DeletedReaders` に ino ごとに預かり、`AssetDeleted` の `readers` に載せる。SSE は管理者か readers にある uid (か `*`) にだけ流す。後に続く `PeopleChanged`・`SimilarityChanged` も、写真が消えていれば管理者だけ、残っていれば見える人だけにし、クライアントへは `asset_id` を落とす。readers はどちらの型でもシリアライズしない | `common/{event,inode}.rs`、`api/{files,system}.rs`、`vfs/file.rs`、`workers/photo_event_worker.rs`、`api/photos/events.rs` |
| SR-57 | 5e966f73 | `create_photo_album_share` は、アルバムの各写真に `asset_writable_by` (所有者・ACL の Write・管理者) を求め、外れたら 403 と `{"error": "album_photo_not_writable"}`。共有中のアルバムへの `add_album_items` も同じ規則で断る。フロントはこのコードで理由を出す | `api/photos/{visibility,albums}.rs`、`api/shares.rs`、`Photos/{photoShared.ts,AlbumShareModal.tsx,AlbumsView.tsx}`、翻訳 2 つ |
| SR-58 | 54b746b3 | `ensure_under_share_root` の一覧の照合をアルバムの共有だけにした。公開の顔のサムネイルは `PhotoStore::representative_face_in_scope` が、代表の顔か写真で指されたクラスタの顔のうち、共有の範囲と作成者の可視性・索引の規則に合うものを 1 本の SQL で返す (代表が合えば代表) | `api/shares.rs`、`stores/photo_store/{faces,assets,mod}.rs` |
| SR-22 | b041e862 | クラスタは顔のある写真をすべて書けるときだけ変えられる (`clusters_with_unwritable_assets`、`require_clusters_writable`)。人物は管理者・作成者・全クラスタの写真をすべて書ける人だけ (クラスタの無い人物は作成者と管理者だけ、`require_person_writable`)。顔の操作はその写真の書き込み権 (`require_face_writable`)。人物の統合は両方の書き込み権を求め、呼び手に見えるクラスタだけを移す (`merge_people_moving`)。`photo_people.created_by` を足し、API の作成で記録する | `api/photos/{visibility,people,faces,mod}.rs`、`stores/photo_store/{faces,people,assets}.rs`、`stores/migrations/0001_init.sql` |
| SR-63 | 6b9e0507 | `seen_person_faces` / `seen_cluster_faces` が、見える写真 (可視性・索引の規則・範囲) だけで写真数・顔の数・代表を SQL で数える。`people_as_seen_by` は人物の `cluster_ids`・`cluster_keys`・`primary_cluster_id` を見えるクラスタに絞って件数と代表を差し替え、`visible_people` を通る全部 (一覧・AI チャット・名前の解決) に効く。`clusters_as_seen_by` はクラスタの一覧と変更の応答に掛ける。公開共有の顔クラスタの一覧は共有の範囲で数える | `api/photos/{visibility,people,faces,mod}.rs`、`api/shares.rs`、`stores/photo_store/{faces,mod}.rs` |
| SR-21 | 40502fe4 | `PhotoAssetQuery` に `visibility`・`visible_foreign` を足し、`album_id`・`album_owner_uid` を `scope` (CatalogScope) にした。`list_assets` は可視性を SQL で掛け、別のバックエンドの写真は呼び手が見えると判じたものだけ通す (`append_asset_visibility_admitting`、`json_each`)。`asset_gate` が索引の規則・可視性・範囲・別のバックエンドの見える写真を `AssetGate` にまとめ、本人の検索・統合検索 (`SearchScope::gate`)・公開共有の検索と一覧が使う。fill_page の一覧 (顔クラスタと類似グループ、本人用と公開共有用) は `list_visible_face_clusters` / `list_visible_similarity_groups` で見える行だけを切る。使われなくなった `list_face_clusters` は消した | `api/photos/{assets,search_unified,faces,visibility,mod}.rs`、`api/shares.rs`、`stores/photo_store/{assets,faces,similarity,mod}.rs` |
| SR-91 | 473c2936、5d48eaea | `MetadataStore::open_local` (既定は `get_local_path` を開く、fs は `open_beneath` で通常ファイルだけ、routing は転送) と `storage::local_read` を足した。プールの写しならそのパス、そうでなければ開いた File を持ち、それだけを指すパス (`/proc/<pid>/fd/N`) を渡す。ダウンロード (`files/:uuid`、索引ワーカーの読み取りもここ)・WebDAV の GET と COPY・WOPI の GetFile・アーカイブの一覧・ROM の判定・SQLite のプレビュー・共同編集の読み込み・メディアのメタデータ (`ensure_media_metadata`、rich metadata、字幕)・複製・AI チャットの読み取りを替えた | `storage/{local_read,local_fs_backend,routing_metadata_store,mod}.rs`、`common/metadata.rs`、`api/{files,webdav,wopi,db,editor_collab,media_meta}.rs`、`stores/media_metadata.rs`、`ai_chat/{fs_helpers,grep_tool,run_code,safety}.rs` |

### 方針の表と違うところ

- **SR-85: 設定の行は足さず、外部サービスの設定 (`FS_EXTERNAL_SERVICES`) に入れた**。この設定は、外部のホストへ出る機能ごとのスイッチと宛先を 1 つの JSON に持ち、画面の「外部送信が発生する機能」で送るものを示す。逆ジオコーディングを別の行にすると、同じ役目のスイッチが 2 か所になり、設定の連鎖 (Config・設定 DB・AppConfig・API・画面) も 1 本増える。JSON に `geocoding` を足せば、一括の停止 (`enabled: false`) に何もせず従う。settings_table の `FS_EXTERNAL_SERVICES` の説明と settings-reference.toml を合わせた。
  - 設定が JSON のオブジェクトでなければ送らない。ビューアは壊れた設定を既定 (オン) で読むが、逆ジオコーディングは誰も頼まなくても動くので、閉じる側に倒した。
  - 失敗した座標はキャッシュしないので、宛先に届かないと 30 分ごとに送り直す (前からの動き)。止めれば送らない。
- **SR-90: 一時ファイルではなくメモリに読む**。表は「SR-88 と同じ形」。SR-88 の上限は 1 GiB だが、保存の本文は共同編集の上限 (既定 8 MiB) の文書の状態なので、上限を 32 MiB に下げてメモリで読む。JSON の解析にはどのみち全部が要る。
- **SR-92: 無認証の構成と `FS_ATTR_CACHE_PRIVATE` は変えていない** (指示どおり `*` の inode だけ)。下の「気づいた別の問題」の 1 つ目。
- **ACL の 500: 409 にした**。再帰の更新の下にそのバックエンドがあるときは、止めずに skipped に数える (前は途中で止まり、半分だけ変わっていた)。FUSE の `setxattr(system.acl)` は前と同じ EIO。
- **SR-62: 後に続く `PeopleChanged`・`SimilarityChanged` も直した** (表に無い)。削除のワーカーは `AssetDeleted` の直後に、その写真の id を載せた 2 つを全員に流していた。同じ削除の知らせなので、写真が消えていれば管理者だけにした。画面は 2 つの `asset_id` を読まないので、クライアントへは落とす。名前の分からない削除 (取りこぼしの補い・再走査) は管理者だけに流れる。本人の画面は再読み込みまで消えた写真を出す。
- **SR-57: 共有の後に足す写真も断る** (表に無い)。作成の時だけ確かめると、共有してから読めるだけの写真を足せた。配信の時の判定は前と同じ `check_visible` で、ファイルの共有と同じく、後から書き込み権を失っても共有は残る。
- **SR-58: フォルダの共有で、共有のルートに置いたハードリンクを uuid で引けなくなった**。最初の名前の親がルートの外にあると、親を辿る判定はルートに着かない。前はルートの一覧の照合がそれを拾っていた。表のとおり一覧の照合はアルバムだけにした。
- **SR-22: 人物には作成者の列を足した** (表に無い)。クラスタの無い人物は写真が無いので、表の「触る写真への書き込み権」では誰でも改名・統合できたままだった。作成者は自分の人物を、写真の書き込み権が無くても改名・統合できる。人物のクラスタを変えるには、そのクラスタの写真をすべて書ける必要がある。
  - 自動クラスタは全利用者の顔を照合するので、複数の利用者の写真にまたがるクラスタは、管理者 (か人物の作成者) しか変えられない。PA-22 の「両方に写る人物は、見えるクラスタを書き換えられる」は 403 になった (既存のテストを改めた)。
  - 統合で呼び手に見えないクラスタが残れば、元の人物は消さずに残す。見えないのに書ける写真 (Write だけの投函箱) のときに起きる。
- **SR-63: 管理者の一覧は前と同じ** (全部見えるので数え直さない)。公開共有の顔クラスタの一覧は、作成者が管理者でも共有の範囲で数える。公開共有の人物の一覧は前から共有の範囲で数えていた (`SharePersonSummary`)。
- **SR-21: 別のバックエンドの写真は、要求ごとに一覧を引いて 1 件ずつ判じる**。SQL にはその inode の行が無い。見えると判じた id を `json_each` で SQL に渡し、見えない行は数えない。ふつうは 0 件で、`photo_assets` を 1 回なめるだけ。行ごとの検査は残し、SQL と食い違ったときの権威にした。
- **SR-91: ジョブに渡すパスは替えていない**。変換 (`api/convert.rs`、AI チャットの `convert_media`)・高解像度化 (`api/ai.rs`、AI チャットの `upscale_image`)・AI チャットのメディア (`ai_chat/media.rs`) は、パスを要求の後で動くジョブに渡すので、開いた File をジョブまで持たせる変更が要る。写真のプレビュー (`api/photos/preview.rs`) は、写真がオブジェクトストレージだけなので fs に届かない。下の「気づいた別の問題」。
  - 子の exiftool・ffprobe には `/proc/<pid>/fd/N` を渡す。記述子は close-on-exec なので、子の `/proc/self` では開けない。SR-44 で変換器を別の利用者に落とすときは、記述子を渡す形に替える。
  - 473c2936 だけでは clippy (`needless_borrows_for_generic_args`) が落ちる。段の終わりの検査で見つけ、5d48eaea で直した。

### テスト

- SR-86: `ai_chat::tools` の `a_photo_search_runs_a_bounded_number_of_queries` (50 件は 8 件で切られ、注記に残りの件数が出る、重複は数えない)。
- SR-90: `editor_collab` の `a_save_is_refused_before_its_body_is_read`。無い uuid・見えないファイル・書けないファイル・上限を超える Content-Length は本文を読まずに断る。壊れた JSON と空の client_id は読んだ後に 400 で、ファイルは変わらない。所有者の保存は書き込まれる。
- SR-92: `util` の `nothing_an_acl_decides_is_cached_by_the_kernel` (認証のある構成ではキャッシュしない、無認証と `FS_ATTR_CACHE_PRIVATE` ではする)。`ttl_for` はプロセス全体の認証の旗を読むので、規則を分けて確かめた。
- ACL の 500: `storage::backend_access` の既存のテストに、箱に入れても型で見分けられることを足した。`api::files` の `an_acl_the_backends_settings_fix_is_refused_with_the_reason` (fs バックエンドの上の ACL の編集が 409 とコードと理由を返し、ACL は変わらない) と `a_recursive_acl_update_skips_a_backend_whose_settings_fix_it` (対象なら止まり、routing の仮想フォルダの下のマウントは skipped 1 で続く)。フロントの `aclSaveFailure.test.ts`。
- SR-72: `api::ai` の `a_share_visitor_sees_no_owner_acl_or_path_above_the_share` (共有の受け手の unit に作成者のパス・owner_uid・acl_principals が無く、本人の unit には残る)。`api::shares` の `a_shared_files_transcript_names_only_the_path_inside_the_share` (実のハンドラで、`/home/alice` の下を共有したときの字幕の path がトップも unit も `/talk.mp3`)。要約は Qdrant を引くので、単体テストでは組み立ての関数を確かめた。
- SR-85: `api::photos` の `reverse_geocoding_follows_the_external_services_setting` (一括の停止・自分のスイッチ・空欄・壊れた設定・file:// で送らない、ほかの機能のスイッチと古い設定では既定、座標は 5 桁) と `the_places_list_sends_nothing_with_external_services_off` (実のハンドラで、外部サービスを止めると GPS 付きの写真があっても待ち行列に入らず `pending_geocode` が 0)。`api::config` の `the_browser_is_not_told_where_the_geocoder_is`。フロントの `externalServices.test.ts` に 2 本 (設定画面の保存でスイッチと URL が残る、一括の停止で止まる)。
- SR-62: `api::photos::events` の `a_deletion_reaches_only_who_could_see_the_photo` (名指しの uid と `*` には届き、ほかの uid には `/` の接頭辞でも届かない、名前の分からない削除は届かない、消えた写真の `PeopleChanged` は届かない、残る写真の `SimilarityChanged` は見える人だけ、クライアントへは `asset_id` が無い)。`workers::photo_event_worker` の `a_photos_deletion_names_who_could_see_it` (ワーカーが readers を `AssetDeleted` に載せ、預かりは 1 回で消える)。既存の `events_leave_without_paths_or_uuids` に readers が出ないことを足した。
- SR-57: `api::shares` の `a_shared_album_holds_only_photos_its_owner_may_write` (読めるだけの写真が入ったアルバムの共有は 403 とコード、外せば共有でき、共有中は読めるだけの写真を足せず、書ける写真は足せる)。フロントの `albumPhotoNotWritable.test.ts`。
- SR-58: `stores::photo_store` の `a_thumbnail_request_finds_the_clusters_face_inside_the_scope` (範囲の外なら代表の代わりに範囲の中の顔、写真の id でも引け、見えない写真の顔は飛ばし、隠れたクラスタと無い id は None)。`api::shares` の `an_album_share_resolves_only_the_photos_it_lists`。フォルダの共有の uuid の解決は既存の `uuid_outside_the_share_subtree_is_rejected` が通る。
- SR-22: `api::photos` の `seeing_a_persons_photo_does_not_let_anyone_change_them`。2000 が 1000 に読み取りで共有した写真と、1000 が 2000 のクラスタに入れた自分の写真で、1000 は 田中花子 を改名・統合 (どちら向きも)・クラスタの統合・顔の除外・分割できず 403。自分の顔は外せる。2000 も 1000 の写真が入ったクラスタの人物は改名できない。クラスタの無い人物は作成者だけが変えられ、作成者の無い人物は誰も (管理者以外) 変えられない。投函箱の写真のクラスタは統合で移らず、元の人物に残る。既存の `another_users_person_cannot_be_read_or_changed` と `a_cluster_goes_only_to_a_person_the_user_can_see` を新しい規則に改めた。
- SR-63: `api::photos` の `a_shared_person_is_counted_over_the_photos_the_viewer_sees` (両方の写真に写る人物は、1000 には自分のクラスタと key と 1 枚・1 顔・自分の写真の代表、2000 には自分の分。両方の写真のクラスタは、保存された代表が 2000 の写真でも 1000 には自分の写真の顔が代表。共有の範囲の外の写真は数えない)。
- SR-21: `api::photos` の `a_search_does_not_count_photos_the_caller_cannot_see` (2000 の非公開の写真 30 枚に一致する検索は、1000 には 0 件で next_offset 0。場所で絞ると自分の 1 枚で next_offset 1。統合検索も同じ。顔クラスタと類似グループの一覧も他人の分を数えない)。`api::shares` の `a_shared_folders_search_counts_only_the_folder` (共有したフォルダの外の、作成者の写真 20 枚に一致する場所・`/` の接頭辞・外のファイルの接頭辞で、見つからず数えない)。`stores::photo_store` の `a_listing_shows_in_sql_only_what_the_user_sees` (SQL の可視性、別のバックエンドの写真は名指しのときだけ通り、ローカルの行を名指ししても通らない)。直す前のコードでは、1 本目の next_offset が 30 になる。
- SR-91: `local_fs_backend` の `a_reader_gets_the_file_opened_not_a_path_to_open_again`。開いた後に途中のディレクトリを外への symlink に差し替えても、読み手は元のファイルを読む (古いパスは外へ行く)。symlink・ディレクトリ・差し替えたディレクトリの下のファイルは開かない。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (918 件、無視 1)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings` (dev のコンテナで。clippy は増分の状態で落ちたので `CARGO_INCREMENTAL=0` で流した)、フロントの `pnpm lint` (エラー 0)・`pnpm test` (128 ファイル・1,315 件)・`pnpm exec tsc -b`、`bash -n async-setup.sh`・`check-settings-registry.sh`・`check-proxy-routes.sh`・settings-reference.toml の作り直しの差分なし・`check-doc-links.py`。途中の全件のテストで、run_code の実の実行のテスト 3 本が負荷で 1 回落ち、流し直すと通った。

### dev に流す SQL

SR-22 で `photo_people` に列を足した (0001_init.sql)。今の dev の DB には無い。新しいバックエンドは列が無くても落ちない。作成者は「記録なし」と読まれ (クラスタの無い人物は管理者だけが変えられる)、人物を作るたびに journal に `could not record who created a person` が出る。新しいバックエンドを起動する前に次を流すか、DB を作り直す:

```sql
ALTER TABLE photo_people ADD COLUMN created_by INTEGER;
```

### 次の起動で変わること

dev のサービスは再起動していない。バックエンドの release バイナリは、次のセットアップ (か再ビルドと再起動) で新しいものになる。フロントは Vite の dev サーバーなので、ページを開き直せば新しいコードになる。

- **dev は無認証で、運用者 (uid 1000) は管理者として扱われる**。SR-21・SR-22・SR-62・SR-63 は管理者には何も変えないので、dev の写真の画面の見え方は変わらない。SR-92 も無認証の構成ではキャッシュを残す。
- **SR-85**: 逆ジオコーディングは既定でオンのまま、座標を小数 5 桁で送る。設定画面の「外部サービス」で「写真の場所の名前」を切ると送らない。公開の shell 設定から `geocodingUrl` が消える。
- **SR-57**: 他人から読み取りで共有された写真が入ったアルバムは、共有できない (外すと共有できる)。共有中のアルバムには、書き込み権のある写真だけを足せる。
- **SR-90**: 共同編集の保存の本文は 32 MiB まで (既定の `FS_EDITOR_COLLAB_MAX_BYTES` の 4 倍)。
- **SR-91**: fs バックエンドのファイルのダウンロード・プレビュー・メタデータは、バックエンドが開いた記述子から読む。dev に fs バックエンドは無い。
- **ACL の 500**: fs か gdrive のバックエンドの上で ACL を変えると、409 と理由が出る。dev に該当のバックエンドは無い。

### 次のセットアップで確かめること

- 写真の画面のタイムライン・検索 (語あり・語なし)・人物・顔クラスタ・類似グループが今までどおり出て、スクロールで続きが読めること。
- 設定画面の「外部サービス」に「写真の場所の名前 (逆ジオコーディング)」の行と URL の欄が出ること。切って保存すると、30 分ごとの掃引で journal に Nominatim への要求が出ないこと (`/places` の「解決中」の表示も出ない)。
- テキストエディタの保存 (共同編集の JSON の形) が今までどおり通ること。
- WebDAV の GET と COPY、Collabora での編集 (WOPI の GetFile)、SQLite のプレビュー、アーカイブの一覧、AI チャットの read_file と grep が、オブジェクトストレージのファイルで今までどおり動くこと (読む場所はプールのパスのまま)。
- 読み取りで共有された写真を入れたアルバムの共有が、理由つきで断られること。
- 認証のある構成と一般ユーザーは dev に無いので、SR-21・SR-22・SR-62・SR-63・SR-92 の断る側は単体テストで見ている。

### 気づいた別の問題

- **無認証の構成の FUSE のキャッシュ**: `ttl_for` は無認証の構成では全部を 1 秒キャッシュさせる。無認証の構成でも管理者は `FS_NO_AUTH_UID` だけで、ほかのローカルのアカウントは管理者ではない。運用者が引いた直後の 1 秒は、ほかのアカウントも名前を当てれば何でも stat できる (SR-92 と同じ形)。指示どおり `*` の inode だけを変え、ここは触っていない。
- **自動クラスタが利用者をまたぐ**: `find_or_create_face_cluster` は全利用者のクラスタと照合する。SR-22 の規則では、複数の利用者の写真にまたがるクラスタは管理者しか変えられず、人物はその作成者と管理者だけが変えられる。家族で同じ人を撮る構成では人物の画面がほぼ読み取り専用になる。利用者ごとにクラスタを分けるのが構造の直し方。
- **SR-91 の残り**: 変換・高解像度化 (Web と AI チャット) と AI チャットのメディアは、まだ `get_local_path` のパスをジョブに渡す。fs バックエンドのファイルを入力にすると、確かめてから開くまでの差し替えが効く。開いた File (か、それを写した一時ファイル) をジョブまで持たせる変更が要る。
- `PeopleChanged` の `person_ids`・`cluster_ids` は、写真に結び付かない変更 (人物の作成・改名・グループ) ではまだ全員に流れる。id だけで名前は載らない。

## 段 9: RAG の索引ワーカーとタスクキュー (と SR-93・SR-94) (2026-10-07)

段 9 の 9 件のうち 8 件 (SR-34・SR-35・SR-36・SR-38・SR-74・SR-76・SR-93・SR-94) を直した。
SR-84 は Rust の側 (状態のファイルの読み方) だけが入り、async-setup.sh の使われていない関数の削除が残る。方針の表の ✅ は付けていない (下の「残り」)。
欠陥は 3 つの形に分かれた。
1 つは、索引ワーカーが自分の持つものを外へ漏らすこと。子に全権の鍵を環境ごと渡し (SR-38)、全員のファイル名を uid 1000 の監査の行に書いた (SR-34)。
もう 1 つは、キューが止まらない入力に弱いこと。落ちるタスクを取り直し続け (SR-35)、重ならない repath を積み上げた (SR-36)。
残りは、確かめた時点と使う時点のずれ。上書きの前の本文を検索で返し (SR-76)、確かめたパスをジョブが開き直した (SR-93)。

| SR | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SR-35 | 8f4146ab | `reset_worker` は、attempts が `DEFAULT_MAX_ATTEMPTS` に届いた running の行を戻さずに止める (`park_exhausted_in_tx`)。子は親に error の結果を報告し (PA-85)、親の無いタスクは failed にして子の結果を消す (PA-97)。止めた親の id を返す。claim も上限に届いた pending の行を止め、空いた分を次の行で埋める (`CLAIM_QUERY` はクエリプランのテストと共有)。worker-reset のハンドラ (`recover_worker`) は、止めた rag_index のファイルを `rag_index_state` に failed で記録する | `stores/task_queue_store.rs`、`workers/task_queue.rs`、`api/tasks.rs` |
| SR-36 | e6485072 | `rag_repath_task_id` (`rag_repath:<uuid>`) で repath を 1 ファイル 1 行に重ねる。待っている行は payload の更新だけ、走っている行は rerun で 1 回だけ走り直す。索引ワーカーの周回は repath を `take_turn` で 32 件 (`REPATH_PER_TURN`) までにして index に進み、残りがあれば待ちに入らない | `workers/{task_queue,rag_event_worker}.rs`、`rag_index_worker/mod.rs` |
| SR-34 | 6a8620ed | `POST /internal/logs` に `file_uuid` を足し、行の持ち主をその inode の所有者にする (`audit_row_uid`)。inode が無ければシステムの行 (`SYSTEM_AUDIT_UID` = 0、管理者にだけ見える)。索引ワーカーは uid 0 とファイルの uuid を送る。変換の失敗の行は、ジョブを始めた利用者 (START の行と同じ) で書く | `api/logs.rs`、`rag_index_worker/backend.rs`、`ffmpeg_worker.rs` |
| SR-38 | 421cfa73、91b703c9 | `common::process::clear_environment` が子の環境を空にし、`child_keeps_variable` の名前 (PATH・HOME・USER・LOGNAME・LANG・LANGUAGE・TZ・TMPDIR・LD_LIBRARY_PATH・GPU_DEVICE_ORDINAL と、LC_・XDG_・CUDA_・NVIDIA_・GGML_・HIP_・ROCR_・HSA_・VK_・LIBVA_・OMP_ の接頭辞) とコマンドに直に設定した変数だけを戻す。索引ワーカーの子はすべて `rag_index_worker/child.rs` の `contained()` の中で作る (pdftotext・soffice・ffprobe・ffmpeg・whisper-server・whisper-cli)。埋め込みの CLI の予備経路も同じ関数を通す。索引ワーカーの main の最初に `forbid_inspection` (`prctl(PR_SET_DUMPABLE, 0)`) を呼び、失敗したら起動しない。91b703c9 はテストが使う環境変数を許可リストに足したもの (421cfa73 だけでは CI の registry のジョブが落ちる) | `common/{process,env,embedding_native}.rs`、`rag_index_worker/{child,mod,documents,video,whisper}.rs`、`bin/rag_index_worker.rs`、`scripts/settings-registry-allow.txt` |
| SR-76 | d74b8784 | `common::metadata::rag_index_is_current`: `rag_index_state` の最後の実行が ok か partial で、その時の (size, mtime) が今の inode と同じときだけ、点は今の中身のもの。search_rag は `resolve_current_projection` でこれを見て、古い点のファイルを結果から落とす。要約は点を読んだ後に古ければ本文も単位も返さず、`index_stale: true` と「索引し直すまで要約は出しません」で返す (組み立ては `index_report_from_points` に切り出した) | `common/metadata.rs`、`ai_chat/rag_search.rs`、`api/ai.rs` |
| SR-94 | 3f0a8d5e | asset_id の無い `PeopleChanged` は、管理者と、名指しの人物かクラスタのどれかが見える利用者 (`seen_people_and_clusters`) にだけ流し、id はその利用者に見えるものに絞る (`people_event_as_seen_by`)。誰も名指さないものは管理者だけ。公開共有の購読者 (フォルダの共有の scope_root、アルバムの共有のストリーム) には流さない。グループの削除のイベントにメンバーの id を載せ、写真の検索の索引はグループのイベントで文書を作り直さない | `api/photos/{events,people,mod}.rs`、`api/shares.rs`、`workers/photo_search_index_worker.rs` |
| SR-93 | c2139f02 | 変換 (Web と AI チャットの convert_media)・高解像度化 (Web と AI チャットの upscale_image)・AI チャットのメディアの 5 か所を `storage::local_read` にし、`LocalRead` をジョブが終わるまで持つ。`ConversionManager::start_job` は `LocalRead` を受け、`ImageUpscaleStartJobParams` は `source_read: Arc<LocalRead>`、チャットのメディアは `MediaOrigin::Storage` が持つ。`LocalRead::at` (そのまま読むパス) を足した | `api/{convert,ai}.rs`、`ai_chat/{operations,media}.rs`、`workers/{ffmpeg_worker,image_upscale_worker}.rs`、`storage/local_read.rs` |
| SR-74 | 192bf781 | settings_table に `LLAMA_CPP_EMBEDDING_SERVER_API_KEY` (cbi、`!secret:36`)。`write_embedding_env` が embedding.env に `LLAMA_API_KEY` として書く。バックエンドと索引ワーカーは `/v1/embeddings` に Bearer で付ける | `async-setup.sh`、`common/embedding_native.rs`、`scripts/settings-registry-allow.txt`、`docs/setup.md`、`docs/settings-reference.toml` |
| SR-84 (一部) | 5637133c | `backend_runtime::read_state_file`: `O_NOFOLLOW | O_NONBLOCK` で開き、開いたハンドルで通常ファイルか・64 KiB 以下かを確かめて読む。`<backend>.selected` と launcher の記録の読み取りが使う | `common/backend_runtime.rs` |

### 方針の表と違うところ

- **SR-35: 止めたファイルを failed で記録する** (表に無い)。止めるだけだと、reconcile の周回 (30 分ごと) が「索引されていないファイル」として積み直し、生き返った行 (attempts = 0) でまた 5 回落ちる。fail の ack が試行を使い切った行を記録するのと同じにした。記録は今の inode の指紋なので、ファイルが書き換えられれば reconcile がまた拾う。
  - claim の側で止まる行は、今のコードでは古い worker-reset が戻した行しか無い。そちらは記録していない (reconcile が一度生き返らせ、次の 5 回で worker-reset が記録する)。
  - バッチで取ったタスクは、落とした 1 件と一緒に試行を使う。同じバッチの罪の無いタスクも 5 回で止まる。どれが落としたかは分からないので、表のとおり試行で止めた。止まったものは書き換えか reconcile で戻る。
- **SR-36: 交互の単位は「1 周に repath 32 件」にした**。index の調整の周回は `ai_index_batch_size` 件まで取るので、repath も周回ごとに上限を付ければ交互になる。32 は定数で、設定の表には足していない。repath は今の場所をバックエンドから引き直すので、1 件に重ねて失うものは無い。
- **SR-34: 行の持ち主はバックエンドが決める**。索引ワーカーの 60 か所の呼び出しに所有者を引かせる代わりに、ログの要求に `file_uuid` を載せ、バックエンドが inode の所有者を引く。ハードリンクで uuid を共有するファイルは、`get_inode_by_uuid` が返す inode の所有者になる。
  - 変換の失敗の行は「ファイルの所有者」ではなく「ジョブを始めた利用者」にした。同じジョブの START の行がその利用者のもので、行が名指すのはその利用者が読めた変換元のブロブと ffmpeg のエラーだけ。ジョブを始めた利用者が自分の失敗を見られなくなるのを避けた。
- **SR-38: 子に残す名前は、子ごとではなく 1 つの許可リストにした**。pdftotext は何も読まないが、soffice は HOME と XDG・ロケール・PATH、whisper.cpp と ffmpeg は GPU のランタイムの変数 (CUDA・Vulkan・VA-API・ggml) を読む。どれも鍵の入る名前ではないので、1 つの表にまとめた。
  - 表に加えて `forbid_inspection` を足した (依頼の指示)。子は同じ uid (rag-index) なので、環境を空にしても親の `/proc/<pid>/environ` を読めた。dump 不可のプロセスの environ と mem は、`CAP_SYS_PTRACE` の無い同じ uid のプロセスから読めない。子は exec で dump 可に戻るが、鍵を持たない。
  - 埋め込みの CLI の予備経路 (`common::embedding_native`) も含めた。索引ワーカーが細工できるファイルの本文を渡して動かす子だから。バックエンド (root) がこの経路を使うときも環境は空になる。
  - ネイティブのバイナリの起動時のプローブ (`native_binaries` の `--help`・`--list-devices`・nvidia-smi・ldconfig) は含めていない。細工できる入力を読まず、信頼できるバイナリを決まった引数で動かすだけなので。
- **SR-76: 点ごとの指紋ではなく `rag_index_state` を使った**。点の payload に指紋は無く、足すと既存の点が全部「指紋無し」になる。`rag_index_state` は ack が「読んだときの (size, mtime)」で記録するので、最後に点を書いた実行の指紋になる。
  - failed は今の inode の指紋で記録される (`record_rag_index_state` の既定)。古い点を「今のもの」と取り違えないよう、ok と partial だけを今のものとした。記録の無いファイル (reconcile が採用する前のもの) も古いかもしれない側に倒した。dev の `rag_index_state` は ok 995 件・failed 1 件。
  - 検索では本文だけでなく、そのファイルを結果から落とした。古い本文が語に一致したこと自体が、消した記述の中身を語るので。ファイル名だけの単位も一緒に落ちる。再索引が済めば戻る。
- **SR-94: 公開共有の購読者には流さない**。名指しの人物が共有の中に写るかは、id からは分からない (共有の範囲で数え直す SQL は一覧にはあるが、イベントごとに回すには重い)。共有の画面の人物の一覧は、改名などをその場では映さず、開き直すと映る。写真に結び付くイベントは今までどおり届く。
  - グループの削除にメンバーの id を載せた (表に無い)。誰も名指さないイベントは管理者だけに流すことにしたので、そのままではグループを見ていた利用者に届かない。作成・変更・メンバーの移動のイベントは前から id を載せている。写真の検索の索引は、これらで文書を作り直していた (グループ名はどの文書にも入らない) ので、グループのイベントでは作り直さないようにした。
- **SR-93: 写真のプレビュー (`api/photos/preview.rs`) は替えていない**。写真はプールにしか無く、パスはプールのもの (段 8 の判断と同じ)。ほかで `get_local_path` を呼ばないことはテストで確かめる。
- **SR-74: 鍵は環境変数 `LLAMA_API_KEY` で渡す**。`--api-key` はコマンドラインに載り、`/proc/<pid>/cmdline` は誰にでも読める。llama-server b10087 が読む名前は `LLAMA_API_KEY` (`LLAMA_ARG_API_KEY` ではない) で、バイナリの文字列と実際の起動で確かめた。
  - 鍵で止まるのは、鍵の無い利用 (スロットの占有) まで。再起動の隙にポートを取ったプロセスは、本文と検索語と、この鍵を受け取れる。鍵は埋め込みにしか使えないので、全権の鍵と違って広がらない。ポートの取り合いそのものを止めるには、Unix ソケットで待つ必要がある (Qdrant も同じ)。

### テスト

- SR-35: `api::tasks` の `a_file_the_worker_keeps_dying_on_is_parked_and_recorded` (5 回取って 5 回再起動すると failed になり、`rag_index_state` が failed になり、次のファイルが取られる。試行の残る行は戻り、記録されない)。`stores::task_queue_store` の `a_child_its_worker_keeps_dying_on_reports_to_its_parent` と `a_claim_parks_a_row_out_of_attempts_and_takes_the_next`。
- SR-36: `rag_event_worker` の `repeated_acl_changes_queue_one_repath_per_file` (ACL の変更 5 回で repath はファイルごとに 1 行、走っている repath は rerun)。`rag_index_worker` の `a_repath_turn_stops_at_its_limit`。
- SR-34: `api::logs` の `a_workers_row_belongs_to_the_files_owner` (所有者・システムの行、一般ユーザーには自分のファイルの行だけ、管理者には全部)。`ffmpeg_worker` の `a_failed_conversion_is_logged_as_its_owners_row`。
- SR-38: `rag_index_worker::child` に 3 本。`a_child_starts_without_the_workers_keys` (テストが置いた秘密が tokio の子にも文書の抽出の子にも届かず、PATH と直に設定した変数は届き、ほかの名前は許可リストのものだけ)。`every_child_is_contained` (子を作る行がすべて `contained(` を通り、埋め込みの CLI が環境を空にする)。`a_child_cannot_read_the_workers_environment` (テストのバイナリの写しの中で、子の `cat` が親の environ を読めたものが、`forbid_inspection` の後は Permission denied。root で走るとき (dev のコンテナ) は、写しのスレッドと子の bounding set から `CAP_SYS_PTRACE` を落としてから確かめる。dev のコンテナで root と nobody の両方で通した)。
- SR-76: `rag_search` の `a_hit_from_overwritten_bytes_is_left_out`、`api::ai` の `an_overwritten_files_summary_shows_none_of_its_old_text` (記録なし・上書き後・新しい中身の失敗で出ず、ok / partial で今の指紋なら出る)。
- SR-94: `api::photos` の `a_people_change_reaches_only_who_sees_the_people`。既存の `a_deletion_reaches_only_who_could_see_the_photo` の「写真に結び付かない変更は誰にでも届く」を、誰も名指さないものは管理者だけに改めた。
- SR-93: `ffmpeg_worker` の `a_conversion_reads_the_file_opened_when_it_was_asked_for` (fs バックエンドのファイルを開いた後、途中のディレクトリを外への symlink に差し替えてから始めた変換が、開いた 1 秒の音を変換し、外の 6 秒の音ではない)。`storage::local_read` の `no_reader_opens_a_checked_path_again`。
- SR-74: `common::embedding_native` の `the_embedding_server_is_asked_with_its_key`。dev のコンテナで llama-server b10087 (cpu) を別のポート (16999) で `LLAMA_API_KEY` 付きで動かし、`/health` と `/v1/models` は 200、`/v1/embeddings` はキー無し・違うキーで 401、正しいキーで 200 を確かめて止めた。
- SR-84: `backend_runtime` の `a_state_file_is_read_only_as_a_regular_file` (symlink の先が出ない、FIFO で止まらない、symlink の launcher の記録は読まない、通常ファイルは読み上限を超えたものは読まない)。
- 段の終わりの検査: `cargo test --lib --locked` (935 件、無視 1)・`cargo check --bins --locked` (dev のコンテナ)、`bash -n async-setup.sh` とコンテナ側のヒアドキュメント、`check-settings-registry.sh` ((a)〜(f) とも OK。`LLAMA_API_KEY` は「コードから読まれていない」の注意に出る)、`check-proxy-routes.sh`、settings-reference.toml の作り直し (SR-74 の行が増えた)、`check-doc-links.py`。
- **clippy**: SR-35・SR-36・SR-34・SR-38・SR-76・SR-94 は、コミットごとに `cargo clippy --all-targets --no-deps --locked -- -D warnings` を通した。SR-84 (一部)・SR-93・SR-74 と段の終わりの clippy は、Claude Code の自動の権限判定に止められて流せていない。この 3 つと 91b703c9 とこの記録は push していない (下の「残り」)。

### dev に流す SQL

なし (表も列も変えていない)。

### 次の起動で変わること

dev のサービスは再起動していない。バックエンド・索引ワーカーの release バイナリは、次のセットアップ (か再ビルドと再起動) で新しいものになる。

- **SR-38**: 索引ワーカーは dump 不可になる。`cat /proc/<索引ワーカーの pid>/environ` は root にしか読めない。索引ワーカーの子 (pdftotext・soffice・ffmpeg・whisper.cpp) の environ には PATH・HOME・ロケールと GPU の変数だけが残る。whisper サービス (rag-whisper) の子も同じ関数を通るので、環境は空になる。
- **SR-34**: 監査ログの索引の行は、ファイルの所有者の行になる。dev は無認証で運用者 (uid 1000) が管理者なので、見え方は変わらない。消えたファイルの行は uid 0 になる。
- **SR-35**: 索引ワーカーが同じタスクで 5 回落ちると、そのタスクは failed になり、journal に `a task was parked` が出る。
- **SR-36**: 新しい repath の id は `rag_repath:<uuid>`。前の乱数の id の行はそのまま処理されて消える。
- **SR-76**: 書き換えた後、索引し直す前のファイルは、チャットの検索に出ず、サイドバーの要約は「索引し直すまで要約は出しません」になる。`rag_index_state` の無いファイルも同じ (reconcile が採用すれば戻る)。
- **SR-94**: 一般ユーザーには、見えない人物の改名などのイベントが届かない。dev は管理者だけなので変わらない。
- **SR-93**: 変換・高解像度化・チャットのメディアは、fs バックエンドのファイルを開いた記述子から読む。dev に fs バックエンドは無い。

### 次のセットアップで確かめること

- **SR-74**: `/etc/rag-system/embedding.env` に `LLAMA_API_KEY=`、`backend.env` と `index-worker.env` に `LLAMA_CPP_EMBEDDING_SERVER_API_KEY=` が同じ値で入ること (rag-dev.toml に自動生成の値が書き戻されること)。`rag-llama-embedding` が起動し、ExecStartPost (`/v1/models`) が通ること。`curl -s -o /dev/null -w '%{http_code}' -d '{"input":["x"]}' http://127.0.0.1:6900/v1/embeddings` が 401 になること。チャットの検索と索引の埋め込みが今までどおり動くこと。`/system/services` の embedding が緑のままであること (`/health` はキー無しで通る)。
- **SR-38**: 索引で PDF・DOCX (soffice)・動画 (フレームと whisper)・音声が今までどおり処理されること。soffice が HOME (`/var/lib/rag-index`) にプロファイルを作れること。GPU の whisper と埋め込みの CLI が CUDA を選ぶこと (環境を空にしたので、GPU の変数が許可リストから漏れていれば CPU に落ちる)。`runuser -u rag-index -- cat /proc/$(systemctl show -p MainPID --value rag-index-worker)/environ` が Permission denied になること。

### 残り

- **SR-84 の残り**: async-setup.sh の使われていない `patch_native_backend_sources` (ggml のパッチ。`build_legacy_cuda_backend` の前、python のヒアドキュメントを含めて約 190 行) の削除。範囲を消す `sed -i` が Claude Code の自動の権限判定に止められ、別の手段で同じ削除をすることも禁じられたので、段 9 の中では入れなかった。2026-10-07 に、利用者の了承を得てオーケストレータが Edit で消した (呼び出しが無いことを grep で確かめ、`bash -n`・コンテナ側のヒアドキュメントの構文・check-settings-registry・check-proxy-routes を通した)。これで SR-84 は済み。`GGML_BACKEND_STATE_DIR` は env に残しているが、読む側は状態のファイルを `O_NOFOLLOW` で開く (5637133c)。
- **clippy と push**: 5637133c (SR-84 の一部)・c2139f02 (SR-93)・91b703c9 (registry の許可リスト)・192bf781 (SR-74) とこの記録のコミットは、clippy を流せず push していない。origin/main の 421cfa73 (SR-38) は、91b703c9 が push されるまで CI の registry のジョブが落ちる。

### 気づいた別の問題

- **rag-ai の中の同じ uid**: whisper サービスと Python の AI サービスは同じ rag-ai で動き、どれも AI 用のトークンを環境に持つ。whisper サービスの子 (ffmpeg・whisper.cpp) は環境を空にしたが、同じ uid のほかの rag-ai のプロセス (dump 可) の environ は読める。AI 用のトークンは worker-config だけに通る鍵なので、索引ワーカーの全権のトークンほど重くない。閉じるなら rag-ai の各プロセスも dump 不可にする。
- **ネイティブのプローブ**: 索引ワーカーと whisper サービスが起動時に動かすプローブ (`native_binaries`) は環境を継ぐ。入力は信頼できるが、同じ `clear_environment` に寄せると表がそろう。
- **Qdrant のポート**: SR-74 と同じく、再起動の隙に 127.0.0.1:6333 を取ったプロセスは `QDRANT_API_KEY` を受け取れる。

## 段 10 (と SR-16 の残り) (2026-10-07)

段 10 の 2 件 (SR-27・SR-70) と、段 11 の SR-16 の残り (rag-backend の `UMask=0077`) を直した。
3 件とも `common/code_sandbox.rs` の `run_python` が作業場所を作るところから始まる。
SR-70 は作業場所の置き場所の問題で、共有の `/tmp` に他人の読める親を作っていた。
SR-27 は量の問題で、出力も作業場所も同時実行も、上限がバックエンドの側に無かった。
SR-16 の残りは、その作業場所のファイルが、バックエンドの umask に頼って 65534 に読めていたことだった。

| SR | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SR-70 | 8fdf73c8 | 作業場所の用意を `prepare_workspace` に切り出し、実行のディレクトリ (`/tmp/rag-code-<id>`) を `DirBuilder` の `mode(0o700)` で作る (作った時点から閉じている)。`create_dir_all` ではなく `create_dir` なので、同じ名前が既にあれば使わない。docker は workspace そのものを bind するので、コンテナは親を通らない | `common/code_sandbox.rs` |
| SR-27 | 6ebf8b72 | 出力は `read_tail` が最後まで読み、各ストリームの末尾 32,000 バイト (8,000 文字ぶん) だけを、最初に確保した大きさの中で持つ。`--log-driver none` でデーモンのディスクにも書かせない。workspace は実行ごとの tmpfs (size = 入力とコードのページ + `FS_CODE_SANDBOX_WORKSPACE_MB`、nr_inodes = 入力 + 1,025、uid/gid 65534・0700・nosuid・nodev・noexec) で、mount できなければ実行しない。`SandboxGate` が全体 (`FS_CODE_SANDBOX_MAX_CONCURRENT`、既定 2) と 1 人あたり (`FS_CODE_SANDBOX_MAX_CONCURRENT_PER_USER`、既定 1) の枠を配り、超えた分は制限時間 + 30 秒まで待って断る。run_code は入力を読む前に枠を取る。`run_python` は枠 (`SandboxSlot`) を値で受け、`RunningContainer` の Drop が、捨てられた実行のクライアントを kill してから `docker rm --force` し、その後で枠を返す | `common/code_sandbox.rs`、`ai_chat/run_code.rs`、`common/logging.rs`、`async-setup.sh`、`docs/settings-reference.toml`、`docs/AI_Chat.md` |
| SR-16 (残り) | 2e97be8d | `write_for_sandbox` が `__main__.py` と入力を書いた後に `set_permissions` で 0644 にする。rag-backend.service に `UMask=0077`。ExecStartPre の `mkdir -p "$FS_MOUNT_POINT"` は `umask 022` で流し、main.rs のマウントポイントの作成は `storage::create_mount_point` (足りないディレクトリを 0700 で作って 0755 にする) にした。ユニットの上と `prepare_data_dirs` のコメント、docs/setup.md を直した | `common/code_sandbox.rs`、`storage/mod.rs`、`main.rs`、`async-setup.sh`、`docs/setup.md` |

### 方針の表と違うところ

- **SR-27: 作業場所の上限は、実行ごとに mount する tmpfs にした**。表は「作業場所に大きさの上限を付け」とだけ書いていた。docker の側には、bind mount の大きさを絞る口が無い (`--storage-opt size=` はコンテナの rootfs だけ、しかも overlay2 と xfs の pquota が要る)。コンテナの中の tmpfs に置くと、入力を入れる口と成果物を出す口が無くなる (`docker cp` は tmpfs に届かない)。`--ulimit fsize` はファイル 1 本ごとの上限で、合計にならない。ホストの側で、workspace のディレクトリに大きさと inode の数を決めた tmpfs を mount し、それを bind する形にした
  - バックエンドは root なので mount できる。dev の LXD の中でも、tmpfs を mount して docker から bind できること、コンテナ (65534) の書き込みが size と nr_inodes で `ENOSPC` になること、`--log-driver none` でも attach で出力が届くことを、手で確かめてから入れた
  - mount できない (root でない) ときは、上限の無いディレクトリに戻さず、実行を断る。モジュールの頭の「緩める口を作らない」と同じ考え方
  - 入力の分は上限の外に足す。`FS_CODE_SANDBOX_WORKSPACE_MB` は「コードが書ける量」になり、入力が大きくても書ける量は減らない
  - tmpfs のページは書いたプロセスのメモリの cgroup に数えられる。コンテナが書いた分は、そのコンテナの `--memory` にも入る
  - workspace の持ち主を 65534 にして 0700 にした (前は root の 0777)。親の 0700 と合わせて二重に閉じる
- **SR-27: 「上限まで読んで捨て」は「最後まで読み、末尾だけ持つ」にした**。先頭を残して読むのをやめると、パイプが詰まって、たくさん出力する実行が制限時間まで止まる。モデルが直すのに要るのは末尾 (traceback) なので、`clamp_stream` が前から切っていたのと合わせた。持つのは各ストリーム 32,000 バイトで、読み終えてから 8,000 文字に切る。切った位置が文字の途中なら、その残りを捨ててから表示する
- **SR-27: `--log-driver none` を足した** (表に無い)。dev の docker の既定は json-file で、コンテナの出力は attach と別に `/var/lib/docker/containers/<id>/<id>-json.log` へ書かれる。`--rm` で消えるのはコンテナが終わった後なので、出力し続ける実行は、制限時間までデーモンのディスクを使えた
- **SR-27: 止めた実行のコンテナを消すようにした** (表に無い)。ターンを止めるとツールの future が捨てられる (runtime.rs の `until_turn_stopped`)。前のコードでは docker run のクライアントも kill されず、コンテナは制限時間なしで走り続けた (無限ループなら終わらない)。枠を入れても、止めるたびに枠だけが返り、コンテナが積み上がる。`RunningContainer` の Drop が、クライアントを kill し、`docker rm --force` し、その後で枠を返す
  - 順番はクライアントが先。負荷の高いホストでは、コンテナを作るのに数秒かかる。先に `docker rm` すると、まだ無いコンテナを消し、その後でクライアントが作って走らせる。最初のテストの実行で、タイムアウトの経路がこの形でコンテナを残した (自分で消した)。タイムアウトも同じ順にした
- **SR-27: 枠は 1 人あたりを先に取る**。1 人の待ちが、サーバー全体の枠を持ったまま待たないように。待つのは制限時間 + 30 秒 (1 回の実行と、起動・停止・取り込みの分) で、過ぎたら「1 人あたり同時に N 件まで」か「サーバー全体で同時に N 件まで」と返す。止めるボタンで待ちを抜けられる (semaphore の待ちは捨ててよい)
- **SR-27: タイムアウトでも、それまでの出力を返す**。前は捨てていた。どこで止まったかがモデルに分かる
- **SR-27: 実のコンテナのテストの「飛ばした」の表示を 1 つの関数にした**。テストが増えるたびに `logging.rs` の許可の数を増やさずに済む (4 → 1)。docker・イメージに加えて、root でなければ飛ばす
- **SR-16: FUSE のマウントポイントも開いた** (表に無い)。バックエンドの書き込みの箇所を全部見て、root 以外が読むものは run_code の作業場所とマウントポイントだけだった。マウントポイントは、Samba が接続した利用者として通り、ホストの利用者も通る。セットアップが umask 022 で作るので普段は既にあるが、ExecStartPre の `mkdir -p` と main.rs の作成はユニットの umask で動く。設定 DB の `mount_point` が env と違う構成では、main.rs が途中のディレクトリごと作る
  - 見たもの: `fs::write`・`File::create`・`create_dir_all`・`create_dir`・`DirBuilder`・`OpenOptions`・`fs::copy`・`rename`・`persist` の全箇所 (テストを除く 120 か所ほど) と、バックエンドが起動する子 (全部 root で動き、出力はバックエンドが読む)。ブランディングの画像はバックエンドが配る (Caddy の `file_server` はフロントの `dist/` だけ)。fs バックエンドはファイルとディレクトリのモードを inode から付け直す。Google Drive のキャッシュは自分で 0700。rag-ai・rag-index・ollama・Caddy・Docker のサービスは、自分の場所を自分で書くか、HTTP で受け取る。`/run/rag-system/native-backends` の記録を書くのは llama-native-launcher (rag-ai) で、バックエンドは読むだけ。whisper の作業場所 (`tmp/whisper`) を作るのは whisper サービスで、バックエンドは使わない

### テスト

- SR-70: `the_run_directory_is_closed_and_its_workspace_sized` (SR-27 で広げた。実行のディレクトリが 0700、入力が置かれる、既にある名前は使わない、drop で消える)
- SR-27:
  - `a_flooded_stream_is_read_through_and_only_its_end_kept` (16 MiB を読み通し、末尾だけを持ち、確保した大きさを超えない)
  - `streams_are_cut_from_the_front_so_the_traceback_survives` に、文字の途中で切れた場合を足した
  - `runs_past_the_caps_wait_for_a_slot_or_are_refused` (1 人の 2 本目と全体の 3 本目が断られ、待っている実行は空いた枠を取り、誰も走っていない利用者の項目は残らない)
  - `the_run_directory_is_closed_and_its_workspace_sized` (workspace が別の mount で 65534 の 0700、入力のほかに決めた量だけ書けて、それを超えると root でも `ENOSPC`、ファイルの数にも上限。root でなければ、mount できずに断ることを確かめる)
  - 実のコンテナで `a_real_run_that_floods_its_output_comes_back_with_the_end` (stdout 約 50 MB・stderr 約 5 MB で、両方の末尾が戻り、実行は自分で終わる)、`a_real_run_cannot_write_past_its_workspace` (書ける量 2 MB に 8 MB を書くと `No space left on device`、3 MB の入力は読める)、`a_run_dropped_midway_takes_its_container_with_it` (走っている実行のタスクを abort すると、枠はコンテナが消えてから返る)
- SR-16: `the_sandbox_reads_its_files_under_a_closed_umask` (umask 0077 で起動したテストのバイナリの写しの中で、`__main__.py` と入力が 0644・実行のディレクトリが 0700、実のコンテナが入力を読み、コードが 0600 にした成果物も戻る)。`write_for_sandbox` の `set_permissions` を外すと落ちる (0600) ことを確かめた。`storage` の `a_new_mount_point_is_reachable_by_everyone`
- dev のコンテナで、`systemd-run -p UMask=0077` の transient ユニットの中で写しのテストを流し、実のコンテナまで通ることを確かめた (イメージ名を変えると「飛ばした」が出るので、umask の検査を越えて docker の段まで進んでいる)。同じく transient ユニットで、ExecStartPre と同じ `umask 022; mkdir -p` が 0755、`umask 022` が無いと 0700 / 0600 になることを確かめた。umask 0077 の下で書いたファイルを、コンテナ (65534) が読めない (`Permission denied`) ことと、0644 にすれば読めることも、手で確かめた
- 実のコンテナのテストは、3 回続けて全部通った。テストの後に `rag-code-` のコンテナと tmpfs のマウントが残っていないことを、毎回 `docker ps -a` と `/proc/mounts` で確かめた
- 段の終わりの検査: `cargo test --lib --locked` (943 件、無視 2)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings` (dev のコンテナ。clippy は 3 つのコミットそれぞれでも通した)、`bash -n async-setup.sh` とコンテナ側のヒアドキュメント、`check-settings-registry.sh` ((a)〜(f) とも OK)、`check-proxy-routes.sh`、settings-reference.toml の作り直し (SR-27 の 3 行が増えた)、`check-doc-links.py`

### 次の起動で変わること

dev のサービスは再起動していない。次のセットアップ (か再ビルドと再起動) で変わる。

- **SR-27**: run_code の workspace は、実行の間だけ `/tmp/rag-code-<id>/workspace` に mount される tmpfs になる。止めるボタンを押すと、走っているコンテナが数秒で消える。タイムアウトの結果にも、それまでの標準出力が付く。混んでいるときは「1 人あたり同時に 1 件まで」などの理由で断られる
- **SR-16**: バックエンドが新しく作るファイルは 0600、ディレクトリは 0700 になる (アップロードの一時ファイル・ブロブ・データベース・サムネイル・`/tmp` の写真のプレビューの予備の置き場など)

### 次のセットアップで確かめること

- **SR-16**: `systemctl show -p UMask rag-backend` が `0077`。アップロードした後の新しいブロブと、`/tmp` の写真のプレビューの予備の置き場の新しいファイルが 0600 であること。`stat -c '%a' /mnt /mnt/rag` が変わらず、Samba で接続して読み書きできること。ログイン・アップロード・サムネイル・写真のプレビュー・変換・高解像度化・チャットの添付が今までどおり動くこと (どれもバックエンドが自分で読む)
- **SR-27**: `FS_CODE_SANDBOX_WORKSPACE_MB`・`FS_CODE_SANDBOX_MAX_CONCURRENT`・`FS_CODE_SANDBOX_MAX_CONCURRENT_PER_USER` が backend.env に入ること。チャットで run_code が動き、図が出ること (サービスの中から mount できること。lxc exec の root では確かめた)。長い出力を出すコードで末尾が返ること。無限ループのコードを止めるボタンで止め、数秒後に `docker ps --filter name=rag-code-` が空であること。実行の後に `grep rag-code /proc/mounts` が空であること

### 気づいた別の問題

- **落ちたときの残り**: バックエンドが実行の途中で落ちると、コンテナ (`rag-code-<id>`) と workspace の tmpfs が残る。コンテナはタイムアウトなしで走り続ける。今は起動のときに掃除していない。起動の最初に `docker rm --force` を名前 (かラベル) で掛け、`/tmp/rag-code-*` のマウントを外すと閉じる。利用者からはバックエンドを落とせないので、今回は入れていない
- **dev の `/tmp` に古い `rag-code-*` が 46 個ある** (2026-09-24〜10-07 04:37、どれも空のディレクトリ)。この変更の前のもので、`/tmp` が作り直されるまで残る。害は無い
- **SR-44 (段 11) を入れるときに umask が効く**: 変換器を非特権の利用者で動かすと、バックエンドが用意する出力の場所は、`UMask=0077` で root の 0700 になる。その利用者が書けるよう、run_code と同じく明示的に権限か持ち主を付ける必要がある

## 段 11 (realesrgan と変換器の分離) (2026-10-07)

段 11 の残り 2 件 (SR-43・SR-44) を直した。これで SR-1〜SR-94 はすべて済んだので、方針と調査の文書を `done/` に移した。
2 件とも、バックエンド (コンテナの root) が動かす外部のプログラムの置き場所と動かし方の問題だった。
SR-43 は、動かすバイナリそのものを、root 以外も書けうるデータディレクトリの中に置いていた。
SR-44 は、アップロードされたファイルを開く変換器を、root のまま、root の環境と記述子をすべて持たせて動かしていた。
変換器 1 つが細工したファイルで乗っ取られれば、全員のファイル・metadata.db・backend.env の鍵まで届いた。

| SR | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SR-43 | 8af15f1d | `AI_IMAGE_UPSCALE_BINARY`・`AI_IMAGE_UPSCALE_MODEL_DIR` の既定を `/usr/local/lib/realesrgan-ncnn-vulkan/{realesrgan-ncnn-vulkan,models}` にした (Rust の予備の既定 `DEFAULT_BINARY` も同じ)。`install_realesrgan_native` は、データディレクトリの中の設定値と相対パスを断り、置き場所のディレクトリを root の 0755 に直し、上のディレクトリまで root 以外が書けないこと (`path_is_root_only`) を確かめ、置いてあるバイナリとモデル 10 個の持ち主を root にして group と other の書き込みを落としてから、固定の sha256 (`REALESRGAN_BINARY_SHA256`・`REALESRGAN_MODELS_SHA256`) で照合する。合わなければアーカイブを取り直し、展開したものも同じ表で照合してから入れる。前のセットアップがデータディレクトリに置いた `tools/realesrgan-ncnn-vulkan` は消す。`prepare_data_dirs` は `tools/` を作らない | `async-setup.sh`、`workers/image_upscale_worker.rs`、`docs/architecture.md`、`docs/settings-reference.toml` |
| SR-44 | (このコミット) | 変換器の起動を `common/converter.rs` の `Converter` 1 つにした (ランチャー)。root のバックエンドでは、子は fork の後・exec の前 (`pre_exec`) に、fd 3 以上を全部 close-on-exec にし (`close_range`)、`setgroups`(その利用者の補助グループ、0 は外す)・`setresgid`・`setresuid` で利用者 rag-convert になり、root に戻れないことを確かめ、`PR_SET_NO_NEW_PRIVS` を立てる。環境は空にして、固定の `PATH`・ロケール・GPU のランタイムの変数 (`child_keeps_variable` から HOME・TMPDIR・USER・LOGNAME・XDG_ を除いたもの) と、作業場所を指す `HOME`・`TMPDIR` だけを入れる。作業場所は変換器ごとに `/var/lib/rag-convert/<id>` (土台は root の 0711、作業場所は rag-convert の 0700、データディレクトリの外) で、終わると消す。入力はバックエンドが開いた記述子を渡す: ffmpeg・ffprobe は `fd:` (`-protocol_whitelist fd -fd N -i fd:`、シークできる)、ImageMagick は `<コーダ>:fd:N`、exiftool は標準入力、rsvg-convert は今までどおり標準入力。パスしか取らない heif-thumbnailer・JxrDecApp・realesrgan には、作業場所に写しを置く。出力は標準出力か、バックエンドが作って開いたファイルの記述子 (変換・音声の切り出し・写真のプレビュー。`create_output`、試しのたびに空にする)、または作業場所のファイルを `O_NOFOLLOW`・通常のファイル・rag-convert の持ち物・大きさの上限で読み戻す (`Workspace::open`)。exiftool の向きの書き換えは、標準入力から標準出力へ書かせ、バックエンドが元の持ち主・モード・時刻を付けて隣に書き、名前を替えて置き換える。GPU のプローブ (`hwaccel.rs`) も同じランチャーを通るので、プローブと変換は同じ利用者で動く。yt-dlp もランチャーを通し、取ったファイルは作業場所から写して取り込む。root でないプロセス (索引ワーカー・whisper サービス) では利用者は替えず、ほかは同じにする。root なのに rag-convert が無ければ何も起動しない (root に戻さない)。セットアップは rag-convert (システムの利用者、ログイン不可、ホーム無し) を作って video・render に入れ、`/var/lib/rag-convert` を root の 0711 で作る | `common/{converter,ffmpeg,imagemagick,thumbnail,exif_orientation,metadata_extractor,media_probe,subtitles,transcription,hwaccel,process,logging,mod}.rs`、`api/{files,photos/preview,photos/mod}.rs`、`workers/{ffmpeg_worker,photo_index_worker,image_upscale_worker,thumbnail_worker}.rs`、`workers/rag_index_worker/{video,whisper,child}.rs`、`ai_chat/{util,operations,startup_benchmarks}.rs`、`storage/local_read.rs`、`main.rs`、`async-setup.sh`、`.github/workflows/ci.yml`、`docs/setup.md`、`docs/architecture.md`、`docs/AI/research/open/remaining.md` (39 を足した) |

### 方針の表と違うところ

- **SR-43: 古い場所の物は消す**。使わないだけにすると、root が実行していたバイナリが他人の書けうる場所に残り、設定を古い値に戻すだけで元の穴が開く。データディレクトリの `tools/` には realesrgan のほかに何も置いていなかったので、空になれば `tools/` も消す
- **SR-43: データディレクトリの中の設定値はセットアップを止める** (表に無い)。表は既定の場所を変えるだけだった。運用者が古い値を `rag-<名前>.toml` に書いていれば、既定を変えても元の場所に入る。止めて、既定の場所を案内する
- **SR-43: 照合の前に、持ち主とモードを直す** (表に無い)。置き場所のディレクトリやファイルを他人が書けるままだと、照合した後に差し替えられる。直してから照合すれば、照合の後に変えられるのは root だけになる。上のディレクトリ (`/usr/local/lib` など) は直さずに、他人が書けるなら止める
- **SR-44: 利用者名と作業場所は設定にせず、定数にした** (`CONVERTER_USER = "rag-convert"`・`WORKSPACE_BASE = "/var/lib/rag-convert"`)。運用者が変える理由が無く、セットアップの `RAG_CONVERT_USER`・`RAG_CONVERT_WORKSPACES` と同じ値であることをテスト (`the_setup_makes_the_user_named_here`) が確かめる。テストは root で動くとき `nobody` (65534) になる
- **SR-44: 決めたことの 6 つに加えて、JxrDecApp・realesrgan・yt-dlp もランチャーに入れた**。JxrDecApp は heif-thumbnailer と同じ、パスしか取らない画像の復号器。realesrgan は依頼の指示。yt-dlp はアップロードではなく外から取ったものを読むが、取ったものに root の ffmpeg を動かしていた (結合・音声の取り出し)。外へ出る通信は SR-23 の中継のままで、rag-convert からも 127.0.0.1 の中継に届く。取ったファイルは作業場所 (コンテナのディスク) に書かれ、`Workspace::copy_out` でデータディレクトリの作業場所に写してから取り込む
- **SR-44: 索引ワーカーと whisper サービスの ffmpeg・ffprobe もランチャーにした**。指示は「環境の扱いだけ確かめる」だった。確かめると、字幕の読み取り (`common/subtitles.rs`) は索引ワーカーでも動くのに `contained()` を通らず、子に全権のトークンの入った環境を丸ごと渡していた (SR-38 の取りこぼし)。字幕は共通のモジュールで、バックエンドでも動くので、ランチャーに入れれば両方で直る。root でないプロセスではランチャーは利用者を替えず、環境を空にし、記述子を閉じ、`no_new_privs` を立てる (`contained()` より狭い)。それなら残りの 3 か所 (フレーム・長さ・WAV への変換) も同じ入口にした方が、「ffmpeg は ffmpeg.rs からしか起動しない」の検査が一本で済む。`every_child_is_contained` は、`Command::new` は `contained(` を、変換器はランチャーを通ることを確かめる形にした
- **SR-44: 記述子の番号は選ばず、バックエンドの番号のまま渡す**。子の中で決めた番号 (3 など) に `dup2` すると、std が exec の失敗を知らせるパイプの番号と重なることがある。渡すファイルはコマンドが持ち、その番号は子の中でも同じファイルを指すので、子の `pre_exec` では close-on-exec を外すだけにした。ほかの記述子は、ライブラリが close-on-exec を付け忘れたものも含めて、`close_range(3, ~0, CLOSE_RANGE_CLOEXEC)` で閉じる (5.11 より前のカーネルでは 1 つずつ)
- **SR-44: 作業場所の片付けの深いところは、rag-convert の `rm` に任せる** (表に無い)。変換器が作るのは作業場所の直下のファイルなので、ふつうはバックエンドが開いた作業場所からの相対の `unlinkat` で消える。ディレクトリが残っていれば (乗っ取られた変換器が作ったもの)、root で辿ると途中をリンクに差し替えられて外へ出されうるうえ、std の `remove_dir_all` は深い木でスタックが溢れる。rag-convert の `rm -rf` なら、消せるのは rag-convert が消せたものだけになる。自分で 000 にしたディレクトリは `chmod -R u+rwX` (これも rag-convert) で開けてからもう一度消す。消えなければ警告を出し、次の起動の `sweep_workspaces` が消す
- **SR-44: 利用者が無いときに、サムネイルの「作れなかった」印を付けない** (表に無い)。サムネイルのワーカーは、作れなかったファイルに 7 日の印 (`.nothumb`) を付けて再試行を止める。rag-convert の無いホストでは変換器の要る形式が全部作れないので、そのまま全部に印が付き、利用者を作っても 7 日戻らない。`converter::can_start()` が偽のときは印を付けない。写真のプレビューは、前から失敗を時間を置いて試し直す
- **SR-44: 対象外にしたもの**。変換器ではない (アップロードされたファイルを解析しない) ので、ランチャーに入れていない。どれも `every_program_the_crate_starts_is_accounted_for` の表に理由とともに載せ、表の外で `Command::new` を書くとテストが落ちる
  - `api/smb.rs` の smbpasswd・pdbedit: Samba の利用者の登録で、入力は利用者名とパスワード
  - `ai_chat/mcp.rs`: 管理者が設定した stdio の MCP サーバー。環境は SR-69 で空にした
  - `ai_chat/startup_benchmarks.rs` の whisper.cpp・llama.cpp: リポジトリの見本で計る。同じファイルの、whisper の見本を WAV にする ffmpeg は、共通の ffmpeg の入口を通るのでランチャーで動く
  - `bin/llama-native-launcher.rs`・`common/embedding_native.rs`・`common/native_binaries.rs`: 埋め込みサーバーと CLI (読むのは文字列)、起動時のプローブ (決まった引数で信頼できるバイナリを動かす)
  - `common/code_sandbox.rs` の docker: run_code のサンドボックスそのもの (SR-27・SR-70)
  - `workers/rag_index_worker/{documents,whisper}.rs` の pdftotext・soffice・whisper.cpp: rag-index / rag-ai で動き、`contained()` で環境を空にする (SR-37・SR-38)
- **SR-44: バックエンドのプロセスの中で読むライブラリは範囲の外**。RAR (`unrar` = C++ の libunrar)・SQLite のプレビュー (同梱の SQLite)・zip の zstd (`zstd-sys`) は C / C++ で、root のまま、アップロードされた中身を解析する。7z (`sevenz-rust2`)・`image` なども同じプロセス。決めたこと 7 の範囲 (外部の変換器) の外なので、remaining.md に 39 として足した

### テスト

- SR-43: `image_upscale_worker` の `the_binary_is_outside_the_data_directory` (設定表の既定がデータディレクトリの外で、Rust の予備の既定と同じ)。
- SR-43 のセットアップの関数: async-setup.sh から `install_realesrgan_native` と関わる関数を取り出し、dev のコンテナで、`/usr/local/lib` に tmpfs を重ねた別のマウント名前空間 (`unshare -m`) の中で動かした (dev の `/usr/local/lib` には触れていない)。何も無いところに入る・入っていて一致すれば取りに行かない・バイナリを 1 バイト変えると取り直す・モデルを symlink に替えると取り直して通常のファイルに戻る・ディレクトリを 0777 にし、モデルを 0666、バイナリを 65534 の持ち物にすると、直してから照合が通る・上のディレクトリが 0777 なら止まる・データディレクトリの中 (`..` を含む書き方と、データディレクトリへの symlink を通る書き方の両方) と相対パスは止まる・壊れたアーカイブでは止まり、入っている物は変わらない。前のセットアップの `tools/` は消えた。アーカイブは dev の今のコピーと中身の sha256 が一致することも確かめた
- SR-44 (`common::converter`)。dev のコンテナで root として流すと、子は実際に `nobody` (65534) になる。CI (root でない) では、利用者を替える部分だけを飛ばし、そう表示する
  - `a_converter_runs_as_the_converter_user`: `id -u`・`id -g`・`id -G` がその利用者の値 (補助グループはその利用者のもの、0 を含まない)、`NoNewPrivs` が 1
  - `without_the_converter_user_nothing_starts`: root で利用者が無ければ `resolve` が NotFound、uid 0 の利用者は断る。そのランチャーで `touch` を動かすと `RunError::Spawn` になり、ファイルはできない (root で動いていない)
  - `a_converter_starts_with_an_emptied_environment`: テストが置いた秘密の名前と値が届かず、`PATH` は固定の値、`HOME`・`TMPDIR` は作業場所、ほかは許可の表の名前だけ
  - `only_the_descriptors_handed_over_reach_the_converter`: close-on-exec を外して漏らした記述子は子に無く、渡した記述子はあって、そこから読める
  - `the_data_directory_is_out_of_the_converters_reach`: root の 0700 のディレクトリの中の 0600 のファイルを、パスでも、バックエンドの `/proc/<pid>/fd/N` でも開けず (Permission denied)、ディレクトリの一覧もできず、渡した標準入力と作業場所の写しからは読める
  - `the_workspace_is_read_without_following_links`: 子が置いた root のファイルへの symlink・FIFO・ディレクトリ・無い名前・`..` を含む名前・上限を超える大きさを読まず、`copy_out` も symlink を断る。root が置いたファイル (rag-convert の物でない) も読まない
  - `the_workspace_is_removed_when_done` (直下のファイル、000 にしたディレクトリ、300 段の入れ子のどれも消える。起動しなかったランチャーの作業場所も消える)、`the_workspace_is_the_converters_alone` (作業場所は rag-convert の 0700、土台は root の 0711 で、子は一覧も名前の変更も作成もできない)、`an_output_file_is_made_anew` (出力のファイルはリンクを辿らずに作り直し、試しの間に空にする)
  - `the_converters_work_on_files_they_cannot_open`: root の 0700 のディレクトリの 0600 のファイルから、実の ffmpeg で動画のサムネイル・長さのプローブ・FLAC の切り出し、実の ImageMagick で PPM のサムネイル (WebP)、実の exiftool で向きの書き換え (時刻・持ち主・モードが残り、一時ファイルが残らない) ができる
  - `every_program_the_crate_starts_is_accounted_for` (上の対象外の表)・`the_setup_makes_the_user_named_here`
- SR-44 (各モジュール)
  - `common::ffmpeg`: `every_conversion_target_is_written_through_a_descriptor` (変換の出力の 9 形式すべてを記述子に書き、ffprobe で読め、mp4・wav・flac は長さが書き戻されている)。`a_concat_list_naming_another_blob_is_refused`・`ordinary_media_still_opens` を記述子の入力に改めた (SR-5 の concat の検査は記述子でも効く)
  - `common::imagemagick`: `imagemagick_reads_and_writes_through_descriptors` (0700 のディレクトリのファイルを `ppm:fd:N` で読み、標準出力と、記述子のファイル (`webp:fd:N`) に書き、標準入力のバイトからも書く。コーダの無い拡張子は試さない)
  - `common::thumbnail`: `path_only_decoders_work_on_a_copy_in_their_workspace` (heif-thumbnailer で AVIF の見本 (ffmpeg の libaom で作る) を、JxrDecApp で JXR の見本 (JxrEncApp で作る) を、0700 のディレクトリから復号する。道具が無ければ飛ばす)
  - `image_upscale_worker`: `the_model_runs_through_the_launcher` (realesrgan を 0700 のディレクトリの入力で 2 倍にし、出力が 16x12。dev では `AI_IMAGE_UPSCALE_BINARY` に今のバイナリを渡して流し、Vulkan の装置 (dev では llvmpipe) に `nobody` で届いた。バイナリが無ければ飛ばす)
  - `photo_index_worker`: `the_keyframe_pass_writes_only_what_it_keeps` を作業場所に改め、作業場所が消えることを足した。`ffmpeg_worker`: `a_concat_list_converts_nothing` を記述子の出力に改めた。`rag_index_worker::child`: `every_child_is_contained` を上のとおりにした
  - 既存の写真の回転のテスト (`api::files`)・変換の取り消し (`ffmpeg_worker`)・yt-dlp の中継 (`ai_chat::util`、実の yt-dlp が `nobody` で 127.0.0.1 の中継を通る)・チャットのメディア・字幕は、手を入れずにランチャーを通って通った
- 手で確かめたこと (dev のコンテナ、`setpriv` で `nobody`): ffprobe・ffmpeg の `fd:` の入力と出力 (mp4 の書き戻し・faststart・FLAC)、ImageMagick 7.1.2 の `<コーダ>:fd:N` の読み書き (dev の policy.xml の下)、exiftool 13.50 の標準入力から標準出力への書き換え (JPEG・PNG・TIFF・WebP・HEIC)、CUDA のプローブと NVENC、realesrgan。JxrDecApp は拡張子の無い入力を `Unsupported format in JPEG XR` で断る (前のプールのパスを渡す形では JXR の復号が動いていなかった)。CI の ffmpeg 6.1.1 (ホストと同じ版) も `fd` プロトコルを持つ
- CI の backend のジョブに ImageMagick を足した (`imagemagick`。ランナーの Ubuntu 24.04 では ImageMagick 6 の `convert` になり、ランチャーは `magick` が無ければ `convert` を使う)。ImageMagick を使うテストは、無い環境では飛ばして、そう表示する
- `async-setup.sh` の `ensure_converter_user` は、`useradd`・`usermod`・`getent`・`install` を置き換えて流し、利用者が無いとき・あるとき・グループが片方だけあるときの手順を確かめた
- 段の終わりの検査: `cargo test --lib --locked` (959 件、無視 2。dev のコンテナで root として。途中の全件の 1 回で run_code の実の実行のテストが負荷で落ち、単独と再度の全件で通った)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、変換器のモジュールのテストを `nobody` として (CI と同じ root でない形で) も流した。`bash -n async-setup.sh` とコンテナ側のヒアドキュメント、`check-settings-registry.sh`、`check-proxy-routes.sh`、`check-doc-links.py`、settings-reference.toml の作り直し (SR-44 では差分なし)

### dev で新しいバックエンドを動かす前に要る手作業

dev のサービスは再起動していない。セットアップも流していない。新しいバックエンドは rag-convert が無いと変換器を何も起動しない (サムネイル・プレビュー・変換・高解像度化・メタデータ・回転・チャットのメディア・yt-dlp が失敗する) ので、release を作り直して再起動する前に、コンテナ (`lxc exec rag-system-dev -- bash`) で次を流す:

```sh
useradd --system --user-group --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin rag-convert
usermod -a -G video,render rag-convert
install -d -o root -g root -m 0711 /var/lib/rag-convert
# SR-43: realesrgan を新しい場所に (dev の今のコピーはリリースの sha256 と一致する)
install -d -o root -g root -m 0755 /usr/local/lib/realesrgan-ncnn-vulkan /usr/local/lib/realesrgan-ncnn-vulkan/models
install -o root -g root -m 0755 /srv/rag-data/tools/realesrgan-ncnn-vulkan/realesrgan-ncnn-vulkan /usr/local/lib/realesrgan-ncnn-vulkan/
install -o root -g root -m 0644 /srv/rag-data/tools/realesrgan-ncnn-vulkan/models/*.bin /srv/rag-data/tools/realesrgan-ncnn-vulkan/models/*.param /usr/local/lib/realesrgan-ncnn-vulkan/models/
sed -i -e "s|^AI_IMAGE_UPSCALE_BINARY=.*|AI_IMAGE_UPSCALE_BINARY='/usr/local/lib/realesrgan-ncnn-vulkan/realesrgan-ncnn-vulkan'|" \
  -e "s|^AI_IMAGE_UPSCALE_MODEL_DIR=.*|AI_IMAGE_UPSCALE_MODEL_DIR='/usr/local/lib/realesrgan-ncnn-vulkan/models'|" /etc/rag-system/backend.env
```

- `id rag-convert` に video (44) と render (990) が入ること。`sha256sum /usr/local/lib/realesrgan-ncnn-vulkan/realesrgan-ncnn-vulkan` が `22c2296a…cdbda9` であること
- dev の `/dev/dri/renderD128` は root:root の 0660 で、rag-convert からは VA-API が使えない (次のセットアップが LXD の GPU を `mode=0666` で付け直す)。dev は CUDA を使い、`/dev/nvidia*` は 0666 なので、CUDA のプローブと NVENC は rag-convert で動く (同じ権限の nobody で手で確かめた)
- dev のデータディレクトリは前のセットアップのまま 0755 (SR-16 の 0700 は次のセットアップで入る) なので、それまでは rag-convert もパスでデータディレクトリを読める。分離が効くのは次のセットアップから
- DB の変更は無い (dev に流す SQL は無い)

### 次の起動で変わること

- 変換器はすべて rag-convert で動き、`ps` では利用者 rag-convert の ffmpeg などに見える。作業場所が `/var/lib/rag-convert/rag-convert-<id>` に一時的にできる
- JXR のサムネイルとプレビューができるようになる (前は JxrDecApp が拡張子の無いプールのパスを断っていた)
- メタデータ (`/metadata/rich`) の exiftool の JSON は、`SourceFile` が `-` になり、`FileName`・`Directory` が無くなる (前はプールの uuid とサーバーの中のパス)。ffprobe の JSON の `format.filename` は `fd:` になる
- yt-dlp の取得は、まずコンテナのディスク (`/var/lib/rag-convert`) に書かれ、データディレクトリに写してから取り込む。上限 (`AI_YTDLP_MAX_FILE_MB`、既定 2 GB) までの空きがコンテナのディスクに要る
- rag-convert の無いまま動かすと、journal に `converters ... cannot start` が 1 回出て、変換器の要る処理が失敗する。サムネイルには「作れなかった」印を付けないので、利用者を作れば次の周回で作られる

### 次のセットアップで確かめること

- **SR-43**: `stat -c '%a %U' /usr/local/lib/realesrgan-ncnn-vulkan{,/realesrgan-ncnn-vulkan,/models}` が 755 root、`/etc/rag-system/backend.env` の `AI_IMAGE_UPSCALE_BINARY`・`AI_IMAGE_UPSCALE_MODEL_DIR` が新しい場所、`/srv/rag-data/tools` が無いこと。セットアップのログに `realesrgan-ncnn-vulkan already installed (sha256 checked)` (2 回目から) が出ること。高解像度化が動くこと
- **SR-44**: `id rag-convert` (システムの利用者、`/usr/sbin/nologin`、video と render)、`stat -c '%a %U' /var/lib/rag-convert` が 711 root。アップロードした動画・HEIC・PSD・RAW・SVG (rsvg-convert)・JXR のサムネイル、写真のプレビュー (動画の AV1 / VP9、HEIC の高画質 PNG)、変換 (mp4 は NVENC、webm・gif・mp3・wav・flac・jpg・png・webp)、高解像度化 (Vulkan)、写真の回転、メタデータ、チャットの音声と動画、yt-dlp のダウンロードが今までどおり動くこと。動いている間に `ps -o user= -C ffmpeg` が rag-convert、終わった後に `/var/lib/rag-convert` が空であること。journal の起動時の `ffmpeg hardware acceleration: cuda` (rag-convert で CUDA に届くこと)

### 気づいた別の問題

- **索引ワーカーの字幕の子が鍵を継いでいた** (SR-38 の取りこぼし、上で直した)。`common/subtitles.rs` の ffprobe・ffmpeg は、索引ワーカーで動くのに `contained()` を通らず、全権のトークン・`QDRANT_API_KEY` の入った環境を丸ごと子に渡していた。`every_child_is_contained` は `rag_index_worker/` の中しか見ていなかった。今はランチャーの検査が crate 全体を見る
- **変換器どうしは同じ uid**。乗っ取られた変換器は、同時に動くほかの変換器の作業場所 (ほかの利用者の写しや出力) を読み書きでき、作業場所の後に残る子を残せる。データディレクトリ・鍵・root には届かない。閉じるなら、変換ごとに uid を分ける (uid の範囲を取る) か、名前空間に入れる
- **変換器はネットワークに出られる**。rag-convert から、ループバックの認証の無いサービス (Ollama の 11434 など) と外へ届く。`CLONE_NEWNET` の空の名前空間に入れれば閉じる (root の子なので `pre_exec` で `unshare` できる)。yt-dlp だけは中継に出る必要がある
- **ネイティブのプローブは今も環境を継ぐ** (段 9 の「気づいた別の問題」のまま)。入力は信頼できる
- **run_code の実の実行のテストが、全件の負荷の下で docker のコンテナを Created のまま残すことがある**。全件の途中の 1 回で 8 個、通った全件の後にも 1 個残った (テストの後に消した)。SR-27 の止めたときの片付けの順 (クライアントを先に kill してから `docker rm`) の隙と見ている。バックエンドの外で作られた分は今は片付けない (段 10 の「落ちたときの残り」と同じ)
