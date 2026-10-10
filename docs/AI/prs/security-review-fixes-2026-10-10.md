# セキュリティの精査の修正 (2026-10-10〜)

[security-review-2026-10-10.md](../research/open/security-review-2026-10-10.md) の SD-n を直した記録。
方針と進捗は [security-review-fixes-2026-10-10.md](../plan/open/security-review-fixes-2026-10-10.md)。
段ごとに節を足す。

## 段 1: アーカイブと ZIP の重い経路 (2026-10-10)

SD-6・SD-1・SD-3・SD-8・SD-4・SD-2 を直した。high 4 件 (SD-1・SD-2・SD-3・SD-4) を含む。
どれも共有リンクの受け手 (書き込みの共有ならアカウントなし) の要求 1 本か、細工した 1 ファイルで、root のバックエンド (Web・WebDAV・FUSE が 1 プロセス) をメモリか blocking の thread で止められる口だった。
前回の SC-2 の重い読みの門は「同時に何本か」だけを数えていたので、門を作り直し (SD-6)、門の外にあった口 (一覧・ZIP の流し出し・ROM の判定・rich-metadata の抽出) を入れ、開く前の検査を zip (SD-4) と 7z (SD-2) に足した。
決めること 1 (SD-2) は推奨の案のとおり、開く前の検査と、取り出すときの検査の両方を入れた。代案 (別 uid の子プロセスに出す) は取っていない。

| SD | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SD-6 | 77d610f4、c6594fdc | 札を接続元 (IPv6 は /64) と、公開共有を通る要求は共有ごとにも数える (`FS_HEAVY_READ_PER_SOURCE` 既定 2、共有は 1 つ多く、ただし枠の全部は取らせない)。要求の主はタスクローカルで渡し、`resolve_client_address` の層と公開共有のルートの層 (`share_requester_scope`) が入れる。本体を流す thread 用の `Outlet`: 相手が `FS_STREAM_STALL_SECS` (既定 120 秒) 何も受け取らなければ送信を打ち切って札を返し、本体は途中で切れた形 (エラー) で終わる。取り消しの旗 `Cancel` も足した。アーカイブの取り出しの sink を `Outlet` に替え、solid の rar は読み飛ばしの総量 (前の項目の宣言の大きさの合計) に 256 MiB の上限を掛け、読み飛ばしの間も相手が去れば止める。c6594fdc は、持ち分を超えた要求を待たせる直し (下) | `common/heavy_read.rs`、`api/files.rs`、`api/shares.rs`、`api/util.rs`、`async-setup.sh`、`docs/settings-reference.toml` |
| SD-1 | e26a6b65 | 一覧も重い読みの門 (取り出しと同じ枠) を通し、札は spawn_blocking の閉包に移して thread が終わるまで持つ。`CappedReader` と `ArchiveListing` に `Cancel` を持たせ、ハンドラの future が捨てられたら (接続を切ったら) 次の read・次の項目で止まる。`ARCHIVE_LIST_SLOTS` (別の 2 枠) は無くした | `api/files.rs` |
| SD-3 | 7e9886d8 | ZIP の流し出し用の列 (`FS_ZIP_STREAM_SLOTS` 既定 16、接続元は 1/4・共有は 1/2 まで) の札を、バッチのダウンロードと公開共有の 3 つの入口 (`build_zip_download_response` に集まる) で取り、thread の閉包に移す。`ChannelWriter` の `blocking_send` を `Outlet` の期限付きの送信に替えた。heavy_read の外で `blocking_send` を呼ばないことをソース走査のテストで保つ | `api/files.rs`、`api/shares.rs` |
| SD-8 | 80253cf9 | ROM の判定と rich-metadata の再抽出を重い読みの門の札の内側で動かす (札は走査する thread の閉包に移す)。抽出が空だったファイルは、大きさと更新時刻を持つ印の行 (`{"extraction_empty": {"size", "mtime_ms"}}`) を保存し、次の GET はファイルを開かずに 204 を返す。ファイルが変われば抽出し直す。ほかのキーが並んだ行は印として扱わず、クライアントには印のキーを見せない。探る物が何も無い種類 (.txt など) は札も取らず何も保存しない | `api/files.rs`、`api/media_meta.rs`、`common/metadata_extractor.rs` |
| SD-4 | 1f3416d8 | `zip_open::open` が、開く前に中央ディレクトリを zip と同じ位置から歩いて、header・名前・extra・comment の合計が 32 MiB (`MAX_DIRECTORY_BYTES`) を超えるものを断る。宣言の大きさも同じ上限で先に断る。ZIP64 の end record と、先頭に付いた stub のずれにも合わせた | `common/zip_open.rs` |
| SD-2 | 5b3a310b | `common/sevenz_open.rs` を新設し、7z は必ずここで開く。クレートに渡す前に start header と最初の encoded header を自前で解析し、次の header の大きさと encoded header の展開量 (32 MiB)、各 coder のメモリ (LZMA・LZMA2 の辞書、PPMd のモデル。64 MiB) を断る。取り出しは、その項目の block の coder を復号の前に見直し、その block だけを 1 thread で復号する。start header が 0 の (書き終わらなかった) アーカイブは開かない | `common/sevenz_open.rs` (新規)、`common/sevenz_fixtures/` (新規)、`api/files.rs` |

### 方針の表と違うところ

- **SD-3: ZIP の流し出しは、重い読みの 4 枠と別の列にした**。方針は「門に入れる」だった。ZIP は大きなフォルダなら何時間も続くので、4 枠を分け合うと、数本の長いダウンロードでアーカイブのプレビュー・SQLite のプレビューが全員 503 になる。thread の本数を縛るという目的は列を分けても同じで、接続元・共有ごとの上限も同じ仕組みで掛かる。
- **SD-6: 持ち分を超えた要求は、断らずに待たせる** (c6594fdc)。最初は即座に 503 にしたが、写真の共有のページのように同じ接続元から 3 本以上を同時に出す画面が、前は待って通っていたのに失敗する。自分の前の要求が終わるまで、枠は 1 つも持たずに待ち、10 秒で打ち切る。ほかの接続元は待たされない。
- **SD-6: 札を渡すのに、引数ではなくタスクローカルを使った**。公開共有のルートは、所有者の headers を作って認証済みのハンドラを呼ぶので、接続元と共有のトークンはそこで消える。ハンドラの引数を全部変えるより、要求の入口の 2 つの層 (接続元を決める層と、公開共有のルートの層) が主を入れるほうが、呼び手が増えても漏れない。
- **SD-4: 方針の「EOCD の directory size に上限」だけでは足りなかった**。zip 8.6.0 は end record の中央ディレクトリの大きさを見ない (offset 以降の最初の項目の header を探し、宣言の件数だけ順に読む) ので、大きさを 0 と宣言すれば避けられる。そのため、宣言の大きさの上限に加えて、zip と同じ位置から項目を歩いて実際の合計を見る。歩くのは header と seek だけで、メモリは使わない。
- **SD-2: 7z は `ArchiveReader` でなく `Archive::read` と `BlockDecoder` で開く**。`ArchiveReader::for_each_entries` は全部の block の復号器を作り、スレッド数を `available_parallelism` にする (LZMA2 は多 thread の復号器になる) うえ、読まなかった項目を読み捨てないので、solid の block の 2 つ目以降の項目は CRC で失敗した (実物の 7z で確かめた)。目当ての項目の block だけを 1 thread で復号し、前の項目は復号して捨てる (上限 256 MiB。rar の読み飛ばしと同じ定数)。これで「開いた後も、取り出す項目の folder の辞書を見る」は、その block だけで足りる。
- **SD-2: LZMA の辞書は、デコーダが出すデータの大きさまでしか数えない**。lzma-rust2 は辞書を `min(宣言, 展開量)` で確保する。7-Zip は小さなデータに大きな辞書を宣言した archive も作るので、宣言だけで断ると正しい archive を断る。LZMA2 はデコーダが宣言どおりに確保するので、宣言をそのまま数える。上限は 64 MiB (7-Zip の最高圧縮の辞書の大きさ)。これを超える辞書の archive は、プレビューできない。
- **SD-8: 「抽出済み・空」の印は、スキーマを変えず、既存の JSON の行に置いた**。印の行は `extraction_empty` だけのオブジェクトで、保存した時の大きさ・更新時刻と合うあいだだけ有効にした (行を消す処理が無いので、ファイルが変わったときに古い印が残らないように)。後から文字起こしなどが同じ行に書かれたときは、印のキーが並ぶだけの行になるので、印としては扱わない。

### テスト

- SD-6: `common/heavy_read.rs` の 14 件。1 つの接続元が枠の全部を取れず、待たされるあいだ枠を持たないので別の接続元はすぐ入れること、持ち分を超えた待ちは 10 秒で断られること、IPv6 は /64 で 1 つの要求者になること、公開共有のルートの層が共有を要求者に足すこと、読まない相手に対して送信が期限で終わり本体がエラーで終わること、遅くても読み続ける相手は切れないこと。`api/files.rs` の `archive_extract_tests` に、読まない相手が thread を握り続けないこと。rar の solid の読み飛ばしの上限は、rar を作る道具が無く、テストしていない。
- SD-1: `a_cancelled_listing_stops_reading`・`a_dropped_request_stops_the_listing_thread` (ハンドラの future を捨てると、終わりの無い流れを読んでいる thread が止まる)。
- SD-3: `zip_stream_tests` の 4 件。読まない相手で書きが `TimedOut` で終わり本体がエラーで終わること、相手が去れば `BrokenPipe`、実物の ZIP が流れ出て札が戻ること、`blocking_send` が `heavy_read` の外に無いこと。
- SD-8: `rich_metadata_extraction_tests` の 4 件 (Gerber でない zip は 1 回だけ抽出し、2 回目はファイルを消しても 204 のこと、古い印は抽出し直すこと、探る物の無いファイルは何も保存しないこと、印の行を他のキーと区別すること)、`the_endpoint_reads_the_zip_inside_a_heavy_read_slot` (ROM)。
- SD-4: `zip_open` の 6 件。名前が 60 KB の項目だけの中央ディレクトリ、宣言を 0 にした同じもの (zip 本体はそれを開けることも確かめた)、宣言が上限を超えるもの、70,000 件の ZIP64 (stub の後ろ) が開くこと、同じ ZIP64 で名前が長いものと宣言を 0 にしたものが断られること。
- SD-2: `sevenz_open` の 10 件と、`api/files.rs` の `sevenz_reader_tests` の 4 件。実物の 7-Zip の archive (sevenz-rust2 のテスト資源。Apache-2.0、NOTICE 付き) の、plain header と encoded header (LZMA) を開く・一覧・solid の 2 つ目の項目の取り出し。手で作ったヘッダで、4 GiB の辞書と 1 TB の展開量・LZMA2 の 4 GiB・PPMd の 4 GiB・上限を超える展開量・大きなヘッダ・start header が 0 のものが断られること、辞書が大きくてもデータが小さければ断らないこと、plain header に隠した 4 GiB の辞書の block を復号の前に断ること。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (1088 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`、設定の雛形 (`./async-setup.sh settings --toml`) が `docs/settings-reference.toml` と一致すること。

### 気づいた別の問題

- **アップロード・WebDAV・サムネイルの worker から呼ぶ `extract_inode_rich_metadata` は、門を通らない**。SD-8 が直したのは GET の経路 (公開共有から届く口)。アップロードの要求の中や worker は、ZIP の走査をそのまま回す。SD-4 の中央ディレクトリの上限で 1 回の量は抑えたが、本数は縛っていない。
- **「抽出済み・空」の印は、ffprobe が期限 (20 秒) で殺された場合も残る**。ホストが忙しいときの一時的な失敗が、ファイルが変わるまで「空」になる。再試行の間隔を持たせるなら、印に時刻を足す。
- **アルバムの共有の ZIP は、札を取る前に `share_children` を同期に回す** (SD-14 の範囲)。札は `build_zip_download_response` で取るので、収集の重さは今の直しでは縛られない。
- **rar の solid の読み飛ばしは、宣言の大きさの合計で縛った**。unrar の C ライブラリの中は割り込めないので、1 項目の読み飛ばしの途中では止まらず、宣言より実際が大きい細工にも効かない。`unrar` を別 uid の子プロセスにする (決めること 1 の代案、remaining.md 39) までは、この程度。
- **dev には 7z の道具が無く**、`lists_and_reads_a_real_archive` は飛ばされる。代わりに実物の archive 2 つを資源にして、同じ経路を通した。

### 次のセットアップで確かめること

dev のサービスは再起動していない。新しい設定は既定値で動くので、セットアップを流すまでは backend.env に出ないだけである。

- **SD-6**: backend.env に `FS_HEAVY_READ_PER_SOURCE`・`FS_ZIP_STREAM_SLOTS`・`FS_STREAM_STALL_SECS` が出ること。同じ公開共有のアーカイブの取り出しを、読まない接続で 3 本開いたとき、3 本目が待たされて 10 秒で 503 になり、別の端末からのプレビューは通ること。
- **SD-3**: 公開のフォルダの共有の ZIP を、読まない接続で並べたとき、120 秒で切れて thread が戻ること (`ss` で接続が消え、他のダウンロードが通る)。通常のダウンロードと、遅い回線のダウンロードが切れないこと。
- **SD-1**: アーカイブの一覧を要求してすぐ切ることを繰り返しても、バックエンドの CPU が積み上がらないこと。
- **SD-4**: 数万件の項目を持つ実際の ZIP (docx・xlsx・node_modules を固めたものなど) と、先頭に stub の付いた ZIP が、今までどおり開くこと。
- **SD-2**: 実際の 7z (LZMA2・solid・BCJ) の一覧と取り出しが通ること、特に solid の archive の 2 つ目以降の項目。辞書が 64 MiB を超える 7z (`7z a -md=128m`) は、断られる旨のメッセージが出ること。
- **SD-8**: 壊れた音声ファイルを共有に置き、rich-metadata を 2 回取ったとき、2 回目は ffprobe が起きないこと (`ps`)。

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

## 段 3: 共有と公開ページ (2026-10-10)

SD-13・SD-14・SD-12・SD-74・SD-53・SD-30・SD-77・SD-52 を直した。バックエンドだけで閉じる。
共有リンクの受け手 (多くはアカウントなし) と、共有を作る一般の利用者が、非同期の作業スレッド・唯一の書き込みの接続・DB を長く握れる口を絞り、取り消し (共有の削除・パスワードの変更) が効かない流れを無くした。
共通部品 6 (公開共有の SSE のくくり) は SD-74 で `end_stream_with_share` として作った。段 1 の門 (SD-6) は SD-14 の album の走査に使い回した。
Argon2 は、作業スレッドから外すかわりに、同時数の上限 (`common/util.rs` の `argon2_slots`、コア数を 2〜8 に挟む) を持たせた。

| SD | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SD-13 | 7228960b | 送信元の鍵は IPv6 を /64 にまとめる (`heavy_read::source_key` を共用)。リンク全体の 200 回の締め出しをやめ、リンクの失敗が 20 回を超えたら確認が誰からのものでも 1 秒ずつ間を置いて順に行う (待ちは 15 秒まで、それより長い列だけ 429)。前に正しいパスワードを出した送信元 (1 時間、4096 件まで) と、解錠済みの Cookie は、この待ちにも数にも入らない。送信元ごとの 10 回/5 分は残る。確認と失敗の記録は `check_link_password` 1 か所にまとめ、共有とページの両方が使う。Argon2 の照合は blocking へ | `common/util.rs`、`api/util.rs`、`api/shares.rs`、`api/pages.rs`、`common/heavy_read.rs` |
| SD-30 | 5e6cd24a | 再利用の判定は、作成者・期限・書き込み可否・パスワードの有無を先に比べ、残りだけを Argon2 で 1 本の blocking 処理にまとめて照合する (新しいハッシュは再利用が無いと決まってから作る)。1 項目に 100 件・1 利用者に 5000 件の上限 (`MAX_OWN_SHARES_PER_TARGET`・`MAX_SHARES_PER_USER`)。利用者ごとの数は `count_shares_created_by` (SQL の COUNT) | `api/shares.rs`、`common/metadata.rs`、`stores/metadata_store_sqlite.rs`、`storage/routing_metadata_store.rs`、`common/util.rs` |
| SD-77 | 5e6cd24a | ロックを `lock_album_sharing(album_id)` のアルバムごとにした (使われていないアルバムの項目は引くたびに掃除する)。アルバムの全写真の書き込みの判定とハッシュ・再利用の照合はロックの外で済ませ、ロックの中は「判定の後に増えた写真だけの再確認」と挿入だけ。写真の追加 (`add_album_items`) も同じアルバムのロック | `api/photos/albums.rs`、`api/shares.rs` |
| SD-14 | 1a73065e | アルバムの共有の一覧・名前・合計の大きさを、持ち主の索引と可視性を SQL に入れた 1 本の問い合わせにした (`album_share_rows`・`album_share_total_size`。`asset_gate` にアルバムを範囲として渡す)。名前の一意化は取り出した行をメモリで行う。`?uuid=` の所属は `album_has_asset` の 1 件の照会。フォルダ一覧・アルバムの ZIP の収集・選択のダウンロードの解決は blocking の thread で行い、アルバムは重い読みの門 (`scan_share`) を通す。アルバムの ZIP の収集は、札を取る前に async の上で走っていた (段 1 の「気づいた別の問題」)。選択のダウンロードは、アルバムの一覧を 1 回だけ読む | `api/shares.rs`、`stores/photo_store/albums.rs`、`stores/photo_store/assets.rs`、`stores/photo_store/mod.rs` |
| SD-14 (別件) | 1a73065e | 索引の拡張子の規則の SQL (`append_user_index_filter`) を直した。規則の副問い合わせの中で、列名 `extension` が規則自身の列に束縛され (`er.extension = LOWER(er.extension)`)、利用者の最初の拡張子の規則が全写真の可否を決めていた。`photo_asset_view.` を付けた | `stores/photo_store/settings.rs` |
| SD-12 | b84b78c7 | 共有からのフォルダの作成を `share_upload_usage` の件数に 1 件として数え (作れなければ返す)、`DiskFloor` を掛ける。フォルダの作成 (Web・アップロードの途中のフォルダ・MKCOL) は、絶対パスが 4096 バイトを超えるものを 400 で断る (`common::names::MAX_PATH_BYTES`、`api::util::ensure_new_folder_fits`) | `api/shares.rs`、`api/files.rs`、`api/upload.rs`、`api/webdav.rs`、`api/util.rs`、`common/names.rs` |
| SD-74 | 3a9c1512 | 公開の写真共有の SSE を、共有の状態 (共有が有る・期限・共有と写真機能が有効・Cookie がパスワードに合う・写真モード・アルバムか共有したフォルダが作成者に有る) を 30 秒ごとと共有の削除の合図で引き直す流れで包み、通らなければ終える (`end_stream_with_share`、共通部品 6)。アルバムの枝は、開いた時の写しでなく、いまアルバムにあって作成者に見える写真の合図だけを流す (削除だけは開いた時の写しで、画面に残る写真を消せるように)。同時の購読は共有ごとに 64・送信元ごとに 8 | `api/shares.rs` |
| SD-53 | b96e0eed | `refuse_cross_site_share_change` は、Cookie の有無を見ずに、GET・HEAD・OPTIONS 以外の全部に `request_is_from_this_site` を求める。パスから Cookie 名を作る `carries_share_cookie` は無くした | `api/shares.rs` |
| SD-52 | 60bc7dca | link-status は、呼び手が作った共有・ページ (管理者は全部) と、呼び手が実際に読める (ACL か持ち主で見える。見えるだけの通り道の折りたたみを除く) 項目の物だけを数える | `api/files.rs` |

### 方針の表と違うところ

- **SD-13: 「失敗ごとに待たせる」は、失敗の数に比例する待ちでなく、リンクごとの順番待ちにした**。失敗のたびに伸ばす待ちは、並列の接続ごとに同じだけ待つので、推測の速さを縛れない (待ちの間に何本でも開ける)。リンクの失敗が 20 を超えたら、リンクごとの「次に確認できる時刻」を 1 秒ずつ進め、誰の確認もそこまで待つ。これでリンクの推測は全送信元の合計で毎秒 1 回に収まる。待てる長さは 15 秒で、それを超える列が溜まったとき (見知らぬ人が 15 本の待ちを保ち続けたとき) に限り、新しい閲覧者が 429 になる。前は 20 個の送信元から 10 回ずつ外すだけで足りたので、手間は大きく上がったが、ゼロではない。正しいパスワードを出した送信元と解錠済みの Cookie は、この列に入らない。
- **SD-13: Argon2 の同時数に上限を足した**。確認を `spawn_blocking` に出すと、非同期の作業スレッドの数に縛られていた同時数が外れる (数百本が 19 MiB ずつ持つ)。`argon2_slots` で、確認・ハッシュ・再利用の照合のすべてを同じ上限に通す。
- **SD-30: 上限は設定表でなく定数にした**。1 項目あたり 100・利用者あたり 5000。UI で変える値でなく、安全の上限なので、設定表の 9 ファイルの鎖には載せなかった。
- **SD-77: ロックの中で再確認するのは書き込みの判定だけで、再利用の照合はしない**。照合は Argon2 でロックの外に出したので、同じ設定の共有を同時に 2 本作ると、パスワード付きの場合は 2 行できることがある (害は無く、利用者が片方を消せる)。パスワードなしの再利用はロックの外の判定のまま。
- **SD-14: `?path=` の名前の解決は、名前を SQL で引く形にせず、アルバムの一覧を 1 本の問い合わせで取ってメモリで探す**。名前の一意化 (`a.jpg` と `a (12).jpg`) が、前の写真の名前に依るので、名前だけでは SQL で引けない。1 回の呼び出しが 1 本の問い合わせ + メモリの走査になり、前の「写真 1 枚ごとの数本の問い合わせ」より桁が下がる。
- **SD-14: 別のバックエンドの写真の大きさ**は SQL では 0 になる (inode がこの DB に無い) ので、`visible_foreign` の写真は inode から足す。複数バックエンドの構成は、テストでは確かめていない (テストの状態は 1 つのバックエンドだけ)。
- **SD-14: 方針に無い「SD-14 (別件)」を足した**。1 本の SQL にしたとき、テスト (旧い写真 1 枚ごとの判定と突き合わせる) が拡張子の規則の SQL の誤りを見つけた。直さないと、拡張子の規則を 1 つでも持つ利用者のアルバムの共有が空になる。同じ SQL は写真の一覧・集計・顔の絞りにも使われているので、規則を持つ利用者の一覧がこれまで誤っていた可能性が高い (実機では確かめていない)。
- **SD-12: 「深さかパスの長さ」はパスの長さ (4096 バイト、Linux の PATH_MAX) にした**。名前 255 バイトで深さ 15 ほどに収まり、`inode_paths` の 1 行の長さ・改名の書き直しの量が深さの 2 乗で増えるのを止める。深さそのものの上限は足していない。
- **SD-53: 方針の「Cookie 名を作るなら、ハンドラと同じく復号したトークンから」は取らず、Cookie の判定そのものを外した**。Cookie の有無で分けると、Cookie 名を作る側とハンドラで同じ復号を保つ必要が残る。全部の変更を同じ規則にするほうが、層が単純になる。副作用として、Origin が別のページから Cookie なしで書き込みの共有に POST する要求も 403 になる (前は共有の自前の検査に任せていた)。Origin を持たない要求 (スクリプト・アプリの自前のクライアント) は今までどおり通る。既存のテストの「Cookie なしなら 401」は 403 に改めた。
- **SD-74: 「共有の削除の合図」は共有を消す入口 2 か所 (共有の削除・アルバムの共有の掃除) から出す**。パスワードの変更・期限・写真モードの無効化・作成者の可視性の喪失は合図が無く、30 秒ごとの引き直しで終わる。

### テスト

- SD-13: `common/util.rs` の 5 件 (無料の失敗の範囲・順番待ち・列が長すぎるときだけ断る・信頼した送信元・信頼の表の上限)、`api/util.rs` の `link_password_tests` 3 件 (IPv6 の /64・外し続けられたリンクに新しい閲覧者が入れること・送信元ごとの上限)。
- SD-30: `share_reuse_tests` の 4 件 (同じ設定が同じ共有に戻る・期限違いの 50 件に Argon2 を 1 回も通さないこと (1 回の照合より速い)・1 項目の上限・1 利用者の上限)。
- SD-77: `the_sharing_lock_is_per_album` (別のアルバムの共有が待たされない)・`only_photos_not_yet_checked_are_checked_again`。既存の `sharing_and_adding_wait_for_each_other` は新しいロックで通る。
- SD-14: `album_share_listing_tests` の 4 件。旧い「写真 1 枚ずつ」の一覧を再現して、1 本の SQL の一覧・名前・合計の大きさが同じこと (見えない写真・索引の拡張子の規則で外れる写真・並びを含む)、名前が写真に解決され見えない写真は解決されないこと、`?uuid=` の所属が一覧と同じ答えになること、走査が blocking の thread で動き門の札が返ること。
- SD-12: `a_share_counts_its_folders_and_stops_at_its_limit` (件数に数える・作れなかった分を返す・上限で 507)・`folders_nest_only_as_deep_as_the_path_limit_allows` (255 バイトの名前の入れ子が 15 段前後で 400)・`names` の 1 件。
- SD-74: `public_stream_tests` の 9 件。共有の削除 (合図)・期限・パスワードの変更・写真モードの無効化・作成者が見えなくなる・アルバムの削除で流れが終わること、続く共有の流れは開いたままのこと、アルバムの枝がいまのアルバムと作成者の可視性に従うこと、本数の上限と返却。
- SD-53: `an_escaped_token_does_not_get_around_the_same_site_rule` と、既存の `a_change_with_the_share_cookie_comes_from_this_site` の改め。
- SD-52: `link_status_tests` (読めない祖先の共有・ページを知らせない、読める祖先なら知らせる、自分が作った物は知らせる)。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (1120 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`。設定・async-setup.sh は触っていない。全件の実行で、`workers::media_jobs::tests::lent_slots_come_back`・`common::convert_broker` の 2 件が一度ずつ落ちたが、単独と再実行では通った (この段の変更とは無関係の、負荷で揺れるテスト)。

### 気づいた別の問題

- **フォルダの共有の一覧 (`get_public_share_content`) は、blocking には出したが門を通していない**。フォルダの子の数だけ `get_inode` を引く走査が残る。アルバムだけ門を通したのは SD-14 の範囲に合わせたため。大きなフォルダの共有の一覧が同じ型で重い。
- **共有の選択のダウンロード (`post_public_share_download_selection`) の `uuids`・`paths` の本数に上限が無い**。1 MiB の JSON に数万件入る。アルバムの一覧は 1 回に直したが、フォルダの共有は選択ごとに親をたどる。
- **フォルダのコピー (`files.rs` のディレクトリのコピー)・改名 (部分木の `inode_paths` の書き直し)・FUSE の mkdir は、パスの長さの上限を通らない**。SD-12 は共有から届く作成の 3 経路 (Web・アップロードの途中のフォルダ・MKCOL)。改名で上の段の名前を長くすると、子孫の行は 4096 バイトを超え得る。FUSE は SD-51 の範囲。
- **送信元の鍵が `unknown` (接続元が分からない要求) のとき、全員が 1 つの送信元になる**。SSE の本数 (8) と SD-13 の送信元ごとの数が、そこでは全員で共有される。プロキシの設定が正しければ起きない。
- **アルバムの共有は、`load_public_share` のたびに `asset_gate` (別のバックエンドの写真を探す問い合わせ) を作る**。1 バックエンドでは空の結果だが、要求ごとに 1 本の問い合わせが増える。SD-29 (写真の段) の「asset_gate を作り直す」と同じ根。
- **信頼した送信元 (SD-13) とパスワードの確認の待ち列はメモリだけ**で、再起動で消える。

### 次のセットアップで確かめること

dev のバックエンドは再起動していない。async-setup.sh・設定表は触っていないので、セットアップ側の確認は無い。次に dev のバックエンドを入れ替えたとき (または本番へ上げるとき) に確かめること。

- **SD-13**: パスワード付きの共有 (リンク) に、別々の送信元から 20 回外したあと、別の端末が正しいパスワードで入れること (1 秒ごとの順番待ちで、数秒の遅れ)。
- **SD-74**: 公開の写真共有の SSE (`curl -N .../photos/events`) を開いたまま共有を削除すると、すぐ接続が閉じること。同じ送信元から 9 本目が 429 になること。
- **SD-14**: 写真の多いアルバム (数千枚) の共有の `info` と一覧の応答時間が、前より下がること。アルバムの共有のダウンロード (ZIP) が今までどおり落ちること。
- **SD-14 (別件)**: 管理画面の写真の索引の設定に拡張子の規則を足した利用者で、写真の一覧・アルバムの共有の枚数が規則どおり (指定した拡張子だけ外れて、ほかは出る) になること。
- **SD-12**: 書き込みの共有からフォルダを作ると、共有の件数 (`share_upload_usage`) が 1 増えること。
- **SD-53**: 本番の Caddy 経由で、共有のページからのアップロード・フォルダの作成・削除・名前の変更が今までどおり通ること (Origin は同じオリジンのはず)。ブラウザ以外のクライアントで共有に書き込んでいる人がいれば、`Origin` を付けていないか。

## 段 4: ファイル API・アップロード・共同編集 (2026-10-10)

SD-9・SD-10・SD-7・SD-11・SD-50・SD-51 を直した。バックエンドだけで閉じる。
どれも、一般の利用者 (SD-50 は書き込みの共有の受け手) が、本文を送る時間や更新の中身を自分で決められる口である。
受けたものを検査する前にメモリへ積む (SD-9)、送っている間に決まりが変わるのを見直さない (SD-10・SD-50)、
共同編集が数える大きさが見える文字だけ (SD-7)、セッションの数が無制限 (SD-11)、名前の検査が口によって抜ける (SD-51) の 5 つの型に分かれる。
段 1・3 の「気づいた別の問題」のうち、この段の口に当たる 2 件 (アップロードの rich-metadata の抽出、選択ダウンロードの本数) も一緒に直した。

| SD | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SD-9 | 30f956d4 | `PUT files/:uuid` の JSON の形は、本文の上限を `collab_save_body_limit` (共同編集の 4 倍、既定 32 MiB) にして一時ファイルへ受け、`serde_json::from_reader` でファイルから直に解析する (本文を 2 回持たない)。同時の解析は 4 本。生のバイト列の形は 1 GiB のまま。`upload_chunk` は `Bytes` 引数をやめ、セッションの持ち主と宣言の大きさを確かめてから、本文を `<index>.part` へ流し、揃ってから `<index>` に改名する (途中で切れても短いチャンクが残らない) | `api/files.rs`、`api/upload.rs`、`api/mod.rs`、`api/editor_collab.rs` (`collab_save_body_limit` を `pub(crate)` に) |
| SD-10 | 66f3c634 | `commit_upload_target` は、名前が計画した inode のままでも、親の書き込み権 (`load_writable_parent`) と削除の認可 (中身ごと) を取り直す。断るときは仮置きの取り込みを消す。取り込みの前にも、親の書き込み権を読み直す (単発・チャンク・書き込みの共有)。`UploadTarget::Replace` の `existing` は使い道が無くなったので外した | `api/upload.rs`、`api/shares.rs` |
| SD-50 | 36afe902 | `DiskFloor` の再検査の間隔 (64 MiB) を、プロセス全体の原子的な数で数える。下限を割ったのを見つけたら数を戻さず、以後の書き込みごとに見て断る。書き込みの共有は `ShareReservation` (新設) で、ファイルを先に取り、本文を書く間は 16 MiB ずつ予約し、書き終えたら使わなかった分を返す。失敗・接続切れ・取り込みの失敗は `Drop` で返す | `api/upload.rs`、`api/shares.rs`、`stores/share_uploads.rs` |
| SD-7 | ccba9c28 | 更新を当てた後、(1) 'monaco' 以外の root 型があれば断り、(2) 符号化した全体の状態を本文の 4 倍までにする (`check_document_size`。測るのは、当てた更新の大きさの合計の見積もりが上限を超えたときだけ)。断ったセッションはそれ以上の編集を受けない。中継は `txn.encode_update_v1()` の差分だけ。当てても変わらない更新 (再送) は流さない。緩衝は 512 から 128 に。1 通の送信は 20 秒で打ち切り、読まない相手の接続を切る | `api/editor_collab.rs` |
| SD-11 | ccba9c28 | セッションは全体で 256・開いた利用者ごとに 32、本文の大きさの合計は全体で `collab_max_bytes` の 32 倍・利用者ごとに 8 倍まで。超えたら、誰も入っておらず未保存の編集も無いセッションを (利用者の上限なら本人のものを) 手放し、無ければ断る。誰も入らなかったセッションは 120 秒でなく 15 秒で消す | `api/editor_collab.rs` |
| SD-51 | 8a157ab8 | FUSE の `create`・`mknod`・`mkdir`・`symlink`・`link` と `rename` の新しい名前を `validate_component_name` に通し、外れれば EINVAL。`mkdir` は Web と同じパス長の上限 (ENAMETOOLONG)。ZIP の項目名は、各成分の `\` と制御文字を `_` にし、同じ名前になるものには ` (2)` を付ける | `vfs/def.rs`、`vfs/file.rs`、`vfs/dir.rs`、`vfs/link.rs`、`api/files.rs` |
| 段 1 の別件 | 44334492 | アップロード (単発・チャンク・書き込みの共有・WebDAV の PUT) の rich-metadata の抽出を、重い読みの門の札を取って行う (`extract_inode_rich_metadata_metered`)。抽出する物が無いファイルは札を取らない。札が取れなくてもアップロードは失敗にせず、抽出なしで入れる | `common/metadata_extractor.rs`、`api/upload.rs`、`api/shares.rs`、`api/webdav.rs` |
| 段 3 の別件 | 2b18aba0 | ZIP の選択ダウンロード (認証済みの `download_batch` と公開共有の選択) の項目数を 10,000 までにし、超えれば 413 | `api/files.rs`、`api/shares.rs` |

### 方針の表と違うところ

- **SD-9: JSON の上限は「8 MiB 程度」でなく 32 MiB**。共同編集の保存の本文の上限 (`collab_save_body_limit`、共同編集の最大の 4 倍) をそのまま使った。8 MiB の本文でも、改行や引用符を逃がせば JSON は 2 倍近くに膨らむので、本文の上限と同じ値では、エディタが開ける大きさのファイルが保存できなくなる。
- **SD-9: 同時の解析を 4 本に絞った**。方針に無い。上限を絞っても、並列の本数に上限が無ければ 32 MiB × 本数をメモリに持てる。解析の間だけ持つ String に対して、待たせる形にした。
- **SD-9: チャンクの上限は、設定 (`FS_UPLOAD_MAX_CHUNK_BYTES`) と 64 MiB の小さい方のまま**。流して書くのでメモリは理由でなくなったが、上限を黙って上げないため。
- **SD-10: 「同じ inode でも見直す」は、断ったときに仮置きの取り込みを消す**ところまで足した。見直しだけだと、断った後に `.upload-<uuid>` の名前の取り込みが、書き込み権を失った人の入れたフォルダに残る。
- **SD-50: 方針の「空きから引いて判定する」は、再検査の間隔を全体で数える形にした**。`statvfs` は書き終えた分を既に空きから引いているので、残る穴は「各要求が自分の 64 MiB まで見ない」ことだけ。全体の数を 64 MiB で割る形にすれば、同時の要求の数に比例する下回りは無くなる。見つけた後に数を戻さないのは、順番に断るだけだと、下回りが要求の数 × 64 MiB に戻るため。
- **SD-50: 書き込みの共有は 16 MiB の塊で予約する**。1 回ごとに予約すると、書き込みの接続 (SQLite の書き手 1 本) を 64 KiB ごとに取る。塊を取りきれないときは、足りない分だけを試す。
- **SD-7: 方針の「中継は当てて変わった差分だけ」の「差分」は `TransactionMut::encode_update_v1`**。状態ベクトルからの差分 (`encode_state_as_update_v1`) は削除の集合を毎回全部含むので、編集のたびに文書の全部の削除が全員へ流れる。
- **SD-7: 'monaco' 以外の root 型は「当てる前に断る」でなく「当てた後に見つけて、セッションを閉じる」**。yrs の `Update` は項目の親の名前を外から見られず、当てた後の取り消しも無い。見つけたセッションは `oversized` の扱い (以後の編集を受けず、接続は 4400 で閉じる) にした。同じファイルを開いた人の編集も止まるが、細工をしたのは書き込みを持つ人なので、そのファイルの共同編集が止まる範囲で済む。
- **SD-7: 緩衝を 512 から 128 にした**。方針に無い。1 通が最大 16 MiB なので、読まない受信者が持てる最大がそのまま 4 分の 1 になる。遅れた受信者はスナップショットで戻るので、通常の使い方には影響しない。
- **SD-7: 「読まない受信者は lag を待たずに切る」は、送信 1 回に 20 秒の期限**にした。受信者が詰まるのは、その接続のループが `send` で止まっている間なので、そこに期限を付ければ、詰まりは 20 秒で終わる。lag の検知で切る案は、詰まった接続のループが `recv` に戻らないので効かない。
- **SD-11: 本数と大きさの上限は、設定表でなく定数**にした (SD-30 と同じ理由)。大きさは `FS_EDITOR_COLLAB_MAX_BYTES` の倍数で持つので、設定を上げた構成でも、ファイルが 1 つは開ける。
- **SD-11: 上限を超えたときの断り方**。`open_session` が `Err` を返し、クライアントは 4400 でセッションなしの編集に戻る (今までの「大きすぎる」と同じ道)。
- **SD-51: 長すぎる名前は EINVAL (方針どおり)**。FUSE のカーネルは 1024 バイトまで通すので、255 バイトを超える名前はここで初めて断られる。

### テスト

- SD-9: `a_json_save_is_held_to_the_editors_size` (JSON は宣言も本文の途中も上限で 413 になり、断られた保存はファイルを変えないこと。上限ちょうどは通ること。生の形は同じ大きさでも通ること)。`a_chunk_is_refused_before_its_body_is_read_and_streamed_to_the_session` (別の利用者・無いセッション・宣言が上限を超えるもの・番号が上限を超えるものは、本文を読まずに断ること。持ち主のチャンクは `.part` を残さず入ること。上限を超える本文は 413)。
- SD-10: `an_overwrite_is_authorized_again_once_the_body_is_in` (計画の後に他人が入れた見えないファイルがあるフォルダは消されず、仮置きの取り込みも消えること。親の書き込み権を失った後は、古いファイルが残り、仮置きも消えること)。既存の `an_overwrite_removes_the_old_file_only_once_the_new_one_is_in` は通る。
- SD-50: `uploads_in_parallel_are_counted_together` (4 本が 16 MiB ずつ書くと 4 本目が再検査を起こして断られ、以後はどの要求も次の書き込みで断られること。下限に戻れば数が戻ること)。`an_upload_holds_its_share_while_it_is_written_and_gives_it_back_when_it_fails` (2 本目が 1 本目の取った分を見て断られること、書き終えた分の余りが戻ること、`Drop` でファイルも戻ること)。
- SD-7: `an_update_that_makes_another_root_type_is_refused` (Text・Map の別名の root、以後の編集と保存の合流も断ること。普通の編集は通ること)、`the_whole_state_is_held_to_its_size_not_only_the_visible_text` (見える文字は 5 のまま、書式の属性だけで全体が上限を超えて断られること)、`only_what_an_update_changed_is_sent_on` (再送は流れず、流れた差分を当てた相手が同じ文書になり、削除だけの更新は流れること)。送信の期限 (`send_bounded`) は、WebSocket を張るテストの道具が無く、確かめていない。
- SD-11: `sessions_are_held_to_a_count_for_each_opener_and_in_all` (利用者ごと・全体の数、使われているもの・未保存のものは手放されないこと、別の利用者は数えられないこと、大きさの合計)、`a_session_made_by_an_upgrade_alone_is_let_go_soon` (誰も入らなかったセッションは短い猶予で消え、入ったものは残ること)。
- SD-51: `a_new_name_is_held_to_the_trees_rule`、`every_entry_that_names_something_asks_first` (FUSE の応答 (`fuser` の reply) はテストで作れないので、6 つの口の本体に検査があることをソースで見る)、`mkdir_asks_the_path_limit`。`entry_names_carry_no_backslash_or_control_character`・`a_zip_of_odd_names_has_plain_entries` (実物の ZIP の項目名)。
- 段 1 の別件: `uploads_extract_through_the_heavy_read_gate` (4 つの口が門を通る形を使い、素の抽出を呼ばないこと。ソースを見る)、`a_file_with_nothing_to_extract_takes_no_slot`。
- 段 3 の別件: `a_selection_past_the_cap_is_refused`。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (1138 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`bash -n async-setup.sh`・`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`。設定・async-setup.sh・フロントは触っていない。全件の実行で `common::convert_broker::tests::ffmpeg_and_ffprobe_run_through_the_broker` が一度落ちたが、単独と再実行では通った (段 3 と同じ、負荷で揺れるテスト)。

### 気づいた別の問題

- **共同編集の接続の本数に上限が無い**。SD-11 はセッションの数と大きさを絞ったが、1 つのセッションに繋げる接続の数 (と、その受信の予算 10 秒 400 通・約 32 MiB は接続ごと) は絞っていない。1 つのセッションを複数の接続から叩けば、受信の予算は接続の数だけ増える。
- **SD-7 の緩衝の持ち分は、事実上「更新の大きさ × 128」が上限**。1 つの更新が最大 16 MiB で、文書の全体の上限 (32 MiB) の中で挿入と削除を繰り返せば、1 つのセッションの緩衝は 2 GiB まで取れる。送信の期限 (20 秒) と受信の予算で、現実には届きにくいが、バイト数での上限は持っていない。
- **書き込みの共有の予約は、プロセスが落ちたときに戻らない**。`ShareReservation` は `Drop` で返すので、接続が切れても戻るが、アップロードの途中でバックエンドが再起動すると、取った分が `share_upload_usage` に残る。共有の上限 (10 GiB) に対して、再起動のたびに最大 (同時のアップロード数 × 1 GiB) が失われうる。
- **フォルダのコピー・改名 (部分木の `inode_paths` の書き直し) とフォルダの改名の FUSE の `rename` は、パス長の上限を通らない** (段 3 の記録と同じ。FUSE の `mkdir` だけ SD-51 で入れた)。
- **FUSE の `mknod` と `symlink`・`link` の検査は、実機で確かめていない**。普通のアプリの操作は `create`・`mkdir`・`rename` で、この 3 つは SMB やアプリからほとんど来ない。テストはソースを見るだけ。
- **アップロード・WebDAV の取り込みの前の `extract_inode_rich_metadata_metered` は、要求の主 (接続元) が分からないと全員が 1 つの主**になる。`resolve_client_address` の層が入れるので、正しいプロキシの構成では起きない。
- **サムネイル・画像の高解像度化のワーカーの抽出 (`thumbnail_worker`・`image_upscale_worker`) は、門を通していない**。要求ではなくワーカーが直列に回すので、段 1 の「要求の数」の問題ではないが、1 つのワーカーが数時間 ZIP を走査し続けることはありうる。

### 次のセットアップで確かめること

dev のバックエンドは再起動していない。async-setup.sh・設定表は触っていないので、セットアップ側の確認は無い。次に dev のバックエンドを入れ替えたとき (または本番へ上げるとき) に確かめること。

- **SD-9**: テキストエディタ (共同編集が使えない大きさ・形式のファイルを含む) で保存できること。8 MiB に近い本文の JSON の保存が通ること。Web のアップロードで、大きなファイル (数百 MB) のチャンク転送が今までどおり完走すること (`<index>.part` が残らないこと。`ls $RAG_DATA_DIR/tmp/uploads/<id>`)。モバイルの写真同期のアップロードが通ること。
- **SD-10**: 上書きのアップロード (Web の「上書き」) が今までどおり通ること。書き込みの共有からの上書きも。
- **SD-50**: 書き込みの共有に大きなファイルを上げている途中で、`share_upload_usage` の bytes が増えていき、終わったら実際の大きさになること。途中で接続を切ると戻ること。
- **SD-7・SD-11**: 共同編集で 2 人が同時に編集して、文字が揃うこと (中継を差分だけにしたため、実際の Monaco + y-monaco で確かめる)。1 人が再接続したとき・リロードしたときに文書が 2 倍にならないこと。別のタブから同じファイルを開き直して、15 秒以内に入った場合にセッションが残ること。
- **SD-51**: `/mnt/rag` で `touch 'a\b'`・`mkdir $'x\ny'` が `Invalid argument` になり、普通の名前 (日本語・空白・先頭のドット) は今までどおり作れること。Samba (Windows のエクスプローラー) から普通のフォルダ・ファイルが作れること。
- **段 1 の別件**: 音声ファイル (mp3 など) を上げた後、rich-metadata が取れること (門が混んでいると、最初は空で、GET で後から埋まる)。

## 段 5: 変換器と子プロセス (2026-10-10)

SD-15・SD-21・SD-60・SD-18・SD-63・SD-16・SD-19・SD-20・SD-44・SD-64・SD-61・SD-62 の 12 件を直した。
バックエンドだけでなく、セットアップ (async-setup.sh) のユニットも変わる。
どれも「細工したファイルで乗っ取られた変換器・子プロセスが、ホストのどこまで届くか」を狭める直しである。
段 9 (10-07) で変換器を専用の uid・空のネットワーク・作業場所に閉じ込めたが、マウント (FUSE・データ・`/tmp`)・システムコール・子の出力の量・仲介の入口・yt-dlp の後処理・環境の継承が残っていた。

決めること 3 (SD-15) は推奨の案のとおり、2 つとも入れた。
共通部品 3 (変換器のマウント名前空間) は新しい `common/converter_sandbox.rs` にまとめた (SD-61 の seccomp も同じ所)。
LXD のコンテナ rag-system-dev の中で、`unshare(CLONE_NEWNS)`・tmpfs・bind・seccomp が root のバックエンドの子として動くことを実際に確かめた (下の「dev での確かめ」)。

| SD | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SD-15 | ab99d1c9 | `directory_uid_allowed` に上限 (開始値から 100 万) を置き、systemd の動的な uid (61184〜65519) を外す。変換器の uid (3000000〜) が範囲の外になり、ACL の `*` の対象にならない。範囲の上限と変換器の下限の関係をテストで固定し、セットアップは `AUTHENTIK_LDAP_UID_START` が 2000000 を超えると止まる。変換器は `unshare(CLONE_NEWNS)` した名前空間で動き、FUSE のマウントの親 (隠せなければマウントポイント自身)・データディレクトリ・fs バックエンドの置き場・設定の DB を、空の読み取り専用 tmpfs (ファイルは `/dev/null`) で覆う。覆う一覧は起動時と設定の保存のたびに作り直す | `common/directory_accounts.rs`、`common/converter_sandbox.rs` (新規)、`common/converter.rs`、`api/config.rs`、`main.rs`、`async-setup.sh`、`docs/setup.md` |
| SD-21 | ab99d1c9 | 同じ名前空間で、`/tmp`・`/var/tmp`・`/dev/shm` に変換器の作業場所を bind する。残した物は作業場所と一緒に消え、ホストの `/tmp` には何も残らない | `common/converter_sandbox.rs`、`common/converter.rs` |
| SD-60 | b84c7dfb | `common::process` は、子の終わりを pidfd (async) か `waitid(WNOHANG\|WNOWAIT)` (blocking) で見て、グループを止めてから刈り取る。刈り取った後は `ProcessGroup` が二度と `killpg` しない。stdout の上限を超えた読み手の thread からの `killpg` もやめ、本体の側から止める | `common/process.rs`、`common/convert_broker.rs` |
| SD-18 | bf3b4d8e | 変換ジョブの ffmpeg を `GroupedChild` (`common::process` に新設。自分のプロセスグループで起動し、終わり・取り消し・drop でグループごと止める) で動かす。stderr は末尾 64 KiB、進捗の stdout は 1 行 4 KiB の `for_each_line`。引数に `-hide_banner -loglevel error -nostats` を足した | `workers/ffmpeg_worker.rs`、`common/process.rs` |
| SD-63 | bf3b4d8e | whisper.cpp の CLI を `run_capped` で動かす (期限は 1 時間 + 音声の長さの 6 倍で最長 1 日、stdout 64 MiB、グループ停止、stderr は末尾)。行ごとに全部溜めて流していた `run_command_with_live_logging` と `collect_logged_output` は無くした | `workers/rag_index_worker/whisper.rs`、`documents.rs`、`mod.rs` |
| SD-16 | 1a4e2a72 | `rag-convert.socket` は `SocketGroup=rag-convert-clients` (rag-index と rag-ai だけ)・0660、1 人 24 本まで。`serve` は読む前に `SO_PEERCRED` を確かめ、要求の読み全体に 5 秒の期限を持たせる。抽出の仲介に繋がらなかった文書 (Spawn・Wait の失敗) は、名前だけのインデックスで完了にせず、タスクを失敗にして後でやり直す | `common/convert_broker.rs`、`async-setup.sh`、`workers/rag_index_worker/{documents,units,ingestion}.rs` |
| SD-19 | ac3e64a5 | 1 人が実行中か待ちに持てる変換は 8 件 (同時に走るのは 2 件。残りは門の枠を持たずに待つ)、全員で 64 件。超えたら 429。変換の級が持てる枠は全体の半分 (1 つは残す)。長さに応じた期限 (30 分 + 長さの 20 倍、最長 1 日) を過ぎたら ffmpeg をグループごと止め、期限切れはソフトウェアでやり直さない | `workers/media_jobs.rs`、`workers/ffmpeg_worker.rs`、`api/convert.rs`、`ai_chat/operations.rs`、`docs/architecture.md` |
| SD-20 | e832492a | yt-dlp は `--ffmpeg-location` を存在しない場所にし `--fixup never` で、自分では ffmpeg を起こさない (`--extract-audio`・`--merge-output-format` もやめた)。結合と音声の取り出しは、yt-dlp が終わった後に、同じ作業場所のネットワークの無い ffprobe・ffmpeg (`ytdlp_post.rs`) が行う。ファイルはリンクを辿らずに開いた記述子で渡し、結果は作業場所で作った記述子へ書く | `ai_chat/ytdlp_post.rs` (新規)、`ai_chat/operations.rs`、`common/ffmpeg.rs`、`common/converter.rs`、`docs/AI_Chat.md` |
| SD-44 | 961d957d | ネイティブのプローブ (`--help`・`--list-devices`・nvidia-smi・rocminfo・ldconfig) を `probe_command` (`clear_environment`) で起動する | `common/native_binaries.rs` |
| SD-64 | 523d104a | stdio の MCP の起動を「root の `env` が環境を空にする → `setpriv` で rag-mcp に降りる → サーバー」の順にする。動いている stdio のサーバーが 0 になったとき、rag-mcp の全プロセスを `kill -9 -1` で止める (数と掃除は 1 つの鍵の下) | `ai_chat/mcp.rs`、`docs/AI_Chat.md` |
| SD-61 | cd61d15b | バックエンドの変換器は、`NO_NEW_PRIVS` の後に seccomp の BPF を入れる (unshare と clone の `CLONE_NEWUSER`・setns・io_uring・bpf・perf_event_open・userfaultfd・鍵リング・マウント系・カーネルモジュールを `EPERM`、`clone3` を `ENOSYS`)。`rag-convert@` と、AI・索引のユニットが共有する `ai_unit_sandbox_lines` に `SystemCallFilter=@system-service`・`SystemCallErrorNumber=EPERM`・`SystemCallArchitectures=native`、AI のユニットには `RestrictNamespaces=yes` を足した | `common/converter_sandbox.rs`、`common/converter.rs`、`async-setup.sh`、`docs/setup.md` |
| SD-62 | cd61d15b | `rag_convert_run` は、始めに自分が PID 名前空間の 1 番か確かめ、違えばクライアントに断りを返して終わる。セットアップは、systemd の版が 257 より前なら止まる | `bin/rag_convert_run.rs`、`common/convert_broker.rs`、`async-setup.sh` |

### 方針の表と違うところ

- **SD-15: 上限は「`AUTHENTIK_LDAP_GID_START` の手前」でなく「UID の開始値から 100 万」にした**。`AUTHENTIK_LDAP_GID_START` はコンテナの設定 (`c`) だけで、バックエンドの env には入らない。セットアップが「GID の開始値 ≥ UID の開始値 + 100 万」を求めるので、同じ位置になる。変換器の下限 (3000000) より下に収まるよう、開始値は 2000000 までに限る (セットアップの検査と、`directory_accounts.rs` のテスト)。
- **SD-15: 覆うのは「親の tmpfs」だけでなく、親が隠せないときのマウントポイント自身も**。親が `/` や `/opt`・`/var/lib` のように、変換器が使うものを含むとき。含むものの一覧 (`NEEDED`) は、AI のユニットの `unit_may_hide` に合わせた。変換器自身のプログラム (`AI_IMAGE_UPSCALE_BINARY`・`AI_IMAGE_UPSCALE_MODEL_DIR`) を含む置き場も覆わない (dev の backend.env は、古いセットアップの値でデータディレクトリの中を指していた。警告を出して見えるままにする。今のセットアップはデータディレクトリの中を断る)。
- **SD-15: 名前空間を作れない環境では、警告を 1 回出して今までどおり動かす**。空のネットワーク名前空間 (SC-13) と同じ扱いで、作れなくて全部の変換が止まるより良いと判断した。root の LXD・systemd の環境では作れる。
- **SD-21: 3 つの場所に同じ作業場所を bind する**。ツールが `/tmp` で作る `.X11-unix` のような物は要らない。作業場所の中で `/tmp`・`/var/tmp`・`/dev/shm` は同じ物で、ホストの tmpfs (メモリの課金) は使わない。
- **SD-60: 刈り取る前の見張りは、blocking は `waitid` の間引いた確認、async は pidfd** にした。仲介 (`convert_broker::watch`) の `waitid(WNOWAIT)` と同じ関数 (`leader_has_ended`) を使う。pidfd が作れない核では、1〜50 ms の確認に戻る。
- **SD-18: 方針に無い 2 つを足した**。ffmpeg の引数 `-hide_banner -loglevel error -nostats`。調査にあるとおり、変換の本体には `-loglevel` が無く、進捗と統計の行が変換の長さに比例して溜まっていた。失敗したときの 1 行 (最後の空でない行) は error の水準でも出る。もう 1 つは `GroupedChild` の新設で、`run_capped` と同じ「グループを止めてから刈り取る」順を、進捗を読みながら待つ呼び手にも使えるようにした。
- **SD-63: 「ログには末尾だけを残す」ので、whisper.cpp の出力を 1 行ずつ流す live のログは無くなった**。完了後に `persist_whisper_run_log` へ末尾が渡る。期限は方針に無く、SD-19 の「入力の長さに応じた期限」と同じ考えで、WAV の大きさ (16 kHz・mono・16 bit の 1 秒 32 KB) から出した。
- **SD-16: 抽出の失敗のうち、やり直すのは「走らなかった」ものだけ**。仲介に繋がらない・仲介が走らせずに閉じた (`RunError::Spawn`・`Wait`) とき。pdftotext・soffice が走ってエラー終了・期限切れ・出力が空のときは、今までどおり名前だけで完了にする (読めない PDF を何度もやり直さない)。方針に無い `MaxConnectionsPerSource=24` も足した (1 人が 32 本を取らない)。AF_UNIX での数え方 (送り手の uid) は、systemd の文書による。dev では動かして確かめていない。
- **SD-19: 上限の値は定数**にした (1 人 8 件・同時 2 件・全体 64 件、変換の枠は半分)。設定表の鎖に載せていない (段 3 の SD-30 と同じ理由)。キャンセルした直後の、まだ止まり切っていない ffmpeg は数えない。
- **SD-20: 「ネットワークの無い別の Converter」は、別の作業場所でなく、同じ作業場所の `Converter::in_workspace`** にした。yt-dlp はもう終わっていて、同じ uid の ffmpeg が同じ作業場所のファイルを、ネットワークの無い名前空間で読む。別の作業場所だと、最大数 GB のファイルを写すことになる。同じ uid でも、yt-dlp のプロセスは作業場所を消すときに kill 済み。出力は `Workspace::create_file` の記述子 (`-fd`) に書く。`output_format_args` に mkv・m4a・opus を足した。
- **SD-20: `--audio-quality` 相当は mp3 の `-q:a 2`・aac 192k・opus 128k に決め打ち**にした (yt-dlp の既定 5 は低め)。ソースが既にその codec なら再符号化せず copy する。
- **SD-61: seccomp は許可の表でなく、断る表にした**。変換器は ffmpeg の全 codec・ImageMagick の delegate・LibreOffice・Python で、許可の表は 1 つ漏れても現場で変換が落ちる。クレートを足さず、BPF を `common/converter_sandbox.rs` で手で組んだ (x86-64 と aarch64 で `AUDIT_ARCH` と `libc::SYS_*` を切り替える)。ユニット側の `SystemCallFilter=@system-service` は許可の表だが、systemd 259 の `@system-service` は io_uring・unshare・keyctl を含むので、ユーザー名前空間の抑止は `RestrictNamespaces=yes` (AI のユニット) と `rag-convert@` の既存の `RestrictNamespaces=yes` に頼る。
- **SD-61: `SystemCallFilter` は `rag-llama-embedding`・`rag-index-worker`・`rag-whisper` にも掛かる** (`ai_unit_sandbox_lines` を共有しているため)。方針の「rag-convert@・rag-index・rag-ai」より広い。dev の GPU で確かめたので外さなかった。断った呼び出しは `SystemCallErrorNumber=EPERM` でエラーにし、プロセスは殺さない。
- **SD-62: セットアップの検査は、版 (257 以上) が足りなければ `die`**。AI ノードのセットアップも通るが、既定の `ubuntu:26.04` は 259 なので当たらない。実行が PID 名前空間に入ったかは、`rag_convert_run` が自分で見る (古い systemd で更新が漏れたときの最後の守り)。
- **SD-64: 掃除は「最後の stdio の呼び出しが終わったとき」**にした (方針は「呼び出しの後に」)。rag-mcp は全部のサーバーで共有する 1 つの uid なので、1 件ごとに `kill -9 -1` すると、同時に走る別の呼び出しを殺す。数と掃除は 1 つの鍵の下に置き、数えた後に始まる呼び出しを掃除が殺さない。

### dev での確かめ

dev のサービスは再起動していない。`async-setup.sh` は流していない。確かめには、セットアップが書くのと同じ中身を、別の名前 (`rag-convert-t.socket` ほか、後で全部消した) で手で入れた。

- **SD-16・SD-61・SD-62 (rag-convert@)**: `async-setup.sh` の 2 つのヒアドキュメントを、変数を埋めて取り出し (`/run/rag-convert-t.sock` に変えるだけ)、同じユニットを入れた。rag-index (新しいグループの一員) から ffprobe・ffmpeg・pdftotext・soffice が通ること、グループ外の nobody は `Permission denied` になること、黙って繋いだ接続が 5.2 秒で閉じられること、1 バイトずつ送る接続が 5 秒で切られること、`PrivatePIDs=no` に書き換えると断りが返ること (pid が 1 でない旨) を見た。
- **SD-61 (AI のユニット)**: dev の GPU (RTX 2060) で、実物のサービスを一時ユニット (`systemd-run`) として別のポートで起動し、同じ絞り (`SystemCallFilter=@system-service`・`SystemCallErrorNumber=EPERM`・`RestrictNamespaces=yes`・`SystemCallArchitectures=native`・`NoNewPrivileges=yes`) の下で動かした。CLIP は CUDA に読み込み、テキストの符号化が通った。顔と OCR (yomitoku) も読み込みが通った。llama-embedding は `llama-native-launcher` (CUDA) が埋め込みを返した。whisper_service は whisper.cpp (CUDA 13.2) で WAV の文字起こしが通った。journal に EPERM・SIGSYS は出なかった。rag-index-worker の実物は、dev のタスクを横取りするので動かしていない (同じ Rust・tokio の whisper_service が通った)。
- **SD-15・SD-21・SD-61 (バックエンドの変換器)**: dev の rag-backend は、rag-convert の利用者が無く (セットアップの前)、変換器をそもそも起動できない。そこで cargo のテストが root で `nobody` とプールの uid を使うのと同じ道で、実物の変換器を、実際に使う `scratch_places()` (`/tmp`・`/var/tmp`・`/dev/shm`) と seccomp の下で動かした。ffmpeg・ffprobe・ImageMagick・exiftool、NVENC/NVDEC (`-hwaccel cuda`・`h264_nvenc`)、realesrgan-ncnn-vulkan (Vulkan の GPU)、yt-dlp と Python (スレッド・subprocess・asyncio) が通った。`unshare -U` と同じ呼び出しは `EPERM`、`clone3` は `ENOSYS` で、スレッドと fork と `os.system` は通る (テストに入れた)。
- **SD-20**: 実物の yt-dlp (2026.08.19) を、ローカルの HTTP サーバーが出す DASH (映像と音声が別) に向けて、`--ffmpeg-location` と `--fixup never` 付きで動かした。`manifest.f0.mp4` と `manifest.f1.m4a` の 2 つが残り、`ytdlp_post.rs` が `manifest.mp4` に結合した。音声だけの取得は `manifest.mp3` になった (確かめた後に一時のテストは消した)。
- **SD-64**: dev には rag-mcp が無いので、テストの代役 (`nobody`) で、環境を空にする `env` が `setpriv` より前にあること、サーバーの環境・uid・グループ・NNP・作業ディレクトリ・記述子が今までどおりのこと、掃除が別の利用者の子に触らないこと (`games` の利用者で) を確かめた。
- dev に作った物 (グループ `rag-convert-clients` への rag-index の追加、一時のユニット・ソケット、`/var/lib/rag-sd-test`) は、確かめた後に全部消した。ビルドは、前の段と同じ `apps/backend-rs/target` (dev の稼働中のバイナリのある `/var/lib/rag-system/dev/backend-target` は使っていない)。

### テスト

- SD-15: `directory_accounts.rs` の 2 件 (上限・動的 uid・変換器の uid が範囲の外、開始値の上限で範囲が変換器に届かないこと、セットアップが同じ上限で止めること)。`converter.rs` の `a_converter_has_mounts_of_its_own` (覆われた親は空・マウントの中は見えない・データベースは空・ホストの側は変わらない)、`what_a_converter_needs_is_not_covered`、`converter_sandbox.rs` の 3 件 (管理画面で足した置き場・オブジェクトのプールと DB の付属のファイル・設定の DB が覆われること、変換器自身のプログラムを含む置き場を覆わないこと、作業場所は覆わないこと)。
- SD-21: `what_a_converter_leaves_in_tmp_goes_with_its_workspace` (3 つの場所が同じ作業場所で、ホストには何も残らず、作業場所と一緒に消えること)、`the_converters_work_in_the_mounts_they_are_given` (ffprobe・ffmpeg・ImageMagick が、覆った名前空間で通ること)。
- SD-60: `a_group_is_not_signalled_after_its_leader_is_reaped` (刈り取った後は、同じ番号のグループを止めないこと。刈り取る前は、グループの全員を止めること)、`a_leader_is_waited_for_without_being_reaped` (pidfd で待っても刈り取らないこと)。既存のグループを止めるテスト 4 件は、新しい順で通る。
- SD-18: `ffmpegs_output_is_read_with_a_cap` (stderr 60 MB・改行の無い stdout 60 MB でも stderr は 64 KiB 以内、後の進捗の行を読めること)、`what_ffmpeg_started_goes_with_it` (終わっても取り消しても、子の子が残らないこと)。
- SD-63: `the_cli_is_run_with_a_limit_a_cap_and_its_group` (stdout の上限・期限切れ・グループ・stderr の末尾)、`the_cli_is_given_time_for_the_sound_it_hears`。
- SD-16: `convert_broker.rs` の `a_peer_not_named_is_answered_before_it_sends_anything` (何も送らなくても断りが返ること)、`a_request_is_cut_at_one_deadline` (黙った接続と 1 バイトずつ送る接続が全体の期限で切れること)、セットアップのユニットの確認 (グループ・0660・0666 でないこと)、`documents.rs` の `an_extractor_that_did_not_run_is_tried_again`。
- SD-19: `media_jobs.rs` の `conversions_hold_only_part_of_the_gate`、`ffmpeg_worker.rs` の `conversions_are_counted_for_each_user_and_in_all`・`a_conversion_is_stopped_at_its_limit`。
- SD-20: `ytdlp_post.rs` の 4 件 (結合・音声の取り出し・コピー・何もしない場合・メディアでないファイル、変換が名前空間にネットワークを持たないこと、`.f<id>` の名前の規則、音声の形式ごとの引数)。
- SD-44: `a_probe_starts_with_an_emptied_environment`・`every_probe_goes_through_probe_command`。
- SD-64: `the_environment_is_emptied_before_the_user_changes`・`what_a_server_leaves_is_swept_after_the_last_one`・`the_sweep_kills_what_a_user_left_and_nothing_else`、既存の 2 件は新しい順で通る。
- SD-61: `a_converter_cannot_make_a_user_namespace`、`the_filter_is_a_program_the_kernel_takes`、ユニット側の行の確認 (`rag-convert@` と `ai_unit_sandbox_lines`)。
- SD-62: `a_run_outside_a_pid_namespace_of_its_own_is_refused`。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (1171 件)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`bash -n async-setup.sh`・`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`、設定の雛形が `docs/settings-reference.toml` と一致すること。全件を何十回か流して、`api::editor_collab::tests::only_what_an_update_changed_is_sent_on` が数回、`common::convert_broker::tests::a_run_gets_its_files_and_gives_back_its_output` と `stores::db::tests::holding_the_writer_is_timed_at_the_call_site` が 1 回ずつ落ちた (どれも 1 つずつ流すと通る。下の「気づいた別の問題」)。

### 気づいた別の問題

- **SD-64 のコミット (523d104a) は、全件を流さずに push したため、次のコミット (cd61d15b) まで `every_program_the_crate_starts_is_accounted_for` が落ちたままだった**。`mcp.rs` が `setpriv` を直に起動するのに、「起動するプログラムの一覧」に載せていなかった。cd61d15b で一覧に足した。
- **段 4 の `only_what_an_update_changed_is_sent_on` (`api/editor_collab.rs`) が、全件を並列に流すと、10 回に 1 回ほど落ちる** (「The document is too large for collaborative editing」)。SD-11 の「セッションの合計の大きさ」の上限が、全体で共有する記録で数えるので、並列に流れる別のテストのセッションと合わさって超えるのだと思う。テストごとに記録を分けるか、上限を一時的に上げる必要がある。この段では触っていない。
- `convert_broker` のテスト (`a_run_gets_its_files_and_gives_back_its_output`) と `stores::db` の 1 件も、負荷で 1 回ずつ落ちた。前の段の記録にあるとおり、負荷で揺れるテスト。
- **dev の rag-backend では、バックエンドの変換器が動かない**: 利用者 rag-convert が無く、ユニットに `Delegate=yes` も無い (セットアップの前)。この段の変換器の分離 (マウント名前空間・seccomp・`/tmp` の差し替え) は、dev ではセットアップを流し直すまで効かない。確かめは cargo のテストで、同じ道 (root の子として、プールの uid へ) を通した。
- **dev の backend.env の `AI_IMAGE_UPSCALE_BINARY` は、データディレクトリの中 (`/srv/rag-data/tools/...`) を指す**。今のセットアップはこれを断る (SR-43) が、dev は古い値のまま。覆う一覧は、この置き場を含むデータディレクトリを覆わずに警告する (SD-15 の違うところの 2 つ目)。
- **変換器から見える `/proc` はホストのまま**で、ほかの利用者のプロセス (whisper-server のコマンドライン、SD-17) が見える。変換器の名前空間で `/proc` を `hidepid=invisible` で付け直せば隠せるが、procfs のオプションの効き方 (PID 名前空間ごとに 1 つ) が核の版で違うので、この段ではやらなかった (段 6 の SD-17 と合わせて見る)。
- **名前空間を作れない環境では、変換器は覆いなしで動く** (警告を 1 回出す)。ネットワーク名前空間と同じ扱いで、2 つとも「黙って弱くなる」ので、`journalctl -u rag-backend` に `cannot be made` が出ていないことを、セットアップの後に見たい。
- **`rag-index-worker` のユニットの `SystemCallFilter` は、dev で実物を動かしていない** (タスクを横取りする)。Rust・tokio の `whisper_service` (同じ土台) が通ったこと、`rag-whisper` が使う `whisper-server`・`rag-llama-embedding` が CUDA で通ったことが根拠。
- 段 1〜4 の「気づいた別の問題」に、変換器に関わる物は無かった (段 1・4 の rich-metadata・サムネイルの抽出は、zip の走査の話で、変換器ではない)。10-07 の段 9 の「`common::process` は刈り取った後にグループを止める」は SD-60 で直した。

### 次のセットアップで確かめること

dev のサービス・ユニットは何も変えていない。次にセットアップを流したとき (または本番へ上げるとき) に確かめること。

- **SD-16**: `getent group rag-convert-clients` に rag-index と rag-ai が入り、`ls -l /run/rag-convert.sock` が `srw-rw---- root rag-convert-clients` になること。rag-index-worker・rag-whisper を起動し直した後、`grep Groups /proc/<pid>/status` にそのグループが出て、索引 (PDF・doc・動画のフレーム) と文字起こしが通ること。`journalctl -u 'rag-convert@*'` に断られた接続が無いこと。
- **SD-61・SD-62**: `systemctl show rag-convert@.service -p SystemCallFilter -p RestrictNamespaces` と、`systemd-analyze security rag-yomitoku.service` などで、絞りが付いていること。AI のサービス (OCR・顔・CLIP・文字起こし・埋め込み)・索引が今までどおり動き、journal に `SIGSYS`・`Operation not permitted` が増えていないこと。GPU が AMD (ROCm)・Intel の構成でも見る (dev で試せたのは NVIDIA だけ)。
- **SD-15・SD-21・SD-61 (バックエンドの変換器)**: サムネイル・プレビュー・動画の変換・メタデータの読み取り・画像の高解像度化 (realesrgan)・yt-dlp が通ること。変換中の ffmpeg のプロセスで、`readlink /proc/<pid>/ns/mnt` がバックエンドのものと違い、`ls /proc/<pid>/root/mnt` が空であること。`journalctl -u rag-backend` に `a mount namespace for the converters cannot be made` と `is in a directory that would be hidden` が無いこと。
- **SD-15 (uid の範囲)**: LDAP の利用者の uid に 61184〜65519 のものが無いこと (あるとその人はログインできない)。Authentik の uid は開始値 (10000) に利用者の番号を足すので、利用者が 5 万人を超えるまでは当たらない。`AUTHENTIK_LDAP_UID_START` を 2000000 より大きくしている構成が無いこと (あるとセットアップが止まる)。
- **SD-19**: 同じ利用者が 9 件目の変換を始めると 429 になること。変換を詰めている間も、アップロードのサムネイルが出ること。
- **SD-20**: チャットの `yt_dlp_download` で、映像と音声が別の形式のサイト (YouTube など) の動画が結合されて保存されること。音声 (`mp3`・`m4a`) の保存。`mkv` が指定なしの結合先になること。
- **SD-64**: stdio の MCP サーバーを足し、呼び出した後に `pgrep -u rag-mcp` が空であること。同時に 2 つ呼んでも、片方が殺されないこと。
- **SD-62**: セットアップが `systemd 259` (26.04) で通ること。`LXD_IMAGE` を古い版にした構成では、止まること。

## 段 6: ループバックの口と送信元 (2026-10-10)

SD-92・SD-91・SD-17・SD-47・SD-90・SD-89 の 6 件を直した。どれも `async-setup.sh` の構築で、コンテナの nftables と Caddy の設定である。
鍵なしでループバックに待つ口は、コンテナの中の非特権の利用者なら誰でも叩ける。それを、受け手のサービスごとに「繋げる利用者」を決めて、カーネルで落とすようにした。
送り手の uid は送るときに分かり、受け手のソケットの cgroup は届くときに分かる。そこで、出る側 (output) で「繋げない uid の最初のパケット」に印を付け、入る側 (input) で「サービスの cgroup のソケット宛ての、印の付いたもの」を RST で返す。Ollama の runner や whisper-server のようにポートが起動のたびに変わる口も、cgroup で全部覆える。

まず、決めること 4 の事前確認として、LXD のコンテナ (rag-system-dev、核 6.8・nftables 1.1.6) で `socket cgroupv2` が使えることを確かめた。使えたので、推奨案 (共通部品 4) のまま進めた。代案 (/proc の hidepid) には切り替えていない。

| SD | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SD-92 | 3c102030 | guard の表を `add table`・`delete table`・定義の 3 文で作る (`destroy table` は nftables 1.0.8・核 6.3 から)。読み込んだ後に `nft list table` で規則を確かめ、無ければ `die` でセットアップを止める。ollama.service の drop-in に `Requires=`・`After=` を足し、guard が無ければ起動しない。install_ollama でも Ollama を起こす前に guard を入れる (初回の窓を塞ぐ) | `async-setup.sh` |
| SD-91 | a2394cb5 | Ollama の表 (`rag_guard_ollama`) を足し、ollama.service の cgroup のソケット宛てを全ポートで、root・rag-index・caddy・ollama 以外から落とす。runner (`llama-server`) の空きポートも覆う | `async-setup.sh` (`write_loopback_guard`・`guard_service_table`) |
| SD-17 | a2394cb5 | whisper-server の表 (`rag_guard_whisper`) を足し、rag-whisper.service の cgroup 宛てを root・rag-ai 以外から落とす。Whisper サービス自身のポート (8604) は、バックエンド・索引・Caddy が呼ぶので除く | 同上、`rag-whisper.service` の `ExecStartPre` |
| SD-47 | a2394cb5 | AI ゲートウェイのポート宛ての、rag-ai の uid からの接続を落とす (静的な表) | 同上 |
| SD-90 | a2394cb5 | Authentik の 9000・9443 宛て (127.0.0.0/8 と ragstack_identity のサブネット) を、root (docker-proxy) と caddy 以外から落とす | 同上 (`identity_network_subnet`) |
| SD-89 | a2394cb5 | Caddy に LXD の proxy 用の専用のポートを足し (18401 アプリ・18402 Authentik・18403 ゲートウェイ)、PROXY ヘッダを読むのはその口だけにした。公開のポートは読まない (ヘッダを付けた要求は 400)。専用のポートへ繋げるのは root だけ (静的な表)。proxy のデバイスは、Caddyfile が新しいときだけ専用の口へ繋ぐ | `async-setup.sh` (`caddy_global_options`・`caddy_proxy_ports`・`configure_lxd_proxies`)、`docs/setup.md` |

### 仕組みの要点

- **表は 4 つ**。`rag_loopback_guard` (静的: Ollama の API ポート・ゲートウェイ・Authentik・Caddy の専用の口。uid だけで決まる)、サービスごとの `rag_guard_ollama`・`rag_guard_whisper` (cgroup で受け手を見る)。ユニット `rag-ollama-guard` は `rag-loopback-guard` になった (古いほうは止めて消す)。
- **cgroup は再起動のたびに作り直され、id が変わる** (dev で確かめた。再起動後に更新しないと全部通る)。表は cgroup を id で持つので、サービスの `ExecStartPre=+nft -f` で起動の前に読み直す。`ExecStartPre` の時点で cgroup は既にあり、パスが引ける。セットアップも、動いているサービスの表をその場で読み直す。
- **level は cgroup の深さ**。コンテナの dev では、コンテナの cgroup の根から数えた深さで当たった。核や配置で数え方が違っても外さないように、深さから 3 つ上までの 4 本を書く (当たるのは本物の 1 本だけ)。
- **印は `meta mark` の 1 ビット** (Ollama 0x10000000・whisper 0x20000000)。SYN (`tcp flags & (syn|ack) == syn`) だけに付け、入る側でも SYN だけ調べるので、費用は接続の数で済む。ソケットの `SO_MARK` は CAP_NET_ADMIN が要るので、利用者は付け外しできない。
- **LXD の proxy は PROXY ヘッダを UNIX ソケットへ送れない** (「The PROXY header can only be sent to tcp servers in non-nat mode」でデバイスが断られる)。そこで方針の表の「UNIX ソケットか専用のポート」のうち、専用のポートにした。proxy の接続はコンテナの中で uid 0 (dev で `meta skuid` の数え上げで確かめた) なので、「root だけ」の規則で通る。

### 方針の表と違うところ

- **SD-17: コマンドラインから経路を外す案は採っていない**。whisper-server (上流) は鍵も UNIX ソケットも持たず、経路を環境から読む口も無い。`/proc` の `hidepid` は、コンテナの `/proc` 全体の見え方を変え (`ps` や systemd の挙動に響く)、経路を知られても繋げなければ効かないので、表のとおり「接続できる利用者を絞る」だけにした。経路が /proc に見えることは残る (繋げるのは root と rag-ai だけ)。
- **SD-89: 専用の口は UNIX ソケットでなく TCP**。上の「仕組みの要点」の理由。番号は設定の表に足さず、固定 (18401〜18403) にした。公開のポートに同じ番号を指定するとセットアップが止まる。ホスト側とコンテナ側のスクリプトに同じ定数が 2 つあり、テストで一致を確かめる。
- **SD-91: 規則の足し方**。方針は「ollama.service の cgroup 宛ての全ポート」。API のポートの静的な規則も残した (cgroup の表が読めない・Ollama が別のユニットで動くときの保険)。
- **表を作る処理を、Caddy を書く前に入れた** (`write_loopback_guard_early`)。専用の口は、guard が入るまで誰にでも開くので、Caddy を起こす前に入れる必要がある。caddy.service にも `Requires=` を付けた。
- **dev の rag-ollama-guard を止めると、Ollama も止まった** (SD-92 で足した `Requires=` が止まるのを伝えた)。旧ユニットの片付けでは、先に Ollama の drop-in を消してから止める。

### テスト

- `app_config.rs` に 3 件を足し、1 件を直した: `the_loopback_guard_loads_on_old_kernels_and_is_checked_after` (`destroy` が無い・3 文・読み込み後の確認と `die`・Requires・install_ollama と Caddy の前に入る)、`the_loopback_guard_covers_every_port_of_the_services_it_guards` (cgroup の規則・各サービスの許す uid・whisper の除外ポート・ゲートウェイと Authentik と専用の口)、`the_proxy_devices_connect_to_caddy_ports_that_only_root_reaches` (番号の一致・サイトが公開と専用の 2 つのアドレスを持つ・`servers :ポート` だけにラッパー・デバイスの接続先)。
- dev の実機で確かめた (下の表)。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (1174 件通過。全件の実行で `api::editor_collab::tests::only_what_an_update_changed_is_sent_on` と `common::convert_broker::tests::a_run_gets_its_files_and_gives_back_its_output` が落ちたが、単独の再実行では通った。負荷で揺れる既知のテスト)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`bash -n async-setup.sh`・`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`。

dev での接続の確かめ (規則を手で入れ、利用者ごとに繋いだ。OPEN = 繋がる、REFUSED = 落ちる)。

| 利用者 | Ollama 11434 | Authentik 9000・9443・172.20.0.3:9000 | ゲートウェイ 28090 | Caddy の専用の口 18401 |
| --- | --- | --- | --- | --- |
| root | OPEN | OPEN | OPEN | OPEN |
| rag-index | OPEN | REFUSED | OPEN | REFUSED |
| rag-ai | REFUSED | REFUSED | REFUSED | REFUSED |
| caddy | OPEN | OPEN | OPEN | REFUSED |
| ollama | OPEN | REFUSED | OPEN | REFUSED |
| nobody | REFUSED | REFUSED | OPEN | REFUSED |

- **Ollama の runner**: llava:7b を読み込むと `llama-server` が 127.0.0.1:37569 で待った。root・ollama・rag-index・caddy は OPEN、rag-ai と nobody は REFUSED。同じコンテナの埋め込みサーバー (rag-llama-embedding、6900) は別の cgroup なので、誰からでも今までどおり OPEN (巻き込まない)。
- **whisper-server**: `/api/ai/load` で起こすとポート 35965 で待った。root・rag-ai は OPEN、rag-index と nobody は REFUSED。Whisper サービスの 8604 は、全員 OPEN のまま。
- **正規の経路**: Ollama の推論 (root から /api/generate)、Authentik (dev の Caddy 経由で 29000 が 302)、バックエンドのヘルスは動いた。
- **再起動**: ollama.service を再起動して、`ExecStartPre` の読み直しで表が入る (API が応える)。表を読み直さずに再起動すると、新しい cgroup は守られず全部通ることも、一時のユニットで確かめた。
- **SD-89**: Caddy 2.10 を dev に一時で起こし、公開ポートに PROXY ヘッダ付きで繋ぐと 400。専用の口では root のヘッダが採られ (`remote=1.2.3.4`)、非 root は REFUSED。LXD の proxy のデバイス (proxy_protocol=true、接続先は専用の口) を一時で足すと、ホストからの要求が通り送信元が正しく渡った。
- dev に作った物 (一時のユニット・一時の Caddy・一時のデバイス・一時の利用者 rag-ai・一時のファイル) は全部消した。dev に残した物は、セットアップが作るのと同じ中身のガード (`rag-loopback-guard.service`・`/etc/rag-system/loopback-guard/{static,ollama}.nft`・ollama.service の drop-in `guard.conf`・caddy.service の drop-in `loopback-guard.conf`) で、旧 `rag-ollama-guard` は消えた。dev の rag-whisper のユニットは古いまま (ExecStartPre が無いので、whisper の表は入っていない。dev は whisper が root で動く)。

### 気づいた別の問題

- **Caddy の専用の口は、外から見ると公開と同じ中身** (Caddy は全アドレスで待つ)。外の相手は 127.0.0.1 ではないので PROXY ヘッダは無視される (400) が、アプリの口が 1 つずつ増える。LXD のブリッジから届く相手は、前から公開のポートに届いていたので、新しい露出ではない。
- **コンテナのファイアウォールの外の相手が使う口 (Authentik の 9000 など) は、コンテナ内の別のコンテナ (Docker のブリッジ) からは何も絞っていない**。この段は「同じ netns のローカルの利用者」だけを絞る。
- **SD-17 の経路は /proc/<pid>/cmdline から読める** まま (上)。
- **古い Caddy (2.6) のコンテナ (dev) は、`rag-loopback-guard` に Caddy を結んだ drop-in を入れても動く**が、専用の口は無い (Caddyfile が新しくなるまで)。dev は Caddy 2.6.2 のままで、`proxy_protocol` が無い。
- **上げるときの窓**: 既存のコンテナで新しい Caddyfile が入ってから、セットアップの終わりの 2 回目の `configure_lxd_proxies` までの間は、proxy のデバイスが旧来の公開ポートに PROXY ヘッダを送り、400 になる (PA-164 のときの逆向きの窓)。新規のコンテナには無い。

### 次のセットアップで確かめること

dev のコンテナはセットアップで作り直される。次に流したとき (または本番へ上げるとき) に確かめること。

- **SD-92**: `systemctl status rag-loopback-guard` が active で、`nft list ruleset` に `rag_loopback_guard`・`rag_guard_ollama` (Ollama が動いているとき)・`rag_guard_whisper` があること。`systemctl cat ollama` に `Requires=rag-loopback-guard.service` と `ExecStartPre=+/usr/sbin/nft -f ...ollama.nft` があること。核が古いホスト (6.3 未満) で、セットアップが `destroy` の失敗でなく先へ進むこと (ここでは 6.8 でしか試していない)。
- **SD-91**: Ollama でモデルを読み込んだ状態で、runner のポート (`ss -ltnp | grep llama-server`) へ、rag-ai の uid (`setpriv --reuid=$(id -u rag-ai)`) からの接続が落ちること。root・rag-index からは繋がること。キャプションと RAG のインデックスが今までどおり動くこと。
- **SD-17**: 文字起こしを 1 件通し (索引のフロー・チャットの音声)、whisper-server のポートへ rag-index・nobody からは繋がらず、rag-ai からは繋がること。AI ノード (RAG_NODE_ROLE=ai) のゲートウェイ越しの `/whisper/` も通ること。
- **SD-47**: AI ノードで、rag-ai の uid から `curl http://127.0.0.1:<AI_GATEWAY_PORT>/healthz` が落ち、ホスト側 (別のノード) からは通ること。
- **SD-90**: `docker ps` の authentik-server のアドレスへ、nobody の uid から 9000 が落ちること。ログインは今までどおり通ること。
- **SD-89**: `curl --haproxy-protocol` (または `printf 'PROXY TCP4 ...'` を nc で) を、コンテナの中の公開ポート (127.0.0.1:APP_SERVICE_PORT) へ送ると 400 になること。ホストから公開のアドレス (LXD の proxy 経由) へのアクセスで、バックエンドの記録 (WebDAV や共有のパスワードの試行の送信元) が本物の送信元になること。`lxc config device show` で rag_app・rag_auth (と rag_ai) の `connect` が 18401・18402・18403 で、`proxy_protocol: "true"` であること。Caddy が 2.7 以降で `servers :18401` などの行を Caddyfile に持つこと。
- **ホストの核が `socket cgroupv2` を知らない (5.13 未満)**: セットアップが `socket cgroupv2 ... に対応していない` と止まること。
- コンテナの cgroup の深さが dev と違う環境 (入れ子の LXD など) で、runner と whisper-server の規則が効くこと (上の「level」)。

## 段 7: 認証とセッション (2026-10-10)

8 件のうち 7 件を直した。SD-46 (Collabora の編集画面がログアウトで切れない) は、dev で確かめた結果、方針の表の案では切れないと分かったので、直していない (下)。
決めること 5 (SD-41) と 6 (SD-43) は推奨案どおりにした。

| SD | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SD-40 | 0978e7b4 | 無認証になれる構成 (`PUBLIC_BIND_ADDRESS` がループバックか `ALLOW_NO_AUTH_REMOTE`) では、Caddy のアプリの口 (`APP_SERVICE_PORT` と 18401) への入りを、ループバックと Docker のブリッジ (`docker0`・`br-*`) 以外から落とす。段 6 の `rag_loopback_guard` の表に input の連鎖を足した。Caddy は 127.0.0.1 に bind していない | `async-setup.sh` (`guard_app_input_chain`、`RAG_NO_AUTH_ALLOWED`)、`docs/setup.md` |
| SD-49 | c19f6d0f | 設定画面の `auth_enabled` は、有効から無効へは `FS_NO_AUTH_ALLOWED` (セットアップが書く) が true のときだけ。`FS_AUTH_ENABLED` は既定値の一覧から外し、バックエンドも一覧にあっても読み捨てる | `async-setup.sh`、`common/no_auth.rs`・`common/config.rs`・`api/config.rs`、`docs/settings-reference.toml` |
| SD-43・SD-48 | 1b4e20fc | `common/directory_accounts.rs` に `Directory` (NSS の管理者グループが引けるときだけ、アカウントが「居ない」と見なす。60 秒の記憶つき) を作り、公開の共有 (`load_public_share_record`・verify)・公開ページ (配信・verify) が作成者を引いて 404 にする。去った利用者の掃除も同じ判定にして、セッションを持つのが去った人だけでも切る | `common/directory_accounts.rs`・`common/admin_groups.rs`・`api/auth.rs`・`api/shares.rs`・`api/pages.rs`・`api/mod.rs`、`docs/sharing.md` |
| SD-42 | f930f850、013c4e7a | チャットのターンを始めたセッションに結ぶ。終わり (ログアウト・強制ログアウト・掃除) は `announce` で即座に、期限切れは各ステップと道具の前の `still_holds` で見る。`end_sessions_of` が uid のターンを全部止める。会話の無い要求のターンも uid で引けるよう、専用の鍵で登録する | `ai_chat/persistence.rs`・`ai_chat/runtime.rs`・`api/auth.rs` |
| SD-41 | c9780b9c、0c9c14e2 | Samba の passdb の行を、強制ログアウト・去った利用者・写してから 30 日で `pdbedit -x` する。写した時刻は passdb 自身の `LCT-`。消したら WebDAV の同期キャッシュも忘れる。対象はディレクトリの uid の行だけ | `api/smb.rs`・`api/auth.rs`、`docs/sharing.md` |
| SD-45 | 9d979e81 | `ApiState.support_client` (既定のヘッダ無し) を足し、SearXNG・Qdrant・死活確認 (Collabora・Qdrant・埋め込み) に使う。`ai_client` を使ってよいファイルをテストで固定 | `common/http.rs`・`api/mod.rs` ほか |

### dev での確かめ

- **SD-40**: 段 6 と同じ作りの表を、セットアップの関数そのもの (`write_loopback_guard`・`start_loopback_guard` を抜き出して dev で実行) で入れた。ホスト (LXD のブリッジ側) から eth0 の 28080・18401 への接続は拒否 (IPv6 も)。Authentik の 29000 は通る (対象外)。コンテナの 127.0.0.1 とコンテナ自身の eth0 のアドレス宛て (ループバック経由) は 200。LXD の proxy 経由 (ホストの 100.89.33.65:28080) は 200。Docker のブリッジ (authentik-server の 172.20.0.1・172.17.0.1 宛て) は 200 (Collabora の戻りと同じ経路)。ワイルドカード (`"br-*"`) が nft 1.1.6 の集合で効くことも確かめた。
- **SD-43 の NSS**: テスト用の一時の試験で、dev の本物の NSS に対し、管理者グループ `RAG-Admin` は引けて (`Some(true)`)、uid 55555 は「居ない」、uid 1 は「居る」と出た。試験は消した。注意: NSS のグループ名は大文字小文字を区別する (`getent group rag-admin` は空)。
- **SD-41**: 専用の passdb (一時の smb.conf) を作る本物の `smbpasswd`・`pdbedit` で、一覧・uid での削除・同期キャッシュの破棄を通すテストが dev で走る (Samba の無い環境では何もせず通る)。
- **SD-46**: 下。
- 一時の物は全部消した (Collabora の試験用コンテナ・WOPI の模擬・クライアント・dev の /root の作業ファイル)。dev に残した物は、段 6 に続いて `rag-loopback-guard` の表 (input の連鎖が増えた) だけで、セットアップが作る中身と同じ。

### SD-46: 行わない (相談)

方針は「dev で、coolwsd が編集中に CheckFileInfo を呼び直すかを確かめる。呼ばないなら、トークンの寿命を短くして再発行する」。dev の Docker の coolwsd (26.04.4.1) を、WOPI の口を模した小さなサーバーに向けた別のコンテナで動かし、WebSocket に直接つないで確かめた。結果は research の SD-46 の節に書いた。要点:

- CheckFileInfo は、文書を開いたとき (と別の参加者が加わったとき) だけで、呼び直さない。
- `access_token_ttl` を短くしても、coolwsd は期限を自分では強制しない。期限後も、そのトークンで PutFile が出る。ブラウザの `Reset_Access_Token` でトークンを差し替える口はあるが、切るのはブラウザ側の仕事で、攻撃者のブラウザは差し替えない。
- あるトークンを 401 にすると、その参加者の保存は失敗する (`saveunauthorized`) が、WebSocket は切られず、受信も編集も続く。直後に、同じ内容 (その参加者の入力を含む) が別の参加者のトークンの PutFile で保存された。つまり調査の「攻撃者の入力が他の参加者の保存に乗る」は成り立つ。
- coolwsd の管理コンソールには、1 人の参加者だけを切る命令が無い (`kill <pid>` は文書の全員を落とす)。

したがって、寿命を短くしても、攻撃者の接続は切れず、保存への混入も防げない。一方で、短い寿命にすると、正当な利用者の長い編集が保存できなくなる恐れがあり、フロントにトークンの更新を足す必要が出る。効かない案に、その費用を払う理由が無いので入れていない。plan の SD-46 の行は ⬜ のまま、確かめた結果を書いた。切るには、`/cool` の WebSocket をバックエンド越しにして、セッションの終わりで切る (大きい変更。タイルの通信がバックエンドを通る) か、WOPI の保存を触らせない別の仕組みが要る。方針を相談したい。

### 方針の表と違うところ

- **SD-40: 条件は「FS_AUTH_ENABLED=false のとき」でなく「無認証になれる構成のとき」**。設定画面から実行時に無認証へ切り替えられるため (SD-49 で、切り替えられるのはループバックの bind か `ALLOW_NO_AUTH_REMOTE` のときだけにした)、その同じ条件 (`RAG_NO_AUTH_ALLOWED`) で規則を入れる。ループバック bind の構成では、認証が有効でも規則が入る。
- **SD-40: 段 6 の確認の関数 (`start_loopback_guard`) の不具合を直した**。`nft list table ... | grep -q` は、`pipefail` 下で grep が先に抜けて nft が SIGPIPE で落ち、規則があるのに「無い」と判定していた (dev で、Ollama の表の確認が必ず失敗した)。パイプをやめた (`guard_table_has`)。段 6 の確認は静的な表だけ偶然通っていた。
- **SD-49: `FS_NO_AUTH_ALLOWED` が無い (古い backend.env) ときは「許さない」**。有効から無効への切り替えだけを断り、すでに無効のときの送り直しは断らない。
- **SD-43: 「directory_accounts のキャッシュ」は無かったので作った** (`Directory`)。掃除でなく公開の口で見る形。NSS が答えないとき (管理者グループが引けない・管理者グループの設定が無い) は、共有を配り続ける (全員が居なくなったと見なして共有が全部止まるほうが悪いため)。無認証のモード・uid 0 は見ない。
- **SD-43: 管理者の「強制ログアウト」だけでは共有は止まらない**。アカウントは IdP に残るので、共有・公開ページは動き続ける (sharing.md に書いた)。方針の「推奨」は NSS から去った場合だけ。
- **SD-48: 管理者グループが設定されていない構成は、前と同じ推測** (見つかる人が 1 人も居なければ不通とみなす) に戻る。
- **SD-42: 会話の無い要求のターンも、`active_turns` に専用の鍵で載せた** (止める口は uid だけ)。方針の「SessionBinding を持たせる」は、タスクの局所値 (`TurnControl`) で持たせた。子の委任は同じタスクで走るので引き継ぐ。
- **SD-41: 写した時刻は DB に持たず、passdb の `LCT-` (最終変更時刻) を使った**。WebDAV のサインインで毎回写すわけではない (プロセスのキャッシュが同じなら写さない) ので、使っていても 30 日で消える。SMB だけを使う人は、30 日ごとに WebDAV で 1 回サインインするか、有効化をやり直す (sharing.md)。
- **SD-45: ファイルの一覧をテストに固定した**。`ai_client` を使ってよいファイルの一覧と、その使用の前後に Qdrant・SearXNG などの名前が出ないことを検査する。

### テスト

- `app_config.rs`: SD-40 (`the_apps_ports_do_not_take_connections_from_the_lxd_bridge_where_no_auth_can_be`・確認の関数の形)・SD-49 (`the_settings_screen_cannot_turn_authentication_off_past_the_setups_checks`)。
- `no_auth.rs`・`config.rs`: SD-49 (切り替えの判定、`FS_AUTH_ENABLED` を既定にしない)。
- `directory_accounts.rs`・`auth.rs`・`shares.rs`・`pages.rs`: SD-43・SD-48 (去ったアカウントの共有・公開ページが 404、不通なら配る、1 人だけの去った利用者のセッションが切れる)。
- `persistence.rs`・`runtime.rs`: SD-42 (uid でのターンの停止、セッションが終わったらターンが止まり、書いた分を残して「停止」で保存される)。
- `smb.rs`: SD-41 (一覧の解析、対象の選び方、本物の passdb での削除)。
- `http.rs`: SD-45 (実際に送るヘッダ、`ai_client` を使うファイル)。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (1191 件通過)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`bash -n async-setup.sh`・`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`。
- **不安定なテストの修正 (段 4・5 の記録の 4 件)**。別のコミットで直した。
  - `editor_collab::only_what_an_update_changed_is_sent_on` (806f4d69): 別のテストが共同編集の上限を環境変数 `FS_EDITOR_COLLAB_MAX_BYTES` で 2,000 に下げていて、並列の 50,000 バイトの編集が「大きすぎる」になった (3 回に 1 回)。上限をスレッドごとの値にした。
  - `stores::db::holding_the_writer_is_timed_at_the_call_site`: 保持時間の記録は全テストで共有で、上位 15 件しか出さないので、負荷で押し出された。全件で見る。
  - `media_jobs::lent_slots_come_back`・`media_metadata_event_worker` の 1 件・`catch_up` の 1 件: 数十ミリ秒の幅を実時計で測っていた。`start_paused` の停止した時計にした (貸した枠の期限は `tokio::time::Instant` に)。`Cargo.toml` の dev-dependencies に tokio の `test-util` を足した (`Cargo.lock` は変わらない)。
  - `convert_broker::a_run_gets_its_files_and_gives_back_its_output` (別のコミットで直した): 子のシェルが開いている記述子を `ls /proc/$$/fd | sort -n | tr ...` で数えていたが、dash はパイプラインの両端を fork し終わるまで握っているので、`ls` がそれを数えて「0 1 2 3 4 5」になることがある。シェルだけの 1,500 回の繰り返しで 2 回出た (負荷の無いときでも)。パイプもリダイレクトも使わない `ls /proc/$$/fd` 1 本にした (3,000 回の繰り返しで常に同じ)。
  - **まだ不安定なテスト (直していない)**: CPU の負荷 8 本の下で全件を 20 回ほど流したとき、`workers::ffmpeg_worker::tests::ffmpegs_output_is_read_with_a_cap` (進捗の数値が最後の行まで届かない)・`a_concat_list_converts_nothing` (実際の ffmpeg を実時間で動かす)・`rag_index_worker::documents::tests::pdftotext_and_soffice_give_the_text_through_the_converter` が、1 回ずつ落ちた。どれも実物の子プロセスと実時間の期限に頼るテストで、負荷が無ければ通る。全件を普通に流して再現するのは editor_collab の 1 件だけだった。

### 気づいた別の問題

- **段 6 の `start_loopback_guard` の確認は、上の SIGPIPE で、セットアップの実行では Ollama の表の確認が落ちて止まったはず**だった。段 6 の次のセットアップの確かめには、この修正が要る。
- **SD-42**: ターンは `still_holds` を、各ステップと道具の前に 1 回ずつ DB から引く (同期の読み)。トークンの流れの途中は、ログアウトの通知 (`announce`) が止める。期限切れのセッションの最大の遅れは 30 秒 (再確認の間隔)。
- **SD-43**: IdP から去ったアカウントの uid を名指しした ACL・所有物は、共有以外 (FUSE・WebDAV) では残る。セッションと共有は切るが、ファイルの所有は消さない。
- **SD-41**: 管理者のパスワード変更後の passdb は、強制ログアウトをしなければ最長 30 日残る。
- **SD-40 の規則は、LXD のブリッジ以外の入り口 (例: ブリッジの NIC でコンテナが LAN に直に出ている構成) から直に届く使い方を、無認証になれる構成では止める**。通常の構成 (LXD の proxy) は影響しない。
- 段 6 の「気づいた別の問題」の「Docker のブリッジからは何も絞っていない」は、アプリの口については無認証になれる構成でも開いたまま (Collabora の戻りに要る)。
- **`api/mod.rs` の `no_auth` の旗は実行時の設定でなお変わる**: `FS_AUTH_ENABLED` を DB の値より優先するので、再起動でセットアップの値に戻る (SD-49 の意図)。

### 次のセットアップで確かめること

- **SD-40**: `nft list table inet rag_loopback_guard` に `chain input` があり、`RAG_NO_AUTH_ALLOWED` が false の構成 (リモートの bind で `ALLOW_NO_AUTH_REMOTE` 無し) では無いこと。`start_loopback_guard` がセットアップを止めずに通ること (SIGPIPE の修正)。ホストから eth0 のアドレスの 28080 が拒否されること、LXD の proxy 経由と Office (Collabora の読み書き) が今までどおり動くこと。
- **SD-49**: backend.env に `FS_NO_AUTH_ALLOWED` が出ること。`FS_ENV_DEFAULTED` に `FS_AUTH_ENABLED` が入らないこと。設定画面で認証を有効から無効にすると、リモートの bind では 403 になること。
- **SD-43・SD-48**: IdP でアカウントを無効にし、5 分後 (1 人だけのときも) にセッションが切れ、そのアカウントの共有・公開ページが 60 秒以内に 404 になること。SSSD を止めると、共有が 404 にならないこと (ログに「the directory does not answer」)。
- **SD-42**: チャットのターンの途中で、そのセッションをログアウト・強制ログアウトし、ターンが止まって書いた分が「停止」で残ること。
- **SD-41**: SMB を有効にしたユーザーを強制ログアウトし、`pdbedit -L` から行が消えること。WebDAV で 1 回サインインすると戻ること。IdP から去った人の行が 5 分以内に消えること。
- **SD-45**: SearXNG と Qdrant (のログや tcpdump) に `X-Internal-Token` が来ないこと。検索・RAG・写真検索・サービス状態の画面が今までどおり動くこと。

## 段 8: AI チャット (2026-10-10)

11 件を全部直した。medium は SD-22 と SD-23。ほかは low で、どれも「乗っ取られた AI ノード・AI ワーカー」か「プロンプトインジェクション」が、読み取りの確認 (SR-25) や「読んだ後の検索の確認」(SC-51) をくぐる経路の穴。
共通部品 5 (上限付きの HTTP の本文の読み) は SD-23 で作り、段 9 の SD-28 で使う。
SD-66 は SD-67 より先に直した (編集のエラーに本文が入らなければ、SD-67 の経路の大半が閉じる)。SD-46 の行は段 7 から変わらず ⬜ (相談待ち)。

| SD | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SD-23 | 327bfd9f | `read_capped` を `common/http.rs` に移し、`ByteLineBuffer` に 1 行の上限を持たせた。LLM の応答のストリームは、1 行 8 MiB・全体 32 MiB・1 イベント 1024 行を超えたら要求を切ってエラーにする。失敗の本文は 64 KiB まで、非ストリームの本文は 16 MiB までしか読まない。`raw_chunks` は誰も中身を読まないので、件数だけ持つ | `common/http.rs`・`common/byte_lines.rs`・`common/openai_compat.rs`、`ai_chat/ollama.rs`・`openai.rs`・`model_pull.rs`・`status_payload.rs`、`rag_index_worker/backend.rs` |
| SD-72 | 0abc080c | `openai_compat::client()` にも `redirect::Policy::none()` を付けた。3xx はほかの HTTP エラーと同じエラーになる。行のサーバーが乗っ取られても、3xx でバックエンドの要求 (307/308 は本文ごと) が主ノードのループバックへ向かない | `common/openai_compat.rs` |
| SD-22 | 058b2bc6 | `run_code` の図は、モデルのコードが書いたバイトなので、そのままモデルの行へ送っていた。ほかの画像の入力と同じく、変換器が復号して符号化し直したコピー (`image_copy`) だけを渡す。画像の直接入力を切っていれば渡さず、変換できない図 (画像でない物・SVG・上限を超える物) は画面にだけ出し、結果の本文にその枚数を書く | `ai_chat/run_code.rs`・`ai_chat/fs_helpers.rs` |
| SD-68 | 00847887 | 画像の説明の代わりの候補から、選んだ行以外の `confirm_reads` の行を外した。別のノードの行へ、画像とモデルの書いた query をカード無しで送らない (`task` の委任と同じ扱い)。外すと候補が無いときは、画像を説明できないと答える | `ai_chat/provider.rs` |
| SD-65 | a27340ff | 「この会話は読んだ」を、保存の形 (隠しの続き・添付の有無など) から推し量るのをやめ、会話の印 `ai_chat_sessions.has_read` (マイグレーション 0007) で持つ。添付のあるターンとカードに答えるターンは始めに、読んだターンは終わりに立て、下ろさない。今ある会話は、形跡があれば 0007 で立てる | `stores/ai_chat_store.rs`・`stores/db.rs`・`stores/migrations/0007_ai_chat_session_read.sql`、`ai_chat/approval.rs`・`persistence.rs`・`runtime.rs` |
| SD-71 | 4c8b400f | 承認した操作の結果の記録 (続きのターンで渡す物) は、全体で 1,000 件を分け合っていて、1 人がカードを作り続けると他の利用者の結果が押し出された。1 人 200 件 (`RUNS_PER_USER`) までにし、あふれたらその利用者の古いものだけを消す | `ai_chat/followup.rs` |
| SD-66 | 32731377 | 編集の道具の失敗のうち、ファイルの中身から成るもの (一致しない・複数に一致する・変わらない・行範囲の外・`expected_text` の不一致・空ファイルへの範囲) は、読み取りを確かめる行には、本文も行番号も件数も種類の差も無い固定の文 (`EDIT_NOT_APPLIED`) だけを渡す。「本文を含むか」は、エラーを作る所の型 (`EditError` の `file_free`) で持つ。ツールの結果の `content`・`error` のほか、`failed_calls` (次のツールメッセージの `workflow_state`)・再試行の催促 (`retryable_tool_error_reprompt`)・未完了の催促 (`unfinished_work_reprompt`)・同じ引数の拒否 (`RepeatGuard`) の 4 か所は、失敗を覚える 1 か所 (`ChatSessionState::note_failed_call`) が `ToolResult::error_for_model` を引いた同じ文を覚える。親の loop と子の loop の両方がここを通る。画面とログは全文のまま。SC-57 の `without_quoted_file_text` (文の頭で見分けていた) は無くした | `ai_chat/fs_helpers.rs` (`EditError`)、`ai_chat/mod.rs` (`ToolResult::err_of_file`・`error_for_model`・`note_failed_call`)、`ai_chat/prompt.rs`・`runtime.rs`・`subagent.rs`・`tools.rs`・`operations.rs` |
| SD-67 | 8e80342e | `tool_reads` (「読んだ」に数える呼び出し) に `edit_file_lines`・`edit_file_replace`・`write_file` を足した。編集の道具の失敗が本文を引用する行 (読み取りを確かめない行) でも、そのあとの `web_search` がカードになる。`delete_file` は引用しないので数えない | `ai_chat/approval.rs` |
| SD-69 | 8e80342e | 子の読み取りのカードは、承認した結果が続きのターンで渡る行 (親の行) の名前と `chat_model_id` を出す (親の行が見つからなければ子の行)。親が確認しない行で子だけが確認する行のときは、文面も「サブエージェントの行は…。確認すると結果はこの会話のモデルに渡ります」にした | `ai_chat/approval.rs` (`read_confirmation_card_seen_by`)、`ai_chat/subagent.rs` (`SubagentRun.parent_row`) |
| SD-73 | 8e80342e | 読み取り・検索・委任の「常に許可」の鍵に、結果を見る行の id を入れた。`read_tool:<行>:<ツール>`・`web_search:<行>`・`task_delegate:<行>` (`row_approval_key`、行は並べ替えて `+` でつなぐ)。親の loop は親の行、子の loop は親の行と子の行 (カード無しなら子のモデルも結果を読むため)、委任は確認する子の行と親の行。裸の種類 (`read_tool:read_file`・`web_search`・`task_delegate`) は効かなくなる。承認した委任の実行が自分の中でカードを作り直さないよう、1 回限りの印 `task_delegate_approved` を別に持つ。フロントは、会話か選んだモデルが替わると、行の入った鍵だけを忘れる (`dropRowScopedKeys`) | `ai_chat/approval.rs`・`subagent.rs`、`apps/frontend-web/.../AIChat.tsx`・`operationFollowUp.ts` |
| SD-70 | 347dfc91 | 承認した結果は、カードの道具 (読み取りと検索はその道具、委任は `task`、ほかは種別) を呼んだ assistant のメッセージと、その結果の tool のメッセージの組にして、履歴のあと・利用者のメッセージの前に合成する。道具の名前は引数の `tool`、引数は `arguments` で、行の id などカードが持つ固定の欄はモデルに見せない。履歴の最後が、その依頼を出した assistant のメッセージなら、呼びをそれに足して役の順を保つ。今ターンに保存した固定の文 (`system`) は結果のあとへ動かす。利用者のメッセージには、利用者が送った文だけが残る (保存の `model_content` も同じ) | `ai_chat/followup.rs` (`OperationFollowup`・`splice_into`)・`runtime.rs` |

### 方針の表と違うところ

- **SD-73: 「会話かモデルを替えたら消す」は、行の入った鍵だけを消す**。書き込みや MCP の鍵 (`write_file`・`mcp_call:<サーバー>/<ツール>`) は、これまでどおりページを開いている間残す。行を鍵に含めたので、これらを消さなくても行をまたいで効かず、消すのは念のための 2 重の備え。全部消すと、長い編集の途中で会話を行き来しただけで書き込みの許可が消える。
- **SD-73: 子の読み取りの鍵は、親の行だけでなく子の行も含める**。方針は「行の id」だが、子が親の行で確認しない行なら、「常に許可」のあとは子のモデルがカード無しで結果を読む。親の行だけを鍵にすると、親の行への許可が子の行の読み取りまで通してしまう。
- **SD-69: 子の行が確認する行で、親は確認しない行のときも、親の行の名前を出す**。結果が渡るのは、承認の後の親の行だから。
- **SD-70: 承認した結果は、以後のターンの履歴に戻らない**。前は利用者の行の `model_content` に結果ごと入り、以後の全ターンに user の文として残っていた (これが問題だった)。ふつうの tool 呼び出しの結果も履歴には戻らず (履歴は役と本文だけ)、その回の最終回答が残るので、同じ扱いにした。以後のターンで読んだ中身が要るなら、読み直す (確認する行ならカードが出る)。
- **SD-70: 固定の文 (`system`) のほうの言い回しを、「次の user メッセージにあります」から「直前の tool の結果にあります」に変えた**。履歴に残る文なので、ここだけ古い書き方が残らないようにした。
- **SD-66: 承認したあとの実行 (`execute_edit_operation`) の失敗は、モデルの行を問わず固定の文にした**。結果は画面とモデルに同じ文で出る。カードを作った時点と同じ内容のはずなので、ここで落ちることはまれ。
- **SD-66: 引数が足りない・`search` が空のような、ファイルの中身から成らない失敗は、これまでの文のまま**。ファイルについて何も言わない文で、成否の差も無い。

### テスト

- SD-66: `fs_helpers.rs` の `a_miss_of_the_file_has_one_sentence_that_holds_nothing_of_it` (一致しない・複数・変わらない・`expected_text` の不一致・範囲の外・変わらない行置換・空ファイルのどれも同じ文で、数字も本文も無いこと。ファイルに触れない失敗は固定の文を持たないこと)。`prompt.rs` の `a_miss_of_the_file_reaches_the_model_as_one_sentence_in_every_place` (読み取りを確かめる行と確かめない行で、ツールのメッセージ・`RepeatGuard` の拒否・未完了の催促・再試行の催促の 4 か所に、固定の文だけ/全文だけが入ること)。
- SD-67: `approval.rs` の `a_search_after_a_read_waits_for_the_user` に、編集の道具 3 つが「読んだ」に数えられ、`delete_file` は数えられないことを足した。
- SD-69・SD-73: `approval.rs` の `a_childs_read_card_names_the_parents_row_and_is_keyed_by_the_rows` (カードが親の行を名指し、鍵が親と子の行の並びによらず同じで、別の親の行・別の子の行・親だけ・古い鍵では出ること)。`a_search_after_a_read_waits_for_the_user` (検索の鍵は行ごとで、別の行や裸の種類では出ること)。`subagent.rs` の `a_task_to_a_row_that_confirms_reads_is_a_card` (委任の鍵は親の行と確認する子の行、別の親・別の子・裸の種類では出ること、承認した委任の実行がカードを作り直さないこと)。フロントは `approvalCard.test.tsx` の `dropRowScopedKeys` (行の入った鍵だけが消え、MCP と書き込みの鍵は残ること)。
- SD-70: `followup.rs` の `a_result_goes_to_the_model_as_a_tools_answer_not_as_the_users_words` (結果に `ユーザー依頼:` と書いても tool の役の中にしか無いこと、道具名と引数が読んだ物であること、カードの固定の欄が出ないこと、直前の assistant に呼びが入って役の順が `system, user, assistant, tool, system` になること、履歴が無いときは assistant を足すこと)。`a_followup_is_built_by_the_server_from_what_it_ran` は `OperationFollowup` に合わせて直した。
- SD-22: `run_code.rs` の `the_model_is_shown_a_converted_copy_of_a_figure` (画像でない物は偽の `.png` も渡さず、本物は変換器の JPEG が渡ること)。SD-23: `ollama.rs`・`openai.rs` の `an_endless_reply_is_cut_off_with_an_error` と `byte_lines.rs` の `a_line_without_an_end_stops_at_the_limit`、`http.rs` の上限付きの読みのテスト。SD-65: `the_read_flag_is_kept_and_the_migration_fills_it_in` (ストア)・`a_conversation_that_read_is_remembered_by_its_flag` (`approval.rs`)。SD-68: `an_image_does_not_go_to_a_row_that_confirms_reads`。SD-71: `one_users_cards_do_not_push_out_anothers_results`。SD-72: `the_client_does_not_follow_a_redirect`。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (1205 件通過、2 件は無視の印つきで前から)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`。フロントは `corepack pnpm test` (148 ファイル・1467 件)・`tsc -b`・lint (error 0、warning は既存の any)。設定・async-setup.sh は触っていない。

### 気づいた別の問題

- **承認した結果が履歴に戻らなくなった (SD-70) ので、「さっきのファイルの 2 段落目は」のような後の質問は、読み直しになる**。確認する行ではまたカードが出る。結果を履歴に残すなら、assistant の行に tool の組として保存する設計が要る (履歴が役と本文だけの今の作りでは大きい)。
- **`write_file` は新しいファイルの作成でも「読んだ」に数える** (SD-67)。作成では何も引用しないので、そのあとの `web_search` が余分にカードになることがある。引き当てるには呼びの結果を見る必要があり、保守側に倒した。
- **古いブラウザのタブは、裸の種類を「常に許可」の鍵として送る** (`read_tool:read_file` など)。サーバーは効かせないので、カードが出るだけ。
- **`retryable_tool_error_reprompt` は `failed_calls.last()` の引数 (`search`・`replacement`、モデルが書いた物) をそのまま渡す**。ファイルの中身ではないが、モデルが書いた文字を `user` の役で渡す経路で、ほかの「結果を user の役で渡す」ものの残りになる。

### 次のセットアップで確かめること

- **SD-65**: 稼働中のバックエンドは作り直していないので、マイグレーション 0007 (`ai_chat_sessions.has_read`) は dev の DB に未適用。次の起動で入り、既存の会話の印が、添付のある・読み取りの続きがある会話だけに立つこと。
- **SD-66・SD-73・SD-70 の実機**: 別のノードの行 (読み取りを確認する行) で、(1) `edit_file_replace` を外れる引数で呼ばせたとき、ツールの結果にファイルの行が出ないこと、(2) `read_file` のカードを「常に許可」にして、別の行に替えると同じ `read_file` がカードに戻ること、(3) カードを承認した続きのターンのログ (`log_chat_trace` の `llm_input`) に、assistant の `tool_calls` と tool のメッセージの組が出て、user のメッセージが `ユーザー依頼:` だけであること。Ollama (gemma4:e4b) と llama-server の両方で、承認の続きが続くこと (assistant の直後の `system` の位置は、ここまで実機で試していない)。

## 段 9: 写真 (2026-10-10)

SD-25・SD-29・SD-24・SD-78・SD-26・SD-27・SD-28・SD-75・SD-76 の 9 件を直した。バックエンドだけで閉じる。マイグレーションは 0008 と 0009。
根は 2 つ。1 つは「バックエンドが 2 つ以上だと、写真の ino が大域の番号になり、写真の DB の `inodes` に行が無い」(SD-25・SD-29)。写真の行に持ち主の uid を持たせて、この構成でも持ち主で決められるようにした。もう 1 つは「可視性で絞る前に LIMIT・OFFSET や上位 N 件を切る」(SD-24・SD-76・SD-78・SD-75)。切る前に、見える物だけに絞った。
SD-25 を SD-29 より先に直した。共通部品 5 (上限付きの HTTP の本文の読み) は、段 8 の SD-23 の `common/http.rs` の `read_text_capped`・`read_error_body` を SD-28 で使った。

| SD | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SD-25 | f0731403 | `photo_assets.owner_uid` を足し (マイグレーション 0008。今ある行は `inodes` の uid から埋める)、写真を登録するとき (`upsert_asset`) にファイルの inode の uid を入れる。顔のクラスタの持ち主 (`photo_owner_uid`) は、写真の DB に inode があればその uid、無ければこの列。持ち主の分からない写真の顔は、どのクラスタとも照合せず、新しいクラスタを作る (`owner_uid IS ?` をやめて `=` にした。NULL どうしが全員の NULL のクラスタと照合していた)。列は、起動時の走査 (変わっていない写真の分) と、chown の `AclUpdated` (写真の行の持ち主だけを更新する軽い処理) でも追う | `stores/migrations/0008_photo_asset_owner.sql`・`stores/db.rs`、`stores/photo_store/{mod,assets,faces}.rs`、`workers/photo_event_worker.rs`、`api/photos/assets.rs` |
| SD-29 | 3076f11e | 可視性の述語 (`push_asset_visibility_predicate`) が、写真の DB に inode の無い写真を、行が記録した持ち主が呼び手なら見えるとして SQL で決める。呼び手に判定を返す「別のバックエンドの写真」(`undecided_by_sql`) は、inode が無く、かつ呼び手の物でない写真だけになった。数える・集計・顔の絞り込み (`clusters_with_visible_assets` ほか 5 か所) も同じ条件。公開共有の顔クラスタの一覧は、ページの各クラスタごとに `asset_gate` を作り直し、共有の写真を探し直していた (最大 500 回) のをやめた。要求の始めに 1 回作る門が共有の規則そのものなので、返るクラスタには共有の見せる写真が必ずある。この一覧と、顔の一覧・人物の集計は、重い読みの門 (`share_heavy_read`) と作業スレッドの中で行う | `stores/photo_store/{assets,faces}.rs`、`api/shares.rs` |
| SD-24 | 3076f11e | `list_faces_for_cluster` に `AssetGate` を渡し、`f.asset_id IN (門を通る写真)` で絞ってから LIMIT・OFFSET を切る。ログイン済み (`list_cluster_faces`) と公開共有 (`list_public_photo_cluster_faces`) の 2 本。公開のほうは、ページが空のとき (最後のページの先か、見える顔が 1 つも無いクラスタか) だけ、offset 0 の 1 件を引き直して 404 と空のページを分ける | `stores/photo_store/faces.rs`、`api/photos/faces.rs`、`api/shares.rs` |
| SD-78 | 38760659 | `resolve_people` に、呼び手に見える人物の id の集合を渡し、`id IN (json_each)` で絞ってから 20 件を切る。ログイン済みは `visible_people` の結果から、共有は共有の人物の一覧 (`summaries`) から集合を作る | `stores/photo_store/people.rs`、`api/photos/assets.rs`、`api/shares.rs` |
| SD-26 | 38760659 | 人物の名前の一意性を (作った人, 正規化した名前) ごとにした (マイグレーション 0009: `photo_people` を作り直し、`UNIQUE(normalized_name)` を `UNIQUE INDEX (COALESCE(created_by, -1), normalized_name)` に)。作成は作った人を INSERT と同時に記録する (前は作った後に `set_person_creator`)。名前の衝突は、API が先に「同じ作成者の、呼び手に見える人物」の中で調べ、通らなければ 409 `A person with that name already exists`。インデックスの制約違反は `PersonNameTaken` にして同じ 409 に畳む。SQLite の文は返さない | `stores/migrations/0009_person_name_per_creator.sql`・`stores/db.rs`、`stores/photo_store/{mod,people}.rs`、`api/photos/people.rs` |
| SD-27 | a59e4213 | `AssetsMoved` の見える件数を数えるのをやめ、全員に合図だけ (`count: 0`) を流す。公開共有の根の外の移動は、これまでどおり共有の聞き手に届かない。ログイン済みの写真の SSE は 1 人 16 本まで (17 本目は 429)。本数は SSE が終わると戻る | `api/photos/events.rs`、`common/event.rs` |
| SD-28 | ce319ea9 | 解析 (1 枚・バッチ) と語の符号化の応答は `read_text_capped` (16 MiB) で読み、失敗の本文は `read_error_body` (64 KiB) で読む。保存の前 (`apply_index_result` の始め、書き込みの鍵を取る前) に `PhotoIndexResult::check` で、画像・顔・動画の瞬間の埋め込みを 1〜4096 次元で有限に、顔を 256 件まで (検出器の順の先頭から)、顔の箱を画像の中 (0〜1 の比率) に、動画の瞬間を 512 件までに、ハッシュの長さを 128 字までに絞る。次元が合わない埋め込みは結果ごと拒む。語の符号化のベクトルも 4096 次元まで。Ollama の `/api/ps` の読みにも上限を付けた | `common/photo_embedding.rs`、`workers/photo_index_worker.rs`、`stores/photo_store/{mod,assets}.rs` |
| SD-75 | 24b3599d | 類似グループの候補を、基点の写真の持ち主 (`photo_owner_uid` と同じ規則) の写真に限る。持ち主の分からない写真にはグループを作らない。候補は基点の時刻に近い順で 200 件 | `stores/photo_store/similarity.rs` |
| SD-76 | 24b3599d | 公開共有の検索は、言葉があるとき、共有が見せる写真 (門を通る物) の ino と uuid を、CLIP の Qdrant の絞り (`ino` の `any`) と字幕・OCR の検索の絞り (`uuid` の `any`) に名指しする。上位 300 件と、CLIP の足切りの中央値は共有の中で決まる。共有の写真が 3,000 枚を超えるときは、名指しせずに従来どおり (作成者のライブラリ全体から取って、あとで範囲で絞る) | `api/photos/search_unified.rs`、`api/shares.rs`、`ai_chat/rag_search.rs`、`stores/photo_store/assets.rs` |

### 方針の表と違うところ

- **SD-25: 持ち主の列は、写真の DB に inode があるときは使わない**。方針は「クラスタの照合と可視性の判定はこの列で行う」だが、inode が実際の持ち主なので、行があればそちらを正にした (chown が `photo_assets` に届く前でも、1 バックエンドの構成ではこれまでと同じ結果になる)。列を使うのは inode の行が無い写真 (複数バックエンド) だけ。列は `AclUpdated` と起動時の走査で追う。
- **SD-25・SD-26: マイグレーションの番号は 0008・0009**。方針は 0007 だが、0007 は段 8 の SD-65 が使った。
- **SD-25: 持ち主の分からない写真は、「持ち主が NULL のクラスタと照合しない」だけでなく、どのクラスタとも照合しない**。方針の言い方では NULL の持ち主の写真どうしが 1 つのクラスタに入り続ける。新しいクラスタ 1 つに 1 つの顔になり、その持ち主が分かるまで (起動時の走査か次の更新) 顔の解析をやり直さないかぎり増えるだけだが、他人の顔と混ざるよりよいと判断した。
- **SD-29: 公開の口の SQL の判定は、写真を登録した持ち主が共有の作成者のときだけ**。作成者でない人の写真 (ACL で作成者に見える物) は、複数バックエンドでは引き続き写真ごとに `get_inode` で判定する。ただし判定は作業スレッドと重い読みの門の中で、門は要求ごとに 1 回。
- **SD-29: 重い読みの門に出したのは、顔クラスタの一覧と顔の一覧、人物の集計**。方針は「公開の口の残りの走査」。アルバムの共有の他の一覧は、段 3 の SD-14 で出した。
- **SD-27: 数えるのをやめ、数える形は作らなかった**。方針は「数えるなら…」の選択。件数はギャラリーが読まない (再読み込みの合図だけ) ので、やめるほうを取った。副作用: 「見える写真が 1 枚も無い人は、フォルダの移動を聞かない」(SC-64) も無くなり、全員が (パスも件数も無い) 合図を受ける。受けたギャラリーは一覧を引き直すだけで、見える物は変わらない。
- **SD-26: 衝突の判定は「同じ作成者の人物のうち、呼び手に見える物」**。作成者が記録されていない人物 (前の版が作った物) は 1 つの作成者として扱う。呼び手に見えない同名の人物に当たったときも、インデックスが同じ 409 を返すので、そのときだけは見えない人物の存在が分かる。見えない人物が同じ作成者の物で、呼び手がそれを書ける (改名の対象の人物の作成者が別人) 場合に限る狭い経路で、管理者は全部見える。
- **SD-76: 小さな共有の CLIP の足切りは、床だけ**。方針は「足切りの中央値も範囲の中で取る」。共有の写真が 600 枚 (深さ 300 の 2 倍) より少ないと、候補の半分は検索に関係のある写真で、中央値が基準線にならず、最良の物の上に足切りが上がる (`search_unified.rs` の `clip_candidates` のコメントにある、種類を絞ると 10 本中 8 本のクエリで CLIP が空になった 2026-09-28 の dev の実測と同じ)。そのため 600 枚以上の共有だけ中央値の倍率を使い、それより小さい共有は床 (`PHOTO_SEARCH_CLIP_MIN_SCORE`、0.06) だけで切る。小さい共有では CLIP の裾に関係の薄い写真が増えるが、順位は変わらない。
- **SD-76: 3,000 枚を超える共有は直っていない**。Qdrant に名指しする ino・uuid が数十万字になるため。この大きさでは従来どおり、作成者のライブラリ全体の上位 300 件から共有の範囲を絞る。

### テスト

- SD-25: `photo_store/mod.rs` の `a_photo_on_a_second_backend_keeps_its_owner_for_its_clusters` (複数バックエンドの大域の ino で、持ち主ごとにクラスタが分かれ、同じ持ち主は 1 つに入り、持ち主の分からない写真は他と混ざらず、そのクラスタの持ち主が NULL であること)、`the_owner_of_a_photo_row_follows_the_file` (chown の更新、一致していれば書かないこと、持ち主を持たない保存で消えないこと)、`the_migration_fills_in_the_owner_from_the_inode` (0008 の埋め戻し)。
- SD-29: `a_photo_on_a_second_backend_is_judged_by_its_recorded_owner` (集計の `visible` と `foreign` の分け方、門を通した一覧に、自分の写真と、呼び手が通した他人の写真だけが出ること)。
- SD-24: `a_page_of_a_clusters_faces_counts_only_the_faces_the_gate_shows` (見えない顔を挟んでも、1 件ずつの offset に隙間が無く、最後の先は空)。
- SD-78: `the_people_a_word_names_are_cut_from_those_allowed` (他人の 25 人が先に並んでも自分の人物が 20 件に入ること)。`underscores_and_percents_in_a_search_match_themselves` は新しい引数に合わせた。
- SD-26: `a_name_is_taken_per_creator` (別の作成者は同名でよく、同じ作成者は `PersonNameTaken`、改名も同じ、作成者の無い人物は 1 つの空間)、`a_person_name_is_refused_only_for_the_same_creators_people` (API: 別の人の同名は作れる。同じ人の同名は 409 と固定の文)。`stores/db.rs` の `rebuilding_the_people_table_keeps_what_references_it` (人物と、それを参照する 3 つの表の行がそろったまま残り、カスケードが働き、外部キーが戻り、名前が作成者ごとに一意なこと)。
- SD-27: `photo_event_stream` まわりの `library_news_reaches_listeners_without_the_librarys_numbers` を、全員に `count: 0` で届き、共有の根の外の移動は聞き手に届かない形に直した。`events.rs` の `a_user_keeps_a_bounded_number_of_streams` (2 本まで、3 本目は 429、別の利用者は別、閉じると戻り、何も残らないこと)。
- SD-28: `photo_store/mod.rs` の `an_index_result_is_held_to_what_a_model_could_send` (顔 256 件で切れ、範囲外・NaN の箱の顔が落ち、空・長すぎ・NaN の埋め込みは結果ごと拒まれ、動画の瞬間 512 件・ハッシュ 128 字を超えると拒まれ、ストアが書く前に拒むこと)、`photo_index_worker.rs` の `an_endless_analysis_reply_is_refused` (果てしない応答が上限で拒まれること)。上限付きの読み自体のテストは段 8 の `http.rs`。既存の `manual_face_work_follows_the_face_not_the_detector_order` は、画像の外へはみ出す箱 (0.9 + 0.2) を使っていたので 0.75 に直した。
- SD-75: `a_similarity_group_holds_one_owners_photos` (別の持ち主の写真・持ち主の分からない写真が入らず、別の持ち主には相手が無いこと)。
- SD-76: `search_unified.rs` の `the_clip_filter_can_hold_the_search_to_a_set_of_photos`、`rag_search.rs` の `the_prefilter_can_hold_the_search_to_a_set_of_files` (`ino`・`uuid` の `any` が `must` に入り、ACL とモダリティの形は変わらないこと)、`photo_store/mod.rs` の `the_photos_of_a_scope_are_named_unless_there_are_too_many` (門を通る写真の名指しと、上限を超えたら `None`)。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (1229 件通過、2 件は無視の印つきで前から)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`。設定・async-setup.sh・フロントは触っていない。最後に全件を流したときは、同時に別の段が async-setup.sh を書き換え中で、それを読む `common::app_config::tests::ollama_runs_in_the_ai_units_sandbox` と `common::convert_broker::tests::the_setup_makes_the_broker_named_here` が落ちた (この段の変更とは無関係)。
- 実機 (dev) では、新しいバイナリを入れず (稼働中のバックエンドは再起動しない)、dev の DB の複製 (`/root` に backup、確認後に消した) にマイグレーション 0008・0009 の SQL を流して確かめた: 780 枚の写真すべてに `owner_uid` が入ること、人物の表の作り直しのあとで 4 つの表の行数が変わらず、外部キーの検査が空であること、2 本のインデックスができること。一覧・顔クラスタ・検索の API は、新しいバイナリで動かしていないので確かめていない。

### 気づいた別の問題

- **dev の DB は 0001 の書き換えに追いついていない**。稼働中の DB は `user_version` 3 で、`photo_people.created_by` (SR-22) も `inodes.content_writer_uid` (SR-12) も無い。方針 (稼働系は dev だけ、壊して作り直す) どおりなら次のセットアップで作り直されるが、作り直さずに新しいバイナリを起動すると、0009 が `created_by` を写せず起動に失敗する (0001 に書き足した列は、番号付きのマイグレーションでは入らない)。そのまま起動する前に、DB を作り直すか、`photo_people.created_by` を足すこと。
- **マイグレーション 0009 は、外部キーを切って表を作り直す初めての物**。`db.rs` の実行側に `REBUILDS_REFERENCED_TABLES` (番号と、参照している表) を足した。`PRAGMA foreign_keys` はトランザクションの中では変えられないので、その番号のあいだだけ外から切って、コミットの前に参照している表を `foreign_key_check` で調べ、戻す。以後、`ON DELETE CASCADE` で参照される表を作り直す移行は、ここに足す。
- **複数バックエンドの構成のフォルダの写真共有は、写真を 1 枚も出さない** (`photo_asset_view.virtual_path` が空になるため、範囲 `Directory` が何にも当たらない)。調査の SD-29 に「機能の問題」として書かれていた物で、この段では直していない。
- **複数バックエンドの構成では、今ある写真の顔クラスタは持ち主 NULL のまま**。0006 が `inodes` から埋められなかった物で、0008 は写真の行を埋めるだけ。顔の解析をやり直すと新しい持ち主のクラスタに入る。古い NULL のクラスタは名前と別名を持ったまま残り、誰のクラスタにも照合されない。
- **今ある類似グループには、別の持ち主の写真が混ざった物が残る** (SD-75)。次にその写真が更新されるまで、1 回作られたグループは変わらない。応答の `rank` の欠番や PATCH の 403 は、その混ざった物でだけ起こる。グループを作り直す入口 (`refresh_similarity_for_asset_by_id` の全件版) は、この段では足していない。
- **公開共有の SSE の `photo_event_as_seen_by` を、SD-27 で全員に同じ合図にした**ので、`AssetsMoved` の `count` は常に 0 になる。フロントの型 (`count: number`) は残っている。

### 次のセットアップで確かめること

- **マイグレーション 0008・0009**: 稼働中の dev のバックエンドは作り直していない。次のセットアップで DB が作り直されるなら、新しい DB が 0001〜0009 を通ること (`user_version` 9)。作り直さずに起動するなら、上の「気づいた別の問題」の `created_by` を先に足すこと。
- **複数バックエンドの構成の実機**: dev は object 1 つなので、SD-25・SD-29 の経路は実機で通っていない。fs か gdrive のバックエンドを足した環境で、(1) 2 人が同じ人物の写真を上げても顔のクラスタが分かれること、(2) 自分の写真だけの一覧・顔クラスタ・検索が、写真の枚数によらず速いこと、(3) アルバムの共有の顔クラスタの一覧が重くならないこと。
- **公開共有の検索**: 共有の写真が 600 枚より少ない共有で、言葉の検索が (CLIP の床だけの足切りでも) 順位として妥当なこと。AI の検索が有効な共有で、`RUST_LOG=fs=debug` の `photo search relevance cut` の `total` が、共有の枚数以下になること。
- **写真のギャラリー**: フォルダの名前を変えたとき、ギャラリーが一覧を引き直すこと (`assets_moved` の合図は残っている)。同じ利用者のタブを 17 個開くと、17 個目の SSE が 429 になること。

## 段 10: ストレージ・FUSE (2026-10-10)

SD-55・SD-56・SD-57・SD-58・SD-59・SD-54 の 6 件を直した。6 件とも low。
FUSE・fs バックエンド・WebDAV・Google Drive・AI ユニットの置き場と、触る場所はばらばらだが、根は「ストレージの側が、中の名前・リンク・親・置き場を、自分が決めたとおりと信じている」ことである。
SD-58・SD-59 は Google Drive の経路で、実機の Drive は無い。dev の FakeDrive (ローカルの HTTP サーバーの模擬) で確かめた。
SD-54 は `async-setup.sh` のユニットが変わる。

| SD | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SD-55 | 8d8347ea | `MetadataStore::refresh_visibility_above(ino)` を足した。`ino` が名前を持つ全てのフォルダ (ハードリンクなら名前ごと) から可視性の索引を計算し直し、変わったところだけ上へ進む。ACL・所有者を変える 4 つの入口 (Web の `apply_acl_update`、FUSE の `setxattr(system.acl)`・`removexattr(system.acl)`・`setattr` の chown/chmod) は、`inode.parent_id` (最初の名前の親) でなく、これを呼ぶ | `common/metadata.rs`、`stores/metadata_store_sqlite.rs`、`storage/routing_metadata_store.rs`、`storage/object_storage_backend.rs`、`vfs/def.rs`・`xattr.rs`・`attr.rs`、`api/files.rs` |
| SD-56 | 8d8347ea | fs バックエンドの `save_inode` は、モードが今のファイルのものと違うときだけ chmod し、その前に `may_write` (リンク数 2 以上・set-user-ID・set-group-ID) を通す。断ったら `PermissionDenied`。FUSE の `setattr` は、これを `EPERM` で返す (今までは chmod の失敗を黙って成功にしていた) | `storage/local_fs_backend.rs`、`vfs/attr.rs` |
| SD-57 | 0727b7d4 | dead property の名前の表を `dead_property_name_allowed` 1 か所にし、PROPPATCH と FUSE の setxattr (`xattr_name_allowed`) と PROPFIND の読み (`parse_dead_prop_xattr_key`) が同じ表を引く。`DAV:` は `displayname` だけ、`xml` と `xmlns` の名前空間は不可 | `api/webdav.rs` |
| SD-58 | f5ed0fec | inode の親は、マウントの内側と確かめた親だけにする (`inside_parent`)。`get_inode`・`open` は、Drive の今の親を見て、内側でなければ対応を忘れて `None`・`ENOENT`。`list_entries`・`parent_drive_id`・移動先の親・`truncate`・`materialize`・`get_local_path`・`remove_inode_data` が引く ino も、内側と確かめた id に限る (`inside_id_for_ino`)。内側の確認は 60 秒覚える | `storage/google_drive_backend.rs` |
| SD-59 | f5ed0fec | 項目名は、一覧にも inode にも `display_name` を通す。素直な 1 要素 (`validate_component_name` が通るもの) はそのまま。`/`・`\`・制御文字は `_` に、空・`.`・`..` は `_` に、長いものは切り、後ろに Drive の id の先頭 8 字を ` (…)` で付ける。`lookup` は一覧から引くので同じ写像になる | `storage/google_drive_backend.rs` |
| SD-54 | 3fdad216 | AI のユニットが隠す置き場を、ユニット本体から drop-in (`<ユニット>.service.d/storage-hide.conf`) に移した。置き場は、入っているディレクトリごと空の tmpfs で隠す (`unit_may_hide_parent`: 場所の表の中で、ユニットが使うものを含まず、その中にも無く、実在するもの)。データベースのファイル・表に無い場所は名前 (`InaccessiblePaths=-`) で隠す。セットアップが `/usr/local/lib/rag-system/apply-storage-hide` (同じ関数を `declare -f` で写したもの) を入れ、バックエンドが設定の保存のときと起動のときに、`FS_BACKENDS` などを環境に入れて動かす。drop-in が変わったユニットは `try-restart` する | `async-setup.sh`、`common/ai_unit_storage.rs` (新規)、`api/config.rs`、`main.rs`、`common/app_config.rs`、`common/converter.rs`、`docs/setup.md` |

### 仕組みの要点 (SD-54)

- **drop-in の対象**: ollama・rag-llama-embedding・rag-index-worker・rag-yomitoku・rag-face・rag-clip・rag-whisper・`rag-convert@`。ユニットが無い物 (AI ノードのバックエンドの側など) は飛ばす。`ai_unit_sandbox_lines` は隠す行を持たなくなった (引数が 3 つになった)。
- **道具**: `apply_storage_hide [--restart] [ユニット…]`。`flock` で直列にし、drop-in の中身が変わった物だけ書き (一時ファイルから `mv`)、`daemon-reload` する。`--restart` のときは、変わったユニットのうち実行中の物を `try-restart` する。`rag-convert@` は実行のたびに起動するので、`daemon-reload` だけで足りる。
- **同じコードを 2 か所で動かす**: セットアップは `write_systemd_services` の中でユニットを書いた後に `apply_storage_hide` を呼び (起動し直しなし。ユニットはこの後に起動する)、Ollama は `install_ollama` の中で `apply_storage_hide ollama` を呼ぶ。バックエンドの側は、入れた道具を `--restart` 付きで動かす。道具は関数の写しなので、2 つがずれない。
- **バックエンドの側**: `common/ai_unit_storage.rs`。設定の保存 (`PATCH /config`) とバックエンドの起動のたびに、自分の thread で道具を動かす。動いている間に来た要求は、待っている物を置き換える (最新の設定だけが要る)。道具へ渡す環境は `process::clear_environment` で空にし、`FS_BACKENDS` (置き場のパスだけ。Google の鍵は入れない)・`FS_MOUNT_POINT`・`FS_SYSTEM_CONFIG_DB` だけを足す。道具が無い (セットアップの前・AI ノード) ときは何もしない。

### 方針の表と違うところ

- **SD-55: ディレクトリの ACL・所有者を変えるときも、同じ入口を呼ぶ**。ディレクトリの親は 1 つなので結果は今までと同じ。ファイルだけを分けると、呼び手が種類で分岐することになる。
- **SD-56: chmod を断るのは、モードが実際に変わるときだけ**。同じモードなら chmod を呼ばない。そのため、リンク数 2 以上や set-user-ID のファイルへの PROPPATCH・xattr の書き込み (どれも `update_inode` → `save_inode` を通る) は、モードに触れずに通る。set-user-ID のファイルでは、今までこれらが set-user-ID のビットを黙って落としていた (`SETTABLE_MODE_BITS` が落とす) が、落とさなくなった。ディレクトリ (リンク数は 2 以上が普通) は断らない。
- **SD-56: FUSE の chmod の失敗が `EPERM` で見える**。`chmod` は今まで結果を捨てていたので、`setattr` は黙って成功を返していた。断られたときだけ `EPERM` にし、ほかの失敗は今までどおり黙って成功のまま。
- **SD-57: 方針の「名前空間は空でなく」は、空の名前空間を断らない**。PROPPATCH は名前空間の無い property (`<x/>`) を通し、同じ表にするなら FUSE も通すのが筋で、書いても害は無い (名前空間を持たない要素として出る)。表は PROPPATCH のものをそのまま使い、断るのは `DAV:` の `displayname` 以外・`xml`・`xmlns` の名前空間。
- **SD-57: すでに入っていた xattr も PROPFIND に出さない**。`parse_dead_prop_xattr_key` が同じ表を引くので、前に FUSE から入れた `DAV:|getetag` などは、表に出ず、live の値が勝つ。`removexattr` は表を掛けない (入ってしまった物を消せるように)。
- **SD-58: 方針の「drive_id_for_ino で引く ino も内側と確かめた id に限る」は、確かめた物を 60 秒覚える形**にした。毎回 Drive に聞くと、一覧の 1 件ごとに `files.get` が増える。覚えるのは、一覧で見たフォルダ・歩いて内側と分かった親・`get_inode_by_uuid` で内側と分かった物。外へ動かされてから最長 60 秒は、前の内側のままに見える (PA-76 の `inside_folders` と同じ有効期間)。件数は 10 万で、超えたら古い物、それでも超えたら全部を忘れる (忘れた物は聞き直すだけ)。
- **SD-58: 移動先の親が外のとき、`rename_entry` は黙って名前だけ変えずに失敗する**。今までは、親の ino が引けないと `None` になり、移動せずに名前だけ変わった。
- **SD-59: 置き換えた名前は ` (id の先頭 8 字)` で終わる**。方針は「置き換えた表示名」だけ。`a/b` と `a_b` が同じフォルダにあると、`_` に置き換えただけでは同じ名前になるので、id を付けた。素直な名前は変えない。
- **SD-54: 「許可の表」は、親を隠してよい場所の表**にした (`/mnt`・`/media`・`/srv`・`/data`・`/storage`・`/home` の下)。方針は「置き場を許可の表で足す」とだけ書く。全てのディレクトリの親を隠すと、`/var/cache` のようなシステムの場所まで隠れる。表に無い・ユニットが使う物を含む (または中にある)・実在しない (systemd は無いマウント先をホストのディスクに作る) 置き場は、今までどおり名前で隠す。置き場の親が `/srv` のようにデータディレクトリを含むときも名前になる。
- **SD-54: 隠す行を、ユニット本体でなく drop-in に移した**。方針は「drop-in を書き直して起動し直す」で、本体に残すと、本体の行と drop-in の行が重なる (リストの設定は足し合わされる)。移した結果、`ai_unit_sandbox_lines` の第 4 引数と、`write_systemd_services` の `hide` が無くなった。
- **SD-54: 起動し直すのは、drop-in が変わったユニットだけ**。設定を保存しても置き場が変わらなければ何も起きない。置き場が増えたときは、実行中の AI のサービス・索引ワーカー・Ollama が一度止まる (CLIP・OCR などのモデルは次の要求で読み直す)。保存のたびにでなく、置き場が変わるときだけなので、これは許容した。
- **SD-54: バックエンドが起動のときにも道具を動かす**。DB の設定がセットアップの `FS_BACKENDS` に勝つ (PA-16) ので、セットアップを流し直すと、管理画面で足した置き場がいったん drop-in から消える。バックエンドの起動 (セットアップの最後) で直る。

### dev での確かめ

dev の稼働中のユニット (`rag-*.service`・`ollama.service`) は変えていない。`async-setup.sh` は流していない。道具は `/usr/local/lib/rag-system` でなく `/root/hidetest-tool` に入れ、ユニットは `rag-hidetest-*` の名前で作って、確かめた後に全部消した (`/etc/systemd/system` に `hidetest` は 0 件、`/srv/hidetest` と `/root` の道具・画像・WAV も無い)。dev の `rag-backend`・`rag-whisper`・`rag-llama-embedding`・`rag-clip`・`rag-face`・`rag-yomitoku`・`rag-index-worker`・`ollama` は、確かめの前後で active のまま。

- **関数そのものを動かす**: `async-setup.sh` から `awk` で関数 (`unit_may_hide`・`unit_may_hide_parent`・`storage_paths_outside_data_dir`・`ai_unit_hide_lines`・`apply_storage_hide`・`apply_storage_hide_locked`・`ai_unit_sandbox_lines`・`install_storage_hide_tool`) をそのまま抜き出し、`lxc exec rag-system-dev -- bash -s` へ流した。`FS_BACKENDS` に、fs の 2 つの置き場 (同じ親)・object の DB と pool・`/var/cache` の Google のキャッシュ・`/mnt` の下・データディレクトリの中・無いパス・`/` 直下を入れ、`TemporaryFileSystem=/mnt:ro`・`TemporaryFileSystem=<同じ親>:ro` (1 行)・DB の 4 つのファイルの `InaccessiblePaths=-`・`/var/cache` は名前・無いパスは名前・`/` 直下は名前、`/mnt` の下とデータディレクトリの中は行が出ないこと、を確かめた。`unit_may_hide_parent` は、`/srv`・`/srv/rag-data`・`/etc/rag-system`・`/var/cache`・`/var/lib` を断り、`/srv/hidetest/storage`・`/mnt` を通した。
- **道具と systemd**: `install_storage_hide_tool` が書いた道具で、スクラッチのユニット (`ai_unit_sandbox_lines` の行と `sleep`) に drop-in を書いた。(1) 置き場 `a` だけで起動したユニットの中は、`/srv/hidetest/other/c` が見えて `a` の親は空。(2) 置き場 `c` を足して `--restart` で道具を動かすと、drop-in に `TemporaryFileSystem=/srv/hidetest/other:ro` が増え、ユニットが起動し直されて `other` が空に見えた (ホストの側は変わらない)。(3) もう一度動かすと、drop-in が同じなので起動し直さない (MainPID が同じ)。(4) ユニットの無い名前は飛ばす。
- **AI のサービス**: dev の GPU (RTX 2060) で、実物のサービスを一時ユニットとして別のポートで、`ai_unit_sandbox_lines` (`SystemCallFilter=@system-service` など) と道具が書いた drop-in の下で動かした。rag-yomitoku は `load` が通り、`ocr` が画像の文字 `OCR test 2026` を返した。rag-face は `load` と `photo/analyze` (`perceptual_hash` を返す) が通った。rag-clip は `load`・`encode-text` (siglip2、768 次元)・`photo/analyze` (画像の埋め込み) が通った。llama-embedding (`llama-native-launcher`、bge-m3) は `/v1/embeddings` が埋め込みを返した。whisper_service は `tmp/whisper` と `logs/native` を結び付けて、WAV の `transcribe` が whisper.cpp (cuda13.2) で通った。どれも、ユニットの中から見ると `/srv/hidetest/storage`・`/mnt`・`/srv/rag-data` は空で、journal に `SIGSYS`・`Operation not permitted` は出なかった。dev の本物のユニットは古い版 (root で動き、`ProtectSystem=full`) で、利用者 `rag-ai` も無いので、HOME は `/root` にして動かした。
- **バックエンドから道具を動かす**: Rust のテストで、偽の道具 (環境と引数を記録する sh) を動かし、`--restart`・`FS_BACKENDS`・`FS_MOUNT_POINT`・`FS_SYSTEM_CONFIG_DB` が渡り、バックエンドの別の変数 (トークン) は渡らないことを確かめた。実物のバックエンドの再配置はしていない (稼働中のバイナリを入れ替えない)。

### テスト

- SD-55: `metadata_store_sqlite.rs` の `a_hard_linked_file_is_refreshed_above_every_name` (2 つの名前を持つファイルから Read を外す。最初の名前の親から計算し直しても、もう一方の親が残ること。`refresh_visibility_above` が両方と祖先を直し、変わったフォルダを返し、所有者は残ること。ルートと無い ino は何も返さないこと)。`api/files.rs` の `an_acl_edit_refreshes_the_folders_of_every_name_of_a_hard_link` (Web の ACL の編集の道で同じ結果。両方のフォルダが `visibility` に出る)。
- SD-56: `local_fs_backend.rs` の `the_mode_of_a_hard_linked_or_set_user_id_file_is_not_changed` (外の所有者のファイルへのハードリンクと set-user-ID のファイルは、`PermissionDenied` でモードが変わらない。モードを変えない更新は通り、set-user-ID のビットを落とさない。普通のファイルとディレクトリは変わる)。
- SD-57: `webdav.rs` の `a_dead_property_set_through_an_xattr_follows_the_proppatch_table` (`DAV:` の resourcetype・getetag・getcontentlength・getlastmodified・getcontenttype・lockdiscovery と `xml`・`xmlns` の名前空間は、xattr も PROPPATCH も断り、入っていても PROPFIND に出ない。displayname・普通の名前空間・名前空間の無い名前・`xmlns` に似た名前は通る)。
- SD-58・SD-59: `google_drive_backend.rs` の `a_name_that_is_no_component_is_listed_under_a_plain_one` (`/`・`..`・`.`・制御文字・`\`・空白・長い名前・`/` が 2 つ。一覧の名前が全部素直で、重ならず、`lookup`・`get_inode` が同じ名前で引けること)、`an_entry_moved_out_of_the_mount_leads_nowhere` (外へ動かされた項目・フォルダ・フォルダの中の項目が、`get_inode`・`open`・`readdir`・`parent_drive_id` で何も返さず、外の親の id が一度も対応づけられないこと)、`the_parent_of_an_entry_is_one_inside_the_mount` (親が内側と外側の項目は内側を親にし、外側だけの項目は内側の項目として扱わず、親を持たない)。FakeDrive に `files.list` と名前を足した。
- SD-54: `ai_unit_storage.rs` の 4 件。`the_tool_is_given_the_places_of_the_storage_and_no_key` (道具へ渡す JSON は置き場のパスだけで、Google の鍵を含まない)、`the_tool_is_run_with_the_places_in_an_otherwise_empty_environment` (引数・環境・失敗・道具が無い場合)、`the_setup_installs_the_tool_the_backend_runs` (パスが同じ。道具が全ての関数を写し、ユニットの本文が隠す行を持たず、全ユニットに drop-in があり、ユニットを書いた後・起動する前に呼ぶ)、`a_directory_that_holds_storage_is_hidden_whole` (`async-setup.sh` の関数をそのまま bash で動かし、ホームの下の木で、親ごと・名前・データディレクトリの中・DB のファイル・表の外を確かめる。python3 とホームが無い環境では何もしない)。`app_config.rs` の Ollama のテストと `converter.rs` の「起動するプログラムの一覧」を直した。
- 段の終わりに CI と同じ検査を通した: `cargo test --lib --locked` (1233 件通過、2 件は無視の印つきで前から)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`bash -n async-setup.sh`・`scripts/check-settings-registry.sh`・`scripts/check-proxy-routes.sh`・`scripts/check-doc-links.py`。

### 気づいた別の問題

- **fs バックエンドの `save_inode` の xattr (`user.webdav.prop.`) の書き込みと消去も、リンク数 2 以上のファイルには root が書く**。SD-56 の chmod と同じ根 (ルートの外のファイルへのハードリンク) で、モードは変えずに属性だけを変える。値は他人の PROPFIND の応答に出るだけだが、同じ門 (`may_write`) を掛けるかどうかを決めていない。この段では chmod だけに掛けた。
- **Drive の `get_inode` は、`entry_is_inside` のために、親が 60 秒以内に確かめた物でないと、親を `files.get` で歩く**。一覧を開いた直後は覚えているので増えないが、深いフォルダに直接 uuid で入ると、最大 64 回の `files.get` (PA-76 の上限) になる。`get_inode_by_uuid` の確認が先に覚えるので、同じ項目の 2 回目からは増えない。
- **SD-54 の drop-in は、セットアップを流すまで、dev の本物のユニットには入らない**。dev のユニットは、古いセットアップが書いた物 (root・`ProtectSystem=full`・隠す行なし) のままで、バックエンドを入れ替えても道具が無いので何も起きない (debug のログだけ)。
- **旧セットアップが書いたユニット本体の `InaccessiblePaths=` と `TemporaryFileSystem=<マウントの親>` は、新しい drop-in と重なる**。リストの設定は足し合わされ、同じ行の重複は無害。新しいセットアップがユニットを書き直せば、本体から消える。
- **置き場を消して保存したときも、drop-in が小さくなるので AI のユニットが起動し直される**。隠す物が減るだけだが、同じ道を通る。
- **`unit_may_hide` の「ユニットが使う場所」の表 (async-setup.sh) と、`converter_sandbox::NEEDED` (Rust) は別々の表**。2 つは中身が少し違う (AI のユニットは `RAG_STATE_DIR`・HOME を、変換器は `/var/lib/rag-convert` を持つ)。1 つにするには、バックエンドがセットアップの値 (HOME など) を知る必要がある。
- **`PATCH /config` は、置き場の追加を全部の AI ユニットへ反映する前に応答する** (道具は別 thread)。応答の直後は、AI のユニットがまだ古い隠し方でいる。数秒。

### 次のセットアップで確かめること

dev のサービス・ユニットは何も変えていない。次にセットアップを流したとき (または本番へ上げるとき) に確かめること。

- **SD-54 (セットアップ)**: `ls -l /usr/local/lib/rag-system/apply-storage-hide` (root の 0755)。`systemctl cat rag-clip rag-whisper rag-index-worker rag-llama-embedding ollama 'rag-convert@'` に `storage-hide.conf` の drop-in が出て、`InaccessiblePaths=`・`TemporaryFileSystem=<マウントの親>` が本体でなく drop-in にあること。ユニット本体の `TemporaryFileSystem=<データディレクトリ>:ro` と `BindPaths=` は今までどおり。AI のサービス (OCR・顔・CLIP・文字起こし・埋め込み)・索引・Ollama が通ること。
- **SD-54 (実行時)**: 管理画面で、データディレクトリの外のディレクトリを置き場にした fs バックエンドを足して保存する。`journalctl -u rag-backend` に `ai-unit-storage` の警告が無く、`/etc/systemd/system/rag-clip.service.d/storage-hide.conf` に新しい行が増え、`rag-clip` の `MainPID` が変わり (起動し直された)、`nsenter -t <MainPID> -m ls <その置き場>` が空であること。もう一度保存しても、MainPID が変わらないこと。AI ノード (`RAG_NODE_ROLE=ai`) では道具を入れず、バックエンドも無いこと。
- **SD-55**: FUSE で、同じファイルを 2 つのフォルダにハードリンクし、利用者 A に Read を与えて両方のフォルダが A に見えることを確かめてから、Read を取り消す (`setfacl`・Web の共有の画面のどちらでも)。A の一覧からどちらのフォルダも消えること。
- **SD-56**: ホストで fs バックエンドのルートの外のファイルをルートの中にハードリンクし、FUSE から `chmod` すると `EPERM` になり、ホストのファイルのモードが変わらないこと。普通のファイルの `chmod` は通ること。
- **SD-57**: FUSE で `setfattr -n 'user.webdav.prop.DAV%3A|getetag' -v x ファイル` が `EINVAL` になること。`DAV%3A|displayname` と、別の名前空間 (`urn%3Ax|colour`) は通ること。
- **SD-58・SD-59 (実機の Drive)**: マウントしたフォルダの中の項目を、Drive の側でマウントの外へ動かし、1 分後に FUSE から開けなくなること (`ENOENT`)。名前に `/` を含む項目を Drive に置き、`ls` が最後まで通って、`a_b (xxxxxxxx)` の形で出ること。

## 段 11: ビューアのパーサ (2026-10-10)

SD-31〜SD-39・SD-84〜SD-88 の 14 件を直した。フロントだけで閉じる。
どれも、ファイルが自分で決める数 (宣言の個数・座標・入れ子の深さ・参照の数) が、ループの回数やメモリの量にそのまま届くのを止める直しである。
前回の PA-206・PA-210・PA-225 と同じ道具を使った。目盛りの値は `Common/ticks.ts` の `tickValues`、参照の展開は `Common/parseLimits.ts` の `ExpansionBudget` と `boundedCount`、配列の最大・最小は `utils/arrayExtent.ts` の `arrayMin`・`arrayMax` である。
深さの上限は、入れ子が 1 段 12〜24 バイトで足りるので、ファイルの長さで深さが決まる型に掛けた (EAGLE バイナリ 48、VCD の scope 128、pcap のトンネル 8)。

| SD | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SD-31 | 4b9abe06 | Vensim の背景グリッドを `gridDots` に出し、軸ごとに `tickValues` (最大 400) で値を作る。間隔は 50 か 100 のまま、画面で 8 px より狭くなるときだけ 1-2-5 の間隔に広げる。GDS のグリッドも `tickValues` にし、回数の見積もりの足切り (`< 400`) をやめた。`fit` の倍率を `minScale`・`maxScale` (既定 1e-9〜1e9) で挟む | `vensim/vensimDraw.ts`、`ic/icDraw.ts`、`Common/useCanvasViewport.ts` |
| SD-32 | e999e93b | `ExpansionBudget.enter` は、循環と深さの上限で断る参照にも 1 回分の予算を引く。AREF は、ループの前に列×行が残りの予算に入るかを `fits()` で見て、入らなければ配列ごと断る | `Common/parseLimits.ts`、`ic/gdsParser.ts` |
| SD-34 | e999e93b | 平坦化の出力の頂点の総数に上限 (`MAX_FLAT_VERTICES` = 500 万点) を設け、超える図形を足す前に打ち切る | `ic/gdsParser.ts` |
| SD-87 | e999e93b | `drawingCells` の `draws` を明示のスタックで反復にした。循環 (決めかけのセルに戻る) は、それまでと同じく「空」と数える | `ic/gdsParser.ts` |
| SD-33 | 876c5d1c | `expandVars` は、元の文字より `MAX_EXPANSION_GROWTH` (16384 文字) を超えて伸びる置換をしない。超えるときは展開をやめて書かれたままの文字を返す。各回の置換の中で長さを足し上げるので、巨大な文字列は作られない | `ic/kicadSexpr.ts` |
| SD-84 | 6450df8e | EAGLE バイナリの `block()` に深さ (`MAX_BIN_DEPTH` = 48) を持たせ、超えたら「入れ子が深すぎる」エラーにする | `ic/eagleBin.ts` |
| SD-39 | 3335ef8e | `parseXml` の閉じタグは、開いている要素の名前ごとの数を持ち、一致が無ければスタックを見ずに飛ばす。巻き戻しで外した要素の数も引くので全体で線形。`findDeep`・`xFind` は添え字で進めるキューにし、`push(...children)` をやめた (共通の `findBreadthFirst`) | `ic/xmlLite.ts`、`ic/eagleXml.ts` |
| SD-37 | 968127a8 | EAGLE の基板は、部品ごとにパッケージの図形の数を `ExpansionBudget` (40 万) に引き、尽きたら残りの部品を図形なしで並べて `PcbDoc.clipped` を立てる。回路図 (KiCad・EAGLE 共通) は 1 フレームに描く図形の合計に上限 (`MAX_SCH_FRAME_WORK` = 20 万) を置き、超えた部品を描かずに `SchDoc.clipped` を立てる。画面に「図形が多いため一部のみ描画しています」と出す。`symBB` はシンボルごとに覚える。EAGLE のシンボル解決は、無いゲート名が最初のゲートに落ちるとき、見つかったゲート名で覚える | `ic/eagleXml.ts`、`ic/kicadDraw.ts`、`ic/kicadSym.ts`、`ic/kicadSch.ts`、`ic/kicadPcb.ts`、`EcadPreview.tsx`、`locales/{ja,en}` |
| SD-35 | 34c97b52、986cedfa | `smallMolecule` に全体の残りの枠を渡し、単位胞を詰めるのは (原子 × 操作) が 20 万と残りの枠の小さい方に入るときだけにする。詰めた原子も `total` に足す。986cedfa は、テストが上限を一時的に下げる箇所の型エラーを直したもの | `molecule/cif.ts` |
| SD-36 | 159fa649 | `parseVox` を `voxParser.ts` に出し、XYZI の個数を `boundedCount` (チャンクの中の 4 バイト単位・全体 200 万) で切る。MAIN は再帰せず同じ繰り返しで読む。切ったときは画面に「ボクセルが多いため一部のみ描画しています」と出す。12 バイトに満たない末尾は読まずに終える | `Specialized/voxParser.ts` (新規)、`VoxPreview.tsx`、`locales/{ja,en}` |
| SD-38 | c6e1e60b | 1 枚の断面の画素数に上限 (`MAX_SLICE_PIXELS` = 4M 画素) を設け、超えたら `sliceStride` ごとの列・行だけを取り出して描く (FITS と同じ)。バッファは間引いた大きさで、画面には断面の全体の長方形に引き伸ばす。十字線と選択は元の voxel のまま。情報の欄に間引いている旨を出す | `nifti/orientation.ts`、`nifti/render.ts`、`NiftiPreview.tsx`、`locales/{ja,en}` |
| SD-85 | 1d7bf262 | `$scope` の深さに上限 (`MAX_SCOPE_DEPTH` = 128) を設ける。超えた scope は作らず、その中の `$var` は残した一番深い scope に入れ、`$upscope` は数えて合わせる。`countVars` を明示のスタックの反復にした | `vcd/vcdParser.ts` |
| SD-86 | 5bcaa84a | location の `Math.min(...)`・`Math.max(...)` を `arrayMin`・`arrayMax` にした。`join(` の中の `parts.push(...)` も、引数の数の上限に当たらない `pushAll` にした | `sequence/location.ts` |
| SD-88 | 80720ad8 | IP-in-IP (プロトコル 4・41) を 1 つのフレームで `MAX_IP_TUNNELS` (8) 段までにし、超えたら「入れ子が深すぎる」で malformed にする | `pcap/dissect.ts`、`pcap/model.ts` |

### 方針の表と違うところ

- **SD-32: 「AREF はループの前に列×行をまとめて予算に照らす」は、使わずに確かめるだけ**にした。まとめて引くと、各回の `enter` が引く分と二重になる。`ExpansionBudget.fits(n)` を足し、入らなければ予算を尽きた状態にして配列ごと断る。その結果、残りの予算より大きい配列 (列×行が 500 万を超えるもの) は、途中まで描くことをやめて何も描かない。図形の上限 (40 万) が先に当たるので、前から全体は描けなかった。
- **SD-31: 方針に無い 2 つを足した**。Vensim のグリッドは、`tickValues` の打ち切り (軸ごとに 400) だけだと、遠く引いた図で点が 1 px 間隔に潰れて塗りが 16 万回になるので、画面の間隔が 8 px を切るとき間隔を広げる。`fit` の挟み込みは Vensim だけでなく、`useCanvasViewport` を使う全部に効く (他は既定の 1e-9〜1e9 なので、今までの図は動かない。FITS は `maxScale` 64 を持つので、8 画素ほどの小さな画像は、開いたときの倍率が 64 で止まる)。Vensim は `minScale` 0.05 なので、幅が約 2 万を超える図は、開いたときに全体は入らない。
- **SD-33: 「各回の後に長さを見る」を「各回の置換の中で足し上げる」にした**。各回の後だと、その回の置換で巨大な文字列を作ってから捨てることになる。
- **SD-37: 回路図の ExpansionBudget は使わず、1 フレームの図形の合計**にした。KiCad の回路図は、旧形式の `.lib` を兄弟のファイルから後で読み足す (`EcadPreview.tsx`) ので、読み込み時には記号の大きさが決まらない。描くたびに合計を数える (部品の数だけの足し算) 形が、読み足した後でも効く。基板の側は方針どおり読み込み時の `ExpansionBudget`。
- **SD-37: 方針に無い 2 つを足した**。`symBB` の記憶 (当たり判定とクロスは部品の数 × シンボルの図形の数だった) と、EAGLE のシンボル解決の記憶の鍵 (調査に書かれた「無いゲート名ごとに作り直す」を塞ぐ)。
- **SD-35: 詰める前の見積もりは上限側**。詰めた後の原子の数は、重なりを除くと (原子 × 操作) より少ないが、詰める前に分かるのは上限だけなので、上限が残りに入らないとき詰めない。全体の枠が小さくなったとき、詰めた単位胞を落とすのが先になる。
- **SD-84: 深さを超えたらエラー**にした (一部だけ読むのではなく)。実物の深さは 8 段ほどで、超えた木は壊れているので、続きを兄弟として読み直すと意味のない図ができる。
- **SD-36: `parseVox` を別のファイルに出した** (テストのため。ほかの方針は表どおり)。

### テスト

- SD-31: `vensimDraw.test.ts` (`gridDots`: 普通の間隔・1e9 幅の図・1e19 の座標・`drawDiagram`)、`icDrawGrid.test.ts` (`drawLayout`: 1e20 の 15 回拡大後に戻る)、`useCanvasViewport.test.tsx` (`fit` の倍率が `minScale`・`maxScale` に挟まれる)。
- SD-32・34・87: `limits.test.ts` に、自分が先祖の AREF 200 万回・深さの上限の位置の AREF・32767×32767 を配列ごと断る・8191 点の多角形の AREF が頂点の上限で止まる・普通の 100×100 の配列は全部出る・3 万の別々のセルの鎖でも再帰せずに決まる・循環と空のセルの答えが変わらない。`parseLimits.test.ts` に、断られた参照も予算を引くこと・循環が切り捨てには数えられないこと・`fits`。
- SD-33: `kicadVars.test.ts` (自分を 50 回参照するタイトル・長い値・200 万文字の値を 5000 回参照しても巨大な文字列を作らない)。
- SD-84: `eagleBin.test.ts` (20 万段の入れ子がメッセージ付きで止まる・20 段は読める)。
- SD-39: `xmlLimits.test.ts` (4 万の開きタグ + 6 万の合わない閉じタグと、子が 25 万の根の `xFind`。直す前は手元で 4.2 秒と 3.6 秒、今は 0.5 秒未満)。
- SD-37: `eagleExpansion.test.ts` (3000 部品 × 3000 本の基板・無いゲート名が 4000 個の回路図・1 フレームの図形の上限・普通の回路図は切られない・`symBB` の記憶)。
- SD-35: `molecule/__tests__/limits.test.ts` (上限を一時的に 30 万に下げ、6 ブロックのうち詰められるのは 1 つ)。
- SD-36: `voxParser.test.ts` (XYZI の個数が残りのバイトより大きいチャンクを 3000 個・全体の上限・MAIN 10 万段・読める普通のファイル)。
- SD-38: `sliceStride.test.ts` (16384² は間引き 8・上限に収まる最小の間引き・間引いた取り出しが元の voxel と同じ・色の断面)。
- SD-85: `vcd.test.ts` (10 万段の `$scope`・20 万段の `countVars`)。
- SD-86: `parse.test.ts` (30 万個の `join`・`complement(join(20 万))`)。
- SD-88: `dissect.test.ts` (5 万段の 0 長のヘッダ・2 段の普通のトンネルは読める)。
- 段の終わりに CI と同じ検査を通した: フロントの eslint (エラー 0、警告 194 は前からのもの)・vitest 全件 (148 ファイル・1465 件)・`tsc -p tsconfig.app.json --noEmit`。バックエンドは触っていない。
- 実ブラウザは使っていない。描画の画面 (EcadPreview・VoxPreview・NiftiPreview の注意書き) は、型と vitest までで、目では確かめていない。

### 気づいた別の問題

- `ExpansionBudget.enter` は DXF・3MF・Gerber・plist の展開も使っているので、循環の参照が 1 回分の予算を引くようになった (どの既存のテストも変わらず通った)。循環が多い DXF は、前より早く予算が尽きる。
- KiCad の基板 (`drawPcb`) と EAGLE の回路図の読み込み (`eagleSchematic`) には、部品の数 × 図形の数の上限を置いていない。基板は KiCad のフットプリントが同じ形を持つ (`fpNodes`) ので、`PA-n` の ExpansionBudget の対象になり得るが、この段では SD-37 に書かれた範囲だけを直した。
- `symBB` の記憶は、`items`・`pins` の個数が変わらない限り同じ答えを返す。シンボルの `fields` だけが後から変わると古い箱を返すが、いまの読み込みでは起きない。
- EAGLE の `<package>` の子の数で予算を引いているので、1 つの `<wire curve="…">` が展開する線分は数えていない (1 本あたり最大 16 本ほど)。
- 段の途中でコミットに型エラーを 1 つ入れ (SD-35 のテスト)、次のコミット (986cedfa) で直した。push した後に気づいたので履歴には残る。

### 次のセットアップで確かめること

フロントだけの変更で、dev は Vite なので今のコードで動く。実画面で見ておくとよいもの。

- **SD-37**: 手元の実物の EAGLE (.brd・.sch) と KiCad の回路図が、今までどおり全部描かれて「一部のみ描画」の表示が出ないこと。
- **SD-38**: 手元の実物の NIfTI (.nii・.nii.gz) が今までどおり描かれ、情報の欄に間引きの注意書きが出ないこと (4M 画素 = 2048² までは間引かない)。
- **SD-36**: 手元の実物の .vox が今までどおり描かれること。
- **SD-31**: Vensim の .mdl を開いたときの背景の点が、今までどおりの間隔で出ること。

## 段 12: 構築と配置 (2026-10-10)

SD-95・SD-94・SD-93 の 3 件を直した。どれも `async-setup.sh` で、SD-94 は `docs/setup.md` と設定表も触った。
SD-95 は「セットアップを流した人の作業木に居る物が、そのままコンテナの `/opt/rag-system` に届く」、SD-94 は「タグで引く像が差し替わっても気づけない」、SD-93 は「dev で root が、コンテナの uid 1000 が書ける木の中を扱う」を止める。

| SD | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SD-95 | 63031d4b | ペイロードの tar の除外の表に `.claude` を足した (深さを問わない)。加えて、リポジトリ直下の「先頭が `.` で git が追跡していないディレクトリ」を 1 行ずつ列挙して `--exclude=./<名前>` で除く (`payload_untracked_hidden_dirs`)。追跡されている `.github` は残す。`.git` の無い複製では `.github` だけ残す | `async-setup.sh` (`build_and_push_payload_archive`) |
| SD-94 | c765bcb6 | LDAP のアウトポストが作られた後に、動いているコンテナの像のダイジェストを `AUTHENTIK_OUTPOST_IMAGE_DIGEST` と照合し、違えば警告する (`verify_authentik_outpost_image`)。Authentik の worker がコンテナを作るまで最大 180 秒待つ。タグで引く SR-80 の判断は変えない。設定表に 1 行足し、像を上げる手順を `docs/setup.md` に書いた | `async-setup.sh`、`docs/setup.md`、`docs/settings-reference.toml` |
| SD-93 | dd8ca95c | dev の `rag-frontend-dev` の root の手順 (`ExecStartPre=+`) は、木の外 (pnpm の store と home・Vite の cache) だけを扱う。`pnpm install` は Vite の利用者の手順にした (`+` なし)。Vite は `--configLoader runner` で設定を木の `node_modules/.vite-temp` に書かず、プレビューの束ねの cache は `$XDG_CACHE_HOME/tsx-preview-runtime` に置く。AI ワーカーの Python の導入・pnpm の版を読む Python・backend の `cargo build` は、専用の利用者 `rag-dev-build` で、空の環境と `--no-new-privs` で流す | `async-setup.sh` (`write_systemd_services`・`ensure_dev_build_user`・`configure_dev_runtime`・`build_dev_backend`)、`vite.config.ts`、`preview-runtime/README.md` |

### SD-93 の仕組みの要点

- **root が木の中で触るのは、`node_modules` というディレクトリそのものだけ**。`configure_dev_runtime` が、そこに居る symlink やファイルを `rm -f` (たどらない) で消し、無ければ `mkdir` し、`chown -R -h` (リンクをたどらない) で `rag-frontend-dev` の物にする。以後の install と Vite は、その利用者が `node_modules` の中を書く。ユニットは `ReadWritePaths=` に `node_modules`・store・home・cache を挙げるだけで、`install -d` で木の中を整える手順は無い。
- **`ReadWritePaths=` の各項に `-` を付けた**。systemd は root の手順にも名前空間を作るので、cache が無い最初の起動は `NAMESPACE` で止まる。cache は root の手順が作る。
- **`pnpm install` の「入れた済みの印」を cache の中に移した**。印は `printf "%s\n"` で書いていたが、ユニットの中の `%s` は利用者のシェルになるので、印の中身が `/bin/bash` になり、起動のたびに install が走っていた。`%%s` に直し、印は Vite の利用者が書ける cache の中にした (旧 `frontend-pnpm-lock.sha256` は消す)。
- **Vite は設定を木に書かない**。既定の設定の読み込みは束ねた写しを `node_modules/.vite-temp` に書く。`--configLoader runner` はメモリの中で読む。この読み方だと、設定が終わった後の `await import('vite')` は「module runner has been closed」で落ちるので、プレビューの束ねに使う `build` は設定の先頭の import に移した。
- **`rag-dev-build` の環境**。`setpriv --reuid --regid --init-groups --no-new-privs` の後ろで `env -i` し、HOME・TMPDIR・PATH・LANG だけを渡す。root の HOME・PATH・秘密は入らない。HOME は `/var/lib/rag-system/dev/build-home` で、root が `install -d` するのはこの 1 か所だけ。中の `tmp` は、利用者に `mkdir` させる (中に置かれたリンクを root がたどらないため)。
- **Rust の toolchain は root の `~/.rustup` にあり、他の利用者は入れない**。`rustc --print sysroot` の中身を `/var/lib/rag-system/dev/rust-toolchain` に `cp -al` (同じディスクならハードリンクで費用は無い。違えばコピー) し、`rustc -vV` の印で作り直す。`rustup update` は新しい版を横に置くので、写しは変わらない。cargo の home (取得した crate) と target は利用者の物。`--locked` で、古い `Cargo.lock` を木に書き直さず、エラーにする。
- **以前に root が作った物は、利用者の物にする**。venv (ハッシュを確かめて入れた 6 GB) は取り直さず `chown -R -h`。cargo の target に root の持ち主の物があれば同じ。次に requirements が変われば、その利用者が作り直す。

### 方針の表と違うところ

- **SD-95: `.claude` は除外の表にも足した** (方針は「表に足し、直下の追跡されない隠しディレクトリを除く」)。表だけでは深さを問わない `*/.claude` が必要で、直下の列挙だけでは `.agents`・`.codex`・`.pytest_cache`・`.web-assets-dist` のような、表に無い名前の物を一般に外せない。両方を入れた。
- **SD-94: 警告だけで止めない**。方針の表のとおり。コンテナができた後に、セットアップができることは無い (像を取り直しても、同じ経路から同じ物が来るかもしれない)。ダイジェストが空・形が違うときも警告して先へ進む。
- **SD-93: `frontend_pnpm_version` (コンテナの installer 側) は変えていない**。方針は「pnpm の版を読む Python も非特権で」。コンテナの installer が動く時点の `/opt/rag-system` は、まだホストの木ではなく、アーカイブを root が展開した root の木 (dev の木の mount は worker の phase の後)。ホストの木を読むのは `configure_dev_runtime` の同じ呼び出しだけなので、そちらだけを `rag-dev-build` にした。
- **SD-93: rag-dev-build の `AI_WORKER_TORCH_INDEX_URL` などの環境は渡していない**。以前の `lxc exec` も渡していなかった (GPU の検出は `nvidia-smi` で、`rag-dev-build` からも同じ結果が出た: dev の RTX 2060)。
- **方針の「.vite-temp などは木の外に置く」は、`.vite-temp` を置かない形にした**。Vite の設定の読み込みを変えると、置く先が要らない。

### テスト

- `app_config.rs`: `the_dev_frontend_does_not_run_the_tree_as_root` (書き直し: root の手順は `/opt/rag-system` を名指さない・install は root の手順でない・`--configLoader runner`・`.vite-temp` が無い・`ReadWritePaths=` の項が全部 `-` 付き・`printf "%s` が無い・Vite の設定が同じ cache の変数を読む)、`the_dev_setup_builds_the_tree_as_a_user_of_its_own` (新規: 利用者の home の作り方・`configure_dev_runtime` の木の Python が全部 `as_build_user` を通る・`node_modules` の引き渡し・`build_dev_backend` が `setpriv` と `--locked` と専用の CARGO_HOME)。
- 検査: `cargo test --lib --locked` (1207 件通過。全件の実行では `code_sandbox` の 7 件が `the container never started` で落ちたが、単独の再実行で 19 件とも通った。他の段にもある、負荷で揺れる docker のテスト)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings`、`bash -n async-setup.sh`・`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py`、フロントの `eslint .` (エラー 0)・`tsc -p tsconfig.app.json --noEmit` と `tsconfig.node.json`・vitest (148 ファイル 1467 件)。
- **dev の実機で確かめた** (セットアップは流さず、セットアップが作るのと同じ中身を手で入れた)。
  - ユニットは `async-setup.sh` の heredoc を抜き出して作った本物を `/etc/systemd/system/rag-frontend-dev.service` に入れた。`configure_dev_runtime` の中身 (コンテナの heredoc) もそのまま dev で流した: venv と `node_modules` と pnpm の store が、それぞれ `rag-dev-build`・`rag-frontend-dev`・`rag-frontend-dev` の物になった。
  - 別の木 (`package.json`・`pnpm-lock.yaml`・`.npmrc` の写し) と別の cache で、同じ形のユニットを一時に作り、cache が無い最初の起動で `NAMESPACE` で止まらず、root でない install が通る (`Done in 2.8s`) ことを確かめた。2 回目は印で install が走らない。
  - 本物の `rag-frontend-dev` を再起動して Vite が `--configLoader runner` で起動し、`/`・`/src/main.tsx`・`/libs/tsx-preview/{react,react-dom-client,lucide-react}.js` が 200 を返すことを確かめた。cache を空にして再起動し、束ねが走って `$XDG_CACHE_HOME/tsx-preview-runtime/` に書かれる。`node_modules/.vite-temp` には何も書かれなかった。
  - `rag-dev-build` で、`python3 -m venv`・`pip install --require-hashes`・`install_worker_requirements.py` の `--help`・`frontend_pnpm_version.py` が動き、`nvidia-smi` で GPU が見つかった (root と同じ結果)。他の利用者 (`rag-frontend-dev`) が venv の python を読み込める。
  - `build_dev_backend` の heredoc の本体を、`cargo build --release --bins --locked` を `cargo check --bins --locked`・target を一時の場所に替えて流した: toolchain の写しの作り直しの印の確認・root が作ったファイルの引き渡し・`setpriv` と空の環境での cargo が通り、build script と proc-macro (ring・libsqlite3-sys・zstd-sys・unrar_sys) が `rag-dev-build` で動いて `Finished`。release の本ビルドは、dev の稼働中のバイナリ (`/var/lib/rag-system/dev/backend-target/release/fs`) を置き換えるので流していない (下)。
- dev に残した物は、セットアップが作るのと同じ状態: 新しいユニット、利用者 `rag-dev-build`・home `build-home`・`rust-toolchain` の写し、`node_modules`・pnpm の store と home・venv の持ち主の変更。試験用の木・ユニット・target は消した。

### 気づいた別の問題

- **dev の `backend-target` は root の物のまま** (次のセットアップが `chown -R -h` する)。それまでに手で root の cargo を流すと、利用者の `--locked` ビルドの前にもう一度 chown が走る。
- **`node_modules` の持ち主が `rag-frontend-dev` になった**ので、ホストの `tsc -b` は今までと同じく `node_modules/.tmp` に書けず EACCES (以前は root の物でも同じ)。ホストでは `tsc -p tsconfig.app.json --noEmit` を使う。
- **root が `chown -R -h` する先 (`node_modules`・store・target・venv) は、その利用者が中を作り替えられる**。`-h` と fts の相対の辿りでリンクはたどらないが、`rag-frontend-dev` や `rag-dev-build` を奪われた場合の競合は、完全には閉じていない。root が書く範囲は、dev の「持ち主が違う物があるときだけ」の引き渡しに絞った。
- **コンテナの uid 1000 が書ける `/opt/rag-system` の `package.json`・`vite.config.ts` は、今も `rag-frontend-dev` として動く** (SC-79 の範囲)。この段は root を外しただけで、Vite が実行する木の中の JS を変えられる点は変えていない。

### 次のセットアップで確かめること

dev のコンテナはセットアップで作り直される。次に流したとき (または本番へ上げるとき) に確かめること。

- **SD-93 (cargo)**: 次の `build_dev_backend` は release の本ビルドを `rag-dev-build` で流す。cargo の home が変わる (root の `~/.cargo` から `build-home/cargo`) ので、crate の取得は一度行われる。依存の再ビルドが起きるか (cargo のフィンガープリントが home の場所に依らないはずだが、release では確かめていない) は初回の所要時間で見る。dev のディスクは 99% 近く使われているので、`df -h /` を事前に見ておく。
- **SD-93 (Vite)**: 最初の `rag-frontend-dev` の起動が `NAMESPACE` で止まらず、`systemctl status rag-frontend-dev` が active、`curl 127.0.0.1:<DEV_FRONTEND_PORT>/libs/tsx-preview/react.js` が 200 で、`apps/frontend-web/node_modules/.vite-temp` が作られないこと。`/var/lib/rag-system/dev/frontend-cache/pnpm-lock.sha256` が `%s` の展開 (`/bin/bash`) でなくハッシュで、2 回目の起動で `pnpm install` が走らないこと。
- **SD-93 (Python)**: 要求ファイルを変えた後の `configure_dev_runtime` が、venv を `rag-dev-build` で作り直し、AI ワーカー (`rag-clip`・`rag-face`・`rag-yomitoku`) が起動して GPU を使うこと (`AI_WORKER_TORCH_INDEX_URL` は渡さないので、自動で `cu126` が選ばれること)。
- **SD-93**: `lxc exec rag-system-dev -- ls -ld /opt/rag-system/apps/frontend-web/node_modules` が `rag-frontend-dev` の持ち主で、コンテナの uid 1000 が `node_modules/.vite-temp` を symlink にしても、次のセットアップ・次の再起動で root がたどらないこと。
- **SD-95**: 作業木に `.claude/` (worktree を含む) と `.pytest_cache` などが居る状態でセットアップを流し、コンテナの `/opt/rag-system` にそれらが無く、`.github` は有ること。
- **SD-94**: 新規のコンテナで、セットアップの終わりに `LDAP outpost image matches the pinned digest` の行が出ること。ダイジェストを書き換えて警告の行が出る場合も、セットアップが最後まで進むこと。なお今の dev は `ldap:2026.5.6` (ダイジェスト `68a595f5…`) で動いていて、既定の設定 (`ldap:2026.5.2`・固定値 `854f32f9…`) と違う。次のセットアップで worker が 2026.5.2 のコンテナを作り直せば照合は通るはずだが、残ったままなら警告が出る (その場合は dev の設定の `AUTHENTIK_OUTPOST_IMAGE` と `AUTHENTIK_OUTPOST_IMAGE_DIGEST` を揃える)。
