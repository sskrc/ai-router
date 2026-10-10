# セキュリティの精査の修正 (2026-10-10)

> 95 件のうち 94 件を直した。**SD-46 は行わない**: dev の coolwsd で確かめた結果、WOPI のトークンの寿命を短くしても編集中の WebSocket は切れず、正当な利用者の長い編集が保存できなくなる恐れだけが残るため。
> 切るには `/cool` の WebSocket をバックエンド越しにする大きな変更が要る。残課題は remaining.md の 38 に書いた。

[security-review-2026-10-10.md](../../research/done/security-review-2026-10-10.md) の SD-1〜SD-95 を直す。
段は「同じ部品を触るものをまとめる」「high と未認証で届くものを先に」で並べた。
1 件直して検証が通るごとに、表の状態を ✅ にする。直した件は調査の文書から節を消す (SC・SR・PA と同じ規約)。

## 進捗

| 段 | 内容 | 件数 | 済み |
| --- | --- | --- | --- |
| 1 | アーカイブと ZIP の重い経路 | 6 | 6 |
| 2 | マークダウンと外部の読み込み | 6 | 6 |
| 3 | 共有と公開ページ | 8 | 8 |
| 4 | ファイル API・アップロード・共同編集 | 6 | 6 |
| 5 | 変換器と子プロセス | 12 | 12 |
| 6 | ループバックの口と送信元 | 6 | 6 |
| 7 | 認証とセッション | 8 | 7 |
| 8 | AI チャット | 11 | 11 |
| 9 | 写真 | 9 | 9 |
| 10 | ストレージ・FUSE | 6 | 6 |
| 11 | ビューアのパーサ | 14 | 14 |
| 12 | 構築と配置 | 3 | 3 |
| 計 | | 95 | 94 |

## 進め方

前回 ([security-review-fixes-2026-10-07.md](../done/security-review-fixes-2026-10-07.md)) と同じ。

- 段は 1 本ずつ進める。cargo はコンテナ (rag-system-dev) の中で 1 本だけ走らせる。ホストのメモリを dev と分け合っているので、走らせる前に `pgrep cargo` と `free` を見る。
- 1 件ごとに、触ったモジュールのテストを足して通す。段の終わりに CI と同じ検査を通す。
  - Rust: `cargo test --lib`・`cargo check --bins`・`cargo clippy --all-targets --no-deps -- -D warnings`
  - フロント: lint・vitest・`tsc -b`
  - 構築: `bash -n`・`scripts/check-settings-registry.sh`・`scripts/check-proxy-routes.sh`・`scripts/check-doc-links.py`
- 1 件 (か、同じ関数を触る数件) ごとに commit して push する。各コミットは単独でも検査が通るようにする。
- ✅ は `scripts/mark-review-fixed.py <この文書> <調査の文書> SD-n` で付ける。方針の ✅・済みの数・調査の節の削除を 1 回でそろえ、同じコミットに入れる。
- 段が終わったら、`prs/security-review-fixes-2026-10-10.md` に段の節を足す。作業の中で見つけた別の問題は、その節の「気づいた別の問題」に書く。
- async-setup.sh の変更は、dev の次のセットアップで効く。セットアップはコンテナを作り直すので、この作業の中では流さない。dev には、セットアップと同じ中身を手で入れて確かめ、prs に「次のセットアップで確かめること」を残す。
- スキーマの変更は、番号付きのマイグレーション (`0007_*.sql` から) にする。dev の DB にも要るため (0003〜0006 と同じ理由)。

## 共通部品

複数の段で使う部品。最初に使う段で作る。

1. **重い読みの門の作り直し** (段 1): `common/heavy_read.rs` の札を持つ間の送信に期限を付け、送れなければ打ち切って札を返す。札に送信元と共有ごとの上限を足し、匿名の要求が門の全部を取れないようにする。アーカイブの一覧・ZIP の流し出し・ROM の判定・rich-metadata の zip の走査もこの門を通す。札は spawn_blocking の閉包に移し、thread が終わるまで持つ。
2. **アーカイブを開く前の検査** (段 1): `common/zip_open.rs` に中央ディレクトリの大きさ (EOCD の directory size) の上限を足す。7z には同じ形の `common/sevenz_open.rs` を作り、開く前にヘッダの宣言の展開量と LZMA・LZMA2 の辞書の大きさを見る (決めること 1)。
3. **変換器のマウント名前空間** (段 5): バックエンドから起動する変換器を `unshare(CLONE_NEWNS)` した名前空間で動かし、FUSE のマウントの親・データディレクトリ・fs バックエンドのパスを空の tmpfs で隠し、`/tmp`・`/var/tmp`・`/dev/shm` を作業場所に差し替える。rag-convert@ の TemporaryFileSystem と同じものを、バックエンドの変換器にも持たせる。
4. **ループバックの口の uid の制限** (段 6): rag-ollama-guard を一般化し、ループバックで認証なしに待つ口へ繋げる uid を、受け手のサービスごとに nftables で絞る (決めること 4)。
5. **上限付きの HTTP の本文の読み** (段 8): `rag_index_worker/backend.rs` の `read_capped` を `common/http.rs` に移し、`ByteLineBuffer` にも 1 行の上限を持たせる。LLM の応答と AI ノードの応答の読みに使う。
6. **公開共有の SSE のくくり** (段 3): セッションの SSE の `take_until` と同じ形で、一定の間隔と共有の削除の合図のたびに `load_public_share_record` と作成者の可視性を引き直し、通らなければ流れを終える。

## 着手前に決めること

規模の大きい件と、作りの選び方が分かれる件。推奨の案を書いた。

1. **SD-2 (7z のヘッダ) の塞ぎ方**
   - 推奨: 共通部品 2 の前検査。start header から next header を読み、encoded header なら coder の性質から辞書の大きさと展開量を取り出し、どちらも上限 (数十 MiB) を超えれば開かない。開いた後も、取り出す項目の folder の coder の辞書の大きさを見てから展開する。
   - 代案: 7z と zip の一覧・取り出しを、変換器と同じく別の uid の子プロセス (RLIMIT_AS 付き) に出す。remaining.md 39 (root のプロセスの中のパーサ) も一緒に閉じるが、規模 L。
2. **SD-5 と外部の読み込みの止め方**
   - 推奨: サニタイズの表から `picture`・`source` を外し、`srcSet` を持てる要素を無くす。ビューアごとの書き換え (SC-67 の形) を続ける。
   - 代案: アプリの CSP に `img-src`・`media-src`・`connect-src`・`frame-src` を足す。型ごと閉じるが、外部の設定の切り替え (地図のタイルなど) を実行時に許す作りと合わない。Caddy の静的な CSP では、利用者の設定ごとに変えられない。
3. **SD-15 (変換器の uid と FUSE の `*`) の塞ぎ方**
   - 推奨: 2 つとも入れる。
     - `directory_uid_allowed` に上限 (`AUTHENTIK_LDAP_GID_START` の手前) を持たせ、systemd の動的な uid (61184〜65519) を明示して外す。変換器の範囲 (3,000,000〜) が上限より上にあることを、セットアップの検査とテストで確かめる。
     - 共通部品 3 で、変換器から FUSE のマウントを隠す。
   - LDAP の利用者に 61184〜65519 の uid が振られると、その人はログインできなくなる。Authentik の uid は開始値 (10000) に利用者の番号を足すので、5 万人を超えるまでは当たらない。セットアップの文書に書く。
4. **ループバックの口の守り方** (SD-17・SD-47・SD-90・SD-91)
   - 推奨: 共通部品 4。`socket cgroupv2` で受け手のサービスの cgroup を見る規則にし、ポートが変わる口 (Ollama の runner、whisper-server) も掛ける。
     - Ollama: 許可した uid (root・rag-index・caddy・ollama) 以外から ollama.service 宛ての接続を落とす。
     - whisper-server: rag-ai 以外から rag-whisper.service 宛ての接続を落とす。
     - Authentik の 9000・9443: root (docker-proxy) と caddy だけ。
     - AI ゲートウェイ: 外からの接続と caddy だけ (rag-ai は落とす)。
     - 先に、LXD のコンテナの核で `socket cgroupv2` が使えることを dev で確かめる。
   - 代案: `/proc` を `hidepid=invisible` で付け直して whisper-server の経路だけを隠し、ほかはポートごとの規則にする。runner の空いたポートには掛からない。
5. **SD-41 (Samba の passdb の古いパスワード)**
   - 推奨: 強制ログアウトと去った利用者の掃除で、passdb の行を消す。passdb に写した時刻を持ち、30 日で消す (WebDAV か有効化のダイアログで入れ直す)。パスワードを変えた後の古いパスワードが最長 30 日残ることを、sharing.md に書く。
   - 代案: SMB 専用のパスワードをアプリが発行し、利用者の画面で取り消せるようにする。Authentik のパスワードと切り離せるが、画面と保存が増える。
6. **SD-43 (去った利用者が作った共有)**
   - 推奨: 公開ルートで作成者を解決するときに、作成者が NSS に居なければ共有と公開ページを 404 にする (directory_accounts のキャッシュを使う)。掃除の側で消す形は、全員が居ないときに何もしない (SD-48) ので頼れない。
   - 代案: 掃除と強制ログアウトのときに、その uid の共有と公開ページを無効にする。
7. **SD-25・SD-29 (複数バックエンドで写真の ino が大域の番号になる)**
   - 推奨: `photo_assets` に持ち主の uid を持たせ、upsert のときに入れる (0007)。クラスタの照合と可視性の判定は、この列で行う。持ち主が分からない写真は、持ち主が NULL のクラスタと照合しない。
   - 代案: 大域の ino を、写真の DB を引く前に元の番号へ戻す関数を routing に足す。写真の行はそのまま。

## 段の順と依存

- 段 1・2 に high (SD-1〜SD-5) が全部入る。先に片付ける。
- 段 1 は共通部品 1 (SD-6) → SD-1・SD-3・SD-8 → 共通部品 2 (SD-4) → SD-2 の順。
- 段 3 の SD-74 は共通部品 6 を作る。SD-30 と SD-77 は同じ照合のループなので続けて直す。
- 段 5 は共通部品 3 (SD-15・SD-21) を先に。SD-18・SD-63・SD-60 は `common::process` を触るので続けて。
- 段 6 は決めること 4 の後。SD-92 (guard の読み込みの失敗) を最初に直してから規則を足す。
- 段 8 の SD-66 を SD-67 より先に (編集のエラーに本文を入れなければ、SD-67 も閉じる)。SD-23 で共通部品 5 を作り、段 9 の SD-28 で使う。
- 段 9 の SD-25 を SD-29 より先に (同じ根)。

## 段 1: アーカイブと ZIP の重い経路

| SD | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SD-6 | medium | 共通部品 1。札を持つ間の送信に期限を付け、送れなければ打ち切って札を返す。札に送信元と共有ごとの上限を足す。rar の solid の読み飛ばしの総量にも上限を掛ける | ✅ |
| SD-1 | high | アーカイブの一覧も門の札を spawn_blocking の閉包に移し、thread が終わるまで持つ。CappedReader に取り消しの旗を足し、相手が去ったら展開を止める | ✅ |
| SD-3 | high | ZIP の流し出しを門に入れ、blocking_send を期限付きの送信にする。公開の入口 3 つ (フォルダ・アルバムの枝・選択の POST) を全部通す | ✅ |
| SD-8 | medium | ROM の判定と rich-metadata の zip の走査を門に入れる。rich-metadata は抽出の失敗も「抽出済み・空」として記録し、GET のたびに抽出し直さない | ✅ |
| SD-4 | high | 共通部品 2。zip_open で中央ディレクトリの大きさ (EOCD の directory size) に上限 (数十 MiB) を掛け、超える ZIP は開かない | ✅ |
| SD-2 | high | 共通部品 2。7z の前検査で、ヘッダの宣言の展開量と、ヘッダと取り出す項目の辞書の大きさに上限を掛ける (決めること 1) | ✅ |

## 段 2: マークダウンと外部の読み込み

| SD | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SD-5 | high | サニタイズの表から `picture`・`source` を外し、`srcSet` を持てる要素を無くす (決めること 2)。チャットの返答・ツールのトレース・サブエージェントの報告・.md と ipynb のプレビューで同じ表が使われることをテストで確かめる | ✅ |
| SD-79 | low | HLS のマニフェストを hls.js と同じ規則で属性ごとに読み (引用符の有無・重複)、URI を含む名前の属性を全部書き換える。外部の URI が 1 つでも残る行は落とす。hls.js の loader でも同じオリジンと blob:・data: 以外を断る | ✅ |
| SD-80 | low | MOBI・AZW3・FB2 の章にも、offlineDocumentPolicy の meta を withLeadingMeta で入れる (script-src なし) | ✅ |
| SD-81 | low | .torrent のプレビューは parse-torrent で解析だけを行い、WebTorrent はダウンロードのボタンを押した後に起こす。外部へ出る機能として外部の設定の切り替えに載せる | ✅ |
| SD-82 | low | TSX のプレビューの文書の先頭に、`connect-src 'none'` などの CSP の meta を withLeadingMeta で置く (script-src は 'unsafe-inline' と /libs/tsx-preview/ だけ) | ✅ |
| SD-83 | low | Excalidraw に渡す前に場面を掃除する。iframe・embeddable の要素を落とし、files は data:image/ の dataURL だけを残す。`validateEmbeddable={false}` を渡す | ✅ |

## 段 3: 共有と公開ページ

| SD | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SD-13 | medium | パスワードの試行の送信元の鍵を、IPv6 は /64 にまとめる。リンク全体の予算は締め出しでなく遅延 (失敗ごとに待たせる) にし、解錠済みの Cookie と前に成功した送信元は数えない | ✅ |
| SD-14 | medium | アルバムの共有の合計の大きさは 1 本の SQL で出し、`?uuid=` の所属はアルバムの項目を 1 件引く問い合わせにする。残る走査は spawn_blocking と門に出す | ✅ |
| SD-12 | medium | 共有からのフォルダの作成も share_upload_usage の件数に数え、空き容量の下限を掛ける。作成の経路に深さかパスの長さの上限を置く | ✅ |
| SD-74 | low | 共通部品 6。公開共有の写真の SSE を、一定の間隔と共有の削除の合図で引き直す流れで包む。アルバムの枝も作成者の可視性を通し、共有ごと・送信元ごとの同時の購読の本数に上限を置く | ✅ |
| SD-53 | low | SC-41 の層で、Cookie の有無を見ずに GET・HEAD・OPTIONS 以外は request_is_from_this_site を求める。Cookie 名を作るなら、ハンドラと同じく復号したトークンから作る | ✅ |
| SD-30 | medium | 共有の作成の再利用の判定で、期限・書き込み可否などの安い比較を Argon2 の照合より先に置き、照合は spawn_blocking に出す。利用者・inode ごとの共有の数に上限を置く | ✅ |
| SD-77 | low | アルバムの共有のロックをアルバムごとにし、Argon2 と全件の書き込みの判定はロックの外で先に済ませる。ロックの中は再確認と挿入だけにする | ✅ |
| SD-52 | low | link-status は、呼び手が作った共有・ページと、呼び手に見える祖先の物だけを数える | ✅ |

## 段 4: ファイル API・アップロード・共同編集

| SD | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SD-9 | medium | PUT files/:uuid の JSON の形は、上限を共同編集と同じ大きさ (8 MiB 程度) に絞る。upload_chunk は持ち主を確かめてから本文を一時ファイルへ流す | ✅ |
| SD-10 | medium | 上書きのアップロードは、取り込みの直前に authorize_unlink(with_contents) と親の write_denial を呼び直す (同じ inode でも) | ✅ |
| SD-7 | medium | 共同編集の更新を当てた後、文書全体の大きさで判定する。'monaco' 以外の root 型を作る更新は断る。中継は当てて変わった差分だけにし、読まない受信者は lag を待たずに切る | ✅ |
| SD-11 | medium | 共同編集のセッションの数と合計の大きさに、全体と利用者ごとの上限を設ける。誰も入らなかったセッションは短く消す | ✅ |
| SD-50 | low | アップロードの書きかけの量をプロセス全体の原子的な数で持ち、空きから引いて判定する。共有の量は書く前に予約し、失敗したら返す | ✅ |
| SD-51 | low | FUSE の create・mknod・mkdir・symlink・link・rename でも validate_component_name を通し、EINVAL を返す。ZIP の項目名は `\` と制御文字を置き換えてから書く | ✅ |

## 段 5: 変換器と子プロセス

| SD | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SD-15 | medium | `directory_uid_allowed` に上限を持たせ、systemd の動的な uid の範囲を外す。変換器から FUSE のマウントを隠す (決めること 3、共通部品 3) | ✅ |
| SD-21 | medium | 共通部品 3 で、変換器の `/tmp`・`/var/tmp`・`/dev/shm` を作業場所に差し替える | ✅ |
| SD-16 | medium | 仲介のソケットを専用のグループ (rag-index と rag-ai だけ) の 0660 にする。受け入れの直後に SO_PEERCRED を確かめ、要求の読み取りに全体の期限 (数秒) を付ける。抽出に失敗した文書は名前だけで完了にせず、後でやり直す | ✅ |
| SD-18 | medium | 変換ジョブの ffmpeg の stderr を末尾だけ、stdout を 1 行の上限付きで読む。子をプロセスグループで起動し、終わりと取り消しでグループごと止める | ✅ |
| SD-63 | low | whisper.cpp の CLI も common::process の run_capped (期限・上限・グループ) で動かし、ログには末尾だけを残す | ✅ |
| SD-60 | low | common::process も仲介と同じく waitid(WNOWAIT) で終わりを見て、killpg してから刈り取る | ✅ |
| SD-19 | medium | 変換ジョブに利用者ごとの同時数と待ち数の上限を付け、変換の級が持てる枠を全体の一部に限る。入力の長さに応じた期限を付ける | ✅ |
| SD-20 | medium | yt-dlp の後処理を止め (取得だけ)、結合と音声の取り出しはネットワークの無い別の Converter で行う | ✅ |
| SD-61 | low | rag-convert@・rag-index・rag-ai のユニットに `SystemCallFilter=@system-service` と RestrictNamespaces を足す。バックエンドの変換器は共通部品 3 に加えて、ユーザー名前空間を作れないようにする | ✅ |
| SD-62 | low | rag_convert_run の最初に、自分が PID 名前空間の 1 番であることを確かめ、違えば断る。セットアップで systemd の版 (257 以上) を確かめる | ✅ |
| SD-44 | low | ネイティブのプローブ (run_probe_command・command_succeeds) に process::clear_environment を通す | ✅ |
| SD-64 | low | stdio の MCP の起動を「root のうちに env で環境を空にする → setpriv で rag-mcp に降りる → サーバー」の順にする。呼び出しの後に rag-mcp の残りのプロセスを止める | ✅ |

## 段 6: ループバックの口と送信元

| SD | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SD-92 | low | guard の表の入れ替えを古い核でも通る形にし、読み込みの後に `nft list table` で確かめて、失敗ならセットアップを止める。ollama.service の drop-in に `Requires=`・`After=` を足す | ✅ |
| SD-91 | low | 共通部品 4。Ollama の規則を ollama.service の cgroup 宛ての全ポートに掛け、runner の空いたポートも塞ぐ (決めること 4) | ✅ |
| SD-17 | medium | 共通部品 4。rag-whisper.service 宛ての接続を rag-ai に限る (決めること 4) | ✅ |
| SD-47 | low | 共通部品 4。AI ゲートウェイの待ち受けへの rag-ai からの接続を落とす | ✅ |
| SD-90 | low | 共通部品 4。Authentik の 127.0.0.1:9000・9443 と ragstack_identity のアドレスへの接続を、root (docker-proxy) と caddy に限る | ✅ |
| SD-89 | low | LXD の proxy の接続先を、PROXY のヘッダを受ける専用の口 (root だけが繋げる UNIX ソケットか専用のポート) にし、127.0.0.1 の公開の口では PROXY のヘッダを受けない | ✅ |

## 段 7: 認証とセッション

| SD | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SD-40 | medium | 無認証の構成では、コンテナの nftables で LXD のブリッジ (eth0) から Caddy の口への入りを落とす。Caddy を 127.0.0.1 に bind すると、Docker のブリッジから来る Collabora の WOPI のコールバックが壊れるので使わない | ✅ |
| SD-49 | low | PATCH /config の auth_enabled=false は、待ち受けがループバックか ALLOW_NO_AUTH_REMOTE のときだけ受ける。auth_enabled を FS_ENV_DEFAULTED から外し、セットアップの値を常に優先する | ✅ |
| SD-42 | low | ライブのターンを uid でも引けるようにし、ログアウト・強制ログアウト・去った利用者の掃除でそのターンを止める。ターンに SessionBinding を持たせ、道具の実行の前に still_holds を見る | ✅ |
| SD-43 | low | 公開ルートで作成者が NSS に居なければ、共有と公開ページを 404 にする (決めること 6) | ✅ |
| SD-48 | low | 去った利用者の掃除は、ディレクトリの生存を利用者の集合と別に確かめる (sssd の応答、管理者グループの getgrnam)。不通と「居ない」を分けて扱う | ✅ |
| SD-41 | low | 強制ログアウトと掃除で passdb の行を消し、写した時刻から 30 日で消す。sharing.md に書く (決めること 5) | ✅ |
| SD-46 | low | まず dev で、coolwsd が編集中に CheckFileInfo を呼び直すかを確かめる。呼ばないなら、WOPI のトークンの寿命を短くし、文書の再読み込みで再発行する。**確かめた (dev): 呼び直さないが、coolwsd はトークンの期限を強制せず、401 になった参加者の WebSocket も切らない。寿命を短くしても攻撃者の接続は切れないので、この案は入れていない。相談待ち (prs の段 7 の節)** | 行わない |
| SD-45 | low | SearXNG と Qdrant には既定のヘッダの無い client を使う (Qdrant は api-key だけ)。ai_client を AI のサービスの URL にだけ使うことをテストで確かめる | ✅ |

## 段 8: AI チャット

| SD | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SD-22 | medium | run_code の図も image_copy (変換器での復号と再符号化) を通してからモデルへ渡す。通せないものは画面に出すだけにする | ✅ |
| SD-23 | medium | 共通部品 5。LLM の応答のストリームの 1 行・内容・raw_chunks と、失敗と非ストリームの本文に上限を付け、超えたら要求を切ってエラーにする | ✅ |
| SD-66 | low | 編集の道具のエラーを、本文・行番号・成否の差を含まない固定の文にそろえる。本文を含むかをエラーを作る所で型で持ち、失敗の記録・再試行と未完了の催促・RepeatGuard の文に同じ物を使う | ✅ |
| SD-67 | low | 編集の道具も has_read を立てる側に入れる (SD-66 で本文を入れなくなれば、念のための備え) | ✅ |
| SD-65 | low | 「このターンは読んだ」を推し量らずに、finish_turn で会話に印を書く。添付のある利用者の行も立てる | ✅ |
| SD-70 | low | 承認した結果は、assistant の tool_calls と tool の役の組を合成して渡す。利用者の依頼と同じ user のメッセージに入れない | ✅ |
| SD-68 | low | 画像の説明の代わりの候補から confirm_reads の行を外す。外せないときは task_delegate と同じくカードにする | ✅ |
| SD-69 | low | 子の読み取りのカードには、結果が実際に渡る親の行の名前を出す | ✅ |
| SD-73 | low | 読み取り・委任・検索の「常に許可」の鍵に行の id を含める。フロントは会話かモデルを替えたら消す | ✅ |
| SD-71 | low | 承認した操作の結果の記録の上限を利用者ごとに数え、あふれたらその利用者の古いものだけを消す | ✅ |
| SD-72 | low | openai_compat::client() にも redirect::Policy::none() を付け、3xx はエラーにする | ✅ |

## 段 9: 写真

| SD | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SD-25 | medium | photo_assets に持ち主の uid を持たせて upsert で入れ、クラスタの照合と可視性の判定に使う (決めること 7、0007) | ✅ |
| SD-29 | medium | SD-25 の列で foreign の判定を SQL にする。公開の口の残りの走査は spawn_blocking と門に出す | ✅ |
| SD-24 | medium | 顔のクラスタの顔一覧に AssetGate を渡し、可視性の述語で絞ってから LIMIT・OFFSET を切る (ログイン済みと公開共有の 2 本) | ✅ |
| SD-78 | low | resolve_people に見える人物の条件を渡し、SQL で絞ってから LIMIT を切る。共有では共有の人物で絞る | ✅ |
| SD-26 | medium | 人物の名前の一意性を持ち主 (作成者) ごとにする (0007)。名前の衝突の判定は呼び手に見える人物の中だけで行い、制約違反の文をそのまま返さない | ✅ |
| SD-27 | medium | AssetsMoved の「見える件数」を流すのをやめ、合図だけにする。数えるなら spawn_blocking と門に出し、移動 1 件につき uid ごとに 1 回にまとめる。SSE の本数に利用者ごとの上限を置く | ✅ |
| SD-28 | medium | 共通部品 5 で AI ノードの応答を上限付きで読む。顔の数・埋め込みの次元・bbox の範囲を受け取るときに確かめる | ✅ |
| SD-75 | low | 類似グループの候補を、基点の写真の持ち主の写真に限る (SC-20 と同じ方針) | ✅ |
| SD-76 | low | 公開共有の検索で、Qdrant の絞りに共有の範囲を足し、足切りの中央値も範囲の中で取る | ✅ |

## 段 10: ストレージ・FUSE

| SD | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SD-55 | low | ACL・所有者を変えた後は、その inode の全ての親から可視性の索引を計算し直す。refresh_visibility に「全ての親から」の入口を足す | ✅ |
| SD-56 | low | fs バックエンドの save_inode の chmod の前にも、may_write と同じ判定 (リンク数 2 以上・set-user-ID・set-group-ID) を掛ける | ✅ |
| SD-57 | low | FUSE の setxattr でも、DAV: の名前は displayname 以外を断り、名前空間は空でなく xmlns・xml の予約でないものに限る (PROPPATCH と同じ表) | ✅ |
| SD-58 | low | Google Drive の parent_id には、マウントの内側と確かめた親だけを使う。drive_id_for_ino で引く ino も、内側と確かめた id に限る | ✅ |
| SD-59 | low | Google Drive の項目名を一覧に出す前に validate_component_name で確かめ、外れるものは置き換えた表示名にする (lookup も同じ写像で引く) | ✅ |
| SD-54 | low | AI のユニットは、置き場を許可の表で足す形 (親ごと TemporaryFileSystem で隠す) にする。設定の保存で置き場が増えたら、ユニットの drop-in を書き直して起動し直す | ✅ |

## 段 11: ビューアのパーサ

| SD | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SD-31 | medium | Vensim と GDS の背景グリッドを Common/ticks.ts の tickValues に移す。fit の倍率も minScale・maxScale で挟む | ✅ |
| SD-32 | medium | ExpansionBudget.enter の循環と深さの上限の分岐でも take() する。AREF はループの前に列×行をまとめて予算に照らす | ✅ |
| SD-33 | medium | KiCad の expandVars で、各回の後に出力の長さに上限を持たせ、超えたら展開をやめて元の文字列を返す | ✅ |
| SD-34 | medium | GDS の平坦化で、出力した頂点の総数にも上限を設ける | ✅ |
| SD-35 | medium | CIF の単位胞に詰めた原子の数も全体の上限に足し、超えたら詰め込みをやめる | ✅ |
| SD-36 | medium | VOX の XYZI の個数を、チャンクの長さと全体の上限で boundedCount する | ✅ |
| SD-37 | medium | EAGLE の基板の部品×パッケージと、回路図のシンボル実体×ライブラリの図形に ExpansionBudget を通し、超えたら「一部だけ描画」と出す | ✅ |
| SD-38 | medium | NIfTI の断面の画素数に上限を設け、超えたら FITS と同じく間引いて描く | ✅ |
| SD-39 | medium | xmlLite の閉じタグの巻き戻しを、名前ごとの出現数で一致が無ければ飛ばす形にする。幅優先は添え字で進めるキューにする | ✅ |
| SD-84 | low | EAGLE バイナリの block() に入れ子の深さの上限を持たせる | ✅ |
| SD-85 | low | VCD の $scope の入れ子に深さの上限を設け、countVars を反復にする | ✅ |
| SD-86 | low | GenBank の location の min・max を arrayMin・arrayMax (PA-210) で取る | ✅ |
| SD-87 | low | GDS の drawingCells の draws を明示のスタックで反復にする | ✅ |
| SD-88 | low | pcap のトンネルの入れ子に深さの上限 (8 程度) を設ける | ✅ |

## 段 12: 構築と配置

| SD | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SD-95 | low | ペイロードの tar の除外の表に `.claude` を足し、直下の追跡されない隠しディレクトリを除く | ✅ |
| SD-94 | low | アウトポストが作られた後に、セットアップが動いている像のダイジェストを固定の値と照合し、違えば警告する (SR-80 のタグの判断とぶつからない)。上げる手順を docs/setup.md に足す | ✅ |
| SD-93 | low | dev の rag-frontend-dev の root の ExecStartPre から木の中の書き込みを無くし、.vite-temp などは木の外に置く。dev の pnpm install・Python の導入・cargo build も非特権の利用者で流す | ✅ |
