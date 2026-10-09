# セキュリティの精査の修正 (2026-10-08〜)

[security-review-2026-10-07.md](../research/done/security-review-2026-10-07.md) の SC-n を直した記録。
方針と進捗は [security-review-fixes-2026-10-07.md](../plan/done/security-review-fixes-2026-10-07.md)。
段ごとに節を足す。

着手の前に方針を読み直し、妥当と判断した。
critical・high と未認証で届くものを先にする順、同じ部品を触るものをまとめる分け方、共通部品の 4 つは、調査の根拠と合っていた。
直し方が方針の表と違ったところは、各段の「方針の表と違うところ」に書く。

## 段 1: アプリのオリジンで動くもの (2026-10-08)

SC-1・SC-4・SC-23 を直した。
3 件とも「アプリのオリジンで、ファイルや要求が決めたものを動かさない」直しである。
Ruffle は opaque origin の枠に移し、パスワード画面からは要求の値とインラインのスクリプトを消し、Caddy は無いパスでもアプリの CSP を外さないようにした。

| SC | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SC-1 | 5be49d77 | Ruffle を `public/swf-frame.html` (iframe の `sandbox="allow-scripts"`、ヘッダの CSP でも sandbox) の中で動かす。SWF のバイト列は親が取り、postMessage で渡す (枠は 1 つの動画だけ受ける)。枠の CSP は `default-src 'none'`・`connect-src 'self'` で、dev のために同じ値を meta にも置く。config に `allowNetworking:'none'`・`openUrlMode:'deny'`・`allowScriptAccess:false` を明示した。枠から wasm を読むため、`/libs/ruffle/*` に `Access-Control-Allow-Origin: *` (Caddy と Vite) | `SwfPreview.tsx`、`public/swf-frame.html`・`swf-frame.js` (新規)、`vite.config.ts`、`async-setup.sh` |
| SC-4 | d2ea8854 | パスワード画面に要求の値を入れない。解錠の後は `location.reload()` で、401 を返した URL そのものを開き直す。スクリプトはバックエンドが配る `/api/v1/public/pages-unlock.js` にし、slug と文言は `data-*` 属性 (HTML のエスケープ) から読む。401 に `default-src 'none'; script-src 'self'` の CSP・nosniff・no-store | `api/pages.rs` |
| SC-23 | f858ef40 | CSP を外す・変えるファイルを `FRONTEND_OWN_POLICY_FILES` の表にし、1 つずつ try_files の無い handle にした (無ければ 404)。アプリの handle は matcher 無しで SPA の CSP を付ける。build の index.html の head の先頭に、同じ値の meta の CSP を入れる | `async-setup.sh`、`vite.config.ts` (`spaPolicyMetaPlugin`) |

### 方針の表と違うところ

- **SC-1: autoplay は `'on'` のまま**。fixes の原文には「autoplay は 'auto' 以下」とあった。枠の中では通信が Cookie を持たず、応答も読めないので、開いた時点で動くことに危うさは残らない。プレビューの使い勝手を変えないため、今までどおり自動で再生する。
- **SC-1: 全画面は許さない**。枠に `allowfullscreen` を付けていない。sandbox の中の動画が全画面になると、アプリの画面を覆う偽の表示を出せるため。前は Ruffle の右クリックのメニューから全画面にできた。
- **SC-1: `connect-src` は `'self'` で、`/libs/ruffle/` に絞っていない**。meta の CSP にはホストを書けず (dev と本番でホストが違う)、Ruffle は wasm を fetch で読むので `'self'` が要る。opaque origin からの要求は Cookie を持たず、ACAO の無い応答は読めないので、`'self'` に届いても閲覧者の権限は使えない。
- **SC-23: 「SPA の CSP は書き換え後のパスで判定させる」は、判定そのものを無くす形にした**。除外するファイルを別の handle に出したので、アプリの handle には除外が無い。header は matcher 無しで、書き換えの前後のどちらでも同じ値が付く。

### テスト

- SC-1: `swfFrame.test.ts`。ヘッダの CSP (設定表の `SWF_FRAME_CONTENT_SECURITY_POLICY`) が sandbox から始まり、残りが枠の meta と一致すること。`/libs/ruffle/*` の ACAO が Caddy と Vite の両方にあること。SwfPreview がアプリの文書に Ruffle を読み込まず、`allow-same-origin` の無い枠を使うこと。枠のスクリプトが親からの、同じオリジンのメッセージしか受けないこと。
- SC-1 は実際のブラウザでも見た。ヘッドレス Chrome 139 で、本番と同じヘッダを付けた静的サーバーから枠を開き、背景色だけの無害な SWF を渡した。Ruffle が枠の中で描き、`swf-frame:loaded` が `origin=null` で届いた。wasm の要求は `Origin: null` で Cookie を持たず、CSP の違反の記録も無かった。
- SC-4: `the_password_screen_reflects_nothing_and_runs_no_inline_script` (`api/pages.rs`)。単引用符 (http は生のまま通す) と百分率符号を含むパスで 401 を受け、本文にそのパスが無いこと、`<script` が 1 つだけで `src` を持つこと、CSP の script-src が `'self'` だけであること。`the_password_screen_escapes_what_it_is_given` は slug のエスケープ。
- SC-23: `caddyFrontendPolicy.test.ts`。セットアップの `frontend_own_policy_handles` を bash で動かし、生成した handle が表のとおりに並び、どれも try_files・rewrite を持たないこと、枠と worker に各々の CSP が付くこと。アプリの handle の header が 1 つで matcher を持たないこと。vite の SPA の CSP が設定表と同じ値であること。`stepImportWorker.test.ts` と `swfFrame.test.ts` は新しい表を見るように直した。
- SC-23 は実物の Caddy でも見た。生成した handle をコンテナの Caddy 2.6.2 に載せ、偽の frontend を配らせた。`/emulatorjs/missing`・`/libs/scratch/missing`・`/netron/missing`・`/lib/v86/missing`・`/assets/stepImport.worker-missing` は 404 (本文なし) で、`/some/app/route` は SPA の CSP 付きの index.html だった。frontend を実際にビルドし (出力は別の場所)、index.html の head の先頭に meta の CSP が入り、インラインのスクリプトが 0 であることも確かめた。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (961 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、フロントの eslint (エラー 0)・vitest 全件 (1323 件)・`tsc -b` (型の誤りは 0。node_modules が root の持ち物で tsbuildinfo を書けないことだけが出る)、`bash -n async-setup.sh`、`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`。

### 次のセットアップで確かめること

dev のサービスは再起動していない。dev の frontend は Vite で、vite.config.ts の変更は Vite の再起動で効く。

- **SC-1**: .swf をプレビューで開き、動画が再生されること。開発者ツールで、枠の文書の origin が `null` であること。ミュートの解除の表示を押して音が出ること。
- **SC-4**: パスワード付きの公開ページを開き、パスワードを入れると元のページに戻ること。間違えたときに文言が出ること。応答のヘッダに CSP が付くこと。
- **SC-23**: 本番の構成で Caddyfile を作り直した後、`/emulatorjs/` の下の無いパスが 404 になること。エミュレータ・Scratch・Netron・v86・HTML のプレビュー (スクリプトを実行)・STEP のビューアが今までどおり開くこと。

## 段 2: 未認証で落とせる口と重い読み (2026-10-08)

SC-2・SC-5・SC-7・SC-10 を直した。
4 件とも「1 要求の上限はあるが、同時に何本走るかの上限が無い」型で、共有リンクや公開ページの URL からアカウントなしで届く。
共通部品 1 の重い読みの門 (`common/heavy_read.rs`) を作り、丸ごと持つ処理を門の内側に入れた。持たずに済むものは流す形に変えた。

| SC | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SC-2 | 395bef07 | 重い読みの門を作った (セマフォ。同時 `FS_HEAVY_READ_SLOTS` 本、既定 4。空かなければ 10 秒待って 503 と Retry-After)。アーカイブの取り出しは門の札を持つ blocking の task で展開し、64 KiB ずつ 8 本までの channel で流す。宣言の大きさが上限を超えるもの・見つからないもの・最初の読みで失敗するものは状態で返し、途中で上限を超えたら流れを壊す。rar は unrar が項目を丸ごと渡すので、上限と門の内側で Vec のまま | `common/heavy_read.rs` (新規)、`api/files.rs`、`async-setup.sh` (設定表に 1 行)、`docs/settings-reference.toml` |
| SC-5 | a6804216 | 公開ページのファイルを `tokio::fs::read` で丸ごと読むのをやめ、開いたファイルの fstat の大きさで `ReaderStream` のまま返す。Range は共通の `parse_byte_range` で 206 / 416。index と単独のファイルの両方がここを通り、sandbox の CSP はそのまま | `api/pages.rs` |
| SC-7 | e8c61c76 | 開いた直後に `SQLITE_LIMIT_LENGTH` (16 MiB)・DEFENSIVE・`trusted_schema=OFF`。上限を超える値は 422。`SELECT *` をやめ、`pragma_table_xinfo` の列ごとに `typeof` と値を取る。blob は `length()` だけ (SQLite は中身を読まない)、virtual の生成列は走らせずに `<generated>`、文字列は 4 KiB で切る。列は 500、応答の文字列は合わせて 8 MiB、表の名前は 1 万件まで (切ったら `truncated`)。読む thread が門の札を持つ | `api/db.rs`、`Cargo.toml` (rusqlite の `limits`) |
| SC-10 | aac73c51 | 共有の写真の顔を `list_faces_for_assets` で 1 本の SQL (json_each) にまとめて引き、写真ごとに今までと同じ順で集計する。集計は門の札を持って spawn_blocking で動かす | `api/shares.rs`、`stores/photo_store/faces.rs` |

### 方針の表と違うところ

- **SC-5: 公開ページは門に入れていない**。ファイルから流すので、1 要求のメモリは ReaderStream の小さな緩衝だけになった。門に入れると、遅い相手が札を持ち続け、公開ページの画像などが同時 4 本に絞られる。丸ごとメモリに読む処理ではなくなったので、門の対象から外した。
- **SC-2: 「上限に近い項目は一時ファイル経由か流れのまま」は、全部を流れのままにした**。大きさで分けると経路が 2 つになる。channel で流せば、項目の大きさに関係なく 1 要求のメモリは 512 KiB 程度で済む。一時ファイルは、遅い相手ごとに上限までのディスクを持たせることになるので使わなかった。
- **SC-7: 計算する列は値を出さない**。方針の表は「上限を絞る」だったが、`SQLITE_LIMIT_LENGTH` は 1 値の上限で、計算する列が何本もあれば 1 行で列数×上限を作れる。virtual の生成列は作者の式なので、走らせずに名前だけを出す。保存された値はファイルの大きさを超えない。blob は `length()` で長さだけを取り、SQLite に中身を読ませない (表示はもともと長さだけ)。これで、大きな blob を持つ普通の .db (サムネイルを入れたアプリの DB など) も、上限で失敗せずに見られる。
- **SC-7: `SQLITE_LIMIT_COLUMN` は絞っていない**。列ごとに 2 つの結果を作るので、プレビューする列を 500 に切り、結果の列数を SQLite の既定の 2000 の内に収めた。表の定義の列数を絞ると、列の多い普通の表が開けなくなる。
- **SC-10: 写真の一覧の読み取りは残した**。共有の範囲と可視性を SQL で落とす `list_assets_for_index_catalog_visible` (remaining.md W-3) をそのまま使い、写真ごとの顔の問い合わせだけを 1 本にした。範囲の外のバックエンド (foreign) の行は Rust で判定するので、1 本の SQL にはまとめられない。

### テスト

- 門: `a_full_gate_turns_the_next_request_away_until_a_slot_is_given_back` (`common/heavy_read.rs`)。2 枠が埋まると 3 本目は待った末に断られ、1 枠が返ると通ること。`busy_says_when_to_try_again` は 503 と Retry-After。
- SC-2: `archive_extract_tests` (`api/files.rs`) の 3 本。実の zip から 300 KiB の項目が channel を通って元と同じバイト列で届くこと。宣言の大きさが上限を超える項目は 1 バイトも送らずに `ENTRY_TOO_LARGE` になること。無い項目は `FILE_NOT_FOUND:`、空の項目は空のまま正常に終わること。宣言より大きい項目は上限で流れが壊れ (エラーで終わる)、送った量が上限を超えないこと。相手が去ると、終わりの無い読み手でも止まること。
- SC-5: `a_published_file_is_streamed_with_ranges` (`api/pages.rs`)。プールの実ファイルで、全体 (Content-Length・Accept-Ranges・中身)・`bytes=10-19` の 206・範囲外の 416・ディレクトリの index に sandbox の CSP が付くこと。
- SC-7: `api/db.rs` の 3 本。生成列 (`zeroblob(200000000)`) は `<generated>` になり計算されないこと、20 MB の blob は上限より大きいのに長さだけで表示されること、長い文字列が 4 KiB と `…` に切られること。上限より長い文字列は 422 になること。応答の文字列の予算を超えると行を打ち切って `truncated` が付くこと。
- SC-10: `the_faces_of_many_photos_come_back_as_one_photo_at_a_time` (`stores/photo_store/faces.rs`)。まとめて引いた顔が、写真ごとに `list_asset_faces` と同じ id の並びになること。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (971 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`bash -n async-setup.sh`、`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`。フロントは触っていない。settings_table に 1 行足したので、`docs/settings-reference.toml` を `./async-setup.sh settings --toml` で作り直した (差分はその 1 項目だけ)。

### 次のセットアップで確かめること

- **SC-2**: アーカイブのプレビュー (zip・7z・rar) で中の画像やテキストが開くこと。共有リンクからも開くこと。大きな項目 (数十 MB の動画など) が途中で切れずに届くこと。backend.env に `FS_HEAVY_READ_SLOTS` が書かれること。
- **SC-5**: 公開ページの動画がシークできること (Range)。ディレクトリの公開ページの index が開くこと。
- **SC-7**: 普通の .db (Firefox の places.sqlite、写真アプリのカタログなど) のプレビューで表が開き、blob の列が `<Blob n bytes>` で出ること。
- **SC-10**: 写真モードの共有リンクで人物の一覧と人物の検索が今までどおり出ること。

## 段 3: 共有と公開ページ (2026-10-08)

SC-3・SC-38・SC-40・SC-41 を直した。
4 件とも、共有のトークンや共有中のアルバムが「誰の権限で、どれだけ」動くかの抜けだった。
SC-3 で high が全部済み、critical・high は 0 になった。

| SC | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SC-3 | d319975b | 共有の再利用の条件に `created_by == uid` を足した (アルバムの共有と同じ)。他人の共有と同じ設定なら新しい共有を作る | `api/shares.rs` |
| SC-38 | 8a852cc9 | `ALBUM_SHARING` (tokio の Mutex) を、アルバムの共有の作成と写真の追加の両方が、確かめる前から書いた後まで持つ | `api/photos/albums.rs`、`api/shares.rs` |
| SC-40 | 59f84eaf | `DiskFloor`: アップロードを置くディスクの空きが `FS_UPLOAD_MIN_FREE_BYTES` (既定 1 GiB、0 で検査しない) を下回るなら 507。書く前と 64 MiB ごとに見る。通常のアップロード・チャンク (書く前と結合の前)・`StagedBody` (WebDAV・WOPI・PUT)・共有へのアップロードに掛けた。共有ごとに受けた量と件数を `share_upload_usage` (マイグレーション 0004) に数え、`FS_SHARE_UPLOAD_MAX_BYTES` (既定 10 GiB)・`FS_SHARE_UPLOAD_MAX_FILES` (既定 1 万) で断る。書く前に残りを見て、取り込む前に条件付きの UPDATE で取り、取り込みに失敗したら返す | `api/upload.rs`、`api/shares.rs`、`stores/share_uploads.rs` (新規)、`stores/migrations/0004_share_upload_usage.sql` (新規)、`api/mod.rs`・`main.rs`・`test_support.rs` (ApiState に `share_uploads`)、`async-setup.sh` (設定表に 3 行) |
| SC-41 | 998f07da | 公開共有のルーターに `route_layer` を足した。GET・HEAD・OPTIONS 以外で、パスの共有の Cookie を持つ要求は `request_is_from_this_site` を通らなければ本文を読まずに 403 | `api/shares.rs` |

### 方針の表と違うところ

- **SC-38: 1 つの begin_write ではなく、プロセスの中の鍵 1 本にした**。確かめる処理 (書き込み権の判定) は inode の store を、書く処理は写真の store と共有の store をそれぞれ通り、どの store も自分で writer を取る。1 つの書き込みのトランザクションにまとめるには、3 つの store の関数に「開いたトランザクションで書く」形を足すことになる。アルバムの共有と中身を変える経路はこの 2 つだけで、書くのはバックエンドの 1 プロセスなので、鍵 1 本で互いの間に入れなくなる。
- **SC-40: 数はマイグレーションの 0004 で足した (0001 の書き換えではない)**。dev の DB にも要るので、0003 と同じ理由で番号付きのファイルにした。共有を消すと `ON DELETE CASCADE` で行も消える。
- **SC-40: FUSE と SMB の書き込みには空きの下限を掛けていない**。ファイルシステムとして書く経路は書き込みごとに大きさが決まらず、下限で断るとアプリが途中で ENOSPC 相当を受ける。SC-40 の攻撃者 (共有リンクの受け手) は Web の経路だけを通るので、Web の受け取りの全部に掛けた。
- **SC-41: Cookie を持つ要求だけを見る**。方針の表は「変更系のルートに掛ける」だった。Cookie を持たない要求は何の権限も借りておらず、トークンを知る人がそのまま送れるものと変わらない。Origin の無い要求 (ブラウザ以外) は SR-87 と同じく通すので、curl などからのアップロードは今までどおり動く。写真の人物などの JSON の変更系も同じ層に入る。

### テスト

- SC-3: `making_a_share_never_hands_back_another_users_token` (`api/shares.rs`)。書ける carol が alice と同じ設定で共有を作ると、alice のトークンでなく自分の共有になり、作成者が carol であること。carol の同じ設定は carol の共有を、alice の同じ設定は alice の共有を再利用すること。
- SC-38: `sharing_and_adding_wait_for_each_other` (`api/shares.rs`、マルチスレッドの tokio)。鍵を持っている間、写真の追加は終わらず待ち、その間に共有ができると、鍵を返した後に読むだけの写真が 403 で断られること。逆に共有の作成も待ち、その間に読むだけの写真が入ると、共有は作られずに 403 になること。
- SC-40: `an_upload_keeps_the_disks_floor` (`api/upload.rs`)。下限 0 は検査しないこと、空きを超える `incoming` は 507、まだ無いディレクトリは上の階層で測ること、書いている途中は次の見直しで 507 になること。`a_share_takes_uploads_up_to_its_limits_and_gets_back_what_failed` (`stores/share_uploads.rs`) は量と件数の上限と返却。`a_share_counts_its_uploads_and_stops_at_its_limit` (`api/shares.rs`) は実のルーターで、共有へのアップロードが数えられ、上限を超えると 507 でファイルができないこと、取り込みに失敗した (プールが無い) アップロードは数えられないこと。
- SC-41: `a_change_with_the_share_cookie_comes_from_this_site` (`api/shares.rs`)。パスワード付きの書き込み共有に、解錠の Cookie と `Sec-Fetch-Site: same-site` (別オリジン) で送ると、本文を読まずに 403。`same-origin` なら本文まで進むこと。Cookie が無ければ今までどおり 401 で、別の共有の Cookie では通らないこと。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (977 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`bash -n async-setup.sh`、`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`。フロントは触っていない。settings_table に 3 行足したので、`docs/settings-reference.toml` を作り直した。

### 次のセットアップで確かめること

- **SC-40**: バックエンドが起動したとき、マイグレーション 0004 が dev の DB に当たり (`PRAGMA user_version` が 4)、`share_upload_usage` ができること。書き込み共有へのアップロードが通り、`share_upload_usage` の行が増えること。backend.env に 3 つの設定が書かれること。
- **SC-41**: 書き込み共有のページ (/share) からのアップロード・フォルダの作成・削除・名前の変更が、今までどおり動くこと (同じオリジンなので通る)。
- **SC-3・SC-38**: 画面から共有を作り直すと同じリンクが返ること (自分の共有の再利用)。共有中のアルバムに自分の写真を足せること。

## 段 4: プレビューの掃除と外部の読み込み (2026-10-08)

SC-66・SC-67・SC-68・SC-69・SC-71 を直した。フロントだけで閉じる。
どれも、ファイルの中身がアプリの画面やプレビューの枠で「書かれていない動き」(外部への取得、枠の遷移、画面の覆い) をするのを止める直しである。
CSP の meta は「探して差す」のをやめて常に先頭に置き、外部へ取りに行かない方針を部品 (`offlineSrcDoc.ts`) にして各プレビューに付けた。

| SC | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SC-66 | 118a2be6 | `withLeadingMeta` は meta を常に先頭に置く。先頭の doctype があれば、その写しを meta の前に付ける (document.write で書く「スクリプトを実行」の枠でモードを保つ)。元の doctype は後ろに残り、構文解析が捨てる | `utils/htmlPreviewSrcDoc.ts` |
| SC-67 | b7a186c2 | `offlineDocumentPolicy` / `withOfflinePolicy`: `default-src 'none'` で data: と blob: だけを許す CSP の meta。AsciiDoc・MHTML・ノートブックの HTML 出力・EPUB の章に付けた (EPUB は bridge の 1 本の URL だけを script-src に入れる)。HLS の書き換えを `hlsManifest.ts` に出し、外部の URI は `data:,` にする。Mermaid は呼び手の方針が無いとき `isLocalImageSrc` で外部の参照を落とす | `utils/offlineSrcDoc.ts` (新規)、`AsciidocPreview.tsx`、`MhtmlPreview.tsx`、`IpynbPreview.tsx`、`EpubPreview.tsx`、`Specialized/hlsManifest.ts` (新規)、`PlaylistPreview.tsx`、`Markdown/GrowiMarkdownPreview.tsx` |
| SC-68 | e1af2cce | `bookSanitize.ts` に `sanitizeBookDocument` を足し、EPUB の章も foliate の本と同じ DOMPurify の設定で掃除する (meta・base・frame・frameset・portal を禁止、link は stylesheet だけ) | `utils/bookSanitize.ts`、`EpubPreview.tsx` |
| SC-69 | c844a74a・e949ba4c | 掃除で処理命令・CDATA・コメントの節点も消し、属性は localName で判定する。`replaceWithSvgMarkup` で掃除した文字列を XML として読み直して importNode で差し込み、GerberViewer の dangerouslySetInnerHTML 2 か所をこれに替えた。e949ba4c は、NodeFilter をモジュールの読み込み時に参照して node の環境のテストを落としていたのを直したもの | `utils/svgSanitize.ts`、`GerberViewer.tsx` |
| SC-71 | e9eabe01 | 許す class を、markdown.css が `.growi-markdown` の内側で定義する Bootstrap の名前と、プラグインが付ける class だけにした | `Markdown/markdownClasses.ts` (新規)、`GrowiMarkdownPreview.tsx` |

### 方針の表と違うところ

- **SC-66: meta の前に doctype の写しを付ける**。方針の表は「常に文字列の先頭に置く」。srcdoc は doctype が無くても標準のモードだが、「スクリプトを実行」の枠は document.write で書くので、先頭が doctype でないと互換のモードになる。写しは 1 つの doctype の字句 (`<!doctype[^>]*>`) で、何を写しても meta が head に入ることは変わらない。
- **SC-67: Mermaid だけに方針を掛け、ファイルのプレビューの GrowiMarkdownPreview には `allowImageSrc` を渡していない**。渡すと PlantUML の図 (管理者が設定した外部のサーバーで描く) が全部リンクに変わる。マークダウンの画像は前から `createAssetResolver` が外部の URL を `data:,` にしているので、残る穴は Mermaid だけだった。Mermaid の SVG はアプリの DOM に直に入るので、呼び手に関係なく外部の参照を落とす。
- **SC-67: HLS の外部の URI は消さずに `data:,` にした**。行を消すと `#EXTINF` が次の断片に掛かってしまう。空の `data:` はどこにも取りに行かず、その部分の再生だけが失敗する。
- **SC-69: importNode にしたのは GerberViewer だけ**。Graphviz (`sanitizeSvgElement`) は前から要素を DOM のまま差し込んでいる。GerberViewer は文字列を状態に持つ作りなので、文字列のまま持ち、差し込む所で XML として読み直す部品 (`SvgMarkupGroup` / `SvgMarkupBoard`) にした。要素ごとの部品にしたのは、表示の切り替えで付け直されたときにも中身が入るようにするため。
- **SC-71: 「専用の接頭辞に限る」ではなく、markdown.css が定義する名前に限った**。markdown.css は GROWI の文書が書く Bootstrap の名前 (alert・card・badge など、216 か所) を `.growi-markdown` の内側で定義している。接頭辞だけにすると、それらの文書の見た目が全部消える。問題だったのは markdown.css が定義しない系統 (modal・position・z・overflow・flex など) で、アプリの全体の class と重なることだった。テストは、アプリの index.css・viewers.css・widgets.css の class と重なるのが 4 つ (btn・text-center・text-muted・text-primary) だけで、その全体の規則が文字の位置と色しか決めない (position・z-index・inset などを持たない) ことを確かめる。

### テスト

- SC-66: `htmlPreviewSrcDoc.test.ts` に `<!-->`・`<!--->`・`--!>` の 3 つを足した (meta が img より前、出力は doctype の写しと meta から始まる)。`mailSrcDoc.test.ts` は jsdom の構文解析 (parse5) で読み、同じ 3 つで meta が head に入り img より前にあることを確かめる。旧の実装ではこの 3 つで meta が body に入る。
- SC-67: `offlineSrcDoc.test.ts` (CSP にネットワークの源が無いこと、script は渡した 1 本だけ、meta が head で取得する要素より前)。`hlsManifest.test.ts` (外部の断片・鍵が `data:,` になり行の数が変わらないこと、外部の入れ子のプレイリストを取りに行かないこと)。`mermaidResources.test.tsx` (mermaid を差し替え、方針の無いファイルのプレビューで外部の `<image>` が落ち、同じオリジンと `#` の参照が残ること)。
- SC-68: `bookSanitize.test.ts` の `sanitizeBookDocument` (meta・base・prefetch の link・frame・portal・object・iframe・on*・javascript: が消え、stylesheet の link・style・章のリンクが残ること)。
- SC-69: `svgSanitize.test.ts` に 3 本 (処理命令・CDATA・コメントが消える、接頭辞の違う XLink の href と on* が消える、`replaceWithSvgMarkup` が SVG の名前空間の節点を入れ、壊れた文字列なら空にする)。
- SC-71: `markdownClasses.test.ts` (アプリの CSS との重なりが上の 4 つだけで、その規則が位置を持たない、markdown.css の class は全部許される、modal-backdrop などは断られる)。
- 実際のアプリの画面でも見た (dev の Vite が配る今のフロント、`/api/*` は CDP で全部模擬、外部への要求は失敗させる)。SC-1: .swf のプレビューが `/swf-frame.html` の sandbox の枠で開き、無害な SWF (背景色だけ) が描けた。SC-67・SC-68: EPUB の章の srcdoc が CSP の meta から始まり、refresh と base が無く、script-src は bridge の 1 本だけ。本の CSS は効き、外部の画像は CSP で止まり (`Refused to load the image`)、章のリンクで 2 章に移れた (bridge が動く)。SC-69: Gerber のボードとレイヤーの両方の表示で、銅箔・パッド・外形・レジストが描け、差し込んだ節点は全部 SVG の名前空間だった。
- 段の終わりに CI と同じ検査を通した: フロントの eslint (エラー 0)・vitest 全件 (1339 件)・`tsc -b`、`check-doc-links.py`。バックエンドは触っていない。

### 次のセットアップで確かめること

dev の frontend は Vite なので、すでに今のコードで動いている (上の実画面の確認はそれで行った)。本番の構成では、次のビルドで効く。

- **SC-67**: AsciiDoc・MHTML・ノートブック・EPUB の手元の実ファイルで、図や文字の見た目が変わらないこと (中に埋め込んだもの、data: のものは表示される)。
- **SC-71**: GROWI 形式のマークダウン (alert・card など) の見た目が変わらないこと。

## 段 5: 認証とセッション (2026-10-08〜09)

SC-29・SC-26・SC-27・SC-33・SC-30・SC-70・SC-28・SC-31・SC-6・SC-32 を直した。
SR-48 で入った「ログアウトで全部の写しが止まる」を、セッションから派生したもの (長い接続・WOPI のトークン・モバイル・ブラウザに残る選択) にまで届かせ、ログアウトそのものを別サイトから起こせないようにした。
共通部品 2 (セッションに結び付く長い接続) は `auth::SessionBinding` と `session_ended` で、SSE は認証のミドルウェアが本文を包む形にしたので、口ごとの直しは要らなかった。
決めること 2・6・7・8 は、着手のときに確かめて推奨の案に決めた (a5001fd1)。

| SC | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SC-29 | 503b1232 | ログアウトは POST だけ (GET は 405)、`request_is_from_this_site` を通らなければ 403、IdP へは 303。フロントチャネルは iss と sid の一致する行だけを消し、届いた Cookie では消さない。フロントはフォームの POST | `api/auth.rs`、`api/mod.rs`、`UserProvider.tsx` |
| SC-26 | c7ece18b | `SessionBinding` (セッションの id のハッシュ・uid・要求の時に管理者だったか) と `session_ended` (30 秒ごとと、ログアウトの合図のたびに行・世代・寿命・管理者かを引き直す)。認証のミドルウェアはセッションの要求の応答が `text/event-stream` なら本文を `take_until` で包む。共同編集の接続はループに枝を足し、終われば 4403 で閉じる | `api/auth.rs`、`api/mod.rs`、`api/editor_collab.rs` |
| SC-27 | 61ee71f6 | WOPI の JWT に `sid` (セッションの id のハッシュ) を足し、`validate_wopi_token` はそのセッションが保たれているかを見る。共有のトークンとセッションの無い呼び手のものは今のまま | `api/wopi.rs` |
| SC-33 | 159b1817 | `SessionStore::delete_by_uid` / `uids`、`end_sessions_of` (行・管理者の付与・長い接続)、`DELETE /api/v1/internal/admin/sessions/:uid` (管理者だけ)、`sweep_departed_sessions` (5 分ごとに NSS で引き、居ない利用者を終える。誰も居なければディレクトリの不通とみなして何もしない) | `api/auth.rs`、`api/mod.rs`、`stores/session_store.rs` |
| SC-30 | 4cda7429 | モバイルのログアウトは `POST /api/auth/logout` を呼び、WebView の Cookie を全部 (アプリと IdP) 消してから端末の保存を消す。サーバーに届かなくても端末の側は消す | `apps/mobile-app/lib/services/api_client.dart`、`lib/state/app_state.dart` |
| SC-70 | b02a05ca | チャットのモデルと権限モードの localStorage のキーに uid を含め、前の共有のキーは最初に読むときに消す。利用者が替われば描画中にその人の選択に合わせる | `AIChat/chatPreferences.ts` (新規)、`AIChat/AIChat.tsx` |
| SC-28 | e0575ab8 | WebDAV の失敗は送信元・名前・(送信元, 名前) に数え、成功では (送信元, 名前) の数だけを送信元の数から引く | `api/mod.rs`、`common/util.rs` |
| SC-31 | 4b96a00c | Caddy はバックエンドへの中継に `X-Rag-Proxy` (`FS_PROXY_SECRET`) を付ける。ルーターの一番外側の層 `resolve_client_address` が、鍵の合う要求だけ転送ヘッダを、ほかは TCP の相手を送信元にして `x-rag-client-address` に入れ、`client_ip` はそれを読む | `api/util.rs`、`api/mod.rs`、`async-setup.sh` (設定表に秘密を 1 行) |
| SC-6 | 111c911c | 無認証の分岐は、Host が IP アドレスの直書き・localhost・APP_PUBLIC_URL のホスト・`FS_ALLOWED_HOSTS` のどれでもなければ GET も 403 | `api/util.rs`、`api/mod.rs`、`async-setup.sh` (設定表に 1 行) |
| SC-32 | 38d933c2 | `AUTHENTIK_LDAP_GID_START` の既定を 2000000 にし、UID の開始値より 100 万以上上でなければセットアップを止める。管理者の判定は主グループも含めてグループの名簿で確かめる | `common/admin_groups.rs`、`async-setup.sh` |

### 方針の表と違うところ

- **SC-26: SSE は口ごとに直さず、認証のミドルウェアで包んだ**。方針は「SSE の tick から呼ぶ」だった。SSE の口は 7 つあり (fs・写真・要約・ログ・タスク・高解像度化のジョブ・子の一覧)、どれも `text/event-stream` で返る。ミドルウェアがセッションで通した要求の応答をまとめて包めば、新しい口を足しても漏れない。管理者向けの流れ (AUTH-1) は、要求の時に管理者だった者が管理者でなくなったら終わる形で、同じ部品に入れた。
- **SC-27: `sid` の無いトークンは今のまま通す**。無認証の構成など、セッションの無い呼び手が発行したものだけが該当する。盗んだ Cookie で発行したトークンは必ず `sid` を持つので、SC-27 の筋はこれで閉じる。「認証のある構成では `sid` を必須」にすると、プロセス全体の無認証の旗を読むことになり、テストどうしが干渉する。
- **SC-28: 「(送信元, 名前) の組だけを消す」は、送信元の数からその組の数を引く形にした**。組だけを消して送信元の数を残すと、NAT の後ろの正しい利用者の打ち間違いで全員が締め出される (SR-9 で送信元の数を消していた理由)。成功した名前の分だけを許せば、正しい利用者は救われ、自分の資格でほかの名前への失敗を消すことはできない。
- **SC-31: 鍵が設定されていない間は、転送ヘッダを今までどおり信じる**。鍵は次のセットアップで backend.env と Caddyfile に入る。それまでに TCP の相手だけを使うと、Caddy を通る全員が 127.0.0.1 になり、1 人の失敗で全員が 429 になる。
- **SC-6: IP アドレスの直書きの Host は許可リストが無くても通す**。DNS リバインディングは攻撃者が向け直せる「名前」でしか起きない。LAN や Tailscale の IP で開く使い方を壊さないため。
- **SC-32: ACL の所属の判定 (`uid_is_member_of`) は主グループを含めたまま**。主グループは OS の上で本当の所属なので、根の番号の重なりを GID の開始値で解き、管理者の判定だけを名簿の照合にした。
- **SC-33: 掃除は NSS で引く**。ログインが preferred_username から NSS で uid を引くので、同じ所で引けば一貫する。Authentik で止めた利用者が LDAP から消えるまでの時間 (SSSD のキャッシュを含む) だけ遅れる。

### テスト

- SC-29: `a_logged_out_cookie_is_refused` (`api/mod.rs`) に、GET が 405、別サイトの Origin の POST が 403 で行が残ること、同じオリジンの POST が 303 で行が消えることを足した。`the_front_channel_leaves_the_cookies_session_alone` (`api/auth.rs`) は sid の無いフロントチャネルが Cookie の行も管理者の付与も残し、Cookie を消さないこと。実画面でも、ユーザーメニューのログアウトが Origin 付きの POST を送り、303 の先へ移ることを確かめた。
- SC-26: `a_stream_ends_with_its_session` (`api/mod.rs`、実のルーター)。fs/events はログアウトの直後に終わり、生きている間は続くこと。管理者の tasks/events は管理者でなくなった次の見直しで終わること。普通の応答は変わらないこと。`a_collab_connection_is_closed_when_its_session_ends` は共同編集の WebSocket を実際につなぎ、ログアウトで 4403 で閉じ、別のセッションの接続は残ること。
- SC-27: `a_token_from_a_session_ends_with_the_session` (`api/wopi.rs`)。ルートで発行したトークンが `sid` を持ち、ログアウトの後は 401、`sid` の無いトークンは通ること。
- SC-33: `a_users_sessions_end_together` (`stores/session_store.rs`)、`a_users_sessions_can_be_ended_and_departed_users_are_found` (`api/auth.rs`、居ない利用者の選び方と、誰も居ないときに何もしないこと)、`only_an_admin_ends_a_users_sessions` (`api/mod.rs`、一般の利用者は 403、管理者なら対象のセッションだけが終わること)。
- SC-30: `test/logout_test.dart` (サーバーへ Cookie 付きの POST、WebView の Cookie の削除、端末の保存の削除。サーバーに届かなくても端末の側は消えること)。`flutter analyze` (問題 0)・`flutter test` 全件 (55 件)。
- SC-70: `chatPreferences.test.ts`。実画面でも、前の共有のキーと別の利用者のキーに「フルアクセス」を入れておいても、この利用者のチャットは「確認」で始まり、共有のキーは消え、この利用者自身のキーなら効くことを確かめた。
- SC-28: `failed_logins_are_throttled_before_the_directory_is_asked` に、自分の資格で 1 回ごとに成功を挟んでも、ほかの名前への失敗で送信元の予算が尽きることを足した。
- SC-31: `forwarded_addresses_count_only_from_the_proxy` (`api/util.rs`)。鍵が無い・違う要求は TCP の相手、鍵が合えば転送ヘッダの最後の要素、鍵が設定されていなければ今までどおり。Caddy の `header_up X-Rag-Proxy "..."` が値を 1 つの字句として `set` になることを `caddy adapt` で見た。
- SC-6: `only_this_sites_names_are_its_hosts` (`api/util.rs`)。無認証の分岐が Host の判定を利用者のヘッダより先に呼ぶことは `a_cross_origin_change_is_refused_whatever_the_route` でソースから確かめる (無認証の構成でルーターを通すと、プロセス全体の旗がほかのテストに響くため)。
- SC-32: `an_admin_group_counts_only_for_its_listed_members` (`common/admin_groups.rs`)。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (986 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、フロントの eslint (エラー 0)・vitest 全件 (1342 件)・`tsc -b`、`bash -n async-setup.sh`、`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`。settings_table に 3 行足して 1 行変えたので、`docs/settings-reference.toml` を作り直した。

### 次のセットアップで確かめること

- **SC-29・SC-26**: 認証のある構成でログアウトし、開いていたファイルの一覧の更新 (SSE) と共同編集の接続が切れること。ログアウトの後に IdP のログアウトのページへ移ること。
- **SC-27**: Collabora で文書を開いたままログアウトし、保存が失敗すること。開き直せば (新しいセッションで) 保存できること。デプロイの前に開いていた Office の画面は、トークンに `sid` が無いので今までどおり動く。
- **SC-33**: 管理者で `DELETE /api/fs/admin/sessions/<uid>` を呼ぶと、その利用者のブラウザが次の操作でログインに戻ること。
- **SC-30**: 次のアプリのビルドで、ログアウトの後に「ログイン」を押すと、IdP のパスワードを求められること。
- **SC-31**: backend.env と Caddyfile に `FS_PROXY_SECRET` が入ること。共有のパスワードを何度か間違えたとき、Caddy を通る別の利用者が 429 にならないこと (送信元が分かれていること)。
- **SC-6**: dev は無認証の構成なので、次にバックエンドを入れ替えると Host の検査が効く。`http://100.89.33.65:28080` (IP の直書き) で今までどおり開けること。名前で開く運用なら `FS_ALLOWED_HOSTS` に足す。
- **SC-32**: GID の開始値が変わるので、dev の Authentik の LDAP プロバイダの gid_start_number が 2000000 になり、グループの gid が作り直されること (移行は書かない)。管理者グループの一員だけが管理者であること。

## 段 6: ファイル API・共同編集・ストレージ (2026-10-09)

SC-11・SC-46・SC-34・SC-37・SC-8・SC-35・SC-36・SC-42・SC-43・SC-44・SC-45 を直した。
SC-45 の前提の SC-77 (段 10) も、ここで先に直した。
どれも「ある口だけが、ほかの口で済ませた判定を通っていない」形だった。
fs バックエンドは通常のファイルかを見ず、共同編集は開くときしか大きさを見ず、WebDAV は SR-53 の見え方を通っていなかった。

| SC | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SC-11 | ea3de631 | `open_regular_beneath`: 最後の名前を O_PATH で開いて fstat し、通常のファイルだけを /proc/self/fd から開き直す (symlink は ELOOP、ディレクトリは EISDIR、ほかは ENXIO)。一覧・lookup・get_inode は FIFO・ソケット・デバイスを出さない | `storage/local_fs_backend.rs` |
| SC-46 | ea3de631 | 書き込み (open の書き込みと O_TRUNC・truncate・置き換え) は、リンク数 2 以上と set-user-ID / set-group-ID のファイルを断る。置き換えのその場に書く分岐は無くした | `storage/local_fs_backend.rs`、`storage/durable.rs` |
| SC-34 | c45db1ea | 既にあるフォルダが `check_visible` を通らなければ、名前が使われているだけとして 409 (使い回さない)。応答の inode は `inode_for_viewer` を通す | `api/upload.rs` |
| SC-37 | 17b668b4 | `ConversionManager` に `WriteCheck` (Weak で `write_denial` を引く) を持たせ、取り込みの直前に聞く。書けなければジョブを失敗にして出力を消す。ジョブの source・target は "" で送り、監査ログの START の path は作るファイルの名前 | `workers/ffmpeg_worker.rs`、`api/mod.rs` |
| SC-8 | 9013d4f5 | 更新を当てた後に文書の長さを `FS_EDITOR_COLLAB_MAX_BYTES` と比べ、超えたらそのセッションは編集を受けない (送った接続は 4400)。接続ごとに 10 秒あたりの通数 (400) と量 (上限の 2 倍 + 1 通) を数える | `api/editor_collab.rs` |
| SC-35 | 9013d4f5 | `collab_denial`: 書き込み権に加えて `check_visible` を求める。接続・保存・60 秒ごとの見直しがこれを通る | `api/editor_collab.rs` |
| SC-36 | 9013d4f5 | awareness の更新は 1 つの clientID だけを語り、接続の client_id は最初の更新の clientID に固定する。ほかの接続が語る clientID は断る | `api/editor_collab.rs` |
| SC-42 | cefedcf5 | `parse_dead_prop_xattr_key` は local の部分が NCName でなければ None (PROPFIND に出さない)。FUSE の setxattr は `user.webdav.prop.` の下でその形を外れる名前を EINVAL | `api/webdav.rs`、`vfs/xattr.rs` |
| SC-43 | cefedcf5 | PROPFIND は子孫からだけ見えるフォルダを xattr を空にして載せ、COPY はその dead property を写さない | `api/webdav.rs` |
| SC-44 | dd08d662 | `is_drive_id` (`[A-Za-z0-9_-]{1,128}`) に外れる uuid は Drive に送らない。files の URL は `file_url` (path_segments_mut) で組む。404 の id とマウントの外の id は 60 秒 (最大 4096 件) 覚える | `storage/google_drive_backend.rs` |
| SC-77 | a6f8a841 | FS_AUTH_ENABLED=false で PUBLIC_BIND_ADDRESS がループバックでなければ、`ALLOW_NO_AUTH_REMOTE=true` が無い限りセットアップを止める (AI ノードは除く)。バックエンドの警告から FS_API_BIND_HOST の案内を外した | `async-setup.sh` (設定表に 1 行)、`api/mod.rs` |
| SC-45 | a6f8a841 | `ttl_for` は無認証の構成でも TTL 0。`FS_ATTR_CACHE_PRIVATE` だけが例外 | `util.rs`、`async-setup.sh` (説明の文) |

### 方針の表と違うところ

- **SC-46: 「その場に書く分岐でビットを落とす」は、分岐ごと無くした**。リンク数 2 以上を断るので、その場に書く場面が残らない。set-user-ID・set-group-ID の付いたファイルも、落とさずに断る。
- **SC-37: ジョブの source・target は消さずに "" にした**。画面の表示の予備がこの欄を読むので、形は残した。
- **SC-42: 既存のテスト `dead_property_keys_round_trip` の名前を変えた**。`display:name` (コロン入り) を往復させていたが、PROPPATCH の名前は roxmltree のタグ名の local の部分で、コロンを含まない。NCName の中でキーのエスケープが要る字 (`·` と漢字) に替えた。
- **SC-44: 覚えるのは 404 とマウントの外の id だけ**。ネットワークやトークンの一時的な失敗まで覚えると、本物のファイルが 60 秒見えなくなる。形の正しい乱数の id を毎回変えて送られる分は、1 回ずつ Drive に届く (割り当ての消費は残る)。
- **SC-77 を段 10 から前に出した**。SC-45 の前提のため。ループバック (127.0.0.0/8・::1・localhost) だけを確認なしで通す。Tailscale や LAN のアドレスも、届く全員が管理者になる点は変わらないので、確認を求める。
- **SC-45: inode ごとには分けず、無認証の構成でも全部 TTL 0 にした**。方針は「運用者以外から見えない inode は TTL 0」だった。FUSE では `*` はディレクトリの利用者にしか効かない (SR-61) ので、全ローカルアカウントが見える inode は無い。分けても全部 TTL 0 になる。

### テスト

- SC-11: `a_fifo_is_neither_listed_nor_opened` (`storage/local_fs_backend.rs`)。FIFO は一覧にも lookup にも出ず、開けば止まらずに断られる。
- SC-46: `a_hard_linked_or_set_user_id_file_is_not_written`・`a_users_file_keeps_its_mode_and_is_not_written_through_another_link`。ルートの外を指すハードリンクの中身が変わらず、set-user-ID のファイルに書けない。
- SC-34: `an_unseen_folder_is_neither_used_nor_described` (`api/upload.rs`)。
- SC-37: `an_output_goes_in_only_while_the_folder_is_writable` (`workers/ffmpeg_worker.rs`)。書き込み権を外した後の完了は失敗になり、出力が残らない。ジョブの状態にサーバーのパスが出ない。
- SC-8: `a_document_past_its_size_takes_no_more_edits` (`api/editor_collab.rs`)。SC-35: `writing_without_reading_does_not_open_a_session`。SC-36: `a_connection_speaks_for_its_own_cursor_only`。
- SC-42: `a_dead_property_name_that_is_not_an_xml_name_is_not_listed` (`api/webdav.rs`)。マークアップ・数字で始まる名前・コロン・空・区切り無しは出ず、setxattr の判定でも断る。PROPPATCH の作る名前 (漢字を含む) は往復する。
- SC-43: `a_folder_seen_through_its_contents_has_no_dead_properties`。中の 1 ファイルだけを共有された利用者の PROPFIND に値も名前空間も出ず、COPY の写しに dead property が無い。所有者には出る。検査を外すと PROPFIND と COPY のどちらの節でも落ちることを確かめた。
- SC-44: `a_uuid_drive_cannot_have_or_did_not_have_is_not_asked_again` (`storage/google_drive_backend.rs`、偽の Drive)。形の外れる uuid は 1 回も Drive に届かず、404 の id は 3 回引いて 1 回、マウントの外の id は 3 回引いて 2 回 (本体と親) だけ問い合わせる。
- SC-45: `nothing_an_acl_decides_is_cached_by_the_kernel` (`util.rs`) を、`*` に Read のある inode が TTL 0 であることに替えた。`ttl_for` はもうプロセス全体の認証の旗を読まない。
- SC-77: セットアップの判定を抜き出して値を替えて流した。ループバック 3 種は通り、`100.89.33.65` は止まり、`ALLOW_NO_AUTH_REMOTE=true` なら警告して通り、`127.0.0.1.evil` は止まり、AI ノードと認証ありは見ない。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (996 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`bash -n async-setup.sh`、`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`。フロントは触っていない。settings_table に 1 行足して 1 行の説明を変えたので、`docs/settings-reference.toml` を作り直した。

### 次のセットアップで確かめること

- **SC-77: dev の次のセットアップは止まる**。`rag-dev.toml` は `FS_AUTH_ENABLED = false` で `PUBLIC_BIND_ADDRESS` を書いておらず、表の既定 `100.89.33.65` で待ち受けている (LXD の proxy で確かめた)。`rag-dev.toml` の注意 3 は「既定の 127.0.0.1」と書いているが、既定は Tailscale のアドレス。続けるなら `PUBLIC_BIND_ADDRESS = "127.0.0.1"` にするか、Tailscale の全員を管理者にすると認めて `ALLOW_NO_AUTH_REMOTE = true` を書く。
- **SC-45**: dev は無認証なので、次にバックエンドを入れ替えると FUSE の lookup と stat が毎回バックエンドに届く (PA-132 の実測で、500 件の lstat が 26 ms から 120 ms 程度)。マウントを 1 人で使うなら `FS_ATTR_CACHE_PRIVATE = true`。
- **SC-8**: 普段の大きさの文書の共同編集が、通数の上限 (10 秒に 400 通) で切れないこと。
- **SC-42**: Windows や macOS の WebDAV クライアントの PROPPATCH が今までどおり通ること。
- **SC-11**: データディレクトリに FIFO を置いても、一覧の表示が止まらないこと。

## 段 7: 写真の可視性と流すもの (2026-10-09)

SC-9・SC-22・SC-63・SC-61・SC-62・SC-39・SC-64・SC-65・SC-20 を直した。
多くは SR-21・SR-22・SR-62 の続きで、同じ規則が届いていなかった口を埋めた。
数える・切る前に可視性で絞る (SC-9・SC-22)、見えるだけでは変えさせない (SC-61・SC-62・SC-63)、共有と一般の購読者に全体の数を流さない (SC-39・SC-64)。
共通部品 3 (可視性の SQL の述語) は、写真の述語を `photo_asset_view` 以外の表にも使える `append_file_visibility_filter` に分けた。写真の FTS は既存の `AssetGate` をそのまま使った。

| SC | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SC-9 | 334d3eec | `MediaMetadataStore::search` は可視性の判定 (`AssetVisibilityFilter`) とフォルダの判定を必ず取り、SQL で絞ってから offset と limit を数える。ハンドラの 4 倍の取り過ぎはやめた。チャットの `media_search` も同じ判定を渡す | `stores/media_metadata.rs`、`stores/photo_store/assets.rs`、`api/media_meta.rs`、`ai_chat/tools.rs` |
| SC-22 | 334d3eec | `search_fts` は `AssetGate` を取り、見える写真の中で bm25 の上位を切る。`search_meta` の lexical の件数も絞った後の数になる | `stores/photo_store/search.rs`、`api/photos/search_unified.rs` |
| SC-63 | c81655ff | `move_face` の移動先も `require_clusters_writable` (merge・assign と同じ) | `api/photos/faces.rs` |
| SC-61 | f006c36b | `photo_person_groups.created_by` (0005)。`person_group_writable` (管理者・作った人・全メンバーを変えられる人。空のグループは作った人と管理者だけ)。変更・削除・移動の先と親にするグループは 403 で断る。外す・移すは `GroupsToLeave` で、変えられるグループの membership だけを消す。一覧の親・子の id は一覧に出るグループだけ | `stores/photo_store/people.rs`、`stores/migrations/0005_person_group_creator.sql`、`api/photos/people.rs`、`api/photos/visibility.rs` |
| SC-62 | f7f8feee | `require_similarity_group_writable`: 見える写真が 2 枚未満なら 404、書けない写真があれば 403。`similarity_key_and_score_as_seen`: 基点の写真が見えなければ key は `similar_group_<id>`、score は見える一致の最大 (一覧・PATCH・公開の共有) | `api/photos/visibility.rs`、`api/photos/faces.rs`、`api/photos/mod.rs`、`api/shares.rs` |
| SC-39・SC-64 | ee45aeb0 | フォルダの共有: 人物・類似の変更は写真が共有の下にあるときだけ。写真の無い類似の変更・スキャン・派生の破棄は流さない。アルバムの共有: アルバムの写真の変更だけ。ログイン済み: `photo_event_as_seen_by` がスキャンと派生の破棄の件数を 0 にし (管理者は件数付き)、移動は見える写真があるときだけ見える件数で流す | `api/photos/events.rs`、`api/shares.rs` |
| SC-65 | 8b38f9f3 | `stored_failure`: 段 (face / clip) ごとに、時間切れ・AI に届かない・AI の HTTP エラー・変換の失敗・顔の検出をしなかった・入力が読めない・失敗、の分類にする。固定の文はそのまま。保存のときに分類にして原文はログへ。前からある行も読むときに分類にする | `stores/photo_store/assets.rs`、`workers/photo_index_worker.rs` |
| SC-20 | cdec8add | `photo_face_clusters.owner_uid` (0006)。クラスタを作るときに写真の inode の uid を入れ、照合は同じ持ち主のクラスタだけ。今あるクラスタは顔の写真の持ち主が 1 人ならその人のもの | `stores/photo_store/faces.rs`、`stores/migrations/0006_face_cluster_owner.sql` |

### 方針の表と違うところ

- **SC-61: グループに作った人を足した (0005)**。方針は「書き込みの判定を求める」だけだった。人物グループには持ち主が無く、判定を「全メンバーを変えられる人」だけにすると、共有で見える他人の人物を自分のグループに入れた時点で、自分のグループが変えられなくなる。人物 (`photo_people.created_by`) と同じ規則にした。今までのグループは作った人が NULL で、空のものは管理者だけが変えられる。
- **SC-61・SC-20: DDL は 0001 ではなく番号付きのファイル (0005・0006) にした**。決めること 4 は「0001 を直接書き換え、dev は作り直す」だった。0001 を書き換えても dev の DB には列が入らず、列を読むクエリが dev で失敗する。dev は他のセッションとも共有しているので、作り直さずに済む形にした (0003・0004 と同じ理由)。0006 は今のクラスタに持ち主を入れるので、移行を書いたことになる。持ち主が 1 人のクラスタが新しい顔を受けられなくなると、名前を付けた人物に同じ人の新しい写真が入らなくなるため。
- **SC-62: 1 枚のグループも 404 にした**。方針どおり「見える項目が 2 つ未満」を PATCH にも掛けた結果、テスト用の 1 枚のグループ (`their_similarity`) は持ち主でも変えられない。実際のグループは基点と 1 つ以上の候補で、いつも 2 枚以上ある。既存のテスト `a_hidden_similarity_group_is_not_changed` は SC-62 のテストに置き換えた。
- **SC-64: スキャンと派生の破棄はログイン済みの利用者に件数 0 で流す**。方針は「件数は管理者だけ」。画面は件数を読まずに一覧を読み直すだけなので、合図は残した。
- **SC-65: 読むときにも分類にする**。前からある行の原文が、次に解析し直すまで返り続けるため。

### テスト

- SC-9: `a_search_pages_over_the_callers_files_only` (`api/media_meta.rs`)。京都の写真 4 枚のうち 2 枚が他人のもの。自分の 2 枚を過ぎた offset は空で、他人の分は数えない。
- SC-22: `the_lexical_cut_is_made_over_the_callers_photos` (`api/photos/search_unified.rs`)。他人の 3 枚が上位を埋める深さ 3 で、絞らない検索には自分の 1 枚が入らず、`AssetGate` を渡すと入る。
- SC-63: `a_face_moves_only_into_a_cluster_the_caller_may_write` (`api/photos/mod.rs`)。読むだけの共有で見えるクラスタへは 403 で、顔は元のクラスタに残る。自分のクラスタへは通る。
- SC-61: `seeing_a_groups_people_does_not_let_anyone_change_it`。他人のグループの改名・削除・人の移し入れ・親にすることは 403。自分で作ったグループは、他人の人物を入れた後も変えられる。外す・移すは自分のグループからだけ外す。一覧は一覧に出ないグループの id を出さない。
- SC-62: `a_similarity_group_is_changed_only_by_who_may_write_its_photos`。1 枚しか見えなければ 404、読むだけの写真があれば 403、管理者は通る。key と score は見える写真から作る。
- SC-39・SC-64: `library_news_reaches_listeners_without_the_librarys_numbers`。共有の購読者にスキャン・派生の破棄・範囲の外の変更・写真の無い類似の変更が届かない。ログイン済みは件数 0、管理者は件数付き。移動は見える件数で、1 枚も見えない利用者には届かない。アルバムの共有の分岐は SSE の中の match なので、テストは足していない。
- SC-65: `a_stored_failure_is_its_class` (`stores/photo_store/mod.rs`)。URL・パス・例外文が分類になり、固定の文は残る。`no_media_command_bypasses_the_input_guard` が分類の中の `"ffmpeg"` の字句を見つけたので、`"ffmpeg "` で判定する形にした。
- SC-20: `a_face_joins_its_owners_clusters_only`。同じ顔でも持ち主が違えばクラスタが分かれ、同じ持ち主の次の写真は同じクラスタに入る。0006 の UPDATE を、持ち主の混ざったクラスタと 1 人のクラスタに流して確かめた。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (1003 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`check-doc-links.py`。フロントと設定の表は触っていない。全体を流したときに `code_sandbox` の実行のテストが 2 件落ち、単独では通った (負荷による時間切れ。この段の変更とは関係しない)。

### 次のセットアップで確かめること

- **SC-61・SC-20: dev の DB に 0005・0006 が当たる**。次にバックエンドを入れ替えると、起動時に `photo_person_groups.created_by` と `photo_face_clusters.owner_uid` が足される。持ち主の混ざった既存のクラスタは残るので、分けるには顔の解析をやり直す。
- **SC-61**: 今までの人物グループは作った人が無いので、メンバーを全員変えられる人と管理者だけが変えられる。dev は無認証で運用者が管理者なので、見え方は変わらない。
- **SC-62**: 認証のある構成で、他人と共有した写真を含む類似グループを閉じる・残すと 403 になること。
- **SC-65**: 写真の情報の画面のエラーの表示が分類の文 (例: `clip: AI service unreachable`) になること。

## 段 8: AI チャット (2026-10-09)

SC-19・SC-51・SC-54・SC-59・SC-57・SC-56・SC-58・SC-55・SC-50・SC-52・SC-53 を直した。
半分は「読んだ中身が、確認なしに外へ出る」経路だった (MCP・web_search・画像の説明の行・task の委任・画像の読み込み)。
残りは、カードと画面が見せる範囲 (ffmpeg の件数、編集の差分、エラーの URL、見えない名前) と、承認した結果が `system` に上がることだった。
決めること 5 は推奨の案のとおりにした。

| SC | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SC-19 | e870ca74 | `requireApproval` の既定を true にし、ツールの対応表に印が無いときも確認待ち。外すのは管理者の定義だけ (サーバーごとは `requireApproval: false`、ツールごとは `autoApprove`) | `ai_chat/mcp.rs`、`docs/AI_Chat.md` |
| SC-51 | 2d08adc0 | `ChatSessionState.has_read` (添付、前のターンの `sources`・ツールのトレース・承認した操作の結果、このターンの読むツール・task・MCP)。立った後の `web_search` は `web_search` の確認待ち。task の子は呼んだ時点の親の状態を継ぐ | `ai_chat/approval.rs`、`ai_chat/subagent.rs`、`ai_chat/runtime.rs`、`stores/ai_chat_store.rs` |
| SC-54 | 46ae38be | `resolve_image_model` は、選んだ行以外を `delegable_rows` に通す。画像を受ける行が無ければ失敗 | `ai_chat/provider.rs` |
| SC-59 | 21f456a8 | 子の行が `confirm_reads` なら、委任を `task_delegate` の確認待ちにする。カードに子ごとの依頼文と行を出し、承認の後はカードの行で子を走らせて報告を渡す | `ai_chat/subagent.rs`、`ai_chat/operations.rs` |
| SC-57 | d6b497cb | `ChatSessionState.confirm_reads`。その行では、モデルへの結果から `preview.diff` と不一致のヒントの本文を外す (画面のカードは今のまま) | `ai_chat/prompt.rs`、`ai_chat/fs_helpers.rs` |
| SC-56 | efd15469 | フロントは `operation_followup` (`operation_id` と結果) だけを送る。サーバーが実行の結果を覚えておき、文を組む。`system` には固定の文だけ、カードの内容と結果は user のメッセージの前に入れる | `ai_chat/followup.rs` (新規)、`ai_chat/runtime.rs`、`ai_chat/persistence.rs`、`AIChat/AIChat.tsx`、`AIChat/operationFollowUp.ts` |
| SC-58 | b29d0d86 | カードの概要に件数と形式、`preview.arguments` に全部の path。重複を除いて 20 件まで (カードと実行の両方) | `ai_chat/tools.rs`、`ai_chat/operations.rs`、`ai_chat/schema.rs` |
| SC-55 | 94623cd2 | `resolve_inode_by_path` は見えない名前も `path not found`。`write_file` と `create_directory` は書けるフォルダでだけ「同じ名前のものが既にあります」と断る | `ai_chat/fs_helpers.rs`、`ai_chat/tools.rs`、`ai_chat/operations.rs` |
| SC-50 | e542f34b | `shown_error`: URL を `<url>` にして出す (外したら元の文を warn でログへ)。`ToolResult::err`・チャットの失敗・子の失敗・承認した操作の失敗が通る | `ai_chat/util.rs`、`ai_chat/mod.rs`、`ai_chat/runtime.rs`、`ai_chat/subagent.rs` |
| SC-52・SC-53 | d1868a71 | `isChatImageSrc`: チャットの添付と図、このページの `data:`・`blob:` だけ。回答・報告・ツールの画像の格子が使い、外れる画像はリンクにする | `AIChat/chatImagePolicy.ts` (新規)、`AIChat/ToolTraceView.tsx`、`AIChat/AIChat.tsx` |

### 方針の表と違うところ

- **SC-19: `autoApprove` を足した**。方針は「管理者が allow で外す」だった。既にある `allowTools` は「公開するツール」の意味なので、確認の要らないツールを選ぶ欄を別にした。サーバーごとに外すなら `requireApproval: false` のまま。
- **SC-51: 「読んだ」に task と添付も数えた**。task の子はファイルを読んで報告を返し、添付は読んだファイルと同じく指示を含みうる。前のターンは、ツールのトレースの名前・応答の `sources`・承認した操作の結果の行で見分ける。分からないとき (保存の読み出しの失敗) は読んだものとする。
- **SC-56: 結果は tool の役でなく user のメッセージの前に入れた**。方針は「tool の役で渡す」だった。保存の行は `user` / `assistant` / `system` しか持てず (CHECK)、tool の役は直前の `tool_calls` が無いと OpenAI 互換の API が断る。モデルは結果を「直前の確認待ち操作の内容と結果」として user の文の中で読む。`system` には承認・却下・失敗ごとの固定の文だけを置く。却下はフロントが実行を呼ばないので、まだ登録されているカードをこのとき取り出す。結果の記録はプロセスの中で 1 時間だけ持ち、無ければ「記録が残っていない」と伝える。
- **SC-57: read の記録の鍵に会話を足すのは行わない**。方針の 2 つ目だった。1 つ目 (確認の要る行には差分もヒントも渡さない) で、その行のモデルが編集のカードからファイルの中身を受け取る経路は閉じた。確認の要らない行は、ファイルを直接読める。会話を鍵に入れると、承認した読み取りと書き込みの経路 (実行の時点では会話が分からない) に会話を通す変更が要り、承認の後の編集で読み直しが要る退行の危険のほうが大きい。
- **SC-59: 承認の後の子のイベントは画面に出さない**。実行は `/ai/operations/execute` の中で走り、頼んだターンは終わっているため。報告だけを次のメッセージでモデルに渡す。子が自分の確認待ちの操作を作ったら、そこで止まる (ターンの中と同じ)。
- **SC-55: 文言を分ける型は作らず、書けるフォルダの中での衝突だけを `lookup` で見た**。`write_file` と `create_directory` は、見えない名前を無い名前と同じに扱って先に進め、親に書けると分かった後で名前の衝突を断る。書けないフォルダでは、無い名前と同じ書き込み権限のエラーになる。`permission denied` の文字列で見分けていた 4 か所は要らなくなった。
- **SC-50: reqwest の `without_url()` は個々の呼び出しに入れず、利用者へ出る口 1 か所で外した**。MCP の transport のエラーも reqwest のエラーを包んで URL を名乗るので、出口でまとめて外すほうが漏れが無い。

### テスト

- SC-19: `an_mcp_tool_waits_for_a_card_unless_the_admin_lets_it_go` (`ai_chat/mcp.rs`)。
- SC-51: `a_search_after_a_read_waits_for_the_user` と `earlier_turns_that_read_are_remembered` (`ai_chat/approval.rs`)。フロントは承認した検索の結果を読み取りと同じ長さまで渡す (この経路は SC-56 でサーバーに移った)。
- SC-54: `an_image_goes_only_where_a_task_could` (`ai_chat/provider.rs`、届かないローカルの行と `.invalid` の外部の行で、ネットワークに出ない)。
- SC-59: `a_task_to_a_row_that_confirms_reads_is_a_card` (`ai_chat/subagent.rs`)。承認の後の実行 (`execute_task_delegate_operation`) は LLM の行が要るので、単体のテストは足していない。
- SC-57: `a_row_that_confirms_reads_is_not_shown_the_files_lines` (`ai_chat/prompt.rs`)。
- SC-56: `a_followup_is_built_by_the_server_from_what_it_ran` (`ai_chat/followup.rs`)。結果の中の指示が `system` に入らないこと、種別ごとの長さ、1 回だけ取り出せること、ほかの利用者の id では取れないこと、却下でカードが取り出されること。実画面でも、承認と却下で `operation_followup` だけが送られ、結果の文が送られないことを確かめた (/api を模擬した CDP)。
- SC-58: `a_conversion_card_shows_every_file_and_has_a_cap` (`ai_chat/operations.rs`)。
- SC-55: `a_hidden_name_answers_as_a_missing_one` (`ai_chat/operations.rs`)。既存の `the_card_follows_a_rename_and_checks_the_folders_above` の期待を `path not found` に変えた。
- SC-50: `a_shown_error_names_no_url` (`ai_chat/util.rs`)。
- SC-52・SC-53: `chatImagePolicy.test.tsx` (判定と、画像の格子が外の画像を描かないこと)。実画面でも、回答の `![](/api/auth/logout)` と検索の外部の画像はリンクになって要求が出ず、添付の画像だけが読まれることを確かめた。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (1013 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、フロントの eslint (エラー 0)・vitest 全件 (1342 件)・`tsc -b`、`check-doc-links.py`。

### 次のセットアップで確かめること

- **SC-19**: 今の dev の MCP の定義は `{}` なので変わらない。MCP サーバーを足すと、全部のツールがカードになる。確認なしで動かしたいツールは `autoApprove` に書く。
- **SC-51**: ファイルを読んだ後の会話で web 検索を頼むと、検索語のカードが出ること。読む前の検索はそのまま動くこと。
- **SC-56**: カードを承認・却下した後の続きのターンで、モデルが結果を受け取って話を続けること。バックエンドを入れ替える前に出たカードは、入れ替えの後に承認すると「記録が残っていない」と伝わる (実行の結果はプロセスの中で持つため)。
- **SC-59**: 別ノードの行 (読み取りの確認が有効) を子にする task で、委任のカードが出ること。

## 段 9: 変換器と子プロセス (2026-10-09)

SC-15・SC-14・SC-12・SC-13・SC-17・SC-48・SC-21・SC-47・SC-16・SC-49・SC-60・SC-18 を直した。
変換器は root のバックエンドが細工したファイルに対して動かすもので、SR-44 で専用の利用者・空の環境・記述子の制限は付いていた。
残っていたのは、同じ uid を全部の変換で分け合うこと、ネットワークとタスク数とメモリがバックエンドと共通なこと、止めても子孫が残ること、そして root でない索引ワーカーと文字起こしサービスの子がそもそも替わる先を持たないことだった。
決めること 2・3・8 は推奨の案のとおりにした。SC-18 は規模 L なので [index-worker-converter-broker-2026-10-09.md](../plan/done/index-worker-converter-broker-2026-10-09.md) に切り出した。

| SC | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SC-15 | b0d659bd | 子を `process_group(0)` で起動し、終わり・期限・呼び手の取り消しのどれでもグループごと止める (`ProcessGroup`)。パイプの読み手はグループを止めた後 5 秒まで待つ。soffice に実行ごとのプロファイル。文書の抽出は `spawn_blocking` | `common/process.rs`、`rag_index_worker/documents.rs`、`rag_index_worker/ingestion.rs` |
| SC-14 | 16f704d7 | stdout の上限 (既定 256 MiB、`Converter::limit_stdout` で下げる)。超えたらグループを止めて `OutputTooLarge`。stderr は末尾の 64 KiB。yt-dlp は 6 時間・64 MiB、高解像度化の進捗は 1 行 4 KiB | `common/process.rs`、`common/converter.rs`、`common/thumbnail.rs`、`ai_chat/util.rs`、`workers/image_upscale_worker.rs` |
| SC-12 | dde01b7d | 作業場所ごとに 3,000,000 からの 4,096 個の uid を 1 つ借りて動かす (アカウントなし、video / render は残す)。作業場所を消すときにその uid の全プロセスを止めてから uid を返す。起動時の掃除も同じ | `common/converter.rs`、`async-setup.sh` |
| SC-13 | 92bf3b72 | 変換器は、最初に作って持ち続ける空のネットワーク名前空間に `setns` してから権限を落とす。yt-dlp だけ `Converter::with_network` で残す | `common/converter.rs`、`ai_chat/util.rs`、`rag_index_worker/child.rs` |
| SC-17 | 19e53f38 | `RLIMIT_CORE=0`・`RLIMIT_FSIZE=128 GiB`・`RLIMIT_NPROC=1024`、GPU を使わない変換器に `RLIMIT_AS`。rag-backend に `Delegate=yes`、委譲されていれば `converters` の cgroup に `pids.max`・`memory.max` (設定 2 行) | `common/converter.rs`、`main.rs`、`async-setup.sh`、呼び手 4 つ |
| SC-48 | e98a2651 | yt-dlp は `--downloader native`・`--match-filter "!is_live"`、形式は `[protocol^=http]` か `[protocol=m3u8_native]` だけ | `ai_chat/operations.rs`、`ai_chat/util.rs`、`docs/AI_Chat.md` |
| SC-21 | dae60205 | プール外のプレビューの置き場を `<データディレクトリ>/cache/` の下に (設定の既定を空に)。0700 で自分のディレクトリだけを使い、書き込みは `create_output`、配信は `O_NOFOLLOW` で開いて自分の通常のファイルを確かめる | `api/photos/preview.rs`、`common/scratch.rs`、`storage/google_drive_backend.rs`、`async-setup.sh` |
| SC-47 | 381edfd7 | `forbid_inspection` を `common::process` に移し、文字起こしサービスの最初で呼ぶ。Python の AI サービスも `main.py` の最初で `PR_SET_DUMPABLE=0` | `bin/whisper_service.rs`、`common/process.rs`、`apps/ai-worker/ai_worker_common.py`、`apps/ai-worker/main.py` |
| SC-16 | 5068d0c8 | whisper-server を起動ごとの乱数の `--request-path` の下で待たせ、推論もそこへ送る。起動の確認は `<経路>/` が 200 で、かつ待ち受けのソケットが子のものであるとき (`/proc/net/tcp` の inode と `/proc/<pid>/fd`) だけ | `rag_index_worker/whisper.rs` |
| SC-49 | ee741174 | run_code のコンテナにラベル。実行中のもの以外を起動時と 10 分ごとに消し、起動時は残った作業場所も外す。止めるときは `docker rm --force` が成功するまで試してから枠を返す | `common/code_sandbox.rs`、`main.rs` |
| SC-60 | e5df8812 | root のバックエンドは stdio の MCP サーバーを `setpriv` で `rag-mcp` として起動する (ほかのグループなし・NO_NEW_PRIVS・作業ディレクトリと HOME は `/var/lib/rag-mcp`)。利用者が無ければ起動しない。バックエンドも起動直後に dump 不可 | `ai_chat/mcp.rs`、`main.rs`、`async-setup.sh`、`docs/AI_Chat.md` |
| SC-18 | 1fcc5706・ac2d79a4・3e864005・311eb102・c8ddd94f | pdftotext と soffice も `Converter` に。root でない索引ワーカーと文字起こしサービスの変換器は、変換の仲介 (`rag-convert.socket`、接続ごとに `rag-convert@`) に要求と記述子を送る。実行は動的な利用者 `rag-convert-run`・PID 名前空間・空のネットワーク・自分だけの /tmp で、データディレクトリは見えない | `common/convert_broker.rs` (新規)、`bin/rag_convert_run.rs` (新規)、`common/converter.rs`、`rag_index_worker/documents.rs`、`bin/rag_index_worker.rs`、`bin/whisper_service.rs`、`async-setup.sh` |

### 方針の表と違うところ

- **SC-16: 鍵でも UNIX ソケットでもなく、起動ごとの経路にした**。使っている whisper.cpp (v1.8.4) の whisper-server はどちらも持たない。経路は子のコマンドラインに出るので、同じ uid のプロセスからは見える。ただ、ポートを先に取った別の利用者は経路を知らず、待ち受けのソケットが子のものかも確かめるので、方針の筋 (別の利用者が答えを差し替える) は閉じた。
- **SC-12: uid の範囲が名前空間に写っていなければ、今までの共有の uid に戻す**。止めるとサムネイルも変換も全部止まるため。そのときは一度だけエラーを残す。dev (LXD、idmap 0〜1e9) では写っている。
- **SC-17: cgroup の分割は、ユニットが委譲しているときだけ**。委譲が無いところで cgroup を触ると systemd の管理とぶつかる。rlimit は委譲が無くても付く。
- **SC-60: 記述子は閉じる手を足さず、閉じていることをテストで見る**。stdio の MCP は別の crate (rust-mcp-transport) の中で起動され、`pre_exec` を差し込めない。バックエンドが開くものは Rust の既定で close-on-exec で、dev の 37 本のうち 0〜2 以外に継がれるものは無かった。テストでサーバーから見える記述子が 0・1・2 だけであることを確かめる。
- **SC-18: 仲介は root のサービスでなく systemd のソケット起動にした**。方針は「root で動く小さなサービスが、2 の Converter で動かす」だった。バックエンドの中に置くと、要求の解析が root のコードになり、変換器の cgroup をバックエンドの変換と分け合う。ソケット起動なら root で動く新しいコードは無い。dev で確かめる中で、`DynamicUser=yes` だけだと同時の実行が 1 つの uid を分け合い、本番ではバックエンドの静的な `rag-convert` が使われると分かった。名前を `rag-convert-run` に分け、`PrivatePIDs=yes` で実行どうしを見えなくした。くわしくは plan の「結果」。

### テスト

- SC-15: `the_childs_whole_group_is_killed`・`the_async_runner_kills_the_group_too` (`common/process.rs`)。
- SC-14: `output_past_the_cap_is_refused_and_stderr_keeps_its_end` (`common/process.rs`)。
- SC-12: `each_workspace_runs_as_a_uid_of_its_own` (`common/converter.rs`、root の dev で、2 つの作業場所が別の uid になって互いのファイルを開けず、`setsid` で残した子が作業場所を消すときに止まる)。
- SC-13: `a_converter_has_no_network`・`only_yt_dlp_keeps_the_network` (`common/converter.rs`)。
- SC-17: `a_converter_runs_under_limits` (`common/converter.rs`)。cgroup の分割は、cgroup の代わりの普通のディレクトリに書く中身で確かめた (dev の rag-backend はまだ委譲されていないので、本物の cgroup では見ていない)。
- SC-48: `every_download_format_names_its_protocol` (`ai_chat/operations.rs`)。実際の yt-dlp で、形式の絞り込みが通ることも見た。
- SC-21: `a_derivative_is_neither_written_nor_served_through_a_link`・`the_fallback_directories_are_below_the_data_directory` (`api/photos/preview.rs`)。テストは `RAG_DATA_DIR` を書き換えない (プロセス全体に効き、dev の実データの場所になる)。
- SC-47: `test_forbid_inspection.py` (unittest 2 件、ai-worker の venv)。文字起こしサービスは呼ぶだけ。
- SC-16: `a_whisper_server_answers_only_under_its_own_path`・`a_listener_is_known_by_the_process_that_holds_it` (`rag_index_worker/whisper.rs`、dev の whisper-server の実物で)。
- SC-49: `a_run_directory_left_behind_is_swept_at_the_start` (`common/code_sandbox.rs`)。
- SC-60: `a_stdio_server_does_not_run_as_root` (uid・グループ・HOME・NoNewPrivs・作業ディレクトリ・記述子)・`the_setup_makes_the_mcp_user_named_here` (`ai_chat/mcp.rs`)。
- SC-18: `common/convert_broker.rs` の 8 件 (知らない相手・決まったプログラム・記述子の番号とコピーと stdin・stdout の上限・期限と呼び手の取り消しで殺す・ソケットが無い・ffmpeg と ffprobe・セットアップのユニット)、`rag_index_worker/documents.rs` の 2 件 (pdftotext と soffice を、手元と仲介の両方で)。dev には本物のユニットを入れ、rag-index からの接続で 4 つの道具、断る相手、動いている変換器の隔離、切断で殺すことを確かめた (plan の「結果」)。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (1035 件)・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`check-settings-registry.sh`。フロントは触っていない。

### 気づいた別の問題

- **`common::process` は、子を刈り取った後にグループを止める**。`run_capped` と `run_blocking` は `wait` の後で `killpg` する。刈り取った後は、その番号が新しいプロセスグループに渡りうるので、root のバックエンドが関係の無いグループを止める隙間がある (pid が一巡して同じ番号がグループの長になるまでの間、ごく短い)。仲介 (`convert_broker::watch`) では `waitid(WNOWAIT)` で終わりを見て、刈り取る前に止める形にした。`common::process` は直していない。
- **アップロードの空き容量の下限のテストが、空きの多い時に落ちた** (dd4744cc で直した)。断られるはずの量が、実際の空きを超えていなかった。
- **dev は、セットアップが作る利用者 (rag-index・rag-ai・rag-convert) がまだ無い**。索引ワーカーと AI のサービスは root で動き、バックエンドの変換器は rag-convert が無いので起動しない。段 9 の分離 (SC-12・SC-13・SC-17・SC-18) は、dev ではセットアップを流し直すまで効いていない。

### 次のセットアップで確かめること

- **SC-17**: rag-backend のユニットが `Delegate=yes` になり、起動のログに「converters run in a cgroup of their own」が出ること。`/sys/fs/cgroup/system.slice/rag-backend.service/converters/` に `pids.max` と `memory.max` があること。
- **SC-12**: サムネイルを作っている間、変換器が 3,000,000 台の uid で動くこと (`ps -o uid,args -C ffmpeg`)。
- **SC-21**: dev の backend.env には `PHOTO_PREVIEW_CACHE_DIR='/tmp/rag_photo_previews'` が明示されている。セットアップで消えて `<データディレクトリ>/cache/photo-previews` に移ること。
- **SC-16**: 文字起こしが今までどおり通ること (whisper-server が経路の下で答える)。
- **SC-60**: MCP の stdio サーバーを足すと `rag-mcp` で動くこと。サーバーが読むファイルは `rag-mcp` が読める場所に置く。
- **SC-18**: 索引ワーカーが rag-index・文字起こしサービスが rag-ai で動き、PDF・doc・動画のフレーム・音声の索引が通ること。`journalctl -u 'rag-convert@*'` に断られた接続が無いこと。dev には、セットアップが書くのと同じ 2 つのユニットを手で入れてある (流し直すと書き直される)。

## 段 10: 構築と配置 (2026-10-10)

SC-74・SC-78・SC-73・SC-76・SC-75・SC-80・SC-79・SC-25・SC-24・SC-72 を直した (SC-77 は段 6 で先に入れた)。
セットアップが書く秘密のファイルとリポジトリの扱い、support の compose の口とネットワーク、Ollama の分離と鍵の無い口、root が取って入れるものの固定の順に進めた。
決めること 6 は推奨の案のとおりにした。SC-72 は規模 L なので [hashed-installs-2026-10-10.md](../plan/done/hashed-installs-2026-10-10.md) に切り出した。
dev では、セットアップを流し直す代わりに、セットアップの関数そのもの (取り出して実行) か同じ中身を手で入れて確かめた。どれも次のセットアップで同じものに書き直される。

| SC | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SC-74 | ed019e11 | sssd.conf を `install -m 0600` で作ってから書く。秘密を展開するヒアドキュメントの書き先は、直前に 0600 で作ることをテストで見る | `async-setup.sh`、`common/app_config.rs` |
| SC-78 | 09b09471 | 直下の `*.toml`・`*.env` とその写しを、名前を問わず .gitignore で無視し (`*.example` を除く)、git-update.sh は追加を断り、ペイロードの tar から外す (直下だけ、下の Cargo.toml は残す) | `.gitignore`、`git-update.sh`、`async-setup.sh`、`docs/setup.md` |
| SC-73 | ff956431 | LDAP のアウトポストを、公開を 127.0.0.1 に限る compose のネットワーク `ldap` (`host_binding_ipv4`) に置く。前のネットワークに残ったアウトポストはセットアップが消し、Authentik が作り直す | `async-setup.sh`、`scripts/setup/configure_authentik.py` |
| SC-76 | 949481ff | Authentik の環境から `AUTHENTIK_BOOTSTRAP_TOKEN` を外し (設定の表からも)、セットアップは worker の `ak shell` で 30 分のトークンを作って configure_authentik.py に渡す。スクリプトは終わるときに、それと前の `authentik-bootstrap-token` を消す | `async-setup.sh`、`scripts/setup/configure_authentik.py`、`scripts/setup/load_toml_config.py` |
| SC-75 | 01aa86e9 | Samba のアカウントを 10 回の誤りで 30 分ロックする (`pdbedit -P`)。sharing.md に解き方と、445 を出すアドレスを信頼できる網に限る理由 | `async-setup.sh`、`docs/sharing.md` |
| SC-80 | 628b0a14 | compose を `qdrant`・`search`・`office`・`identity`・`ldap` に分ける。`identity` はセットアップが作り、そのゲートウェイ/32 だけを Authentik の `trusted_proxy_cidrs` にする。使われなくなった `ragstack_default` は消す | `async-setup.sh` |
| SC-79 | 23ba6aa9 | dev の Vite を専用の利用者 `rag-frontend-dev` で動かす。root の `pnpm install` は `--ignore-scripts --ignore-pnpmfile`。Vite が書く 2 つの場所だけをその利用者のものに | `async-setup.sh` |
| SC-25 | 9f55a5c5 | ollama.service に rag-ai と同じ分離の drop-in (`sandbox.conf`)。チャットの `open_original_file` と添付の画像は、変換器 (ImageMagick、HEIC は heif-thumbnailer) が作った長辺 1536 px までのコピーだけをモデルに渡す | `async-setup.sh`、`ai_chat/image_copy.rs` (新規)、`ai_chat/fs_helpers.rs`、`ai_chat/attachments.rs`、`docs/AI_Chat.md` |
| SC-24 | c3fb0f0f | `rag-ollama-guard.service` が nftables の表を読み込み、ローカルの Ollama のポートへの接続を root・rag-index・caddy・ollama の uid に限る。AI ゲートウェイは `/ollama` の推論と pull の経路だけを中継する | `async-setup.sh`、`docs/setup.md` |
| SC-72 | 1c3a2757・5078cd94・7273eea1・398663c5 | venv の pip・setuptools・wheel、AI ワーカーの venv (選び方と機械ごとの一覧)、run_code の像の pip を、ハッシュ付きの一覧から `--require-hashes --only-binary :all:` で入れる。一覧は `scripts/hashed-locks.sh` が uv で作る。pnpm は packageManager の sha512 で tarball を照合してから入れる | `scripts/hashed-locks.sh` (新規)、`apps/ai-worker/locks/` (新規)、`apps/ai-worker/install_worker_requirements.py`、`deploy/code-sandbox/`、`apps/frontend-web/package.json`、`scripts/setup/frontend_pnpm_version.py`、`async-setup.sh` |

### 方針の表と違うところ

- **SC-73: `docker_map_ports` は外さず、ネットワークで公開のアドレスを決めた**。アウトポストは Authentik のコントローラが作るもので、compose には無い。compose に移すと、アウトポストのトークンを compose に書き、作り直しも自分で持つことになる。Docker の `daemon.json` の `ip` も試したが、効くのは既定のブリッジだけで、compose のネットワークには効かなかった (dev で確かめた)。また、Authentik は `docker_network` を変えても、既にあるアウトポストを動かさない (dev で 5 分待っても動かなかった) ので、前のネットワークのものはセットアップが消す。
- **SC-76: 次のセットアップのトークンは、Authentik の API でなく worker の `ak shell` で作る**。bootstrap のトークンを消した後は、API に入る鍵が手元に無いため。Authentik の bootstrap の blueprint は、`AUTHENTIK_BOOTSTRAP_TOKEN` が環境にあるかぎり、消したトークンを起動のたびに作り直す (blueprint を読んで確かめた)。だから環境から外した。設定に書いたままの値は、読み込みで「廃止された」と言って止める。
- **SC-75: 回数と時間は設定にせず、10 回・30 分に決めた**。ロックの間は正しいパスワードでも SMB に入れないので、他人が利用者の SMB を 30 分止められる。Web と WebDAV には響かない。
- **SC-80: Valkey の `requirepass` は付けない**。網を分けた後に Valkey に届くのは SearXNG だけで、SearXNG はパスワードを持つ側なので、守るものが無い。また、Valkey の公式の像はパスワードをコマンドラインか、Valkey の利用者が読めるファイルでしか受けない。
- **SC-79: `node_modules` はマウントの外に移さない**。ホストの eslint / tsc とコンテナの vitest が、リポジトリの中の `node_modules` を使っているため (移すと、この 2 つの手順が壊れる)。代わりに、root で動くのは `pnpm install` だけにし、木のスクリプトと pnpmfile を動かさない。Vite (vite.config.ts と node_modules のコード) は専用の利用者で動く。
- **SC-25: 動画のフレームはそのまま**。フレームは ffmpeg (変換器) が書いた PNG で、保存されたバイト列ではないため。
- **SC-24: OpenAI 互換の `/v1/models`・`/v1/chat/completions`・`/v1/completions`・`/v1/embeddings` も通す**。LLM の行が AI ノードの Ollama を OpenAI 互換で指すことがあるため。接続を許す uid は、セットアップのときにいる利用者の数字で書く。利用者を後から足したら、セットアップを流し直す。
- **SC-72**: 切り出した plan の「結果」に書いた (sdist を 1 つだけ許す・openvino は一覧が無い・`cpu` の一覧も作った・cu126 のハッシュの出どころ)。

### テスト

- SC-74: `a_setup_file_holding_a_secret_is_made_private_before_it_is_written` (`common/app_config.rs`)。直す前の async-setup.sh に同じ検査をかけると、sssd.conf だけが引っかかることも確かめた。
- SC-78: 捨てるリポジトリで git-update.sh の `--dry-run` (my-config.toml と prod.env.bak を断り、example と下の Cargo.toml は通す)。async-setup.sh の tar の行をそのまま流し、直下の設定が入らず Cargo.toml が入ることを見た。
- SC-73: `the_ldap_outpost_publishes_on_the_loopback_only`。dev で、アウトポストが 127.0.0.1:389・636 だけで待ち、コンテナのブリッジのアドレスでは断られ、SSSD が利用者を引けることを確かめた。
- SC-76: `authentik_keeps_no_api_token_of_the_setup`。dev で、セットアップの関数でトークンを作り configure_authentik.py を流した後、`authentik-bootstrap-token` と実行のトークンが消え、どちらも 403 になることを確かめた。
- SC-75: `samba_locks_an_account_after_wrong_passwords`。dev で、捨てる利用者に 11 回誤ると `NT_STATUS_ACCOUNT_LOCKED_OUT` になり、正しいパスワードも断られ、sharing.md に書いた手順で解けることを確かめた。
- SC-80: `the_support_services_are_kept_apart`。dev で compose をセットアップの関数で作り直し、Collabora の名前空間から Authentik・Valkey・SearXNG・Qdrant・PostgreSQL・アウトポストに届かず、WOPI の Caddy (host-gateway) には届くこと、Authentik が Caddy の来るゲートウェイの X-Forwarded-For を取り、同じネットワークの worker からのものは取らないことを確かめた。
- SC-79: `the_dev_frontend_does_not_run_the_tree_as_root`。dev で Vite が `rag-frontend-dev` で動き、ページと依存の事前バンドルが返り、root の頃のキャッシュが空になって作り直されることを確かめた。
- SC-25: `the_model_gets_a_converted_copy` (`ai_chat/image_copy.rs`、本物の ImageMagick で、ファイルとバイト列から長辺 1536 の JPEG、小さいものは拡大しない、中身の違うものは断る、アニメーションは 1 枚目)、`ollama_runs_in_the_ai_units_sandbox`。dev で Ollama を drop-in つきで動かし、GPU を使い (33/33 層)、llava が変換したコピーの色を答えることを確かめた。
- SC-24: `ollama_is_reached_for_inference_by_its_own_clients_only`。dev で、表を読み込むと root・caddy・rag-index・ollama だけが繋がり、nobody などは `[::1]` やブリッジのアドレスからも切られること、ゲートウェイの関数で作った Caddy の設定で、推論と pull の経路は通り、create・copy・delete・push・blobs は 403 になることを確かめた。
- SC-72: `tests/test_install_worker_requirements.py` (18 件、unittest。一覧の選び方・pip の引数・生成した一覧そのもの・Python の版の照合)。dev で 3 つの一覧 (bootstrap・run_code の像・`pypi-cuda` と `cpu`) を実際に入れた (plan の「結果」)。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (1045 件)・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、ai-worker の unittest (109 件)、`check-settings-registry.sh`、`check-doc-links.py`。フロントのコードは触っていない (package.json の packageManager だけ)。

### 気づいた別の問題

- **dev の LXD の proxy に `proxy_protocol` が無い**。Caddy に PROXY protocol の用意ができているときだけ有効にするので、dev の `rag_app`・`rag_auth` は送信元を渡していない。Caddy から見た送信元が全部 127.0.0.1 になり、Authentik の記録もそうなる (SC-80 の確認のときに見た)。本番の形では有効になる。
- **ペイロードの tar に `.claude/worktrees/` が入る**。エージェントが作る作業木がリポジトリの中にあると、コンテナへ送られる (SC-78 の確認のときに見た)。追跡されないローカルの物で、設定の秘密は入っていないが、送る理由も無い。
- **Intel のアクセラレータの OpenVINO が使えない**。onnxruntime-openvino に Python 3.14 の wheel が無い。今までも sdist の組み立てで失敗していたはずで、これからは CPU 版になる。
- **dev の SSSD が、利用者の主グループの名前を引けない** (`cannot find name for group ID 10004`)。SC-32 で GID の範囲を変えた後、dev のディレクトリを作り直していないため。

### 次のセットアップで確かめること

- **SC-73・SC-80**: compose が 5 つのネットワークで上がり、`ragstack_default` が消えること。アウトポストが `ragstack_ldap` に作り直され、127.0.0.1 でだけ待つこと。Authentik のログイン (Caddy 経由) が通ること。
- **SC-76**: セットアップが実行ごとのトークンで Authentik を構成でき、終わった後に API のトークンが残らないこと (`ak shell` で Token を引く)。古い設定の秘密のファイルに `AUTHENTIK_BOOTSTRAP_TOKEN` が残っていても使われない。
- **SC-24**: `rag-ollama-guard` が動き、セットアップの後に rag-index で動く索引ワーカーが Ollama に繋がること。
- **SC-25**: チャットで画像を開くと、縮小したコピーがモデルに渡ること。
- **SC-72**: 本番の AI の venv は、一覧が変わったので作り直される。Pascal の機械 (192.168.5.4) では `cu126` の一覧が入り、onnxruntime-gpu の CUDA が動くこと (dev には Pascal が無く、入れていない)。
- dev には、SC-18・SC-24・SC-25・SC-73・SC-79・SC-80 のユニットとネットワークを、セットアップと同じ中身で手で入れてある。次のセットアップで書き直される。
