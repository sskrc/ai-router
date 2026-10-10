# セキュリティの精査の修正 (2026-10-10〜)

[security-review-2026-10-10.md](../research/open/security-review-2026-10-10.md) の SD-n を直した記録。
方針と進捗は [security-review-fixes-2026-10-10.md](../plan/open/security-review-fixes-2026-10-10.md)。
段ごとに節を足す。

## 段 2: マークダウンと外部の読み込み (2026-10-10)

SD-5・SD-79・SD-80・SD-81・SD-82・SD-83 を直した。フロントだけで閉じる。
どれも、ファイルや返答の中身が「開いた人のブラウザから外へ要求を出させる」のを止める直しである (SC-67 の型の続き)。
アプリの CSP は script-src などだけで img-src・connect-src を持たないので、外部への取得は ビューアごとに止める。
止め方は 3 通りで、書き換えで読み込む名前を消すもの (SD-5・SD-79)、文書の先頭の CSP の meta で止めるもの (SD-80・SD-82)、起こすのを遅らせるか掃除するもの (SD-81・SD-83) である。

| SD | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SD-5 | c0ee27bf | マークダウンの掃除の表を `markdownSanitizeSchema.ts` に出し、`picture`・`source` を tagNames と attributes から外した。`srcSet` を持てる要素が表に無いこと、チャット・ツールのトレース・サブエージェントの報告・.md・ipynb が同じ `GrowiMarkdownPreview` を通ることをテストで固定した | `Markdown/markdownSanitizeSchema.ts` (新規)、`GrowiMarkdownPreview.tsx` |
| SD-79 | bfd29533 | HLS の書き換えを、hls.js と同じ属性の分け方 (`ATTR_LIST_REGEX`) で行う。`URI`・`URL` を含む名前と `X-ASSET-LIST` の属性は、引用符の有無・重複・大文字小文字によらず全部ローカルの URL にする。残った文字 (属性の名前・ほかの属性・間のテキスト) に `scheme://`・`//`・`\\` が見える行は `#` に替える。行の区切りは `\r`・U+2028・U+2029 も hls.js と同じに扱う。`data:`・`blob:` は空白・`#`・引用符・`{` の無い 1 語だけ通す。`#EXTINF` の題は捨てる。再生は、hls.js の loader を同じオリジンと `data:` と同じオリジンの `blob:` だけに絞った loader に替え、interstitials を切る | `Specialized/hlsManifest.ts`、`PlaylistPreview.tsx` |
| SD-80 | 23a75c34 | foliate の章 (MOBI・AZW3・FB2) の掃除の後に、`offlineDocumentPolicy` (script-src なし) を先頭に置く。XHTML の章は head の先頭に XHTML 名前空間の meta 要素を差し込んでから直列化し (head が無ければ作る)、HTML の章と整形式でない XHTML (HTML として返す) は `withOfflinePolicy`。根が `<html>` でない章 (svg だけ) は head のある HTML にくるむ | `utils/bookSanitize.ts` |
| SD-81 | 4bbac3ba | 開いたときは `parse-torrent` で読むだけにし、WebTorrent は「ダウンロード開始」を押してから `import()` して起こす (.torrent の取得に失敗したときに URL を WebTorrent に直に渡す退避も廃止)。押す前に、接続先のトラッカーのホストを見せる。外部サービスの切り替えに `torrent` を足した (URL は持たず、管理者が止められる。止めると開始のボタンが効かず、理由を出す) | `Specialized/TorrentPreview.tsx`、`Specialized/torrentSummary.ts` (新規)、`config/externalServices.ts`、`Config/ExternalServicesSection.tsx`、`common/ExternalServiceUnavailable.tsx`、`locales/{ja,en}/translation.json`、`package.json`・`pnpm-lock.yaml` (parse-torrent 11.0.19 を直接の依存に) |
| SD-82 | 4452fa37、31c0366c | TSX の文書の組み立てを `tsxPreviewDocument.ts` に出し、先頭に `withOfflinePolicy` の meta を置く。script-src は `'unsafe-inline'` とこのオリジンの `/libs/tsx-preview/` だけ。fetch・WebSocket・画像・フォーム・入れ子の枠は `default-src 'none'` で閉じる。コンパイルに失敗したときの文書は script なしの方針にし、メッセージは HTML のエスケープをかけてテキストで出す。31c0366c は、文書を移したことで `viewerColors.test.ts` の許可の表の行き先が変わったのを直したもの | `Code/tsxPreviewDocument.ts` (新規)、`Code/tsxPreviewRuntime.ts`、`Code/TextEditor.tsx`、`theme/__tests__/viewerColors.test.ts` |
| SD-83 | 4452fa37 | `excalidrawScene.ts` の `sanitizeExcalidrawScene` で、iframe・embeddable の要素を落とし、files は `data:image/` の dataURL だけを残す。読み込んだ直後に通す。`validateEmbeddable={false}` も渡す | `Specialized/excalidrawScene.ts` (新規)、`ExcalidrawPreview.tsx` |

### 方針の表と違うところ

- **SD-80: 「`withLeadingMeta` で入れる」は HTML の章だけ**。XHTML の章は XML なので、文字列の前に `<meta>` を置くと XML の宣言より前に出て、整形式でもなくなる。木に XHTML 名前空間の meta を入れて直列化した。実ブラウザ (後述) で、この meta が `application/xhtml+xml` の blob の枠で効くことを確かめた。
- **SD-79: 方針の「外部の URI が残る行は落とす」は、行を消さずに `#` (コメント) へ替えた**。行を消すと、前後の行の数と対応が変わる (`#EXT-X-STREAM-INF` と次の URI の組など)。SC-67 の「外部の URI は `data:,` にする」と同じ理由。
- **SD-79: loader の「blob: を通す」は、同じオリジンの blob: だけ**にした。他のオリジンの blob: はそもそもネットワークに出ないが、通す理由が無い。
- **SD-79: 方針に無い 2 つを足した**。hls.js は `#EXT-X-MEDIA:` のような多変種の tag を、行のどこにあっても読む (正規表現が行頭に固定されていない)。属性の分け方を合わせるだけでは、属性の値の中に隠れた `#EXT-X-MEDIA:URI=...` を拾えないので、「残った文字にアドレスが見える行を落とす」を足した。もう 1 つは `enableInterstitialPlayback: false` で、`X-ASSET-LIST` を読む部品そのものを動かさない。
- **SD-81: 「外部の設定の切り替えに載せる」の載せ方**。切り替えは宛先の URL を設定する作りだが、.torrent の宛先はファイルが決めるので、`torrent` だけ URL を持たない。`externalServiceUrlKey('torrent')` は `null`、`resolveExternalService` は有効なら空の url と host を返す。設定の画面では、宛先の欄に「ファイルが指定するトラッカー」と出す。
- **SD-81: parse-torrent は package.json に直接足した**。webtorrent の下にあるが、pnpm では直接は import できない。lock は手で 1 件足し、`pnpm install --frozen-lockfile --offline` で通した。
- **SD-82: 方針は meta を置くだけだが、文書の組み立てを別ファイルに出した**。テストで実物の文書の CSP を調べるため。`'self'` は opaque origin では何にも当たらないので、script-src にはこのオリジン (`window.location.origin` + `BASE_URL`) を書き下ろす。
- **SD-83: 掃除は描くときでなく読み込んだ直後**に行う (描くたびに直さない)。

### テスト

- SD-5: `markdownSanitizeSchema.test.tsx`。表に picture・source・srcSet が無いこと。チャットの方針 (`isChatImageSrc`)・ファイルの方針 (`isLocalImageSrc`)・方針なしの 3 通りで、`<picture><source srcset>` と `<img srcset>` が `evil.example` を出さないこと。picture の中の `<img>` が普通の img として方針に掛かること (外ならリンクに、ファイルなら解決される)。`react-markdown`・`rehype-raw`・`rehype-sanitize` を読むのが `components/Markdown` だけで、チャット・トレース・.md・ipynb が `GrowiMarkdownPreview` を呼ぶこと。
- SD-79: `hlsManifest.test.ts` に、引用符の無い URI・2 つ目の URI・X-URI の後の URI・SERVER-URI・X-ASSET-LIST・X-ASSET-URI・`//host`・バックスラッシュ・小文字の `uri`・行の途中の `#EXT-X-MEDIA:`・CR や U+2028 の後の tag・`{$var}` を含む 20 通りの手の込んだ行。hls.js の属性の分け方を再現して、出力の URI の名前の属性が全部ローカルであることを見る。必要な tag (VERSION・PROGRAM-DATE-TIME・KEY の IV・MAP の BYTERANGE・EXTINF の数) が変わらないこと。`hlsLoader.test.ts` は hls.js の実物の `XhrLoader` を土台にして、他のオリジンへは XMLHttpRequest を作らず、同じオリジンは渡すこと。
- SD-80: `bookSanitize.test.ts` に、XHTML (head の先頭に XHTML 名前空間の meta・整形式)・head の無い XHTML・HTML・整形式でない XHTML・根が svg の章・本が持ち込んだ CSP や refresh の meta が消えること。
- SD-81: `torrentSummary.test.ts` (単一・複数ファイルの torrent、URL や magnet のテキストでは fetch しないこと)、`torrentPreview.test.tsx` (jsdom。開いただけでは WebTorrent を作らず、ボタンの後に 1 回作り、管理者が止めていれば作らないこと)、`externalServices.test.ts` に torrent の 3 件。
- SD-82: `tsxPreviewDocument.test.ts`。meta が最初の要素で script・style より前にあること。script-src が `'unsafe-inline'` とこのオリジンのランタイムの置き場だけ。connect・画像・媒体・フォント・フォーム・base が閉じていること。コンパイルに失敗した文書は script-src なしでテキストの表示になること。
- SD-83: `excalidrawScene.test.ts`。iframe・embeddable (大文字小文字違いも) が落ちること。files は `data:image/` だけが残り、https・`//`・`/api/...`・`blob:`・`data:text/html`・`javascript:` が落ちること。
- 実ブラウザ (ヘッドレス Chrome + CDP、dev の Vite のフロントに `/api/*` を全部模擬、外部への要求は失敗させて記録、ws は `Network.webSocketCreated` で見る) で確かめた。
  - SD-5: .md のプレビューに `<picture><source srcset=https://offsite.test/…>` と外部の `<img>`・`![]()` を書いても、picture・source・srcset が DOM に無く、外部への要求は 0。
  - SD-79: 引用符の無い KEY の URI・2 つ目の MAP の URI・`X-ASSET-LIST`・外部の断片を書いた .m3u8 を開くと、hls.js は blob のマニフェストと `data:,` を取りに行くだけで、外部への要求は 0。
  - SD-80: foliate の経路 (`sanitizeBookSection` を esbuild で束ね、`sandbox="allow-same-origin allow-scripts"` の blob: の iframe で開く) で、`<link>`・`@import`・`url()`・`@font-face`・`<img>` を書いた章が、XHTML・HTML・整形式でない XHTML のどれでも要求を出さない。対照に、方針なしの同じ内容は、形ごとに 2〜4 件の要求を出した。
  - SD-81: .torrent を開いても WebSocket は作られず (メタデータと接続先のホストは出る)、「ダウンロード開始」の後に `wss://offsite.test/announce` が作られる。
  - SD-82: .tsx のプレートモードが `tsx rendered` を描き (ランタイムは `/libs/tsx-preview/` から読めている)、CSP の meta が付き、枠の中の fetch・WebSocket・画像が CSP に拒まれ、外部への要求は 0。
  - SD-83: 場面に iframe (srcdoc の HTML で外部の画像・CSS)・embeddable (YouTube)・外部の URL の dataURL の画像を書いても、iframe の要素は DOM に出ず、外部への要求は 0 で、canvas は描かれる。
- 段の終わりに CI と同じ検査を通した: フロントの eslint (エラー 0、警告 194 は前からのもの)・vitest 全件 (141 ファイル・1407 件)・`tsc -p tsconfig.app.json --noEmit`、`check-doc-links.py`。バックエンドは触っていない。

### 気づいた別の問題

- **`FS_EXTERNAL_SERVICES` の説明 (async-setup.sh と settings-reference.toml) に `services.torrent` が載っていない**。バックエンドは `services` の鍵を見ないので動きは変わらない (欠けた鍵は「有効」) が、説明の文に足りない。両方とも段 1 の作業で触っているので、この段では触らなかった。
- ファイルのプレビューのマークダウンで、外部の画像は `src` の無い `<img alt>` になった (なぜ `src` が消えるかは調べていない)。要求は出ないので害は無いが、チャットのようなリンクへの置き換えは無く、何が消えたか読む人に伝わらない。
- hls.js の `loadSource` が呼ばれた後の実際の再生 (同じオリジンの鍵・断片での再生) は、ブラウザでは確かめていない。確かめたのは、外部の URI が全部消えたことと、同じオリジンの断片への要求が出ることまで。

### 次のセットアップで確かめること

dev の frontend は Vite なので、上の実画面の確認はすでに今のコードで行った。本番の構成 (Caddy のヘッダ付き) では、次のビルドで効く。

- **SD-82**: 本番ビルドの `/preview-frame.html` (ヘッダの `sandbox allow-scripts allow-popups`) の中で、.tsx のプレートモードが描けること。dev で確かめたのは Vite の配信で、meta の `script-src` に書いたこのオリジンのランタイムが、ヘッダの CSP と重なっても読めることは本番で見る。
- **SD-80**: 手元の実物の MOBI・AZW3・FB2 で、本文・本の CSS・埋め込みの画像・フォントが今までどおり出ること (本が埋め込んだ `blob:` と `data:` は通る。外部の画像や CSS は出なくなる)。
- **SD-79**: 手元の実物の HLS (同じフォルダの断片・鍵を持つもの) が再生できること。暗号化 (`#EXT-X-KEY`) と fMP4 (`#EXT-X-MAP`) の両方。
- **SD-81**: https の本番で .torrent を開き、開いただけでは接続しないこと、「ダウンロード開始」で動くこと。管理者の設定の「外部サービス」に BitTorrent の行が出て、止めると開始が効かないこと。
- **SD-83**: 手元の実物の .excalidraw (画像入り) が今までどおり描けること。
