# セキュリティの精査の修正 (2026-10-06)

[security-review-2026-10-06.md](../../research/done/security-review-2026-10-06.md) の SR-1〜SR-94 を全部直す (SR-86〜SR-94 は修正の作業中に見つけて足した)。
段は「同じ部品を触るものをまとめる」「重いものと未認証で届くものを先に」で並べた。
1 件直して検証が通るごとに、表の状態を ✅ にする。直した件は調査の文書から節を消す (PA と同じ規約)。

## 進捗

| 段 | 内容 | 件数 | 済み |
| --- | --- | --- | --- |
| 1 | 未認証で届く口 | 5 | 5 |
| 2 | フロントの同一オリジンでの実行と外部の読み込み | 8 | 8 |
| 3 | AI チャットの外向きの経路と確認待ち | 13 | 13 |
| 4 | メディア処理の入力と上限 | 8 | 8 |
| 5 | 認証とセッション | 6 | 6 |
| 6 | ファイル API と共同編集 | 11 | 11 |
| 7 | WebDAV・FUSE・ストレージのバックエンド (と SR-88・SR-89) | 11 | 11 |
| 8 | 写真と共有 (と SR-90〜SR-92) | 12 | 12 |
| 9 | RAG の索引ワーカーとタスクキュー (と SR-93・SR-94) | 9 | 9 |
| 10 | run_code のサンドボックス | 2 | 2 |
| 11 | プロセスの分離と構築 | 9 | 9 |
| 計 | | 94 | 94 |

## 進め方

- 段は 1 本ずつ進める。cargo はコンテナ (rag-system-dev) の中で 1 本だけ走らせる (ホストのメモリを dev と分け合っているため)。
- 1 件ごとに、触ったモジュールのテストを足して通す。段の終わりに CI と同じ検査を通す: `cargo test --lib`・`cargo check --bins`・`cargo clippy --all-targets --no-deps -- -D warnings`、フロントは lint・vitest・`tsc -b`、構築は `bash -n` と `scripts/check-settings-registry.sh`・`scripts/check-proxy-routes.sh`・`scripts/check-doc-links.py`。
- 1 件 (か、同じ関数を触る数件) ごとに commit して push する。この文書の ✅ と、調査の文書から消した節を同じコミットに入れる。
- 段が終わったら [security-review-fixes-2026-10-06.md](../../prs/security-review-fixes-2026-10-06.md) に段の節を足す。
- async-setup.sh の変更は、dev の次のセットアップで効く。セットアップはコンテナを作り直すので、この作業の中では流さない。prs に「次のセットアップで確かめること」を残す。

## 着手前に決めたこと

規模の大きい件は、次の形で直す (推奨の案をそのまま採った)。

1. **SR-10 (平文 HTTP の Cookie)**: HTTPS は強制できないので、APP_PUBLIC_URL が https のときは Cookie に Secure と `__Host-` を付ける。http のときはセットアップの完了表示とログで危険を明示する。
2. **SR-14 (Collabora と同一オリジン)**: 別のオリジンに分けるのは構成の変更が大きいので、今回は上流の CSP を落とさず `frame-ancestors` だけを書き換える。別のオリジンへの分離は remaining.md に残す。
3. **SR-17 (fs バックエンドの ACL)**: fs にも gdrive と同じ所有者・ACL の項目を持たせる。未設定の既定は、fs も gdrive も「管理者だけ」に倒す (稼働系は dev だけなので、互換のための全許可は残さない。PA-76 の判断を改める)。設定画面には所有者と ACL の欄を足す。
4. **SR-21 (next_offset の数え方)**: 可視性を SQL に入れて、見えない行を数えない。共有では、検索を共有のルートに SQL で閉じ込める。
5. **SR-25 (別ノードのチャットのモデル)**: モデルの行に「ファイルを読むツールを確認待ちにする」設定を足し、別ノード (AI ゲートウェイ経由) の行では既定で有効にする。
6. **SR-37 (rag-ai の環境変数)**: ユニットごとに要る変数だけの env ファイルを作る。全権トークンを持つ索引ワーカーは、Python の AI サービスと別の利用者 (rag-index) で動かす。
7. **SR-44 (変換器を root で動かす)**: 外部の変換器 (ffmpeg・ffprobe・ImageMagick・exiftool・heif-thumbnailer・rsvg-convert) は、起動を 1 つの関数にまとめ、専用の非特権の利用者に落として、環境を空にしてから動かす。入力は root が開いた fd を渡し、子にはデータディレクトリを見せない。
8. **SR-48 (ログアウトで失効しない)**: セッションに乱数の id を持たせ、SQLite の表で引く。ログアウトとフロントチャネルログアウトで行を消す。

## 段 1: 未認証で届く口

| SR | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SR-2 | high | WOPI の PutFile は Request で受け、share_ の判定・トークン・check_writable を済ませてから本文をストリームで一時ファイルへ読む。Caddy の /api/wopi にも上限を付ける | ✅ |
| SR-3 | high | 共有へのアップロードは、共有の存在・期限・パスワード・allow_write を multipart を読む前に確かめ、テキスト欄は数 KB の上限で読む (認証つきの upload.rs の同じ形も直す) | ✅ |
| SR-83 | low | AI サービスの encode-text は、トークンを確かめてから本文を読み、Content-Length と読み取りの上限を掛ける | ✅ |
| SR-7 | medium | /api/setup・セットアップの favicon・Drive の setup は、起動時に 0600 のファイルへ書くワンタイムトークンを必須にし、Caddy でループバック以外からを 403 にする | ✅ |
| SR-11 | medium | cool.html の app_ws_origin は、ホストが要求の X-Forwarded-Host (無ければ Host) と一致するときだけ使う | ✅ |

## 段 2: フロントの同一オリジンでの実行と外部の読み込み

| SR | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SR-1 | critical | emulator.html の system を既知のコア名と別名の固定の集合で検査し、外れたら起動しない。rom も同じオリジンの /api/ の経路だけにする | ✅ |
| SR-6 | high | チャットの回答の画像は、同じオリジンと data:/blob: だけを img にし、外部の URL はリンクの文字列で出す (GrowiMarkdownPreview に画像の許可判定の口を足す) | ✅ |
| SR-39 | medium | /pages は Sec-Fetch-Site: same-origin で Sec-Fetch-Dest が script・worker 系の要求を拒む | ✅ |
| SR-40 | medium | .eml の添付の Blob は application/octet-stream に固定し、表示に型が要る画像だけを許可リストの型にする (GzipPreview の SVG も同じ) | ✅ |
| SR-14 | medium | cool.html の中継で上流の CSP を残し、frame-ancestors だけを書き換える (決めたこと 2) | ✅ |
| SR-77 | low | メールのプレビューの CSP の meta を文書の先頭に置く (htmlPreviewSrcDoc と同じ形) | ✅ |
| SR-78 | low | 共同編集の相手の名前を CSS に入れない (名前札は textContent で描く) | ✅ |
| SR-79 | low | アプリの DOM に入れる SVG の URL 属性は `#` で始まる文書内の参照だけにし、image・feImage の外部 URL は落とす | ✅ |

## 段 3: AI チャットの外向きの経路と確認待ち

| SR | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SR-4 | high | yt_dlp_info・yt_dlp_search と download の事前取得を確認待ちにする。管理者の設定で yt-dlp のツールを外せるようにする | ✅ |
| SR-23 | medium | yt-dlp に渡す値は url::Url で解析して http/https を必須にし、検索式は許可リストの形だけにする。リダイレクト先も私設アドレスとポートの検査に掛ける (yt-dlp の外向きの通信を、検査するプロキシ経由にする) | ✅ |
| SR-24 | medium | 一般ユーザー向けの status から MCP の設定の中身を外し (名前・件数・エラーだけ)、中身は管理者だけに返す | ✅ |
| SR-25 | medium | モデルの行に「読むツールを確認待ちにする」設定を足し、別ノードの行では既定で有効にする (決めたこと 5) | ✅ |
| SR-26 | medium | MCP の確認カードに呼び出しの引数を出す (長いものは折りたたみ、秘密らしいキーは伏せ字) | ✅ |
| SR-45 | medium | サブエージェントの委任先は、利用者が明示しない限り親と同じ種類 (ローカル同士) の行だけにする | ✅ |
| SR-64 | low | chat の入口で session_id の持ち主を先に確かめ、違えば錠と中継表に触る前に 404 | ✅ |
| SR-65 | low | 確認待ちの上限を利用者ごとに数え、超えた分はその利用者の古いものから消す | ✅ |
| SR-66 | low | MCP の「常に許可」をサーバーとツールの組ごとにする | ✅ |
| SR-67 | low | AI 用のクライアントはリダイレクトを辿らない | ✅ |
| SR-68 | low | チャットの優先の主張に連続時間の上限を付け、利用者ごとに間隔を絞る | ✅ |
| SR-69 | low | stdio の MCP サーバーは環境を空にしてから、PATH・HOME・LANG と設定の env だけで起動する | ✅ |
| SR-75 | low | search_rag の queries を固定の件数で切る | ✅ |

## 段 4: メディア処理の入力と上限

| SR | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SR-5 | high | ffmpeg・ffprobe の入力に format_whitelist を付け、concat・hls・dash などの、ほかのファイルを参照する demuxer を除く | ✅ |
| SR-28 | medium | アーカイブの中身の一覧に、件数と読み進めた量の上限を掛け、超えたら truncated で返す | ✅ |
| SR-29 | medium | EPS・PS を ImageMagick の policy で none にし、サムネイルの対象から外す | ✅ |
| SR-30 | medium | OOXML・ODF の抽出は、実際に読んだ量で切り、合計にも上限を掛ける。原本の取得もサイズで足切りする | ✅ |
| SR-31 | medium | サムネイルと顔の切り抜きは、先にサイズで足切りし、画像は Limits 付きの Reader で読む | ✅ |
| SR-32 | medium | キーフレームの抽出は scratch の作業場所に移し、ffmpeg の側で枚数を絞る | ✅ |
| SR-33 | medium | zip を開く前に、ファイルの大きさと中央ディレクトリの件数の比を確かめる | ✅ |
| SR-71 | low | 写真のプレビューの変換・顔の切り抜き・probe・exiftool も、時間の上限のある共通の起動に寄せる | ✅ |

## 段 5: 認証とセッション

| SR | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SR-8 | medium | IdP と WebDAV から来た名前で引いた uid は、LDAP の範囲に限り、uid 0 とシステムアカウントを拒む | ✅ |
| SR-9 | medium | WebDAV の失敗を送信元と利用者名で数え、閾値を超えたら LDAP に行かずに 429。LDAP の操作にタイムアウトを付ける | ✅ |
| SR-10 | medium | https の構成では Cookie に Secure と `__Host-` を付け、http の構成では危険を表示する (決めたこと 1) | ✅ |
| SR-47 | low | 設定 DB が空なら認証を有効として扱い、起動時の設定の保存の失敗は致命にする | ✅ |
| SR-48 | low | セッションをサーバー側の表で引き、ログアウトで失効させる (決めたこと 8) | ✅ |
| SR-49 | low | 共同編集の WebSocket は upgrade の前に Origin を確かめる | ✅ |

## 段 6: ファイル API と共同編集

| SR | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SR-12 | medium | inode に「最後に中身を書いた uid」を持たせ、/relative の 2 人目の主体にする | ✅ |
| SR-13 | medium | /logs の limit を 1〜1000 に切り、一般ユーザーの絞り込みは SQL で行い、spawn_blocking で読む | ✅ |
| SR-50 | low | 名前の無い inode の DELETE は管理者だけにする | ✅ |
| SR-51 | low | system の stats・services・office-status は管理者だけにし、ai/status は一般ユーザーに URL とエラー文を返さない | ✅ |
| SR-52 | low | 共同編集の接続は、ACL・属性の変更と削除で check_writable をやり直し、外れた接続を閉じる | ✅ |
| SR-53 | low | 子孫からだけ見えるフォルダのメタデータは、ACL と xattr を空にして返す | ✅ |
| SR-54 | low | 見えない inode には 404、見えて書けないときだけ 403 にそろえる | ✅ |
| SR-55 | low | 変換結果の Content-Disposition は filename* で組み、unwrap をやめる | ✅ |
| SR-56 | low | 共同編集の awareness の名前は、サーバーが接続の uid から引いて配る | ✅ |
| SR-73 | low | 要約の SSE は事件ごとに可視性を見直す | ✅ |
| SR-87 | medium | Cookie で認証した GET・HEAD・OPTIONS 以外の要求には、Origin か Sec-Fetch-Site: same-origin を求める (内部トークン・WebDAV の Basic・WOPI のトークンの経路は対象外) | ✅ |

## 段 7: WebDAV・FUSE・ストレージのバックエンド

| SR | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SR-15 | medium | WebDAV の MOVE の移動元を authorize_unlink に置き換える | ✅ |
| SR-17 | medium | fs と gdrive のバックエンドに所有者と ACL を持たせ、未設定は管理者だけにする。設定画面に欄を足す (決めたこと 3) | ✅ |
| SR-18 | medium | fs バックエンドは symlink を辿らない (symlink_metadata、O_NOFOLLOW、ルートの下かの確認) | ✅ |
| SR-19 | medium | WebDAV の XML は、解析の前に入れ子の深さを数えて上限を掛ける | ✅ |
| SR-20 | medium | FUSE の setxattr に、inode あたりの個数と合計の上限を掛ける (WebDAV と共通の定数) | ✅ |
| SR-46 | medium | Drive のキャッシュは、データディレクトリの下の root の 0700 に置き、ファイルは O_NOFOLLOW・0600 で作る | ✅ |
| SR-59 | low | FUSE の link は、元の inode の可視性と書き込み権 (か所有者) を求める。WebDAV の DELETE・MOVE は要求の名前を使う | ✅ |
| SR-60 | low | FUSE の getxattr・listxattr は、先に可視性を確かめる | ✅ |
| SR-61 | low | FUSE で ACL の `*` を当てる相手を、アプリの利用者の uid の範囲に限る | ✅ |
| SR-88 | medium | ファイルの上書き (PUT files/:uuid) は Request で受け、書き込み権を確かめてから本文をストリームで一時ファイルへ読む (SR-2・WebDAV の PUT と同じ StagedBody) | ✅ |
| SR-89 | low | 共同編集の client_id は接続の uid と結び付け、別の uid が同じ id を使う接続は拒否する (またはサーバーが id を振る) | ✅ |

## 段 8: 写真と共有

| SR | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SR-21 | medium | 写真の一覧と検索は可視性を SQL に入れ、見えない行を数えない。共有はルートに SQL で閉じ込める。fill_page の他の一覧も合わせる (決めたこと 4) | ✅ |
| SR-22 | medium | 人物・クラスタ・顔の変更は、触る写真への書き込み権を求める。統合は呼び手に見えないクラスタを移さない | ✅ |
| SR-57 | low | アルバムの共有は、作成者が各写真に書き込み権を持つことを求める | ✅ |
| SR-58 | low | 共有の uuid の解決で、ルートの全件の照合はアルバムの共有のときだけにする。顔のサムネイルの代表は SQL で引く | ✅ |
| SR-62 | low | 写真の SSE の AssetDeleted は、その写真を見られた購読者にだけ流す | ✅ |
| SR-63 | low | 人物とクラスタの一覧の件数と id は、呼び手に見える写真だけで数え直す | ✅ |
| SR-72 | low | 共有の summary・transcript は、パスを共有のルートからの相対にし、所有者と ACL の欄を落とす | ✅ |
| SR-85 | low | 逆ジオコーディングに有効・無効と宛先の設定を足し、外部サービスの一括の停止に従わせる。座標は 5 桁に丸める | ✅ |
| SR-86 | low | チャットの photo_search の queries を、search_rag (SR-75) と同じ件数で切る | ✅ |
| SR-90 | medium | 共同編集の保存は Request で受け、権限を確かめてから本文を上限付きで読む (SR-88 と同じ形) | ✅ |
| SR-91 | low | fs バックエンドは、確かめたパスではなく開いた File を呼び手に渡す口を足し、ダウンロード・プレビュー・索引をそれに替える | ✅ |
| SR-92 | low | ttl_for は、`*` を含む ACL の inode をキャッシュしない (アプリの利用者以外に届かせない) | ✅ |

## 段 9: RAG の索引ワーカーとタスクキュー

| SR | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SR-34 | medium | 索引ワーカーと ffmpeg ワーカーの監査の行は、ファイルの所有者 (無ければ uid 0 のシステム行) で書き、システム行は管理者だけに見せる | ✅ |
| SR-35 | medium | worker-reset と claim は、試行の上限を超えた行を failed にする | ✅ |
| SR-36 | medium | repath の id を uuid から決め、重ねる。repath と index のキューを交互に取る | ✅ |
| SR-38 | medium | 索引ワーカーの子の起動を 1 つにまとめ、環境を空にしてから要る変数だけ入れる | ✅ |
| SR-74 | low | 埋め込みサーバー (llama-server) に、専用の API キーを付ける | ✅ |
| SR-76 | low | 検索と要約で、索引の指紋と今の inode の (size, mtime) が食い違う点は本文を返さない | ✅ |
| SR-84 | low | 使われていない patch_native_backend_sources を消し、root が状態のファイルを読むときは O_NOFOLLOW で開いて通常ファイルか確かめる (読み方は入った。関数の削除が残る: prs の「段 9」の「残り」) | ✅ |
| SR-93 | low | 変換・高解像度化・チャットのメディアも、開いた File (か、その fd) をジョブまで持たせ、パスで開き直さない (SR-91 の残り) | ✅ |
| SR-94 | low | 写真に結び付かない PeopleChanged は、その人物を見られる人と管理者にだけ流す (SR-62 の残り) | ✅ |

## 段 10: run_code のサンドボックス

| SR | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SR-27 | medium | stdout・stderr は上限まで読んで捨て、作業場所に大きさの上限を付け、run_code に全体と利用者ごとの同時実行の上限を入れる | ✅ |
| SR-70 | low | 作業ディレクトリの親を 0700 で作る | ✅ |

## 段 11: プロセスの分離と構築

| SR | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SR-16 | medium | rag-backend に UMask=0077、データディレクトリの各場所を root の 0700 にし、既存の分も直す。rag-ai のユニットは書ける場所を絞り、ストレージと DB を InaccessiblePaths で隠す (UMask 以外は prs の「段 11 (データの権限と env の分割)」、UMask は run_code の作業場所のファイルを 0644 にした後に「段 10 (と SR-16 の残り)」で入った) | ✅ |
| SR-37 | medium | ユニットごとの env ファイルに分け、索引ワーカーを別の利用者で動かす (決めたこと 6) | ✅ |
| SR-41 | medium | セットアップでホストの RAG_DATA_DIR を 0700 にし、親が他人に書けるなら止める | ✅ |
| SR-42 | medium | Caddy の管理 API を caddy だけが触れる Unix ソケットにする | ✅ |
| SR-43 | medium | realesrgan をデータディレクトリの外の root だけが書ける場所に置き、展開済みのものも sha256 で照合する | ✅ |
| SR-44 | medium | 外部の変換器を、専用の非特権の利用者・空の環境・fd 渡しの入力で動かす (決めたこと 7) | ✅ |
| SR-80 | low | Ollama は版と sha256 を固定したバイナリ、Docker イメージはダイジェストで固定、yt-dlp は版を固定してハッシュ付きで入れる。Docker と apt-fast の鍵は指紋を照合する | ✅ |
| SR-81 | low | GITHUB_TOKEN のヘッダは、curl の引数ではなく 0600 の一時ファイルか標準入力で渡す | ✅ |
| SR-82 | low | /opt/rag-system の展開に --no-same-owner を付け、root の所有にする | ✅ |
