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
