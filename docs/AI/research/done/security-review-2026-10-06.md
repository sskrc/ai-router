# セキュリティの精査 (2026-10-06)

main の 602f33cb を、セキュリティの観点だけに絞って読み直した。
前回の全体監査 ([project-audit-2026-09-25.md](../done/project-audit-2026-09-25.md)、PA-1〜PA-330) は今日すべて直し終えた。
今回は、その修正で入ったコードと、前回くり返し出た 5 つの型が再発していないかも見た。

領域ごとに 12 本のエージェントが候補を探し、別の 7 本がコードを読み直して確かめた。
critical の 1 件 (SR-1) と high の SR-2 は、手でもコードを読んで確かめた。
どれも静的に読んだだけで、dev やブラウザで動かしては確かめていない。
候補は 106 件。同じ根の重複 19 件をまとめ、反証された 2 件を除いて、85 件が残った。
修正の作業中に見つけた 9 件を SR-86〜SR-94 として足した (2026-10-07)。

> 修正の方針と進捗は [security-review-fixes-2026-10-06.md](../../plan/done/security-review-fixes-2026-10-06.md)。未修正は 0 件 (2026-10-07 にすべて直した)。

ID (`SR-n`) は振り直さない。直したら本文から消し、要約はコミットメッセージに残す (PA と同じ規約)。
この文書は調査で、直し方は書いていない。

## 件数

| severity | 件数 | 主なもの |
| --- | --- | --- |
| critical | 0 | — |
| high | 0 | — |
| medium | 0 | — |
| low | 0 | — |

## まず読むもの

- 2026-10-07 にすべて直した。バックエンドのプロセスの中でアップロードされたファイルを解析するライブラリ (libunrar・SQLite など) は、SR-44 の範囲 (外部の変換器) の外として [security-leftovers-remaining-2026-10-19.md](../open/security-leftovers-remaining-2026-10-19.md) の 39 に残した。

## くり返し出た型

1. **認証の前に本文を読む** (SR-2・SR-3・SR-83)。axum の `Bytes` や multipart の `field.text()` は、ハンドラの本体が走る前に、ルートの上限まで本文を読む。前回は上限をルートごとに分けたが、ファイルの中身を受けるルートの上限 (1 GiB) が、未認証の入口にも付いたままだった。
2. **確認待ちを通らない外向きの経路** (SR-4・SR-6・SR-23・SR-26・SR-45・SR-66)。チャットの書き込みは確認待ちに集まった。ただ、外へ出る経路 (yt-dlp の事前取得、画像の自動読み込み、サブエージェントの委任先、MCP の「常に許可」) は確認待ちの外に残っている。プロンプトに書いた「外部送信に使うな」は制御にならない。
3. **rag-ai の分離 (PA-178) の穴** (SR-16・SR-38・SR-44)。細工ファイルを解析するプロセスは rag-ai と rag-index に分かれ、env ファイルもユニットごとに分かれ、データディレクトリはそのユニットから見えない。索引ワーカーが起動する解析の子 (pdftotext・soffice・ffmpeg) が全権の鍵を環境ごと継ぐこと (SR-38) は直った。バックエンドの UMask (SR-16) も入った。バックエンドが変換器を root のまま動かすこと (SR-44) も、専用の利用者・空の環境・記述子で渡す入力で直った。
4. **「読めるなら許す」の再発** (前回の型 2。SR-15・SR-22・SR-57・SR-59)。人物の改名・統合が、その人物の写真を 1 枚見られるだけで通る。WebDAV の MOVE だけがスティッキービットを見ない。アルバムの共有は書き込み権を求めない。FUSE の link は元のファイルの権限を見ない。
5. **同一オリジンでの実行の抜け道** (前回の型 1 の変種。SR-1・SR-14・SR-39・SR-40)。ファイルを返す経路の `guard_user_content` は守られている。抜けたのは、CSP の対象から外したページ (エミュレータ・Collabora)、スクリプトとして配る公開ページの `.js`、フロントが作る `blob:` だった。
6. **ログと状態 API の見せすぎ** (SR-24・SR-34・SR-51・SR-63・SR-72)。索引ワーカーの監査ログが uid 1000 の行として書かれ、その一般ユーザーに全員のファイル名とパスが見える。MCP の設定 (args の接続文字列など) と AI のエンドポイントの URL は、全員に返る。
7. **上限の無い入力** (前回の型 4。SR-13・SR-19・SR-20・SR-27・SR-28・SR-30〜SR-33・SR-35・SR-36・SR-75)。XML の入れ子の深さ、zip の展開量、アーカイブの件数、xattr の個数、ログの limit、run_code の出力、キーフレームの枚数。

## 脅威モデルと severity

攻撃者は 7 種類に分けた。

- 未認証のインターネット利用者
- 一般ユーザー (他人のファイル・管理者権限・サーバーを狙う)
- 共有リンクの受け手 (パスワード付きを含む)
- 細工したファイルを置く人 (他人がそれを開く・サーバーがそれを処理する)
- プロンプトインジェクション (チャットが読むファイルや Web ページの中身が、承認なしの書き込み・削除・外部送信をさせる)
- 乗っ取られた AI ノード・AI ワーカー
- サーバー上のローカルの非特権ユーザー

管理者ができて当然のこと (設定で任意のパスや URL を指定する) は欠陥に数えない。
このシステムは、アプリの管理者と OS の root の間を境界として守っていない (SR に入れなかった MEDIA-8 の理由)。

- **critical**: 未認証か任意の一般ユーザーが、利用者の境界を越えられる (他人のファイルの読み書き、管理者への昇格、サーバーでの任意コード実行、他人が見るアプリのオリジンでのスクリプト実行)
- **high**: 現実的な前提つきで境界を越えられる (細工ファイル、共有の受け手の権限昇格、プロンプトインジェクションによる承認なしの書き込みや外部送信、AI ノードからの昇格、内部サービスへの SSRF)。未認証でサービスを落とせる
- **medium**: 珍しい構成が要る、影響が限られる (メタデータの漏れ、認証済みユーザーによる DoS、筋のある多層防御の穴)
- **low**: 堅牢化、多層防御、軽微な情報漏れ

**パーサの任意コード実行が前提の件は medium にそろえた** (SR-16・SR-37・SR-42・SR-44)。
これらは「ffmpeg・ImageMagick・Python のライブラリなどに、任意コード実行の脆弱性がある」ことを前提にしている。
検証役は「AI ワーカーからの昇格」として high を付けた。
しかし、前回の監査では同じ前提の PA-178 (root で解析していた) を low としている。
分けたはずの境界が効かない多層防御の穴として、4 件を medium にそろえた。
既知の脆弱性を持つ版を使っているかは、確かめていない (「見ていない範囲」)。

## 進め方

12 の領域に 1 本ずつ finder を割り当てた: 認証・セッション、ファイル API の認可、共有・公開ページ・WOPI、WebDAV・FUSE・ストレージ層、写真、AI チャット、run_code のサンドボックス、サーバー側のメディア処理、RAG の索引と検索の分離、フロントの XSS と CSP、構築・配置・秘密、外向きの通信と設定。
finder は見つけた候補を 1 件ずつ JSON で書き出し、見た範囲と問題なしと判断した点を別に残した。

検証役は 7 本で、領域ごとにまとめて読み直した。
候補ごとに反証を試み、呼び出し元・ミドルウェア・Caddy の設定・extractor まで辿って、止める処理が無いかを探した。

| 判定 | 件数 |
| --- | --- |
| 主張どおり | 80 |
| 核心は正しく、細部が違う | 5 (SR-44・SR-51・SR-74・SR-79・SR-84。各項目の「候補との違い」) |
| 同じ根の重複 (代表にまとめた) | 19 |
| 反証 | 2 (末尾の表) |

検証役が severity を変えたのは 11 件で、理由は各項目の「severity の見直し」に書いた。
そのうち 2 件と、検証役が変えなかった 2 件は、上の基準で medium にそろえた。

途中で 3 本の finder の応答が安全分類器に止められた。

- **サンドボックスの finder**: 隔離の設定を読み終えたところで止まった。残りの論点は手で確かめた (SR-27・SR-70)。
- **ファイル API の finder**: 経路ごとの認可の表を作り終えたところで止まった。再開して、記録していなかった候補を書き足させた。
- **写真の finder**: 派生画像の生成 (細工ファイルの観点) を見る前に止まった。同じ範囲は、メディア処理の finder が見ている。

## critical

## high

## medium

## low

## 反証したもの

| 候補 | 主張 | 判定と理由 |
| --- | --- | --- |
| AUTH-10 | 共有用の WOPI トークンが共有のパスワードに結び付いておらず、パスワードを変えても発行済みのトークンで最大 8 時間読める | 反証: shares.rs の全ルート (internal_router・public_router)・create_share と create_photo_album_share の再利用の分岐・stores に password_hash を UPDATE する箇所が無いことを grep で確かめた。 |
| MEDIA-8 | 変換 API の「直接パス」で、アプリの管理者が root の ffmpeg に任意の入力 (ホストのパス・URL) を渡せる | 反証: convert.rs の分岐が is_admin_uid だけで守られ一般ユーザーは 403 になること、update_config が backends をそのまま保存し main.rs の "fs" がパスを制限しないこと、管理者が OIDC/NSS からしか生まれないことを確かめた。 |

## 問題なしと確かめた主な点

finder と検証役が「止める処理がある」と確かめたもの。次に同じ所を見る人が、読み直さずに済むように残す。

- **認証**: セッション Cookie は PrivateCookieJar (AES-GCM、Cookie 名を AAD) で、期限・世代・未来の発行時刻も見る。OIDC は state の定数時間比較・nonce・PKCE (S256)・署名と issuer/aud の検証があり、ロールも同じ検証を通した型付きクレームから読む。`return_to` は同一オリジンのパスだけを残す。内部トークンは定数時間で比べ、プロキシ経由と公開アドレスからは拒む。AI トークンは許可リストの 1 経路だけ。X-User-Is-Admin を読むハンドラは無い。CORS は許可リストが無ければ ACAO を返さない。Cookie は SameSite=Lax で、別サイトからの POST と WebSocket には付かない。
- **ファイル API**: `build_router` の全経路の認可を表にして確かめた。`:ino` / `:uuid` を取るハンドラは check_visible / check_writable / authorize_unlink を通る。ワーカー専用の経路は ensure_internal_request を通る。アップロードの名前と相対パスは各段で validate_component_name を通り、upload_id は manifest の uid と照合する。ZIP は見えないファイルを含めない。db.rs は読み取り専用・immutable で、時間の上限がある。test_support.rs は `#[cfg(test)]`。
- **共有・公開ページ・WOPI**: トークンは UUID v4 (122 bit)。一覧は作成者と管理者にだけトークンを返す。パスは `.`/`..` を拒み、uuid の指定は親を辿って共有の内側かを確かめる。書き込みは毎回 allow_write と作成者の check_writable を見る。パスワードは Argon2id で、Cookie は HMAC(トークン, パスワードのハッシュ)。検証前の情報は伏せる。配信は guard_user_content (nosniff と、HTML/XML への sandbox の CSP)。WOPI の JWT は識別子に束縛し、共有用は書き込めない。公開ページの発行には対象への書き込み権が要る。
- **WebDAV・FUSE**: unlink・rename・delete の権限は authorize_unlink 1 か所で、FUSE・Web API・チャットは食い違わない (WebDAV の MOVE の移動元だけが例外で SR-15)。Destination は別ホストを無視し、パーセント復号の後に `..` を弾く。PROPFIND の Depth: infinity は 403。roxmltree は DTD を拒むので XXE と実体展開は起きない。LOCK は実装していない。PUT はディスクにストリームしてから原子的に差し替える。VFS の symlink はメタデータだけで、サーバーは辿らない (fs バックエンドだけが例外で SR-18)。SMB はゲスト不可・SMB3・NTLMv2 だけ。
- **写真**: asset・face・cluster・person・album の id を取るハンドラは、読む前・変える前に可視性を判定する。可視性は毎回 inode から読むので、ACL の変更や移動の後に古い値が残らない。地図と場所の一覧は可視性で絞った行からだけ作る。`debug=1` は管理者だけ。索引の設定は利用者ごと。
- **AI チャット**: 会話・メッセージ・添付・確認待ちは owner_uid で絞る。確認待ちはサーバーが uuid を振り、実行するのは登録済みの内容だけで、1 トランザクションの DELETE で二重に実行しない。ツールはチャットの利用者の uid と ACL で動く。書き込みは確認待ちになり、実行のときに権限を取り直す。edit と上書きは SHA-256 で、承認と実行の間の差し替えを検出する。「フルアクセス」と「常に許可」はモデルからは変えられない。yt-dlp は `--` の後に置き、`-` で始まる値を拒む。
- **run_code**: `docker run --rm` に `--network none`・`--read-only`・`--user 65534:65534`・`--cap-drop ALL`・no-new-privileges・pids/memory/cpus の上限。環境変数は HOME と MPLCONFIGDIR だけ。成果物の取り込みは symlink や FIFO を飛ばし (O_NOFOLLOW のうえ、開いたハンドルで確かめ直す)、確保の前に大きさを見る。ストレージへの書き戻しは既定で無効で、有効にしても必ず確認待ち。
- **メディア処理**: ImageMagick への入力は必ず `coder:` を前置する。policy.xml は coder を既定で全部 none にし、TEXT・MSL・MVG・URL・@file などを止める (EPS/PS だけ許していて SR-29)。SVG は rsvg-convert に標準入力で渡す。外部コマンドに渡すパスはプールの uuid か乱数の名前で、利用者のファイル名は入らない。一時ファイルは UUID v4 の名前。pe_icon と exif_orientation の自前パーサには件数と範囲の検査がある。サーバー側でアーカイブを VFS へ展開する機能は無い。
- **RAG**: 検索は Qdrant の事前フィルタの後、全ヒットを今の inode の check_visible で絞ってから、本文・スニペット・パスを LLM と応答に入れる。Qdrant のフィルタに利用者の入力は入らない。タスクキューの書き込み系は全部 ensure_internal_request で、SQL は全部パラメータ。ワーカーは payload の uuid だけを使い、パスはバックエンドから引き直す。Qdrant は 127.0.0.1 で API キー必須。
- **フロント**: 「スクリプトを実行」のプレビューは、allow-same-origin の無い sandbox の preview-frame.html で動く。メール・MHTML・Asciidoc・Ipynb・EPUB は、スクリプトの動かない sandbox。mermaid は strict、KaTeX は trust:false、マークダウンの href は javascript:/data: を落とす。rehype-sanitize は style と svg を許さない。postMessage は origin を確かめる。Netron は独自の CSP で、モデルを解析するだけ。
- **構築・秘密**: 生成する秘密のファイル (backend.env・ai-worker.env・sssd.conf・compose など) は 0600 root。秘密をプロセスの引数に載せない (例外は SR-81)。git の履歴に、今使っている秘密は無い。Qdrant・SearXNG・Collabora・Authentik は 127.0.0.1 で待つ。Caddy は内部ヘッダを剥がし、`/api/v1/internal` と `/api/ai` を 404、Collabora の管理と変換の口を 403 にする。native-stack・web-assets・モデルは manifest の sha256 で照合する。CI は pull_request_target を使わず、secrets も使わない。モバイルのセッションは Keychain / Keystore に置き、バックアップから外している。
- **外向きの通信**: OpenAI 互換の行への送信は、既定ヘッダの無い専用クライアントを通り、内部トークンは付かない。bearer は reqwest が別ホストへのリダイレクトで剥がす。設定の取得と変更は管理者だけ。一般ユーザーが URL を決められる外向きの経路は yt-dlp だけ。Drive の q パラメータは引用符を逃がす。TLS の検証を外すのは、Collabora の内部リンクの opt-in だけ。ブランディングは管理者だけが置け、PNG/ICO に描き直す。

## 依存パッケージ

- **CI**: 602f33cb で cargo audit と `pnpm audit --prod --audit-level high` が通っている。cargo audit の除外は 2 件で、どちらも修正版が無く、理由が `apps/backend-rs/.cargo/audit.toml` にある。
- **手元の `pnpm audit --prod`**: pnpm の集計は high 1・low 4 で、勧告は high 1 つと low 3 つ (DOMPurify 2・KaTeX 1) だった。
  - high の 1 件 (GHSA-2p57-rm9w-gvfp、ip) は、CI で理由付きで除外しているもの。webtorrent の Node 側からしか届かない。
  - low の 2 件は DOMPurify の IN_PLACE の不具合 (GHSA-p98j-92pf-mc4p、GHSA-6688-9rhm-gjv2)。アプリのコードで IN_PLACE を使うのは電子書籍のサニタイザ (`utils/bookSanitize.ts`) だけで、これは修正版の 3.4.16 を読む。脆弱な 3.4.15 は Monaco の内部だけにある。
  - low の 1 件は KaTeX (GHSA-238p-pmpm-9mq7)。別にプロトタイプ汚染があることが前提。

## 見ていない範囲

- **実行**: どれも静的に読んだだけで、dev・ブラウザ・ffmpeg でファイルを処理させては確かめていない。SR-1 と SR-5 は、仕組みを手と検証役が読んで確かめたもので、実証はしていない。
- **ネイティブのツールの版の既知の脆弱性**: ffmpeg・Ghostscript・libheif・poppler・LibreOffice・exiftool・ImageMagick の、使っている版の CVE は調べていない。「パーサの任意コード実行が前提」の件 (SR-16・SR-29・SR-37・SR-42・SR-44) の重さは、ここで変わる。
- **ベンダーのライブラリ**: x3dom・dwv・ruffle・foliate-js・Excalidraw・pcb-stackup・viz-js などの本体は読んでいない。EmulatorJS は必要な関数だけ読んだ。
- **Collabora のクライアント**: サーバーから来た内容をどう描画するか。SR-11 が XSS まで進むかは、ここで決まる。
- **Authentik の実際の設定**: 評判ポリシー、ユーザー名の変更可否、登録の流れ。SR-8・SR-9 の成り立つ条件に関係する。
- **写真の検索の内部**: photo_store の search.rs・similarity.rs の中身。
- **リリースの配布物**: GitHub Releases の配布物そのもの (SR-84 は手元の木で確かめた)。
