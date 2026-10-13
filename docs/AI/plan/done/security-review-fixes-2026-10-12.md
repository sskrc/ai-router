# セキュリティの精査の修正 (2026-10-12)

> 80 件のうち 79 件を直した (進捗表は全段 ✅)。**SE-23 は行わない**: 管理者が作った共有と公開ページは、管理者の権限で動くのが仕様だという所有者の判断 (2026-10-12) による。
> SE-23 は remaining.md の「仕様として確定した制限」に書いた。直さなかった範囲 (42) と、直した後に残った別の問題 (43〜47) も remaining.md に移した。40・41 は段 6 の時点で足した SE-15・SE-38 の残りである。

[security-review-2026-10-12.md](../../research/done/security-review-2026-10-12.md) の SE-1〜SE-80 を直す。
**SE-23 は行わない**: 管理者が作った共有と公開ページは、管理者の権限で動くのが仕様である (2026-10-12 の所有者の判断)。直すのは残りの 79 件。

段は「同じ部品を触るものをまとめる」「利用者の取り違えと匿名で届くものを先に」で並べた。
1 件直して検証が通るごとに、表の状態を ✅ にする。直した件は調査の文書から節を消す (SD・SC・SR・PA と同じ規約)。

79 件のうち 68 件は「要確認」(needs_validation) で、欠陥であることをまだ実行で確かめていない。
要確認の件は、先に確かめのテストを書き、今のコードで欠陥が出ることを見てから直す (進め方)。

## 進捗

| 段 | 内容 | 件数 | 済み |
| --- | --- | --- | --- |
| 1 | 認証とセッション | 7 | 7 |
| 2 | ファイルの権限と名前の束縛 | 11 | 11 |
| 3 | 公開共有 | 6 | 6 |
| 4 | 写真 | 8 | 8 |
| 5 | 応答のキャッシュ指示 | 3 | 3 |
| 6 | 変換器・子プロセス・AI サービスの分離 | 8 | 8 |
| 7 | Collabora と Caddy | 3 | 3 |
| 8 | AI チャットと RAG | 8 | 8 |
| 9 | AI サービスの応答の読み | 3 | 3 |
| 10 | 容量・共同編集・アーカイブ | 6 | 6 |
| 11 | クライアント (SPA・モバイル) | 9 | 9 |
| 12 | ビューアの負荷 | 7 | 7 |
| 計 | | 79 | 79 |

## 進め方

前回 ([security-review-fixes-2026-10-10.md](../done/security-review-fixes-2026-10-10.md)) と同じ。違うのは、要確認の件の扱いだけ。

- **要確認の件は、確かめてから直す。**
  - 確かめ方の全文は、実行の出力 (`~/security-audit-skill/RAG-System-2/run-1/NEEDS-VALIDATION.md`) の同じ件にある。調査の文書の SE-n と、NEEDS-VALIDATION.md の N 番号の対応は `SE-n = N-(n-11)` (SE-12 が N1)。
  - まず、そこに書いた回帰テストを足し、今のコードで失敗する (欠陥が出る) ことを見る。そのあと直して、同じテストが通ることを見る。
  - テストが今のコードでも通る (欠陥が出ない) ときは、直さない。理由を prs に書いて ✅ にする。
  - 配備の設定でしか決まらない件 (Collabora・Caddy・GPU・SMB) は、dev で読み取りだけの確認をしてから直す。dev への書き込みは、セットアップと同じ中身を手で入れるときだけにする。
- 段は 1 本ずつ進める。cargo はコンテナ (rag-system-dev) の中で 1 本だけ走らせる。ホストのメモリを dev と分け合っているので、走らせる前に `pgrep cargo` と `free` を見る。
- 1 件ごとに、触ったモジュールのテストを足して通す。段の終わりに CI と同じ検査を通す。
  - Rust: `cargo test --lib`・`cargo check --bins`・`cargo clippy --all-targets --no-deps -- -D warnings`
  - フロント: lint・vitest・`tsc -b`
  - 構築: `bash -n`・`scripts/check-settings-registry.sh`・`scripts/check-proxy-routes.sh`・`scripts/check-doc-links.py`
- ブラウザでしか決まらない件 (段 11 の Netron・電子書籍・prototype pollution) は、dev の SPA を CDP で開いて確かめる。/api/* は CDP の Fetch で模擬し、共有の dev に書かない。
- 1 件 (か、同じ関数を触る数件) ごとに commit して push する。各コミットは単独でも検査が通るようにする。
- ✅ は `scripts/mark-review-fixed.py <この文書> <調査の文書> SE-n` で付ける。方針の ✅・済みの数・調査の節の削除を 1 回でそろえ、同じコミットに入れる。
- 段が終わったら、`prs/security-review-fixes-2026-10-12.md` に段の節を足す。作業の中で見つけた別の問題は、その節の「気づいた別の問題」に書く。
- async-setup.sh の変更は、dev の次のセットアップで効く。この作業の中では流さず、prs に「次のセットアップで確かめること」を残す。
- スキーマの変更は、番号付きのマイグレーション (`0010_*.sql` から) にする。
- ベンダリングしたライブラリ (Netron・three.js・fit-file-parser) を直すときは、パッチ (`scripts/patches/`) か pnpm の patch にし、取り込み直しても残るようにする。

## 共通部品

複数の件で使う部品。最初に使う段で作る。

1. **名前から uid を決める関数** (段 1): OIDC・WebDAV の Basic ログイン・SMB のパスワードの同期の 3 か所が使う。`@`・`\`・制御文字を含む名前を断る。getpwnam が返した pw_name が要求した名前とバイト単位で一致するときだけ uid を採る。WebDAV では、bind で確かめた項目の uidNumber とも突き合わせる。
2. **名前と ino を束ねて外すストア関数** (段 2): `unlink_child_if(parent, name, expected_ino)`・`rename_entry_if`・`remove_empty_directory(parent, name, expected_ino)`。名前が期待した ino を指しているか、最後の名前か、ディレクトリが空かを、1 つの書き込みトランザクション (`begin_write`) の中で確かめてから外す。合わなければ何も変えずに断る。FUSE と Web・WebDAV・AI チャットの削除・移動の全部をこれに通す。
3. **木の反復の走査と、移動・コピーのパス長の検査** (段 2): フォルダの木を辿る関数を、明示の作業リスト (Vec・VecDeque) の反復にする (rag_event_worker の collect_subtree_files が手本)。移動・改名・コピーでは、移動後の部分木の最長パスを MAX_PATH_BYTES と比べる (SD-12 の上限を作成以外にも掛ける)。
4. **公開共有のパスを (共有の中の親, 名前, 対象) に解く関数** (段 3): share_scope に足す。WebDAV の `resolve_with_parent` と同じ形で、共有の根を下限にして歩く。根の外へ出る段と歩行中のエラーは、どれも同じ 404 にする。削除・改名・パスの表示・相対参照の解決が使う。
5. **Cache-Control の層** (段 5): build_router に「Cache-Control が無い応答には `private, no-cache` を付ける」層を 1 つ置く。パスワード付き・期限付きの共有と公開ページの応答には、ハンドラで `private, no-store` を付ける。
6. **変換器と MCP の私有の /dev と IPC 名前空間** (段 6): MountPlan に CLONE_NEWIPC と /dev/mqueue の張り直しを足す。GPU を明示しない変換器には、私有の最小の /dev (null・zero・full・random・urandom・tty と fd のリンク、/dev/shm は作業場所) を作る。stdio の MCP サーバーも同じ /dev で起動する。
7. **上限付きの読みの徹底** (段 9): AI サービス・Ollama・Whisper・埋め込みサーバーの応答を読む所を、全部 `common/http.rs` の read_capped と、1 行の上限のある ByteLineBuffer に通す。AI のクライアントで reqwest の `.json()`・`.text()`・`.bytes()` を呼ぶ所をテストで列挙して禁じる (`Command::new` の表のテストと同じ形)。
8. **空き容量の下限を共通の場所に** (段 10): DiskFloor を `api/upload.rs` から `common/` に移す。受け取りのハンドラだけでなく、中身を複製する import_into、チャットの受け取り、変換・高解像度化・yt-dlp のジョブの開始と出力の取り込みで見る。

## 着手前に決めること

作りの選び方が分かれる件。推奨の案を書いた。

1. **SE-37 (管理者のフォルダ写真共有の SSE)**
   - 推奨: SR-94 の規則どおり直す。SE-23 の判断は「共有の範囲の中」の話である。SE-37 で流れるのは範囲の外 (全ライブラリ) の人物とクラスタの id で、コードのコメントも「公開共有の購読者には流さない」と決めている。
   - 代案: SE-23 と同じく、管理者の共有の振る舞いとして行わない。
2. **SE-14・SE-15 (同じ機械の上のサービスの uid)**
   - 推奨: 2 つとも入れる。
     - 無認証の構成での管理者の付与を、Caddy を通った要求 (X-Rag-Proxy の鍵) に限る。ループバックのガードに、サービスの uid からバックエンドの 3000 とアプリの 28080 への接続を落とす規則を足す (rag-ollama-guard と同じ仕組み)。
     - AI ワーカーには、相手がバックエンドであることを確かめる手段 (root 所有の Unix ソケットか、root 所有の秘密) を足す。それまでの間は、fetch_remote_config で採るキーを 5 つに絞る。
   - 代案: 無認証の構成を、ループバックだけで待つときに限る (セットアップで断る)。
3. **SE-22 (fs バックエンドの uuid の形)**
   - 推奨: `fs<idx>-<ino>` の形に変える。fs バックエンドの派生 (索引・共同編集のセッション) は uuid が変わるので作り直す。稼働系は dev だけなので、移行の手順は書かない。
   - 代案: uuid は変えず、get_inode_by_uuid で複数のバックエンドが答えたら断る。衝突は防げるが、ハッシュの一致を探す手間に頼ることになる。
4. **SE-29 (SMB の DOS の時刻と属性)**
   - 推奨: smb.conf に `dos filetimes = no`・`store dos attributes = no`・`map archive = no` を書く。持ち主でない Write 保持者は SMB で時刻を変えられなくなるが、FUSE の規則と同じになる。sharing.md に書く。
   - 代案: FUSE が uid 0 を無条件に通す範囲を、バックエンド自身の要求だけに絞る (smbd の root での再試行を断る)。
5. **SE-51・SE-52 (Collabora への中継)**
   - 推奨: 拒否リストをやめて許可リストにする。先に dev の coolwsd で、アプリが使うパス (WebSocket・静的資材・discovery・capabilities) を一覧にする。coolwsd の版を上げて増えた口も、自動で閉じたままになる。あわせて coolwsd の net.post_allow で REST の送信元を閉じる。
   - 代案: 拒否リストに `/cool/get-thumbnail` を足し、Caddy の前に生のパスを正規化して断る層を置く。
6. **SE-63 (yrs の復号の確保)**
   - 推奨: IdRange の復号の確保を残りのバイト数で抑えた yrs を `[patch.crates-io]` で使い、上流に報告する。版を上げるだけでは直らない (0.27.3 も同じ)。
   - 代案: 共同編集の更新の復号を、別の uid の子プロセスで行う (規模 L)。
7. **SE-65・SE-66 (7z の前検査)**
   - 推奨: 前検査を、crate と同じ添字と確保の比 (約 96 倍) に合わせて直す。入出力が 1 本でない coder を含む encoded header は断る。
   - 代案: 7z と zip の一覧・取り出しを、別の uid の子プロセスに出す。remaining.md 39 (root のプロセスの中のパーサ) も一緒に閉じるが、規模 L。
8. **SE-47 (Netron の CSP)**
   - 推奨: パッチの直しに加えて、/netron/* のヘッダに CSP を付ける (`default-src 'self'`・`frame-src 'none'`・`form-action 'none'`・`style-src 'self' 'unsafe-inline'`・`img-src 'self' data: blob:`)。モデルの説明文の https の画像は出なくなる。
   - 代案: パッチの直しだけにする。
9. **SE-45・SE-46 (ブラウザでの prototype pollution)**
   - 推奨: fit・FBX・USD(A) の解析を専用の Worker に移し、結果だけを structured clone で受け取る (STEP の stepImport と同じ形)。
   - 代案: 名前の事前検査 (`__proto__`・`constructor`・`prototype` を断る)。または、起動時に `Object.freeze(Object.prototype)` を掛ける (依存ライブラリが壊れないかの確認が要る)。
10. **SE-50 (モバイルの自動削除)**
    - 推奨: 同期のときに mtime と ctime を記録し、削除の前にサーバーの今の値と比べる。違えば端末の写真を消さない。
    - 代案: サーバーに内容のハッシュを持たせて比べる (スキーマとアップロードの経路が変わる)。

## 段の順と依存

- 段 1 を最初に。SE-12 は利用者の取り違え (管理者を含む) で、ほかの件より重くなりうる。決めること 2 は SE-14 の前に決める。
- 段 2 は共通部品 2 → SE-19・SE-21 → SE-20 → 共通部品 3 (SE-54・SE-79) の順。SE-20 と SE-54 は同じ delete_name を触るので続けて直す。
- 段 3 の共通部品 4 は SE-2 で作り、SE-6・SE-36 で使う。
- 段 4 の SE-37 は決めること 1 の後。SE-37 と SE-57 は同じ events.rs と shares.rs を触るので続けて。
- 段 6 は共通部品 6 (SE-39・SE-40) を先に作り、SE-41 で使う。
- 段 7 は決めること 5 の後、dev で coolwsd のパスを一覧にしてから。
- 段 9 の共通部品 7 は、段 6 の SE-43 (同じ BackendClient) の後。
- 段 11 の SE-44 と SE-48 は同じ bookSanitize.ts を触るので続けて。SE-45・SE-46 は決めること 9 の後。
- 段 12 の SE-9・SE-70・SE-71 は EAGLE の同じ入口なので続けて。

## 段 1: 認証とセッション

| SE | 区分 | 直し方 | 状態 |
| --- | --- | --- | --- |
| SE-12 | 要確認 | 共通部品 1。OIDC の名前から uid を決める所を共通の関数に通す。あわせて、セットアップの sssd のドメイン節に `re_expression = ^(?P<name>.+)$` を書き、`名前@ドメイン` の分解そのものを止める | ✅ |
| SE-13 | 要確認 | 共通部品 1。WebDAV の Basic ログインは、bind で確かめた項目の uidNumber と NSS の uid が一致するときだけ通す。smbpasswd に渡す名前は、決まった uid の getpwuid の名前にする | ✅ |
| SE-28 | 要確認 | 強制ログアウト (end_sessions_of) で、その uid の webdav_auth_cache の項目を消す。/dav の分岐では、キャッシュからの成功のときは smb::sync_after_webdav_auth を呼ばない | ✅ |
| SE-7 | low | passdb の掃除は、uid 列が (uid_t)-1 の行 (名前を NSS が引けない行) を、ディレクトリが応答しているとき (`Directory::is_answering() == Some(true)`) に限って消す。forget_uid も、去った利用者の行はこの規則で消す | ✅ |
| SE-30 | 要確認 | 無認証の分岐の応答にも、認証が有効になったら終わる結び付けを付ける (end_streams_with_session と同じ形)。stream_logs と task_events は、管理者かどうかを tick ごとに見直す | ✅ |
| SE-14 | 要確認 | 決めること 2。無認証の構成での管理者の付与を、Caddy を通った要求 (X-Rag-Proxy の鍵) に限り、鍵の判定を extension に残して auth_middleware で読む。ループバックのガードに、サービスの uid から 3000 と 28080 への接続を落とす規則を足す | ✅ |
| SE-80 | 要確認 | 索引ワーカーが全権の内部トークンを送る前に、ループバックの相手の uid を /proc/net/tcp で確かめる (root 以外が待っていれば何も送らない)。API のクライアントと media-job のゲートの両方。SE-14 を直すときの読みで起こした件 | ✅ |

## 段 2: ファイルの権限と名前の束縛

| SE | 区分 | 直し方 | 状態 |
| --- | --- | --- | --- |
| SE-19 | 要確認 | 共通部品 2。FUSE の unlink・rename・rmdir と、Web・WebDAV・AI チャットの削除・移動を、期待する ino を渡すストア関数に通す。最後の名前かどうかは、同じトランザクションの中で dir_entries から数え直す | ✅ |
| SE-21 | 要確認 | 共通部品 2。vfs/dir.rs の rmdir と delete_name のディレクトリの段を `remove_empty_directory` に通し、空の確認と行の削除を 1 つのトランザクションにする | ✅ |
| SE-20 | 要確認 | delete_name に uid を渡し、走査の各エントリでその時点の check_visible と may_take_name_out を確かめる (FUSE の rm -rf と同じ)。断られたエントリとその祖先は残し、呼び手には 403 を返す | ✅ |
| SE-54 | 要確認 | 共通部品 3。木を辿る 5 つの関数 (disk-usage・写真の起動時の走査・delete_name・batch-copy・WebDAV COPY) を反復にする。移動・改名・コピーで、移動後の部分木の最長パスが MAX_PATH_BYTES を超えるなら断る | ✅ |
| SE-79 | 要確認 | 共通部品 3。AI チャットの create_directory も、確認のカードを作る前に ensure_new_folder_fits を通す | ✅ |
| SE-4 | low | フォルダの大きさの合計を呼び手ごとにする。管理者には今の合計を、それ以外には check_visible と同じ条件を満たすファイルだけを足す SQL を使う。キャッシュの鍵を (呼び手, ino) にし、一覧の先読みも同じ関数を呼ぶ | ✅ |
| SE-17 | 要確認 | 相対参照の 2 人目の viewer に NOBODY_UID を入れるときは、'*' を効かせない判定 (FUSE の wildcard_applies と同じ) を使う。util.rs の「u32::MAX はどの ACL 主体にも当たらない」という前提を、'*' についても成り立たせる | ✅ |
| SE-18 | 要確認 | 内容の最後の書き手 (content_writer_uid) を、書き込みモードの open ではなく、実際に書いたとき (write・truncate・置き換え) に記録する | ✅ |
| SE-22 | 要確認 | 決めること 3。fs バックエンドの uuid にバックエンドの番号を含め、get_inode_by_uuid はその 1 つのバックエンドだけに問い合わせる。10 進の local ino の受け付けをやめる。CollabSession に本文を読んだ global ino を持たせ、接続・再判定・保存・ディスクからの同期のたびに照合する | ✅ |
| SE-75 | 要確認 | PROPFIND の文字と属性の書き出しで、XML の Char の外の文字を置き換える。xml の処理命令 (大小文字を問わず) と、名前空間に Char の外の文字を含む dead prop を断る。validate_component_name で U+FFFE・U+FFFF も断る | ✅ |
| SE-77 | 要確認 | create_share は util::write_denial の状態コードを返す。list_shares は見えなければ 404、見えて読めないときだけ 403 にする (SR-54 の揃え方) | ✅ |

## 段 3: 公開共有

| SE | 区分 | 直し方 | 状態 |
| --- | --- | --- | --- |
| SE-2 | medium | 共通部品 4。公開共有の削除・改名は、walk が通った (共有の中の親, 名前) に対して行う。target の parent_id と name をその親と名前に置き換えてから、authorize_unlink と delete_and_announce に渡す | ✅ |
| SE-6 | low | 共通部品 4。共有の中のパスは、そのファイルの名前のうち共有の根の下にあるものから作り、無ければ 404 にする。MetadataStore に `get_path_below(ino, dir_ino)` を足し、AI レポートの path と選択 ZIP の項目名で使う | ✅ |
| SE-36 | 要確認 | 共通部品 4。相対参照の解決は共有の根を下限にして歩き、根の外へ出る段と歩行中のエラーを、どれも同じ 404 にする | ✅ |
| SE-35 | 要確認 | 書き込みの共有へのアップロードは、本文を読み終えた後に ensure_share_writable_dir を呼び直す。断られるか、親のフォルダが変わっていれば、一時ファイルを消して断る | ✅ |
| SE-68 | 要確認 | 重い読みの門の共有の鍵を、load_public_share_record が引いた share.token (DB の正規の値) で置き直す | ✅ |
| SE-74 | 要確認 | パスワードの試行の予算は、照合の前に実行中の試行を予約して数え、照合の結果で確定するか戻す (共有・公開ページ・WebDAV の 3 か所) | ✅ |

## 段 4: 写真

| SE | 区分 | 直し方 | 状態 |
| --- | --- | --- | --- |
| SE-1 | medium | クラスタの無い人物を全員に見せる規則をやめ、作成者と管理者だけに見せる (作成者の記録が無い人物は管理者だけ)。person_writable と同じ区別にそろえ、visible_people と person_has_visible_assets を 1 つの補助関数にして、人物の一覧・グループ・検索・SSE・AI チャットの全部から使う | ✅ |
| SE-5 | low | 公開共有の写真の q・place・dir_prefix・検索語を、訪問者に見える世界で評価する。PhotoAssetQuery にサーバーだけが決めるパスの照合の指定を足し、フォルダの共有では根を取り除いた相対パスに、アルバムの共有ではパスを照合の対象から外す | ✅ |
| SE-24 | 要確認 | share_photo_scope_for_inode で「パスが無い」と「根 "/"」を分け、パスを引けない根は範囲を空 (404) にする。load_public_share も、名前を失った根を断る | ✅ |
| SE-37 | 要確認 | 決めること 1。photo_event_relevant で、写真に紐づかない PeopleChanged を scope_root のある購読者から外す腕を、管理者の判定より前に置く (SimilarityChanged と同じ形)。SR-94 のテストに、作成者が管理者の場合を足す | ✅ |
| SE-57 | 要確認 | 公開フォルダの写真共有の SSE は stream_photo_events を呼ばず、アルバムの枝と同じく photo_event_stream を直接包む。公開の購読は PublicStreamSlot だけで数える。SD-74 の回帰テストに、内側の状態コードの確認を足す | ✅ |
| SE-69 | 要確認 | 公開共有の類似グループの一覧も、兄弟の公開写真の走査と同じく、重い読みの門と spawn_blocking に通す (SD-29 の掛け漏れ) | ✅ |
| SE-55 | 要確認 | 写真の検索の入口で、検索語の長さとユニークなトークンの数に上限を置き (CLIP の 512 文字にそろえる)、超えたら 400 にする。moment_for_query_ms にも、トークンの数の上限を持たせる | ✅ |
| SE-56 | 要確認 | 写真の face・CLIP の子は、1 枚ずつ送る前に毎回到達を確かめる。自分のリクエストの直後にサービスが落ちたタスクだけを、attempt を数えて返す。attempt を戻して返すのは、一度も送っていないタスクだけにする (OCR の経路と同じ形) | ✅ |

## 段 5: 応答のキャッシュ指示

| SE | 区分 | 直し方 | 状態 |
| --- | --- | --- | --- |
| SE-26 | 要確認 | 共通部品 5。ログイン済みの本文・WOPI トークン・/api/v1/internal/* の JSON に、層で `private, no-cache` を付ける。`:filename` に別の拡張子を付けても同じ指示が付くことを確かめる | ✅ |
| SE-25 | 要確認 | 共通部品 5。パスワード付きの共有の応答 (info・/share の HTML・content・download・wopi-token など) に `private, no-store` を付け、Vary に Cookie を足す | ✅ |
| SE-27 | 要確認 | 共通部品 5。published_file_builder にページの情報を渡し、パスワードか期限のあるページは `private, no-store`、それ以外のページも `private` にする。200 と 206 の両方で確かめる | ✅ |

## 段 6: 変換器・子プロセス・AI サービスの分離

| SE | 区分 | 直し方 | 状態 |
| --- | --- | --- | --- |
| SE-39 | 要確認 | 共通部品 6。変換器の MountPlan で CLONE_NEWIPC と /dev/mqueue の張り直しを足し、/run・/dev の下の 1777 のディレクトリも覆う | ✅ |
| SE-40 | 要確認 | 共通部品 6。Converter に GPU を明示する指定 (with_gpu) を足し、指定の無い変換器は私有の最小の /dev で動かして video・render も外す。GPU を明示するのは ffmpeg のハードウェア変換・hwaccel の探査・realesrgan だけ | ✅ |
| SE-41 | 要確認 | 共通部品 6。stdio の MCP サーバーを私有の /dev で起動する (PrivateDevices=yes の一時ユニットか、setpriv の前の私有のマウント名前空間) | ✅ |
| SE-42 | 要確認 | AI の編集・削除のバックアップの置き場を、object のプールが無い構成でもデータディレクトリの下にする。prepare_private_dir と O_NOFOLLOW・O_EXCL で確かめてから書く | ✅ |
| SE-43 | 要確認 | rag_index_worker の BackendClient::new に `redirect(Policy::none())` を足す | ✅ |
| SE-15 | 要確認 | 決めること 2。fetch_remote_config で採るキーを AiWorkerConfigResponse の 5 キーに限り、型を確かめる。モデルの場所・trust_remote_code・アイドルの時間・顔の検出の大きさ・デバイスの方針は env だけから読む | ✅ |
| SE-38 | 要確認 | 埋め込みサーバーを専用の利用者 (例 rag-embed) で動かすか、rag-ai の全ユニットに PrivatePIDs=yes を付ける。ユニットの文字列のテスト (convert_broker.rs のものと同じ形) で確かめる | ✅ |
| SE-29 | 要確認 | 決めること 4。smb.conf に `dos filetimes = no`・`store dos attributes = no`・`map archive = no` を書き、smbd が root で時刻と DOS 属性を書き直す経路を止める | ✅ |

## 段 7: Collabora と Caddy

| SE | 区分 | 直し方 | 状態 |
| --- | --- | --- | --- |
| SE-51 | 要確認 | 決めること 5。Collabora への中継を許可リストにすれば閉じる。許可リストにしないなら、CADDY_BLOCKED_PATHS に `/cool/get-thumbnail` を足す | ✅ |
| SE-52 | 要確認 | 決めること 5。/cool・/browser・/hosting の中継を、アプリが使う coolwsd のパスだけを通す許可リストに替える。coolwsd の net.post_allow で REST の送信元も閉じる。拒否表と許可表を check-proxy-routes.sh で検査する | ✅ |
| SE-53 | 要確認 | coolwsd の外部データの許可リストと REST の送信元の許可を、WOPI ホストと Caddy のゲートウェイだけに明示する (既定の要素を残さない)。office のブリッジからの新規接続は、host-gateway のアプリのポートだけを通す規則を置く。compose と規則の生成結果をテストで確かめる | ✅ |

## 段 8: AI チャットと RAG

| SE | 区分 | 直し方 | 状態 |
| --- | --- | --- | --- |
| SE-16 | 要確認 | 索引ワーカーは、利用者が書ける frame-captions の単位の metadata で予約キー (uuid・owner_uid・acl_principals・filename・unit_index・modality) を上書きしない (finalize_units で予約キーを後から書く)。検索側でも、点の id とペイロードの uuid が食い違う結果を捨てる | ✅ |
| SE-31 | 要確認 | 確認待ちの task_delegate を承認したときの実行も、SessionBinding を受け取って SessionTurnGuard に載せる。ログアウト・強制ログアウト・去った利用者の掃除で止まるようにする | ✅ |
| SE-32 | 要確認 | MCP のカードを (サーバー, ツール) に結び付け、実行時に引き直した対応がカードと違えば断る。公開名と signature の決まり方を、サーバーの並びとツールの並びの順序に依らない形にする | ✅ |
| SE-33 | 要確認 | 確認待ちのカードの結果は、カードが名指しした行のモデルにだけ渡す。続きのターンの行が違えば、「別のモデル宛てに承認された」旨の固定の文だけを渡す | ✅ |
| SE-34 | 要確認 | run_code の入力ファイルの別名キー (inputs・files) も、読み取りの確認カードと has_read の判定に通す。または別名のキーを断る | ✅ |
| SE-76 | 要確認 | web_search の成功結果から search_url を外す。モデルへの tool メッセージと、承認したカードの応答にも、利用者向けの見出し落としを掛ける | ✅ |
| SE-78 | 要確認 | ffmpeg_convert のカードは、承認したときに media_conversion_enabled を見直す | ✅ |
| SE-67 | 要確認 | edit_file_replace の照合を spawn_blocking に載せ、locate に作業量 (ファイルの行数 × 探す行数) の上限か、時間の予算を付ける | ✅ |

## 段 9: AI サービスの応答の読み

| SE | 区分 | 直し方 | 状態 |
| --- | --- | --- | --- |
| SE-60 | 要確認 | 共通部品 7。root のバックエンドが Ollama・AI ワーカー・Whisper・埋め込みサーバーの非ストリームの応答を読む所を、全部 read_capped に通す | ✅ |
| SE-61 | 要確認 | 共通部品 7。Ollama の pull の進捗ストリームを、1 行の上限のある ByteLineBuffer で読む | ✅ |
| SE-62 | 要確認 | 共通部品 7。rag-index ワーカーの OCR・Ollama の show と pull とキャプション・Whisper・埋め込みの応答の読みを、read_capped に通す | ✅ |

## 段 10: 容量・共同編集・アーカイブ

| SE | 区分 | 直し方 | 状態 |
| --- | --- | --- | --- |
| SE-58 | 要確認 | 共通部品 8。チャットの音声・動画の受け取り (receive_upload) と、データ URL の添付の書き込みも、空き容量の下限を通す | ✅ |
| SE-59 | 要確認 | 共通部品 8。中身を複製する import_into、変換・高解像度化・yt-dlp のジョブの開始と出力の取り込みで、空き容量の下限を見る。batch-copy の inos に件数の上限を付け、重複を除く | ✅ |
| SE-63 | 要確認 | 決めること 6。yrs の IdRange の復号の確保を、残りのバイト数で抑えるか try_reserve で Err にする版を `[patch.crates-io]` で使う | ✅ |
| SE-64 | 要確認 | Yjs の更新の統合を spawn_blocking に出し、1 回の更新の大きさと項目の数に上限を置く。セッションのロックを持つ時間を短くする | ✅ |
| SE-65 | 要確認 | 決めること 7。7z の前検査で、ヘッダが宣言するファイル数・ブロック数にも、確保の比 (約 96 倍) を見込んだ上限を掛ける | ✅ |
| SE-66 | 要確認 | 決めること 7。7z の encoded header の前検査で、crate と同じ添字で coder の unpack size を読むか、入出力が 1 本でない coder を含む encoded header を断る | ✅ |

## 段 11: クライアント (SPA・モバイル)

| SE | 区分 | 直し方 | 状態 |
| --- | --- | --- | --- |
| SE-3 | medium | Mermaid の描画を、opaque origin の sandbox の枠 (preview-frame.html と同じ形) に移し、SVG の文字列だけを postMessage で返す。枠の CSP は `default-src 'none'`・`img-src data: blob:`・`style-src 'unsafe-inline'` とスクリプト 1 本 | ✅ |
| SE-8 | low | base の無い createAssetResolver は、相対参照も素通しせず BLOCKED_ASSET_URL を返す。GzipPreview は、元の .gz の fileUuid と shareToken を TextEditor に渡す | ✅ |
| SE-44 | 要確認 | withPolicyInXhtml の直列化の前に、Document の子のうち doctype と根以外 (処理命令とコメント) を取り除く | ✅ |
| SE-48 | 要確認 | foliate の XHTML の章で、オフラインの CSP の meta を文書順の先頭 (head の最初の子) に置く。それより前に要素も処理命令も無いことを、bookSanitize.test.ts で確かめる | ✅ |
| SE-47 | 要確認 | 決めること 8。netron-hardening.patch に、TextView の code・bold の書式の view.escape、TensorView の textContent (tensor.layout の 2 か所も)、DocumentationSidebar の名前と型の欄の view.escape を足す | ✅ |
| SE-45 | 要確認 | 決めること 9。fit の解析を専用の Worker に移し、records と sessions だけを受け取る | ✅ |
| SE-46 | 要確認 | 決めること 9。FBX と USD(A) の解析を専用の Worker に移す (stepImport と同じ形)。すぐに移せないなら、`__proto__`・`constructor`・`prototype` の名前を断る事前検査を置く | ✅ |
| SE-49 | 要確認 | ファイル一覧とパンくずの drop は、文書の中で dragstart が起きたときだけ移動として扱う。inode の一覧も、DataTransfer ではなくその記録から取る | ✅ |
| SE-50 | 要確認 | 決めること 10。モバイルの自動削除は、同期のときに記録した mtime と ctime がサーバーの今の値と違えば、端末の写真を消さない | ✅ |

## 段 12: ビューアの負荷

| SE | 区分 | 直し方 | 状態 |
| --- | --- | --- | --- |
| SE-9 | low | symbolResolver の名前の探索と device の connects を、1 回だけ作る Map から引く。新しい symbol の実体は点の重みで ExpansionBudget から引き、尽きたら部品を missing として描く。読み込みの切り捨ては SchDoc.loadClipped に分け、drawSch で clipped と合わせる。variant と key の文字数も 16 文字 1 点で引く (長い deviceset 名 x 多数のゲート) | ✅ |
| SE-70 | 要確認 | SD-37 の予算に点の重みを渡す (polygon は vertex の数、curve 付きは 16 倍、curve 付きの wire は 25)。回路図は、シンボルごとの点の重みを覚えて 1 フレームの仕事に足す。text は長さ 16 文字 1 点を足し、drawText・textWidth・textBB は 4096 文字で切る | ✅ |
| SE-71 | 要確認 | xmlLite の readAttrs の正規表現の名前の部分に、直前が名前の文字でないことの後読みを足す (または手書きの走査にする)。xschemParser の props も同じ形で、同じ直しを入れた (名前は最初の英字から取る従来の振る舞いを保つ) | ✅ |
| SE-10 | low | 宣言された銅箔層を 64 で切り、超えたら P.clipped を立てる。expandLayers の重複除去を、挿入順を保つ Set にする | ✅ |
| SE-11 | low | VCD の `$var` の幅を boundedCount で切り、表示側でも書式化するビット数を 4096 で切る。16 進のループは配列に積んで join する。real / string の値は 256 文字で切る | ✅ |
| SE-72 | 要確認 | VoxPreview のグリッドの分割数を上限で挟むか、他のビューアと同じく固定にする。parseVox で SIZE の各辺を 256 に挟むのは補助 | ✅ |
| SE-73 | 要確認 | GenBank の readExpr に深さを渡し、32 段を超えたら LocationSyntaxError にする | ✅ |

## この方針の外

- **見ていない範囲**: 網羅の点検役が挙げて探索しなかった 5 つの範囲と、開き直した 1 単位 (調査の文書の「見ていない範囲」)。別の精査で見る。
- **検証できなかった候補** (索引ワーカーが全権の内部トークンを、相手を確かめずにループバックのポートへ送る): SE-14 を直すときに読み、成り立つので SE-80 として調査の文書に足し、段 1 に入れた。
- **強化の注記**: 実行の出力の HARDENING.md にある探索役の注記 (所見ではない) は扱わない。
