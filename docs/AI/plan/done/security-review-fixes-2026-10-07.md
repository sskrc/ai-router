# セキュリティの精査の修正 (2026-10-07)

[security-review-2026-10-07.md](../../research/done/security-review-2026-10-07.md) の SC-1〜SC-80 を直す。
段は「同じ部品を触るものをまとめる」「critical・high と未認証で届くものを先に」で並べた。
1 件直して検証が通るごとに、表の状態を ✅ にする。直した件は調査の文書から節を消す (SR・PA と同じ規約)。

## 進捗

| 段 | 内容 | 件数 | 済み |
| --- | --- | --- | --- |
| 1 | アプリのオリジンで動くもの | 3 | 3 |
| 2 | 未認証で落とせる口と重い読み | 4 | 4 |
| 3 | 共有と公開ページ | 4 | 4 |
| 4 | プレビューの掃除と外部の読み込み | 5 | 5 |
| 5 | 認証とセッション | 10 | 10 |
| 6 | ファイル API・共同編集・ストレージ | 11 | 11 |
| 7 | 写真の可視性と流すもの | 9 | 9 |
| 8 | AI チャット | 11 | 11 |
| 9 | 変換器と子プロセス | 12 | 12 |
| 10 | 構築と配置 | 11 | 11 |
| 計 | | 80 | 80 |

## 進め方

- 段は 1 本ずつ進める。cargo はコンテナ (rag-system-dev) の中で 1 本だけ走らせる。ホストのメモリを dev と分け合っているので、走らせる前に `pgrep cargo` と `free` を見る。
- 1 件ごとに、触ったモジュールのテストを足して通す。段の終わりに CI と同じ検査を通す。
  - Rust: `cargo test --lib`・`cargo check --bins`・`cargo clippy --all-targets --no-deps -- -D warnings`
  - フロント: lint・vitest・`tsc -b`
  - 構築: `bash -n`・`scripts/check-settings-registry.sh`・`scripts/check-proxy-routes.sh`・`scripts/check-doc-links.py`
- 1 件 (か、同じ関数を触る数件) ごとに commit して push する。各コミットは単独でも検査が通るようにする。
- ✅ は `scripts/mark-review-fixed.py <この文書> <調査の文書> SC-n` で付ける。方針の ✅・済みの数・調査の節の削除を 1 回でそろえ、同じコミットに入れる。
- 段が終わったら、`prs/security-review-fixes-2026-10-07.md` に段の節を足す。作業の中で見つけた別の問題は、その節の「気づいた別の問題」に書く。
- async-setup.sh の変更は、dev の次のセットアップで効く。セットアップはコンテナを作り直すので、この作業の中では流さない。prs に「次のセットアップで確かめること」を残す。

## 共通部品

複数の段で使う部品。最初に使う段で作る。

1. **重い読みの門** (段 2): ファイルを丸ごとメモリに読む処理の同時実行の上限。アーカイブの取り出し・公開ページ・SQLite のプレビュー・公開の写真共有の集計が通る。アーカイブの一覧の `ARCHIVE_LIST_SLOTS` と同じ形のセマフォを、`common` に 1 つ置く。上限の値は設定の表に 1 行足す。
2. **セッションに結び付く長い接続** (段 5): 長い接続と WOPI のトークンに、発行元のセッションの id のハッシュを持たせる。定期に `session_store` の行・期限・世代と、管理者かどうかを引き直す。共同編集の 60 秒ごとの見直しと SSE の tick から呼ぶ。
3. **可視性の SQL の述語** (段 7): `append_asset_visibility_admitting` (SR-21) を、写真の FTS と media-metadata の検索でも使う。offset・limit・上位 N 件は、見える行だけで数える。
4. **変換器の実行ごとの身元** (段 9): `common/converter.rs` の Converter を、実行ごとの uid・空のネットワーク名前空間・プロセスグループ・rlimit で起動する形にする (決めること 2)。stdio の MCP と、索引ワーカーの仲介も同じ起動を使う。

## 着手前に決めること

規模の大きい件と、作りの選び方が分かれる件。推奨の案を書いた。
1・3・4・5 は 2026-10-07 に、2・6・7・8 は 2026-10-08 に、どれも推奨の案に決めた (各項目の「決めた」)。

1. **SC-1 (Ruffle) の閉じ込め方** — 決めた (推奨の案)
   - 推奨: Ruffle を専用の opaque origin のページ (`/swf-frame.html`) に移す。ページには、Caddy のヘッダで `sandbox allow-scripts` の CSP を付ける (preview-frame.html と同じ形)。SWF のバイト列は親が取り、postMessage で渡す。opaque origin からの要求にはアプリの Cookie が付かず、応答も CORS で読めない。
   - 設定だけでは足りない。上流の `web/src/navigator.rs` は `allow_networking` を `navigate_to_url` でしか見ず、`fetch` では見ないので、`allowNetworking:'none'` は通信を止めない。
   - 必要な作業: opaque origin のページが wasm を読めるよう、`/libs/ruffle/*` に `/libs/tsx-preview/*` と同じ `Access-Control-Allow-Origin` を付ける。
   - 代案: SWF のプレビューをやめ、ダウンロードだけにする。
2. **SC-12・SC-13・SC-17 (変換器の分離) の形** — 決めた (推奨の案)
   - 推奨: 変換ごとに、予約した範囲の uid を枠から 1 つ取って使う。root は passwd の行が無い uid にも setresuid できるので、利用者は作らない。作業場所の持ち主をその uid にし、読み戻しの uid の検査も合わせる。
   - ネットワークは、起動時に 1 つだけ作った空のネットワーク名前空間に、pre_exec で setns する。作り直しを毎回しないので速い。yt-dlp だけは中継に届く必要があるので外す (残りは SC-48 の引数で絞る)。
   - プロセスグループで起動し、終わりと期限で killpg する (SC-15 と同じ部品)。rlimit を付ける。cgroup は、rag-backend のユニットに `Delegate=yes` を付け、変換器用の子の cgroup で TasksMax・MemoryMax を分ける。
   - 代案: 変換ごとに systemd-run の一時ユニット (DynamicUser・PrivateNetwork) で動かす。ただし、入力の記述子を渡せないので、今の入力の方式 (SR-44) と合わない。
3. **SC-18 (索引ワーカーの子) の扱い** — 決めた (推奨の案)
   - 推奨: 変換の仲介を作る。root で動く小さなサービスが UNIX ソケットで入力の記述子を受け取り (SO_PEERCRED で rag-index と rag-ai だけを通す)、2 の Converter で動かして結果を返す。索引ワーカーは root でないので、自分では uid を替えられない。CAP_SETUID を持たせると setuid(0) もできてしまうので使わない。
   - whisper.cpp は GPU を使うので rag-index のまま残し、入力は ffmpeg で作った WAV に限る。
   - 規模 L なので、段 9 の最後に別の plan として切り出す。
   - 代案: 見送り、remaining.md に残す。
4. **SC-20 (顔のクラスタが利用者をまたぐ) の直し方** — 決めた (推奨の案)
   - 推奨: クラスタを写真の所有者ごとに分け、`find_or_create_face_cluster` の照合をその利用者のクラスタに限る。DDL は `0001_init.sql` を直接書き換え、dev は作り直す (移行は書かない)。家族で同じ人を撮っても、人物は利用者ごとに分かれる。ただ、SR-22 の規則で、今も人物の画面は事実上そうなっている。
   - 代案: クラスタはまたいだまま、人物の名前と別名を、作成者と管理者にだけ返す。
5. **SC-19・SC-51 (外へ出るツールの確認) の既定** — 決めた (推奨の案)
   - 推奨: MCP のツールは既定で確認待ちにし、管理者が allow で外す。web_search は、その会話がファイル・検索の結果・MCP の結果を読んだ後だけ確認待ちにする。読む前の検索まで毎回カードにすると、検索が使い物にならないため。
   - 代案 1: web_search も常に確認待ちにする。
   - 代案 2: web_search は今のまま、確認なしで外へ送ることを AI_Chat.md に受け入れた設計として書く。
6. **SC-24 (ローカルの Ollama に認証が無い) の塞ぎ方** — 決めた (推奨の案)
   - 推奨: AI ゲートウェイの /ollama を推論と pull の経路だけにする。加えて、コンテナの nftables で 127.0.0.1:11434 への接続を `meta skuid` で決めた uid (バックエンドの root・rag-index・caddy) に限る。LXD のコンテナの中で nft が効くかを、先に dev で確かめる。
   - systemd の IPAddressDeny は宛先のアドレスでしか絞れない。rag-ai と rag-index はループバックの別のサービスにも繋ぐので、11434 だけを塞げない。
   - 代案: ゲートウェイの経路の絞りだけにし、ローカルは変換器のネットワーク名前空間 (2) に任せる。
7. **SC-32 (UID と GID の範囲が重なる)** — 決めた (推奨の案)
   - 推奨: `AUTHENTIK_LDAP_GID_START` を UID の範囲と重ならない値にする。管理者の判定でも、主グループに member の照合を求める。稼働系は dev だけなので、移行は書かない (gid は作り直す)。
8. **SC-60 (stdio の MCP が root で動く)** — 決めた (推奨の案)
   - 推奨: 2 の起動の形で、専用の利用者 (rag-mcp)・空の環境・記述子を閉じた形で動かす。あわせてバックエンドを dump 不可にする。
   - 代案: root のまま、SR-44 の除外の理由と AI_Chat.md を「root で動く。信頼できるサーバーだけを入れる」に書き直す。

## 段の順と依存

- 段 1〜3 に critical と high (SC-1〜SC-5) が全部入る。先に片付ける。
- SC-67・SC-68 は SC-66 の後 (withLeadingMeta を使う)。
- SC-53 は SC-29 の後 (ログアウトが POST になれば、チャットの画像の判定を狭められる)。
- SC-45 は SC-6・SC-77 の後 (無認証の HTTP の口を先に閉じる)。
- 段 9 は SC-15 (プロセスグループ) → SC-14 → SC-12・SC-13・SC-17 (決めること 2) → SC-60 → SC-18 の順。SC-48 は SC-13 で yt-dlp を外す範囲を決めてから。
- SC-25 の画像の再符号化は、段 9 の Converter の形が決まってから。

## 段 1: アプリのオリジンで動くもの

| SC | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SC-1 | critical | Ruffle を専用の opaque origin のページ (ヘッダの CSP で sandbox、preview-frame.html と同じ形) に移し、SWF のバイト列は親が取って postMessage で渡す。config に allowNetworking:'none'・openUrlMode:'deny' を明示する (決めること 1) | ✅ |
| SC-4 | high | パスワード画面のスクリプトに要求のパスを入れない (戻り先は今の URL の再読み込み)。スクリプトは外部の .js に移し、401 の応答にも script-src 'self' の CSP を付ける。slug も同じ扱いにする | ✅ |
| SC-23 | medium | CSP を外す・変えるディレクトリは別の handle にして try_files を付けない (無ければ 404)。SPA の CSP は書き換え後のパスで判定させ、index.html にも同じ値の meta の CSP を置く。生成した Caddyfile に「存在しないパスでも CSP が付くか 404」を確かめるテストを足す | ✅ |

## 段 2: 未認証で落とせる口と重い読み

| SC | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SC-2 | high | アーカイブの取り出しにも重い読みの門 (共通部品 1) を掛け、上限に近い項目は一時ファイル経由か流れのまま返す | ✅ |
| SC-5 | high | 公開ページの配信を File のストリーム (Range 対応) にし、重い読みの門を通す | ✅ |
| SC-7 | medium | SQLite のプレビューは開いた直後に SQLITE_LIMIT_LENGTH・SQLITE_LIMIT_COLUMN を絞り、DEFENSIVE と trusted_schema=OFF を付ける。セルの文字列と応答全体に上限を掛け、重い読みの門を通す | ✅ |
| SC-10 | medium | 公開の写真共有の人物の集計を 1 本の SQL にして spawn_blocking に出し、重い読みの門を通す | ✅ |

## 段 3: 共有と公開ページ

| SC | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SC-3 | high | 共有の再利用の条件に `created_by == uid` を足す (アルバムの分岐と同じ)。他人の共有を返さないことをテストに足す | ✅ |
| SC-38 | low | アルバムの共有の作成と、写真の追加の検査から挿入までを、それぞれ 1 つの begin_write にまとめる | ✅ |
| SC-40 | low | 取り込みの前にデータディレクトリの空き容量の下限を見る (認証済みのアップロードにも効かせる)。書き込み共有に合計の大きさと件数の上限を持たせる | ✅ |
| SC-41 | low | 公開共有の変更系のルート (upload・directories・files の DELETE・rename) にも request_is_from_this_site を掛ける | ✅ |

## 段 4: プレビューの掃除と外部の読み込み

| SC | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SC-66 | low | CSP の meta を置く位置を正規表現で探さず、常に文字列の先頭に置く (withLeadingMeta)。`<!-->`・`<!--->`・`--!>` をテストに足す | ✅ |
| SC-67 | low | Asciidoc・MHTML・ノートブック・EPUB の章の srcDoc に mailSrcDoc と同じ形の CSP の meta を SC-66 の withLeadingMeta で入れる。HLS の外部の URI を落とし、ファイルのプレビューの Mermaid にも同一オリジンだけの allowImageSrc を渡す | ✅ |
| SC-68 | low | EPUB の章の掃除を bookSanitize.ts の DOMPurify の設定 (meta・base・frame・frameset・portal を禁止、link は stylesheet だけ) にそろえる | ✅ |
| SC-69 | low | svgSanitize は掃除した DOM を importNode で差し込み (文字列にしない)、処理命令・CDATA・コメントも消す。URL の属性は localName と namespaceURI で判定する | ✅ |
| SC-71 | low | マークダウンに許す class を専用の接頭辞 (`growi-md-` など) に限る。index.css の class と重ならないことをテストで検査する | ✅ |

## 段 5: 認証とセッション

| SC | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SC-29 | low | ログアウトを POST にして request_is_from_this_site を通す。フロントチャネルログアウトは iss と sid の一致する行だけを消し、届いた Cookie の行は消さない | ✅ |
| SC-26 | low | 長い接続 (共同編集の WebSocket と SSE) にセッションの id のハッシュを持たせ (共通部品 2)、定期にセッションの行と管理者かどうかを引き直し、無ければ閉じる。ログアウトでは閉じる合図を流す。管理者向けの SSE (AUTH-1) もここで閉じる | ✅ |
| SC-27 | low | WOPI のトークンにセッションの id のハッシュを入れ、CheckFileInfo・GetFile・PutFile でセッションの行を確かめる (共有用のトークンは今のまま) | ✅ |
| SC-33 | low | session_store に uid ごとの削除と、それを呼ぶ管理者の API を足す。数分ごとに、利用者がディレクトリにまだ居るかを確かめ、居なければ行を消す | ✅ |
| SC-30 | low | モバイルのログアウトで /api/auth/logout を呼び、WebView の Cookie (アプリと IdP) を消してから端末の保存を消す | ✅ |
| SC-70 | low | チャットの権限モードとモデルの選択の localStorage のキーに uid を含める (利用者が変わったら既定に戻す) | ✅ |
| SC-28 | low | WebDAV の失敗の数は、成功したら (送信元, その利用者名) の組だけを消す。送信元全体の数は窓の終わりまで残す | ✅ |
| SC-31 | low | 転送ヘッダは Caddy から来たと確かめられる要求 (Caddy が付ける固定の秘密のヘッダ) だけで使い、それ以外は TCP の相手を鍵にする | ✅ |
| SC-6 | medium | 無認証の構成では、Host が APP_PUBLIC_URL のホスト・localhost・許可リストのどれでもなければ断る (GET も) | ✅ |
| SC-32 | low | LDAP の GID の開始値を UID の範囲と重ならない値にし、管理者の判定では主グループでも member の照合を求める (決めること 7) | ✅ |

## 段 6: ファイル API・共同編集・ストレージ

| SC | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SC-11 | medium | fs バックエンドの最後の段を O_PATH|O_NOFOLLOW で開いて fstat し、通常ファイルだけを /proc/self/fd から開き直す。FIFO・ソケット・デバイスはファイルとして見せない | ✅ |
| SC-46 | low | fs バックエンドで、nlink が 2 以上のファイルへの書き込みと、set-user-ID・set-group-ID の付いたファイルを断る (その場に書く分岐でも、書く前にビットを落とす) | ✅ |
| SC-34 | low | upload/dirs は、既にある子を使い回す前に check_visible を通し、応答は inode_for_viewer を通す | ✅ |
| SC-37 | low | 変換の出力を取り込む直前に write_denial を見直す。ジョブの応答と監査ログにはパスを出さない | ✅ |
| SC-8 | medium | 共同編集で、更新を適用した後の文書の大きさを上限と比べ、超えたら拒んで閉じる。接続ごとの受信量と頻度にも上限を掛ける | ✅ |
| SC-35 | low | 共同編集の接続と保存で check_visible (Read) も求める | ✅ |
| SC-36 | low | awareness の clientID を接続ごとに 1 つに固定し、ほかの clientID を含む更新と除去を拒む | ✅ |
| SC-42 | low | dead property の xattr の名前を NCName として検査し、外れるものは PROPFIND に出さない (FUSE の setxattr でもその形を拒む) | ✅ |
| SC-43 | low | PROPFIND と COPY で、子孫からだけ見えるフォルダの dead property を空として扱う | ✅ |
| SC-44 | low | gdrive の id を `[A-Za-z0-9_-]{1,128}` に限り、URL は path_segments_mut で組む。見つからなかった id を短時間キャッシュする | ✅ |
| SC-45 | low | 無認証の構成でも、運用者以外から見えない inode は TTL 0 にする (SC-6・SC-77 の後) | ✅ |

## 段 7: 写真の可視性と流すもの

| SC | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SC-9 | medium | media-metadata の検索に可視性の SQL の述語 (共通部品 3) を入れ、offset と limit を見える行で数える。dir_prefixes も見えるフォルダに限る | ✅ |
| SC-22 | medium | 写真の FTS の検索に photo_asset_view と可視性の述語を JOIN してから上位を切る。search_meta の件数は絞った後の数にする | ✅ |
| SC-61 | low | 人物グループの変更・削除・移動に書き込みの判定を求め、外す・移す操作は呼び手が変えられるグループの membership だけにする。一覧の parent/child の id は見えるグループに絞る | ✅ |
| SC-62 | low | 類似グループの状態の変更には全項目への書き込み権を求め、見える項目が 2 つ未満のグループは 404 にする。group_key・score は見える項目から作り直す | ✅ |
| SC-63 | low | 顔の移動先のクラスタにも require_clusters_writable を求める (merge と同じ) | ✅ |
| SC-39 | low | 公開共有の写真の SSE は、範囲の中の写真のイベントだけを流し、範囲の無い全体のイベントは流さない | ✅ |
| SC-64 | low | AssetsMoved は、呼び手に見える写真があるときだけ、見える件数で流す。ScanCompleted と DerivativesInvalidated の件数は管理者だけにする | ✅ |
| SC-65 | low | last_error と derivative_error には短い分類だけを保存して返し、原文はログにだけ残す (公開共有の応答も) | ✅ |
| SC-20 | medium | 顔のクラスタを写真の所有者ごとに分け、find_or_create_face_cluster の照合をその利用者のクラスタに限る (決めること 4) | ✅ |

## 段 8: AI チャット

| SC | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SC-19 | medium | MCP のツールを既定で確認待ちにし、管理者が allow で外す形にする (決めること 5) | ✅ |
| SC-51 | low | web_search は、その会話がファイルや外部の結果を読んだ後は確認待ちにする (決めること 5) | ✅ |
| SC-54 | low | 画像の説明の代わりの行の候補を delegable_rows と同じ規則に絞る。caption の行に届かないときは、外部の行に落とさず失敗にする | ✅ |
| SC-59 | low | 子の行が confirm_reads の行なら、task の委任 (prompt を含む) をカードにする | ✅ |
| SC-57 | low | confirm_reads の行では、編集のカードの差分と不一致のヒントをモデルへの結果から外す (画面にだけ出す)。read の記録の鍵に会話を足す | ✅ |
| SC-56 | low | 承認したカードの結果は、サーバーが operation_id から組み、tool の役で渡す。system の役はサーバーの固定の文だけにする | ✅ |
| SC-58 | low | ffmpeg_convert のカードに件数と全部の path を出し、件数に上限を付ける | ✅ |
| SC-55 | low | 見えない inode は path not found と同じ文言で返す (write_file と mkdir の既存の判定は別の型で持つ) | ✅ |
| SC-50 | low | reqwest のエラーは without_url() してから文字列にし、利用者へ流すエラーは 1 か所で without_urls を通す (原文は管理者のログに残す) | ✅ |
| SC-52 | low | ツールのトレースの画像も isLocalImageSrc で判定し、外部のものはリンクだけにする | ✅ |
| SC-53 | low | チャットの画像は、添付の口と data:/blob: だけを許す (SC-29 の後) | ✅ |

## 段 9: 変換器と子プロセス

| SC | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SC-15 | medium | 子を process_group(0) で起動し、期限と終了で killpg する。読むスレッドの join にも期限を付ける。soffice には実行ごとの UserInstallation を渡し、抽出は spawn_blocking に出す | ✅ |
| SC-14 | medium | 変換器の stdout に呼び手ごとの上限を持たせ、超えたら止めて失敗にする。stderr は末尾だけ残す | ✅ |
| SC-12 | medium | 変換ごとに、予約した範囲の uid で動かす。終わったら killpg で子孫を残さない (決めること 2) | ✅ |
| SC-13 | medium | 変換器を、起動時に作った空のネットワーク名前空間に入れる (yt-dlp だけ除く。決めること 2) | ✅ |
| SC-17 | medium | 変換器に RLIMIT_NPROC・RLIMIT_FSIZE・RLIMIT_CORE=0 と、呼び手ごとの RLIMIT_AS を付ける。委譲した子の cgroup で TasksMax・MemoryMax を分ける (決めること 2) | ✅ |
| SC-48 | low | yt-dlp の形式の選択を HTTP(S) と m3u8_native に限り、外部の downloader と live を断る | ✅ |
| SC-21 | medium | プレビューの代わりの置き場をデータディレクトリの下にする。HEIC・JXR・SVG の分岐と印は create_output の記述子に書き、配信は O_NOFOLLOW で開いて持ち主を確かめる | ✅ |
| SC-47 | low | whisper サービスと Python の AI サービスも、起動直後に PR_SET_DUMPABLE=0 にする | ✅ |
| SC-16 | medium | whisper-server を UNIX ソケットか起動ごとの鍵で待たせ、起動の確認ではその鍵で答えることを見る (使っている版が対応するかを先に確かめる) | ✅ |
| SC-49 | low | run_code のコンテナにラベルを付け、起動時と定期に消す。docker rm が成功するまで枠を返さない | ✅ |
| SC-60 | low | stdio の MCP サーバーを、専用の利用者・空の環境・記述子を閉じた形で起動する。バックエンドを dump 不可にする (決めること 8) | ✅ |
| SC-18 | medium | 索引ワーカーの子 (pdftotext・soffice・ffmpeg) を変換の仲介で動かす (決めること 3。規模 L なので別の plan に切り出す)。[index-worker-converter-broker-2026-10-09.md](../done/index-worker-converter-broker-2026-10-09.md) に切り出して入れた。仲介は systemd のソケット起動 (接続ごとの動的な利用者・PID 名前空間・空のネットワーク) | ✅ |

## 段 10: 構築と配置

| SC | severity | 直し方 | 状態 |
| --- | --- | --- | --- |
| SC-74 | low | sssd.conf は install -m 0600 で作ってから書く | ✅ |
| SC-78 | low | .gitignore と git-update.sh の拒否を、設定の `*.toml`・`*.env` 全般に広げる (example を除く)。ペイロードの tar からも除く | ✅ |
| SC-77 | low | 無認証の構成で公開のアドレスなら、セットアップを止めるか明示の確認の設定を求める。バックエンドの警告文から FS_API_BIND_HOST の案内を外す | ✅ |
| SC-73 | low | LDAP のアウトポストの docker_map_ports を外し、compose で 127.0.0.1 にだけ公開する | ✅ |
| SC-76 | low | configure_authentik.py の最後に bootstrap のトークンを失効させ、次のセットアップはその回だけの短い期限のトークンで入る | ✅ |
| SC-75 | low | Samba のロックアウト (bad lockout attempt・lockout duration) を設定する。445 を出すアドレスを信頼できる網に限ることを文書に書く | ✅ |
| SC-80 | low | compose を用途ごとのネットワークに分ける。Valkey に requirepass を付け、Authentik の trusted_proxy_cidrs を Caddy の来る 1 アドレスに絞る | ✅ |
| SC-72 | low | ai-worker の venv と run_code の像の pip を、インデックスごとのハッシュ付きの一覧 (`--require-hashes --only-binary :all:`) で入れる。pnpm は packageManager のハッシュで固定する。規模 L なので [hashed-installs-2026-10-10.md](../done/hashed-installs-2026-10-10.md) に切り出して入れた | ✅ |
| SC-79 | low | dev の rag-frontend-dev を非特権の利用者で動かし、node_modules をマウントの外に置く | ✅ |
| SC-25 | medium | ollama.service に rag-ai と同じ分離を drop-in で付ける。チャットから LLM に渡す画像は、変換器で再符号化した縮小コピーにする | ✅ |
| SC-24 | medium | AI ゲートウェイの /ollama を推論と pull の経路だけにする。ローカルの 11434 への接続を nftables で決めた uid に限る (決めること 6) | ✅ |
