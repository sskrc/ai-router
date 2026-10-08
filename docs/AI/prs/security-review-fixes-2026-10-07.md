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
