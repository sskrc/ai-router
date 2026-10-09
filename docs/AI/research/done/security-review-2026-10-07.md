# セキュリティの精査 (2026-10-07)

main の 193d5f69 を、セキュリティの観点だけでもう一度読んだ。
前回の精査 ([security-review-2026-10-06.md](../done/security-review-2026-10-06.md)、SR-1〜SR-94) は今日すべて直し終えた。
今回は、その修正で入ったコード (602f33cb からの 116 コミット、約 2 万 3 千行) に抜け道が無いかを主に見た。
前回の修正の記録 ([security-review-fixes-2026-10-06.md](../../prs/security-review-fixes-2026-10-06.md)) に「気づいた別の問題」として残したものが、今も成り立つかも確かめた。

領域ごとに 9 本のエージェントが候補を探し、別の 9 本がコードを読み直して確かめた。
critical の SC-1 と、high の SC-2・SC-3・SC-4 は、手でもコードを読んだ。
どれも静的に読んだだけで、dev やブラウザで動かしては確かめていない。
候補は 84 件。同じ根の重複 3 件をまとめ、反証された 1 件を除いて、80 件が残った。

ID (`SC-n`) は振り直さない。直したら本文から消し、要約はコミットメッセージに残す (SR・PA と同じ規約)。
この文書は調査で、直し方は書いていない。

> 修正の方針と進捗は [security-review-fixes-2026-10-07.md](../../plan/done/security-review-fixes-2026-10-07.md)。未修正は 0 件。

## 件数

| severity | 件数 | 主なもの |
| --- | --- | --- |
| critical | 0 | — |
| high | 0 | — |
| medium | 0 | — |
| low | 0 | — |

出どころで分けると、次のとおり。

| 出どころ | 件数 | SC |
| --- | --- | --- |
| 新しく見つけたもの | 42 | 下の 2 つ以外 |
| 前回の SR の修正の範囲の外に残っていたもの (各項目の「既知」) | 28 | 2・6・9・21・25・26・27・28・30・34・36・38・39・41・43・48・50・52・53・54・55・57・59・60・61・63・65・66 |
| 前回の修正の記録の「気づいた別の問題」で、今も成り立つもの | 10 | 12・13・18・20・24・45・47・49・72・79 |

## まず読むもの

- **SC-1 (critical)**: 2026-10-08 に直した。Ruffle を sandbox の枠 (opaque origin) に移し、SWF は親が取って渡す。
- **SC-4 (high)**: 2026-10-08 に直した。パスワード画面に要求の値を入れず、スクリプトはサーバーの .js にして、401 に script-src 'self' の CSP を付けた。
- **SC-3 (high)**: 2026-10-08 に直した。共有の再利用は作成者が同じものに限る。
- **SC-2・SC-5 (high)**: 2026-10-08 に直した。アーカイブの取り出しは重い読みの門の内側で展開しながら流し、公開ページはファイルから Range 付きで流す。
- 前回の修正の記録の「気づいた別の問題」は、下の表のとおり半分ほどが直っていた。

### 前回の「気づいた別の問題」の今

| 前回の記録 | 今 |
| --- | --- |
| photo_search の queries に上限が無い | 直っている (SR-86。分けた後の語を 8 件で切る) |
| `AUTHENTIK_LDAP_UID_START` が backend.env に書かれない | 直っている (書き込み先が `cb` になり、allow の行も消えた) |
| 同一サイトの別オリジンからの、Cookie 付きの状態変更 | SR-87 で auth_middleware に入った。残りは公開共有の multipart のアップロード (SC-41) と、無認証の構成の DNS リバインディング (SC-6) |
| `PUT files/:uuid` と editor/save が権限の前に本文を読む | 直っている (SR-88・SR-90) |
| 共同編集の `client_id` をクライアントが選ぶ | 直っている (SR-89)。awareness の中の Yjs の clientID は別に残る (SC-36) |
| SR-18・SR-91 の残り (`get_local_path` をパスで開き直す呼び手) | 直っている。呼び手は開いた File をジョブまで持つ |
| 索引ワーカーの子が rag-index のまま | 残る (SC-18) |
| 無認証の構成の FUSE のキャッシュ | 残る (SC-45) |
| 自動の顔クラスタが利用者をまたぐ | 残る (SC-20) |
| rag-ai の中の同じ uid (dump 可) | 残る (SC-47) |
| run_code のコンテナが落ちたとき残る | 残る (SC-49) |
| 変換器どうしが同じ uid | 残る (SC-12) |
| 変換器がネットワークに出られる | 残る (SC-13。Ollama 側の認証の無さは SC-24) |
| ai-worker の venv などをハッシュなしで入れる | 残る (SC-72) |
| dev の /opt/rag-system がホストのリポジトリ | 残る (SC-79) |
| ネイティブのプローブが環境を継ぐ・Qdrant のポートの取り合い・ほかのローカルの利用者が FUSE の `*` を読む・後で足したストレージが隠れない・データのマウントの付け直し・AI ノードの backend.env | 今回は確かめていない (「見ていない範囲」) |

## くり返し出た型

1. **アプリのオリジンで動くものの抜け** (前回の型 5 の続き。SC-1・SC-4・SC-23)。ファイルを返す経路の `guard_user_content` と、HTML のプレビューの opaque origin の枠は守られている。抜けたのは、アプリの文書の中で動くプレイヤー (Ruffle)、バックエンドが自分で組む HTML (公開ページのパスワード画面)、Caddy の CSP の matcher が書き換え前のパスを見ること、だった。
2. **1 要求の上限はあるが、同時実行の上限が無い** (前回の型 7 の続き。SC-2・SC-5・SC-7・SC-8・SC-10・SC-14・SC-17)。前回は要求ごとの量に上限を付けた (アーカイブの展開 256 MiB など)。ただ、丸ごとメモリに読む経路が並列に走れば、上限の数倍を確保させられる。一覧には同時 2 本の上限があるのに、取り出しには無い。
3. **前回の修正が 1 か所の入口にだけ掛かり、横の経路が残った** (28 件)。SR-48 はセッションの行を消すようにしたが、開いたままの WebSocket・SSE・WOPI のトークン・モバイルのログアウトは行を見ない (SC-26・SC-27・SC-30)。SR-6 の画像の判定は回答の本文だけで、ツールのトレースの画像には掛からない (SC-52)。SR-25 の読み取りの確認は、編集のカードの差分と task の委任を通らない (SC-57・SC-59)。SR-22・SR-53・SR-87 も同じ形。
4. **分けた uid の間に認証の無い口が残る** (SC-12・SC-13・SC-16・SC-18・SC-21・SC-24・SC-25・SC-47)。細工ファイルを解析するプロセスは rag-convert・rag-index・rag-ai に分かれた。ただ、変換器どうしは同じ uid で、ループバックの Ollama・whisper-server は認証なしで待ち、/tmp の固定名は先に作った者の物になる。どれも「パーサの任意コード実行」が前提で、多層防御の穴として medium にそろえた。
5. **確認待ちの外の外向きの経路** (前回の型 2 の続き。SC-19・SC-51・SC-54・SC-59)。MCP のツールは既定で確認待ちにならず、web_search は検索語を外へ送り、画像の説明の代わりの行は外部の API を選び得る。
6. **可視性で絞る前に数える・流す** (SC-9・SC-22・SC-39・SC-64・SC-20)。offset や上位 N 件を全利用者の行で決めてから絞るので、他人の非公開の物の件数が自分の結果の並びに出る。SSE も、写真に結び付かないイベントを全購読者と匿名の閲覧者に流す。

## 脅威モデルと severity

攻撃者の 7 種類と severity の基準は、前回 ([security-review-2026-10-06.md](../done/security-review-2026-10-06.md) の「脅威モデルと severity」) と同じにした。

- 管理者ができて当然のこと (設定で任意のパスや URL を指定する、fs バックエンドで任意のホストのパスをマウントする) は欠陥に数えない。アプリの管理者と OS の root の間は、守っている境界ではない。
- 「パーサ (ffmpeg・ImageMagick・Python のライブラリ・Ollama の画像のデコーダなど) に任意コード実行の脆弱性がある」ことが前提の件は medium にそろえた。
- 未認証でサービスを落とせるものは high にした (前回の SR-2・SR-3 と同じ)。共有リンクや公開ページの URL を知っているだけの人も、アカウントを持たないので未認証として扱った (SC-2・SC-5)。アカウントを持つ人が自分で作った共有を使うもの (細工した .db など) は、認証済みの利用者による DoS として medium にした (SC-7)。

## 進め方

9 の領域に 1 本ずつ finder を割り当てた: 認証・セッション、ファイル API、共有・公開ページ・WOPI、ストレージ・FUSE・WebDAV、変換器と run_code、AI チャット、写真と運用の API、フロント、構築と配置。
finder は前回の修正の差分 (`git diff 602f33cb..HEAD`) を起点に読み、候補を 1 件ずつ JSON に書き出した。見た範囲と、問題なしと判断した点も別に残した。

検証役は 9 本で、領域ごとにまとめて読み直した。
候補ごとに反証を試み、呼び出し元・ミドルウェア・Caddy の設定・systemd のユニットまで辿って、止める処理が無いかを探した。

| 判定 | 件数 |
| --- | --- |
| 主張どおり | 72 |
| 核心は正しく、細部が違う | 8 (SC-4・16・45・48・55・60・61・80。各項目の「検証 (候補との違いあり)」) |
| 同じ根の重複 (代表にまとめた) | 3 (SHARE-4 → SC-2、AUTH-1 → SC-26、DEPLOY-1 → SC-21) |
| 反証 | 1 (末尾の表) |

検証役が足した候補が 3 件ある。
finder が途中で止まった所 (下記) を検証役が読んで見つけたもの (SC-1・SC-7) と、finder が確かめ切れなかった点を検証役が詰めたもの (SC-21) である。

severity は 8 件で変えた。理由は各項目の「severity の見直し」に書いた。
SC-1 は検証役の high を、手で確かめたうえで critical に上げた。
SC-4 は finder の critical を、検証役が high に下げた (スクリプトはパスワードの入力の後にしか動かない)。

途中で 3 本の応答が安全分類器に止められた。

- **ファイル API の finder**: SQLite のプレビュー (`api/db.rs`) を読む途中で止まった。検証役が続きを読んで SC-7 を見つけた。
- **フロントの finder**: SwfPreview (Ruffle) の設定を読む途中で止まった。検証役が続きを読んで SC-1 を見つけた。
- **ストレージの finder**: 1 回止まった後、欠陥と根拠だけを書く形で続けた。

## critical

## high

## medium

## low

## 反証したもの

| 候補 | 主張 | 判定と理由 |
| --- | --- | --- |
| CHAT-13 | 要約と字幕の API は、持ち主でなく ACL で見えるだけの利用者にも、索引の時点の path・indexed_path と owner_uid・acl_principals をそのまま返す | 反証: Owner の分岐で payload を伏せないことは事実だが、主張の漏れは今のコードでは起きない。(1) 索引の時点のパスは payload に無い: ingestion.rs は『payload は filename 中心で、今のパスは表示の時点に引く』として path も indexed_path も書かない (348-356)。indexed_path を書くコードは crate にも ai-worker にも無く、ai.rs:956 は無ければ payload.path に落ちる。payload.path を書くのは rag_repath (mod.rs:629-638) だけで、その時点の今のパスを書く。名前の変更・移動・ディレクトリの移動は rag_event_worker が rag_repath にする (40-56、160-212) ので、finder の『Renamed は既知の未対応』は古い (remaining.md の『rag_repath で名前とパスだけ直す』)。古いパスが残るのは、2 万件を超えるディレクトリの移動で打ち切った残りと、repath がキューにある間だけ。transcript の報告は Qdrant の payload を使わず、path は resolve_current_projection の今のパス (1196)。(2) owner_uid と acl_principals は、同じ閲覧者が /metadata から元々受け取れる: check_visible を通ったファイルには inode_for_viewer が inode_for_response をそのまま返し、owner_uid と acl を伏せない (伏せるのは子孫からだけ見えるディレクトリ、SR-53)。ファイルはゴーストトラバーサルの対象にならない。SR-72 で伏せたのは、それを元々受け取れない公開共有の受け手の場合で、Owner の分岐を広げる理由にはならない。 |

## 問題なしと確かめた主な点

finder と検証役が「止める処理がある」と確かめたもの。前回の同じ節 ([security-review-2026-10-06.md](../done/security-review-2026-10-06.md)) に足す形で、今回の修正で入った部品を中心に残す。

- **認証**: auth_middleware の分岐の順 (内部トークン → AI トークン → 無認証 → /dav → /api/auth/・/api/wopi/ の素通し → セッション) と、素通しの接頭辞の下にあるルートが login・callback・logout・frontchannel-logout と WOPI の 2 本だけであること。X-User-Is-Admin と X-Role を読むハンドラは無い。SR-8 (directory_uid_allowed)・SR-9 (送信元と名前の予算、LDAP の 5 秒のタイムアウト)・SR-47 (表が空なら認証あり)・SR-48 (`v3:` の Cookie、表には SHA-256 だけ、読むたびに世代と寿命を判定)・SR-49 / SR-87 (WebSocket の Origin、GET 以外の request_is_from_this_site) は成り立っていた。セットアップの API はルートの層で X-Setup-Token を定数時間で比べてから本文を読み、完了後の本体には /api/setup のルートが無い。
- **ファイル API**: `:uuid` / `:ino` を取るハンドラは、読む前・変える前に check_visible / write_denial / authorize_unlink / can_change_acl を通る。移動は行き先の書き込み権と移動元の authorize_unlink の両方を見る。共同編集は upgrade の前に Origin と write_denial、60 秒ごとに書き込み権を見直す。SQLite のプレビューは check_visible の後に開いた記述子を読み取り専用・immutable で開き、固定の 2 文しか実行せず、ATTACH と拡張の読み込みは無い (上限の欠如は SC-7)。
- **共有・公開ページ・WOPI**: 公開ルートは要求ごとに共有の有効性・期限・Cookie・作成者の可視性と範囲を引き直すので、共有の後の移動・削除・ACL の変更に追従する。WOPI の JWT は識別子に束縛され、共有用は書き込めない。Collabora は WOPI のホストを固定し、convert-to・admin などは Caddy で 403。共有の配信は JS の型を text/plain に落とす (SR-39 の型は共有の経路では成り立たない)。SR-14・SR-39・SR-40 の抜け道は見つからなかった。
- **ストレージ・FUSE・WebDAV**: fs バックエンドのパスの解決は open_beneath (途中を O_PATH|O_NOFOLLOW で 1 段ずつ) で、作成・改名・削除・置き換えも親の記述子の下で行い、途中の symlink で外へ出ない。`get_local_path` をパスで開き直す読み手は無くなった (local_read.rs のソース検査のテストが強制)。FUSE のマウントは fuser の既定で nosuid・nodev。trusted.*・security.* の xattr はカーネルが FUSE に届く前に止める。認証のある構成では属性のキャッシュは 0 (SR-92)。S3 互換の対象ストレージはコードに無い (object バックエンドはローカルのプール)。
- **変換器と run_code**: Converter の降格は setgroups → setresgid → setresuid → root に戻れないことの確認 → NO_NEW_PRIVS。記述子は close_range で閉じてから渡す物だけ残す。環境は空にして許可の表だけ。作業場所の読み戻しは O_NOFOLLOW・通常のファイル・持ち主の uid・大きさの上限。`Command::new` の表のテストと実コードは一致していた (表の外は `#[cfg(test)]` の中だけ。ただし MCP の子は別の crate の中で起動するので表に載らない、SC-60)。ffmpeg の入力は全部 `-protocol_whitelist fd -fd N -i fd:` と形式の許可表。ImageMagick は `<coder>:fd:N` と policy.xml の既定 none。egress_proxy は全アドレスを確かめてから確かめたアドレスへ接続し、ポートは 80/443 だけ。
- **AI チャット**: 確認待ちの実行はストアの行を owner_uid 付きで取り出して消す。「常に許可」と「フルアクセス」は要求の欄でモデルからは変えられない。書くツールは全部カード。operation_id はサーバーの UUID v4。会話・添付・ライブのターンは uid で絞る。共有の作成・ACL・設定を変えるツールは無い。ツールの結果からは token・secret・password・cookie・api_key を含むキーを落とす。
- **写真と運用の API**: 可視性の SQL は check_visible の非ディレクトリの分岐と一致する。asset・face・cluster の変更系は SR-22 の書き込みの判定を通る (例外は SC-61・SC-63)。監査ログは一般ユーザーに自分の行だけ、タスクキューの書き込み系は内部トークンだけ、設定の GET/PATCH は管理者だけ。ai-worker は全エンドポイントで本文を読む前に hmac.compare_digest で内部トークンを確かめ、パスや URL を受け取る口が無い。
- **フロント**: SR-1 のエミュレータは system を固定の表に、rom を同一オリジンの 2 つの API に絞っている。postMessage の受け手は source と origin を確かめる。マークダウンは rehype-sanitize (style と svg なし)・KaTeX trust:false・Mermaid strict。HTML のプレビューのスクリプトは opaque origin の preview-frame.html でだけ動く。localStorage にトークンや秘密は無い (設定だけは SC-70)。
- **構築と配置**: 取得物は鍵の指紋か固定の sha256 で照合する (apt の鍵・rustup・Ollama・realesrgan・yt-dlp・native-stack・web-assets・compose の像のダイジェスト。例外は SC-72)。秘密は openssl rand か /dev/urandom で 36〜64 バイト、0600 で作ってから書く (例外は SC-74)。コマンドラインに秘密を載せない。バックエンド・AI サービス・whisper・埋め込み・Ollama は 127.0.0.1 で待つ。Caddy は内部のヘッダを剥がし、内部の経路を 404 にする。CI は contents: read で、秘密を使わない。モバイルは TLS の検証を外していない。

## 見ていない範囲

- **実機**: すべて静的に読んだだけ。SC-1 の Ruffle の credentials の既定は上流のソース (GitHub の master) で確かめたが、配布物の版 (0.4.1) で動かしてはいない。SC-6 は Chrome の Local Network Access がどこまで止めるか、SC-32 は Authentik の gidNumber の振り方、SC-73・SC-76・SC-80 は Authentik の既定の挙動に依る (各項目の検証に前提として書いた)。
- **ベンダーのライブラリの中身**: EmulatorJS・foliate-js・x3dom・dwv・Netron・scratch-gui・Collabora のクライアントは、アプリとの境目 (渡す値・枠の sandbox・CSP) だけを見た。Ruffle は設定と通信の credentials だけを見た。
- **前回の「気づいた別の問題」のうち確かめていないもの**: 上の表の最後の行。
- **深く読んでいないもの**: google_drive_backend.rs の書き込みの経路、metadata_store_sqlite.rs の可視性の索引の更新の全経路、places.rs の逆ジオコーディングの後半、ai_chat の startup_benchmarks.rs・edit_match.rs・loop_guard.rs、ストリームの解析 (ollama.rs・openai.rs)、DICOM・DjVu・3D・ECAD などのビューアのパーサの中身 (外部の URL を createAssetResolver で止めることだけを確かめた)。
- **依存の既知の脆弱性**: `cargo audit` と `pnpm audit` は CI で回っているので、今回は版を確かめていない。
