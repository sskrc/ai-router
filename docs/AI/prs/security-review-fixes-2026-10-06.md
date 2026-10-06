# セキュリティの精査の修正 (2026-10-06〜)

[security-review-2026-10-06.md](../research/open/security-review-2026-10-06.md) の SR-n を直した記録。
方針と進捗は [security-review-fixes-2026-10-06.md](../plan/open/security-review-fixes-2026-10-06.md)。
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
