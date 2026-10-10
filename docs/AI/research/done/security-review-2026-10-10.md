# セキュリティの精査 (2026-10-10)

main の e3a6b1d3 を、セキュリティの観点だけでもう一度読んだ。3 回目の精査になる。
前回の精査 ([security-review-2026-10-07.md](../done/security-review-2026-10-07.md)、SC-1〜SC-80) は今日すべて直し終えた。
今回は、その修正で入ったコード (193d5f69 からの 98 コミット、約 2 万 8 千行) に抜け道が無いかを主に見た。
差分を起点に、呼び出し元・呼び出し先・同じ型の別の入口まで辿った。
前回「見ていない範囲」に残した所 (Google Drive の書き込みの経路、可視性の索引の更新、ストリームの解析、ビューアのパーサ) も今回は読んだ。

領域ごとに 9 本のエージェントが候補を探し、別の 10 本がコードを読み直して確かめた。
high の 5 件 (SD-1〜SD-5) は、手でもコードを読んだ。
どれも静的に読んだだけで、dev やブラウザで動かしては確かめていない。
候補は 106 件。同じ根の重複 10 件をまとめ、反証された 1 件を除いて、95 件が残った。

ID (`SD-n`) は振り直さない。直したら本文から消し、要約はコミットメッセージに残す (SC・SR・PA と同じ規約)。
この文書は調査で、直し方は書いていない。

> 修正の方針と進捗は [security-review-fixes-2026-10-10.md](../../plan/done/security-review-fixes-2026-10-10.md)。94 件を直した。SD-46 だけは行わない (理由は plan の冒頭と SD-46 の節)。

## 件数

| severity | 件数 | 主なもの |
| --- | --- | --- |
| critical | 0 | — |
| high | 0 | 共有リンクから届くアーカイブと ZIP の重い経路 (SD-1〜SD-4)、マークダウンの `srcset` が画像の判定を通らない (SD-5) |
| medium | 0 | 変換器の uid が FUSE の `*` に入る (SD-15)、仲介のソケットを誰でも塞げる (SD-16)、whisper-server の経路がコマンドラインから読める (SD-17)、ビューアのパーサ (SD-31〜SD-39) |
| low | 1 | — |

出どころで分けると、次のとおり。

| 出どころ | 件数 | SD |
| --- | --- | --- |
| 前回の修正で入ったコードそのものの欠陥 (退行を含む) | 13 | 6・15・16・17・21・27・53・62・64・77・89・90・92 |
| 前回までの修正の横の経路 (修正が 1 か所の入口にだけ掛かった) | 54 | 下の 3 つ以外 |
| 前回の記録の「気づいた別の問題」と「見ていない範囲」で、今も成り立つもの | 22 | 23・31〜39・44・54・55・58・59・60・84〜88・95 |
| 前回までの修正と関係の無い、新しく見つけたもの | 6 | 13・19・28・30・45・94 |

## まず読むもの

- **SD-1〜SD-4 (high)**: 前回の SC-2 で入れた重い読みの門は、アーカイブの取り出し・SQLite のプレビュー・共有の人物の集計の 3 か所にしか掛かっていない。
  アーカイブの一覧は札をハンドラ側に持つので、接続を切ると札だけ返る (SD-1)。
  ZIP の流し出しには本数の上限も期限も無い (SD-3)。
  7z のヘッダ (SD-2) と ZIP の中央ディレクトリ (SD-4) は、ファイルが宣言する大きさのままメモリを取る。
  どれも共有リンクの URL から届き、root のバックエンド (Web・WebDAV・FUSE) を落とせる。
- **SD-5 (high)**: マークダウンの `<picture><source srcset>` は、チャットの画像の判定 (SR-6・SC-52) も参照の書き換えも通らない。
  プロンプトインジェクションで、返答を表示しただけで外へ要求が出る。
- **SD-15 (medium)**: SC-12 で変換器を 3,000,000 台の uid で動かすようにした結果、その uid が FUSE の ACL の `*` の対象に入った (SR-61 の退行)。
  バックエンドから起動する変換器はマウント名前空間を持たないので、`/mnt/rag` が見える。
- **SD-16・SD-17 (medium)**: SC-18 の変換の仲介のソケットは 0666 で、要求を読み切ってから相手の uid を確かめる。
  SC-16 の whisper-server の経路は、どの uid からも `/proc/<pid>/cmdline` で読める。
  どちらもサーバー上のローカルの利用者に開いた口になっている。

### 前回の「気づいた別の問題」の今

| 前回の記録 | 今 |
| --- | --- |
| `common::process` は子を刈り取った後にグループを止める (10-07 段 9) | 残る (SD-60) |
| アップロードの空き容量の下限のテストが落ちた (10-07 段 9) | 直っている (dd4744cc) |
| dev に rag-index・rag-ai・rag-convert が無い (10-07 段 9) | dev の状態。今回は dev を見ていない |
| dev の LXD の proxy に `proxy_protocol` が無い (10-07 段 10) | 本番の流れでは、2 回目の configure_lxd_proxies で有効になる。ただ、127.0.0.1 からなら誰でも PROXY のヘッダを送れる (SD-89) |
| ペイロードの tar に `.claude/worktrees/` が入る (10-07 段 10) | 残る (SD-95)。今の作業ツリーには 106 MB の作業木と `.claude/settings.local.json` がある |
| OpenVINO・dev の SSSD (10-07 段 10) | セキュリティの外 |
| ネイティブのプローブが環境を継ぐ (10-06) | 残る (SD-44) |
| ほかのローカルの利用者が FUSE の `*` を読む (10-06) | 1000 番台のサービスの利用者は SR-61 で外れた。変換器の uid が新しく入った (SD-15) |
| 後で足したストレージが隠れない (10-06) | 残る (SD-54) |
| データのマウントの付け直し (10-06) | セットアップの中で、`ALLOW_DATA_MOUNT_CHANGE=true` か初回のときだけ起きる。管理者の操作なので数えない |
| AI ノードの backend.env (10-06) | AI トークン以外の秘密は空になる (role_secret_names)。問題なし |
| Qdrant のポートの取り合い (10-06) | 今回も確かめていない |

## くり返し出た型

1. **本数・保持の時間・宣言の大きさに上限の無い重い経路** (前回の型 2 の続き。SD-1〜SD-4・SD-6・SD-8・SD-9・SD-11・SD-12・SD-14・SD-19・SD-27・SD-29・SD-30)。
   SC-2 の門は 3 か所に入ったが、門の外に同じ重さの入口が残った。
   門の中でも、相手が読み進めるまで札を持ち続けるので、読まない接続 4 本で全員が 503 になる (SD-6)。
2. **ファイルが宣言する数と大きさを信じる** (全体監査の型 4 の続き。SD-2・SD-4・SD-31〜SD-39・SD-84〜SD-88)。
   サーバーでは 7z のヘッダの展開量と LZMA の辞書、ZIP の中央ディレクトリ。
   フロントでは GDS の AREF・KiCad の変数の展開・CIF の単位胞・VOX のチャンク・NIfTI の断面・Vensim のグリッド。
   PA-206・PA-225 で入れた予算と共通の目盛りの関数に、移っていない所が残っている。
3. **前回までの修正の横の経路** (前回の型 3 の続き、54 件)。
   SC-25 の画像のコピーは run_code の図を通らない (SD-22)。
   SC-51 の「会話が読んだか」の判定は、前のターンの添付と大きすぎて落としたトレースを数えない (SD-65・SD-67)。
   SC-57 の本文の剥がしは、失敗の記録と再試行の催促に効かない (SD-66)。
   SC-26 のセッションの失効は、公開共有の SSE・進行中のチャットのターン・Collabora の編集画面に届かない (SD-74・SD-42・SD-46)。
   SC-67 の外部の読み込みの止めは、HLS の 2 つ目の URI と foliate-js の章に掛かっていない (SD-79・SD-80)。
4. **サーバー上のローカルの利用者に開いた口** (前回の型 4 の続き。SD-15・SD-16・SD-17・SD-21・SD-64・SD-89・SD-90・SD-91)。
   前回は「細工ファイルの解析を別の uid に出す」ことを進めた。
   その結果、uid の間の口 (ソケット・コマンドライン・/tmp・環境・PROXY のヘッダ・Ollama の runner のポート) が増え、認証の無いものが残っている。
5. **可視性で絞る前に切る、全利用者で 1 つの空間** (前回の型 6 の続き。SD-24・SD-26・SD-75・SD-76・SD-78)。
   顔の一覧の offset、人物の候補の LIMIT 20、人物の名前の UNIQUE、類似グループの rank が、他人の非公開の物の存在を漏らす。
   複数バックエンドの構成では、写真の ino が大域の番号になり、利用者ごとのクラスタの分離 (SC-20) が効かない (SD-25・SD-29)。
6. **セッションと利用者の失効が届かない、長く生きるもの** (SD-41・SD-42・SD-43・SD-46・SD-48・SD-74)。
   Samba の passdb の古いパスワード、ログアウトの後も動くチャットのターン、去った利用者が作った共有リンク、Collabora の編集画面、公開共有の写真の SSE。

## 脅威モデルと severity

攻撃者の 7 種類と severity の基準は、前々回 ([security-review-2026-10-06.md](../done/security-review-2026-10-06.md) の「脅威モデルと severity」) と同じにした。

- 管理者ができて当然のこと (設定で任意のパスや URL を指定する、fs バックエンドで任意のホストのパスをマウントする) は欠陥に数えない。アプリの管理者と OS の root の間は、守っている境界ではない。
- 「パーサ (ffmpeg・ImageMagick・Python のライブラリ・Ollama の画像のデコーダなど) に任意コード実行の脆弱性がある」ことが前提の件は medium にそろえた。
- 未認証でサービスを落とせるものは high にした。共有リンクや公開ページの URL を知っているだけの人も、アカウントを持たないので未認証として扱った (SD-1・SD-3)。
- 細工したファイルが要るもので、1 要求でプロセスごと落ちうるもの (SD-2・SD-4) は high にした。置けるのは一般ユーザーと書き込みの共有の受け手 (アカウント不要) で、開くのは共有リンクの受け手でもよい。前回、自分の共有の細工した .db を medium とした SC-7 は、1 要求の重さが CPU と時間だった。
- フロントのビューアのパーサは、全体監査の型 4 にそろえた。細工したファイルを開いた人のタブだけが固まるものは medium、例外になってエラーの表示で止まるものは low。

## 進め方

9 の領域に 1 本ずつ finder を割り当てた: 認証・セッション、ファイル API、共有・公開ページ・WOPI、ストレージ・FUSE・WebDAV、変換器と run_code、AI チャット、写真と運用の API、フロント、構築と配置。
フロントの finder は、ビューアのパーサの読み取りを別の 1 本に分けた (FRONTPARSE)。
finder は前回の修正の差分 (`git diff 193d5f69..e3a6b1d3`) を起点に読み、候補を 1 件ずつ JSON に書き出した。見た範囲と、問題なしと判断した点も別に残した。

検証役は 10 本で、領域ごとにまとめて読み直した。
候補ごとに反証を試み、呼び出し元・ミドルウェア・Caddy の設定・systemd のユニット・依存のクレートのソースまで辿って、止める処理が無いかを探した。

| 判定 | 件数 |
| --- | --- |
| 主張どおり | 68 |
| 核心は正しく、細部が違う | 27 (SD-1・2・6・10・16・20・22・29・38・39・40・41・44・47・49・50・53・54・58・61・64・66・77・81・82・85・94。各項目の「検証 (候補との違いあり)」) |
| 同じ根の重複 (代表にまとめた) | 10 (SHARE-5 → SD-3、SHARE-V1 → SD-4、SHARE-6 → SD-6、AUTH-4・CONVERT-6 → SD-15、DEPLOY-6 → SD-16、CONVERT-8 → SD-64、AUTH-9・SHARE-3 → SD-74、FRONTPARSE-15 → SD-31) |
| 反証 | 1 (末尾の表) |

検証役が足した候補が 3 件ある。
ZIP の中央ディレクトリの件 (SD-4) は、ファイル API と共有の検証役が別々に見つけたので 1 件にまとめた。
共有の作成の Argon2 の照合の件 (SD-30) は、写真の検証役が同じ形のループを読む途中で見つけた。

severity は 5 件で変えた。理由は各項目の「severity の見直し」に書いた。
SD-28 は、同じ型の SD-23 を検証役が medium に上げたので、取りまとめでそろえた。

途中で 1 本の応答が安全分類器に止められた。
フロントの finder が Excalidraw の iframe の要素を読む途中で止まり、欠陥と根拠だけを書く形で続けた。止まった所は検証役が読み直した (SD-83)。

## critical

## high

## medium

## low

### SD-46 [行わない] ログアウト・強制ログアウトの後も、それより前に開いた Collabora の編集画面 (coolwsd の WebSocket) は切られない。SC-27 の sid の検査は coolwsd がホストへ WOPI の要求を送ったときにしか効かない

- 攻撃者: 一般ユーザー
- 場所: `apps/backend-rs/src/api/wopi.rs:215`、`apps/backend-rs/src/api/wopi.rs:236`、`apps/backend-rs/src/api/auth.rs:1128`、`apps/frontend-web/src/components/FileExplorer/Viewers/Specialized/DocumentPreview.tsx:92`、`async-setup.sh:3878`
- 既知: SC-26・SC-27 (長い接続とトークンをセッションに結び付けた修正の横の経路)

SC-27 で WOPI の JWT に sid を入れ、validate_wopi_token (wopi.rs:215) がセッションの生存を見るようになったが、効くのは coolwsd がホストに WOPI の要求 (CheckFileInfo・GetFile・PutFile) を送ったときだけ。coolwsd は文書を開くときに CheckFileInfo/GetFile を 1 回呼んだ後、編集の WebSocket (/cool、Caddy から coolwsd へ直接、async-setup.sh:3878) をトークンで再検証しない。ホストから coolwsd の編集のセッションを閉じる経路 (adminws など) も使っていない。

影響: 盗んだ Cookie で発行したトークンで Office の文書を開いておけば、被害者のログアウトや管理者の強制ログアウト (SC-33) の後も、その文書を開いている間は、同じ文書を開いている正しい利用者の入力をリアルタイムに読み続けられる。攻撃者の保存 (PutFile) は 401 になるが、編集は coolwsd の中の共通の文書に入るので、正しい利用者の保存で書き込まれうる。

検証: バックエンドの側は主張どおり: validate_wopi_token (api/wopi.rs:215-234) の sid の検査 (SessionBinding::still_holds) は CheckFileInfo・GetFile・PutFile の要求のときだけ走る。logout_handler (auth.rs:1128-1159)・end_sessions_of (auth.rs:404-409) は announce_sessions_ended だけで、その購読者は SSE の包み (auth.rs:360-398) と共同編集の WebSocket だけ。coolwsd の編集の WebSocket は Caddy から coolwsd へ直接 (`/cool collabora -`、async-setup.sh の CADDY_PROXY_ROUTES) で、バックエンドを通らない。ホストから coolwsd のビューを閉じる経路も無い (/cool/adminws は Caddy で 403、async-setup.sh:3890、バックエンドからの呼び出しも無い、grep)。フロントは access_token を cool.html の URL に入れて iframe を開くだけ (DocumentPreview.tsx:92)。SC-26 の修正で共同編集 (テキスト) には session_ended の枝を入れたが、Office の編集は同じ手当てを受けていない。確かめていない点: coolwsd が編集中に CheckFileInfo を呼び直すか、PutFile が 401 のときに別の参加者のトークンで保存し直すか (coolwsd のソースは見ていない)。したがって『攻撃者の入力が他の参加者の保存に乗る』は coolwsd の挙動次第。前提は SC-26・SC-27 と同じ Cookie の写しで、届くのは開いていた文書だけなので low のまま。

実験で確かめた (2026-10-10、dev の Docker の collabora/code:latest = coolwsd 26.04.4.1。WOPI の口を模した小さなサーバーを別に立て、coolwsd の WebSocket に直接つないで、要求を全部記録した): (1) CheckFileInfo と GetFile は、文書を開いた (あるいは別の参加者が加わった) ときに 1 回ずつだけで、200 秒の編集の間も呼び直さない。(2) PutFile は、保存を起こした参加者のトークンで来る。(3) 参加者 A のトークンを 401 にすると、A の保存は `saveunauthorized` (「Invalid or expired access token」) で失敗するが、A の WebSocket は切られず、A は編集と受信を続ける。直後に、同じ内容 (A の入力を含む 5413 バイト) が B のトークンの PutFile として 200 で保存された。つまり『攻撃者の入力が他の参加者の保存に乗る』は成り立つ。(4) `access_token_ttl` を 30 秒後にして開いても、coolwsd は期限を自分では強制しない。期限後も A のトークンで自動保存の PutFile が出る。切れたときの通知 (`tokenexpired`) はブラウザのページ宛てで、記録した範囲では来なかった。(5) coolwsd の管理コンソールの命令は `kill <pid>` (文書の全員を落とす)・`shutdown` などで、1 つの参加者だけを切る命令は無い。ブラウザからのトークンの差し替え (`Reset_Access_Token` → `resetaccesstoken`) はある。

元の候補: AUTH-7

## 反証したもの

| 候補 | 主張 | 判定と理由 |
| --- | --- | --- |
| FRONT-7 | 3D のプレビューの VRML (.wrl) だけ参照の書き換え (createAssetResolver) を通らず、ImageTexture の URL をそのまま読み込む | 反証: VRMLLoader に manager が無いこと (ThreeDPreview.tsx:640-644 new VRMLLoader()、他は assetManager()) と、ImageTexture の url を textureLoader.load(url) に渡すこと (three@0.183.2 VRMLLoader.js:1480-1482) は事実。ただし VRMLLoader.js:3340-3341 は textureLoader.setPath(this.resourcePath \|\| path) で、path は load の :80 LoaderUtils.extractUrlBase(url) (LoaderUtils.js:12-20、最後の / まで)。url は ThreeDPreview.tsx:81・:167 の buildContentUrl (fileUrls.ts:20-23) で、'/api/fs/files/<uuid>' か '/api/v1/public/shares/<token>/content?uuid=..' (fileUrls.ts:10-18) の path-absolute な同一オリジンの URL なので、path は '/api/fs/files/' か '/api/v1/public/shares/<token>/'。ImageLoader.js:47 は url = this.path + url と文字列でつなぐので、'https://外部/x.png' も '//外部/x' も '/api/fs/files/https://外部/x.png' のような同一オリジンのパスになり、外部へは出ない。MMDPreview が DefaultLoadingManager に掛けた URL の書き換えが残っていても、その結果は isResolvedAssetUrl に当たってそのまま返る (siblings.ts:112・:167-170・:190-193)。残るのは (1) 相対のテクスチャが兄弟のファイルに解決されず壊れる正しさの問題と、(2) '..' で同じオリジンの任意のパスへ閲覧者の Cookie 付きの GET を出せること。(2) は finder の『候補にしなかった気づき』の isResolvedAssetUrl の '..' と同じ型で、副作用のある GET は api/mod.rs のルートに見つからなかった (FRONT-V を書かなかった理由に記す)。VRML の他の url (Inline・Anchor・AudioClip・MovieTexture) は VRMLLoader.js:747-770・:866-868 で読まない。 |

## 問題なしと確かめた主な点

finder と検証役が「止める処理がある」と確かめたもの。前回の同じ節 ([security-review-2026-10-07.md](../done/security-review-2026-10-07.md)) に足す形で、前回の修正で入った部品を中心に残す。

- **認証**: auth_middleware の分岐の順 (内部トークン → AI トークン → 無認証 → /dav → /api/auth/・/api/wopi/ の素通し → セッション) は前回と同じで、X-User-ID は素通し以外の全分岐で置き換えるか消す。ルーターの `.route(` 173 本と merge される公開のルーターを全部列挙し、各ハンドラが認可の部品に届くことを確かめた。届かないものは、uid で絞るストアの問い合わせか、全員に同じ物を返すものだけだった。SC-26 (SSE は axum の Sse で、ミドルウェアがまとめて包む。WebSocket は共同編集の 1 本だけ)・SC-27 (WOPI の sid)・SC-29・SC-30・SC-31・SC-32・SC-33 は、それぞれの入口に掛かっていた。AI ノードの backend.env には AI トークン以外の秘密が入らない。
- **ファイル API**: 取り出し・SQLite のプレビュー・共有の人物の集計は、門の札を spawn_blocking の閉包に移しており、返し忘れは無い。SQLite のプレビューは読み取り専用・immutable・DEFENSIVE・trusted_schema=OFF で、同梱の SQLite に csv・fileio の仮想表は無い。共同編集は SC-35・SC-36・SR-89 と 60 秒ごとの見直しが効いていた。アップロードの名前は各段で validate_component_name を通る。HEAD と Range で門を抜ける経路は無い。
- **共有・公開ページ・WOPI**: SC-3 (再利用は作成者が同じもの)・SC-4 (パスワード画面に要求の値を入れない、`script-src 'self'`)・SC-5 (Range 付きで流す) は成り立っていた。公開ルートは要求ごとに共有の有効性・期限・Cookie・作成者の可視性を引き直す。SC-40 の予約は条件付き UPDATE 1 文で、並列でも上限を越えない。
- **ストレージ・FUSE・WebDAV**: WebDAV は Basic だけで、どのメソッドもパスの各段で check_visible を通る。PROPFIND の Depth infinity は 403。fs バックエンドの open_beneath と、親の記述子の下での作成・改名・削除・置き換えに抜けは無い。SC-45 は直っている (TTL は FS_ATTR_CACHE_PRIVATE のときだけ)。Google Drive の書き込みは、登録済みの id にしか届かない (例外は SD-58)。可視性の索引は、作成・削除・移動・ACL・所有者の変更のどれでも計算し直す (例外は SD-55)。
- **変換器と run_code**: 仲介は記述子を 23 本まで・program を 5 つの表・環境の名前を絞り、終わりを waitid(WNOWAIT) で見てから刈り取る。rag-convert@ は DynamicUser・PrivateNetwork・ProtectSystem=strict・データディレクトリと FUSE の親を TemporaryFileSystem で隠す。バックエンドの変換器の降格の順と、作業場所の読み戻し (O_NOFOLLOW・持ち主の uid・大きさ) は前回のまま。Command::new の表の外は `#[cfg(test)]` の中だけ。run_code は SC-49 の掃除と、像のハッシュ付きの pip が入っていた。
- **AI チャット**: 確認待ちの実行・却下は (operation_id, owner_uid) で取り出す。続きのターンの記録は (uid, operation_id) の鍵。MCP の requireApproval の既定は true で、MCP サーバーは変えられない。web_search の確認待ちは親・子・承認後の task の子で同じ関数を通る。SC-25 の画像のコピーは、ファイル・composer・添付の画像に掛かっている (例外は SD-22)。
- **写真と運用の API**: SC-9・SC-22・SC-61・SC-63・SC-65・SC-21 は、見つけたすべての入口に掛かっていた。派生画像のキャッシュのキーは blob の uuid と AUTOINCREMENT の顔 id で、他人の派生画像が同じキーで返る経路は無い。RAG の要約・字幕・検索はヒットごとに check_visible を通る。逆ジオコーディングは、呼び手に見える写真の座標の分だけを返す。
- **フロント**: swf-frame・preview-frame・x3d-frame・EPUB の章は opaque origin の枠で、メッセージの受け手は source と origin を確かめる。マークダウンの class は表だけ、Mermaid は strict、KaTeX は trust:false。isChatImageSrc は new URL で正規化してから判定する。isResolvedAssetUrl は `..` を解決しないが、副作用のある GET は見つからなかった (logout は POST だけ)。アプリの CSP には img-src・connect-src・frame-src が無いので、外部への取得は CSP では止まらない (SD-5・SD-79〜SD-83 の前提)。
- **構築と配置**: AI ワーカーと run_code の像の pip は `--require-hashes --only-binary :all: --no-deps`。pnpm の照合値はリポジトリの package.json から取る。秘密は 0600 で作ってから書き、Authentik のセットアップのトークンは 30 分で消える。compose の公開は全部 127.0.0.1。rag-ollama-guard は inet の表で IPv6 も掛かる。CI は contents: read で秘密を使わない。

## セキュリティではない気づき

読む途中で見つけた、機能の不具合の見込み。どれも動かしては確かめていない。

- アーカイブの取り出し (files.rs:4215) と ZIP の流し出し (files.rs:2934) は `local_read` でなく `get_read_path` (プールの中だけ) を使う。fs バックエンドのファイルは取り出せずに 404 になり、ZIP からは黙って抜ける。
- solid の 7z は 2 つ目以降の項目を取り出せない。sevenz-rust2 の for_each_entries は読まなかった項目を読み捨てないので、後ろの項目が前の項目のバイト列から読まれて CRC で失敗する。
- 共有の行と別の DB のバックエンドに置いた書き込みの共有では、share_upload_usage の外部キーで予約が失敗し、アップロードが 500 になる。
- 複数バックエンドの構成では photo_asset_view の virtual_path が空になり、フォルダの写真の共有が 1 枚も出さない。MediaMetadataStore::search の可視性の述語も全行を落とす。
- Drawio のプレビューが同時に 2 つあると、片方の保存を両方が受ける (受け手が source を見ない)。
- MMD のプレビューは three の DefaultLoadingManager に setURLModifier を残すので、一度開いた後はその解決器がほかの 3D の読み込みにも掛かる。
- VRML の相対のテクスチャは、モデルの URL のフォルダを文字列でつなぐので壊れる (反証した FRONT-7 の中で見つけた)。

## 見ていない範囲

- **実機**: すべて静的に読んだだけ。上流の挙動に頼った点がある: Caddy が不要な百分率符号を上流へそのまま渡すか・Chromium が送る前に復号するか (SD-53)、Ollama 0.34.2 の runner の待ち受けと /load (SD-91)、nftables の `destroy table` に要る核の版 (SD-92)、Linux の FUSE の readdir が `/` の名前で EIO を返すか (SD-59)、coolwsd が編集中に CheckFileInfo を呼び直すか (SD-46)、Authentik で無効にした利用者が LDAP の search から消えるか (SD-41・SD-48)、Drive の 1 項目 1 親への移行が古い項目で済んでいるか (SD-58)。whisper-server の `/load` は上流のソース (1.9.1) と配布物のバイナリの文字列で確かめた (SD-17)。ループの回数と時間は、検証役がループの形を写したスクリプトで測った (SD-31〜SD-39)。
- **ベンダーのライブラリの中身**: EmulatorJS・scratch-gui・Netron・dwv・djvu.js・x3dom・foliate-js・Excalidraw は、アプリとの境目と外部への取得だけを見た。unrar (C++) の中身と、同梱の SQLite 3.45.0 の既知の脆弱性は照合していない。rust-mcp-transport の子の止め方は読んでいない。
- **深く読んでいないもの**: ai_chat の searxng.rs・rag_search.rs・media.rs の大半・grep_tool.rs・uploads.rs、photo_preview_worker.rs と photo_similarity_worker.rs の upkeep、object_storage_backend.rs のプールの複製と rebuild_worker、startup_benchmarks.rs が root で起動する native-stack の実行ファイルとモデルの出どころ。Docker の既定の seccomp と AppArmor が LXD の入れ子で効くかは確かめていない。
- **AI ワーカーが実行時に取るモデル**: Hugging Face の revision を固定していないこと、insightface の buffalo_l の取得は、rag-ai が取るもので root の取得ではないので深く見ていない。
- **依存の既知の脆弱性**: `cargo audit` と `pnpm audit` は CI で回っているので、今回は版を確かめていない。
