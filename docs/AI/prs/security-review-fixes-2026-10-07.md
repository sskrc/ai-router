# セキュリティの精査の修正 (2026-10-08〜)

[security-review-2026-10-07.md](../research/open/security-review-2026-10-07.md) の SC-n を直した記録。
方針と進捗は [security-review-fixes-2026-10-07.md](../plan/open/security-review-fixes-2026-10-07.md)。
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
