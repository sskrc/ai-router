# セキュリティの精査の修正 (2026-10-12〜)

[security-review-2026-10-12.md](../research/open/security-review-2026-10-12.md) の SE-n を直した記録。
方針と進捗は [security-review-fixes-2026-10-12.md](../plan/open/security-review-fixes-2026-10-12.md)。
段ごとに節を足す。

## 段 1: 認証とセッション (2026-10-12)

SE-12・SE-13・SE-28・SE-7・SE-30・SE-14 の 6 件と、SE-14 を直すときの読みで起こした SE-80 を直した。
区分は、SE-7 が low、残りの 6 件 (SE-80 を含む) が要確認である。
要確認の件は、確かめのテストを先に書いて今のコードで欠陥が出ることを見てから直した。
SE-12 は実際の sssd に別名の項目が無く、sssd の既定の `re_expression` を模した NSS の引きで確かめた。

どれも「名前から uid を決める所」か「認証の状態が変わったあとも生きている物」の件である。
名前から uid を決める所 (SE-12・SE-13) は、OIDC と WebDAV の 2 か所が、sssd の `name@domain` の読み替えを通していた。
共通部品 1 (`directory_uid_for_name`) に集め、SMB のパスワード同期もここを通す。
認証の状態が変わったあとも生きている物 (SE-28・SE-30・SE-7) は、WebDAV の認証キャッシュ、無認証で開いた SSE・WebSocket・チャットのターン、去った利用者の passdb の行である。
SE-14・SE-80 は、同じ機械の上の別の uid が、Caddy の鍵も資格情報も無しにバックエンドの口を使える (SE-14) か、バックエンドの口を先に取って内部トークンを受け取れる (SE-80) 件だった。

決めること 2 は、SE-14 について推奨の案を採った (無認証の管理者の付与を Caddy の鍵に限り、ループバックのガードに uid の規則を足す)。
ただし 2 点が推奨と違う。理由は「方針の表と違うところ」に書いた。

| SE | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SE-12 | 34687d51 | OIDC ログインの名前→uid (`host_uid_for_login`) が、getpwnam の uid を範囲 (SR-8) の確認だけで採っていたので、sssd の既定の `re_expression` による `victim@authentik` → `victim` の読み替えを通した。共通部品 1 として `directory_uid_for_name` (と `NameRefusal`・`login_name_is_plain`) を作った。`@`・バックスラッシュ・制御文字 (NUL を含む)・空の名前は NSS に渡さず断り、返った pw_name が要求した名前とバイト単位で一致しなければ断り、最後に範囲を見る。NSS の引きは差し替えられる (`directory_uid_for_name_from`)。`host_uid_for_login` はこの関数を通し、断った種類ごとに FORBIDDEN とログを出す。セットアップの sssd のドメイン節に `re_expression = ^(?P<name>.+)$` を足した (流していない) | `common/directory_accounts.rs`、`api/auth.rs`、`async-setup.sh` |
| SE-13 | 91884139 | WebDAV の Basic ログイン (`authenticate_with_ldap`) が、bind が通っても uid を NSS の同じ文字列の答えから範囲だけで採っていたので、共通部品 1 に通した。`@` などを含む名前は directory にも NSS にも渡さない。NSS が同じ pw_name の項目を返したときは、bind した接続で読んだ項目の uidNumber と同じ uid のときだけ通す。NSS が知らない名前は従来どおり項目の uidNumber を範囲つきで採る。SMB 側は `sync_after_webdav_auth` が名前でなく uid を受け、getpwuid の名前を NSS に引き直して同じ uid が返るときだけ smbpasswd に渡す。`sync_password_if_changed` も `@` などを含む名前を断る。SMB の有効化 (`enable`) は、ログインで決まった uid がセッションの uid と同じときだけ同期する | `api/mod.rs`、`api/smb.rs`、`api/auth.rs`、`common/directory_accounts.rs` |
| SE-28 | 680fe940、7c3bbee1 | 強制ログアウト (`end_sessions_of`) が、WebDAV 認証キャッシュのその uid の項目も消す (`forget_webdav_logins_of`)。`/dav` の分岐は、ディレクトリが今確かめた成功 (`webdav_login_verified` が true) のときだけ `sync_after_webdav_auth` を呼ぶので、キャッシュが答えた成功は passdb に書き戻さない。照合の最中に強制ログアウトが入った成功がキャッシュに残らないよう、世代を利用者ごとに数える (7c3bbee1 で、最初のプロセス全体の 1 本から直した)。7c3bbee1 は、そのような成功を passdb にも写さず (`mirror_verified_login`)、`end_sessions_of` の順を、WebDAV の項目の破棄、passdb の削除の順にした | `api/mod.rs`、`api/auth.rs`、`docs/sharing.md` |
| SE-7 | 9b6dee51、7c3bbee1 | `pdbedit -L -w` の uid の列は passdb に保存された値でなく、名前を NSS で引き直した値で、引けない名前では 4294967295 になる。このため去った利用者の行は、掃除のどの枝にも `forget_uid` にも選ばれなかった。その行 (`UNRESOLVED_UID`) を、ディレクトリが応答しているときに限って、5 分ごとの掃除 (`purge`) と強制ログアウト (`forget_uid`) の両方で消す。消す直前に名前が NSS でまだ引けないことを引き直す。ディレクトリが黙っているとき (sssd 停止) と admin グループを引けないときは残す。7c3bbee1 で、「応答している」の判定を 30 秒のキャッシュでなく、今の答え (`Directory::answers_now`) にした | `api/smb.rs`、`api/auth.rs`、`docs/sharing.md` |
| SE-30 | 565cff05、7c3bbee1 | 無認証の分岐 (`auth_middleware`) の応答にも、認証が有効になったら終わる結び付けを付けた。`common/no_auth.rs` の `NoAuthBinding` が、無認証が有効に戻った回数を数え、開いたときの回数と同じで今も無認証のときだけ有効とする。旗だけの見直しだと、有効→無効と戻したときも、管理者グループの `FS_NO_AUTH_UID` で管理者のまま残る未認証の接続も見逃すので、回数で結ぶ。`update_config` は旗の切り替えの直後に合図を出す。共同編集の WebSocket (`editor_collab`) も、`NoAuthBinding` があるときは閉じる。`stream_logs` は管理者かを tick ごとに引き直し、`task_events` は管理者でなくなったら終わらせる。7c3bbee1 は、無認証で始めたチャットのターンも、認証が有効になった時点で止める (`TurnBinding::NoAuth`) | `common/no_auth.rs`、`api/auth.rs`、`api/mod.rs`、`api/config.rs`、`api/editor_collab.rs`、`api/logs.rs`、`api/tasks.rs`、`ai_chat/runtime.rs` |
| SE-14 | 884cf9af、7c3bbee1 | 無認証の分岐は、`X-Rag-Proxy` と `FS_PROXY_SECRET` の一致を見て extension に残した `ThroughProxy` が無い要求を 403 にする (鍵の判定は `carries_proxy_secret`)。内部トークン・AI トークンの分岐はその前にあるので、索引ワーカーと AI ワーカーの呼び出しは変わらない。セットアップに `guard_app_output_rules` を足し、`RAG_NO_AUTH_ALLOWED=true` で AI ノードでない構成では、バックエンドの口を root・caddy・rag-index・rag-ai 以外から、Caddy のアプリの口を root 以外から、nft の output で落とす。7c3bbee1 は `FS_PROXY_SECRET` の説明と architecture.md を、無認証の管理者の付与がこの鍵に掛かることに合わせた | `api/mod.rs`、`api/util.rs`、`common/app_config.rs`、`async-setup.sh`、`docs/setup.md`、`docs/architecture.md`、`docs/settings-reference.toml` |
| SE-80 | 884cf9af | 調査になかった件。バックエンドは root で動き、落ちて起き直すまで 3000 は空き、1024 より上なので誰でも bind できる。索引ワーカーの `BackendClient::request` と media_jobs の `RemoteGate::post` は、相手を確かめずに `X-Internal-Token` (uid を選べる万能鍵) と本文を送っていた。`common/loopback_owner.rs` の `require_listener_owner` が、URL がループバックのときに `/proc/net/tcp`・`tcp6` の LISTEN 行を読み、その口の待ち受けの uid が全部期待の uid (`BACKEND_UID` = 0) でなければ断る (待ち受けが無い・読めないときも断る)。`BackendClient` は断ったら何も送らず、media_jobs は借り出しを Unreachable にして再試行する。AI サービス向けの `BackendClient` は対象外 | `common/loopback_owner.rs` (新規)、`workers/rag_index_worker/backend.rs`、`workers/rag_index_worker/mod.rs`、`workers/media_jobs.rs` |

### 方針の表と違うところ

- **SE-14: nft の許可の uid に rag-ai を入れた**。決めることの推奨は「サービスの uid から 3000 を落とす」だったが、rag-ai は設計上、AI トークンで worker-config のためにバックエンドの 3000 へ繋がる。nft では止められないので、rag-ai への守りはバックエンド側の鍵の判定が担う (rag-ai が無認証のバックエンドで管理者になる経路は鍵で塞いだ)。
- **SE-14: AI ワーカーの `fetch_remote_config` が採るキーを 5 つに絞る部分は行わなかった**。推奨に含まれていたが、応答を信じる側の件なので SE-15 (段 6) に任せた。
- **SE-80: 確認の下限は uid 0 に固定した**。設定項目は足していない。バックエンドは `rag-backend.service` に `User=` が無く root で動く。
- **SE-12: 名前に `@` を含む正当な利用者 (メールアドレス形の username) は、ログインできなくなる**。方針の指定どおりで、推奨から外れてはいない。SE-13 の WebDAV でも同じである。
- **SE-30: 旗の見直しだけでなく、回数で結ぶ `NoAuthBinding` にした**。NEEDS-VALIDATION.md の修正の注意 (有効→無効の戻りと、管理者のままの uid) に従ったもの。

### 確認役の指摘

段の実装のあとに確認役が指摘した 14 件のうち、13 件は実在で 7c3bbee1 にまとめて直し、1 件は退けた。
退けたのは、SE-12 の `directory_uid_for_name` の doc コメントが WebDAV・SMB 同期も通すと書くが 34687d51 の時点では OIDC だけだった、という指摘である。
今は SE-13 のコミットが済み、`authenticate_with_ldap` と `account_name_of_uid` がどちらもこの関数を通すので、コメントは正しい。
直した 13 件は次のとおり。

- SE-13: 試験が `AUTHENTIK_LDAP_UID_START` を書く窓が、別の試験の結果を変えうる。env を書く部分を外し、実 NSS での確かめを root の件に置き換えた。
- SE-13: smbpasswd の前の名前の検査は `is_err()` だけでは、`login_name_is_plain` の検査を捉えられない。専用の文言 (`NOT_A_PLAIN_NAME`) を与え、文言まで確かめる。
- SE-13: 結線の試験が ubuntu の無いホストでは何も確かめずに通る。どのホストにもある root (uid 0) を使う。
- SE-28: ソース検査が、テスト自身の文字列で自明に真になる。写しを `mirror_verified_login` に出し、実行して確かめる試験を足した。本文を見るソース検査は最初の `#[cfg(test)]` までに切った。
- SE-28: 照合の最中の強制ログアウトが、キャッシュには入らないが passdb には写る。世代を見て `(uid, false)` を返し、写しを呼ばない。
- SE-28: 世代がプロセス全体で 1 つで、並列の試験が間欠的に落ちる。利用者ごとにした。
- SE-7: 掃除が 30 秒キャッシュの `is_answering` で行を消す。キャッシュなしの `answers_now` にした。
- SE-7: docs/sharing.md と `Passdb` のコメントの「ディレクトリの利用者の行だけ」が、実際の消す範囲と食い違う。書き直した。
- SE-7: 調査の文書の low の行に、直った件の説明 (Samba の passdb) が残っていた。削った。
- SE-30: 無認証で始めたチャットのターンが、認証が有効になった後も走り続ける。`TurnBinding::NoAuth` を足した。
- SE-30: 無認証で開いた共同編集の WebSocket が認証の有効化で閉じることの回帰試験が無い。足した。
- SE-30: `tasks/events` の試験が、結び付けでなく `take_while` で終わる。運用者の uid に管理者の付与を与え、結び付けだけが終わらせる形にした。
- SE-14: `FS_PROXY_SECRET` の説明と architecture.md が、無認証の管理者の付与がこの鍵に掛かることを書いていない。合わせた (docs/settings-reference.toml も `./async-setup.sh settings --toml` と一致)。

### テスト

- SE-12: `common/directory_accounts.rs` に、sssd の既定の分解を模した NSS で、`victim@authentik`・別名・大文字小文字違い・末尾空白・`@`・バックスラッシュ・制御文字が断られ `victim` は通る試験。`async-setup.sh` に `re_expression` があることを見る試験。名前の検査と pw_name の照合を外した版では `Ok(10005)` が出て失敗することを見てから戻した。
- SE-13: bind した項目の uidNumber (20000) と NSS の uid (1000) が違うとき、直す前のロジックは `Ok(1000)` を返して失敗する試験 (`a_bind_logs_in_only_as_the_entry_that_was_bound`) を先に書いた。NSS を差し替えた試験 (別名・uid の食い違い・NotFound・trim 後の名前・`@` を含む名前で NSS も directory も呼ばれない) と、`smb` の `account_name_of_uid` の試験。
- SE-28: `a_forced_logout_drops_the_cached_webdav_logins_of_the_user` は、`end_sessions_of` の呼びを外すと `Ok((987021, false))` が返って失敗した。キャッシュの成功が `verified=false` になること、TTL 0 は常に true、強制ログアウトに追い越された成功がキャッシュにも passdb にも入らないこと、`mirror_verified_login` が `(uid, true)` のときだけ写すこと。
- SE-7: 実物の `pdbedit`・`tdbdump`・`tdbrestore` で uid 列が 4294967295 の行を作る回帰試験 2 本 (掃除、強制ログアウト。どちらも黙っているディレクトリでは残す)。直す前は「purge が 0 件、期待は 1 件」で失敗した。ほかに、純関数の試験と、今の答えで読むこと (`unresolved_entries_are_removed_only_on_a_fresh_answer_from_the_directory`)。
- SE-30: 無認証で開いた logs/events と tasks/events が認証の有効化で終わること、有効→無効でも終わること、`NoAuthBinding` の単体、ログとキューの tick ごとの再判定、無認証で始めたチャットのターンが止まること、無認証で開いた共同編集の WebSocket が閉じること。結び付けを外した版で 4 本が失敗することを見た。無認証の旗は、テストではスレッドごとの値にした (`cfg(test)` の `thread_local`)。並列の試験が互いの旗を倒す不安定さがあったため。
- SE-14: `no_auth_grants_the_administrator_only_through_the_proxy` (鍵ありは 200 で管理者、鍵なし・誤った鍵・空の鍵・Host が localhost や 28080・転送ヘッダだけの POST は 403)。直す前は 200 で失敗した。`only_the_configured_key_is_through_the_proxy`、`the_backends_and_the_apps_ports_turn_away_other_uids_where_no_auth_can_be`。
- SE-80: `loopback_owner` の 4 件 (行の読み・アドレスの族・実物の表)、`the_full_token_goes_only_to_a_listener_of_the_backends_uid`、`a_slot_is_not_asked_of_a_listener_that_is_not_the_backend`、`the_full_token_is_sent_only_after_the_listener_is_checked`。コンテナは root で動くので、root 以外の相手の試験は作れない。実物の `/proc/net/tcp` の読みと、自分の uid + 1 を要求して断られることで確かめた。
- 段の終わりに CI と同じ検査を通した (HEAD 7c3bbee1)。`cargo test --lib --locked` (1262 件通過・失敗 0・無視 2)・`cargo check --bins --locked`・`cargo clippy --all-targets --no-deps --locked -- -D warnings` (警告なし)、`bash -n async-setup.sh`・`check-proxy-routes.sh`・`check-settings-registry.sh` (許可リストの `LLAMA_API_KEY` の注意が 1 件。この段の前からある)・`check-doc-links.py` (232 files、壊れたリンク 0)、設定の雛形 (`./async-setup.sh settings --toml`) が `docs/settings-reference.toml` と一致すること。この段はフロントとモバイルを触っていないので、フロントの検査 (lint・vitest・`tsc -b`) は流していない。

### 気づいた別の問題

- **dev の Caddyfile は古く (9 月 21 日のまま)、`X-Rag-Proxy` の `header_up` が無い**。dev の `backend.env` に `FS_PROXY_SECRET` があるかも未確認である。SE-14 の直しで無認証の構成は鍵なしでは 403 になるので、次のセットアップが Caddyfile を書き直すまで、dev の無認証の画面は Caddy 経由でも 403 になりうる。
- **無認証の dev では、バックエンドの 3000 へ root 以外が直に繋ぐ経路が使えなくなる**。scripts の測定、dev-live-measurement の手順、Vite の `server.proxy` でブラウザが Vite の口から直に API を使う経路である。Caddy の口 (`APP_SERVICE_PORT`) を通す必要がある。docs/setup.md に書いた。
- **rag-ai が AI トークンで取れる worker-config の応答と、`fetch_remote_config` が応答の全キーを採る件は SE-15 (段 6) のまま**。AI ワーカーが AI トークンを rag-ai の 3000 向けに送る側にも、`loopback_owner` 相当の確認が無い。
- **SMB の有効化 (`enable`) も WebDAV のキャッシュを通る**。強制ログアウトでキャッシュは消えるが、IdP でパスワードを変えただけで強制ログアウトをしないときは、最長 TTL (60 秒) の間、古いパスワードで有効化と passdb への書き込みが通る。`webdav_login_verified` の true を要求する手もある。
- **強制ログアウトの `forget_user` は `spawn_blocking` で非同期** (呼び手は待たない)。完了を確かめる手段は無い。確認を通った直後に強制ログアウトが入り、写しの smbpasswd がその後に走る極めて狭い窓は残る (コメントに書いた)。
- **`pdbedit -x -u <NSS に無い名前>` の終了コード**。ローカルとコンテナの Samba 4.23.6 では終了コード 0 で行も消えたが、本番の 4.19.5 は未確認。非 0 を返す版なら `Passdb::remove` は WARN を出す。
- **WebDAV のサインインで passdb に行を書く経路 (`sync_after_webdav_auth`) は、名前が NSS で引けない行を残しうる**。去った利用者の行を消すのは掃除と強制ログアウトだけで、掃除は 5 分ごと。`forget_uid` は、uid 列から誰の行か区別できないので、去った別の利用者の行も一緒に消す (次のサインインで入れ直される)。
- **OIDC のコメントは `preferred_username` を不変で一意と仮定し、`sub` への永続的な対応づけを残している**。`sub_mode=user_username` なので `sub` も名前と同じで、SE-12 の直しは名前の形の検査にとどまる。
- **`tdbdump` に `--help` を渡すと、ファイル名として開いて `apps/backend-rs/--help` (root 所有) を作る**。試験は PATH を探す形に直し、できた 1 ファイルは消した。
- **loopback_owner の実ソケットの試験は、並列で閉じた直後のポートが別の試験の待ち受けに再利用され、「待ち受けが無い」の確認が不安定だった**。その確認は外し、純粋な関数の試験で確かめている。
- **`rag-ai` と、無認証で開いた WebSocket のうち共同編集以外のもの**は、段 1 の範囲では確かめていない。

### 次のセットアップで確かめること

dev の `rag-backend` は再起動・デプロイしていない。`async-setup.sh` の変更 (SE-12 の `re_expression`、SE-14 の nft の規則) は流していない。

- **SE-12**: `/etc/sssd/sssd.conf` のドメイン節に `re_expression = ^(?P<name>.+)$` が入り、sssd が起動し直して再起動後も起動すること (`systemctl status sssd`)。sssd 2.12 が domain グループの無い `re_expression` を受け付けること (ログにパースエラーが無いこと)。root で既存の利用者名 N について `getent passwd N` が引け、`getent passwd N@authentik` は何も返さないこと。OIDC ログインが通常の利用者名で従来どおり通り、username が `name@authentik` の形の利用者は 403 (not a plain account name) になること。`getent group` で管理者グループ (RAG-Admin) の member が同じ名前で引けること (`admin_groups` の判定が変わらないこと)。
- **SE-13**: directory 利用者の WebDAV の Basic ログインと SMB (smbpasswd) が通ること。dev の本物の Authentik の LDAP で、bind した cn の項目の `uidNumber` が `getent passwd <名前>` の uid と一致すること (一致しないと WebDAV のログインが断られる)。
- **SE-28**: 認証有効かつ SMB 有効の環境で、パスワード A で PROPFIND → IdP で B に変更 → 強制ログアウト → 60 秒以内に A で PROPFIND を送り、401 になり `pdbedit -L -w` に行が戻らないこと (NEEDS-VALIDATION.md の N17 の (a)〜(d))。
- **SE-7**: `FS_SMB_ENABLED=true` の実機で、IdP から利用者を削除または無効化して sssd が名前を引けなくなった後、5 分以内の掃除で `pdbedit -L -w` の uid 列が 4294967295 の行が消え、journal に `its name is not in the directory any more` が出ること。管理者が別の利用者を強制ログアウトしたときにも、去った利用者の行が消えること。sssd を止めている間は、passdb の行が 1 本も消えないこと。本番の Samba 4.19.5 で `pdbedit -x -u <NSS に無い名前>` が終了コード 0 で行を消すか。
- **SE-30**: 無認証の dev で、LogViewer かダッシュボードのキュー表示を開いたタブを残し、別のタブの設定画面で認証を有効にして保存する。開いていたタブの SSE が数秒以内に切れ (EventSource が再接続して 401)、確認後は認証の設定を戻すこと。
- **SE-14**: `rag-loopback-guard.service` が active で、`nft list table inet rag_loopback_guard` の output に、`RAG_NO_AUTH_ALLOWED=true` の構成だけ `tcp dport 3000 ... meta skuid != { 0, caddy, rag-index, rag-ai } reject` と `tcp dport 28080 ... meta skuid != 0 reject` が入ること。`RAG_NO_AUTH_ALLOWED=false` の構成と `RAG_NODE_ROLE=ai` では入らないこと。`/etc/caddy/Caddyfile` (0640 root:caddy) の、バックエンドへ中継する全 handle に `header_up X-Rag-Proxy` が入り、`/etc/rag-system/backend.env` に `FS_PROXY_SECRET` があること。無認証の dev で、Caddy の口 (28080) 経由の画面と API (`GET /api/fs/user/info` が `is_admin` true) が通り、同じ要求を root で 127.0.0.1:3000 へ鍵なしで送ると 403 になり、nobody など root 以外の uid から 3000 と 28080 へ繋ぐと接続が拒否されること。Office (Collabora の WOPI の戻りは Docker のブリッジ経由) とホストからの LXD proxy の経路が今までどおり動くこと。rag-mcp・rag-frontend-dev・rag-dev-build・ollama の uid が、無認証の構成で 3000 と 28080 に繋げないこと。
- **SE-80**: `rag-index-worker` (`ProtectProc=invisible`) が `/proc/net/tcp` を読めて、バックエンドが動いている間は索引・media-job の借り出しが今までどおり進むこと (`journalctl -u rag-index-worker` に `not sending to` が出ないこと)。バックエンドを止めている間は `not sending ... nothing listens` を出して待ち、起き直したら再開すること。

## 段 2: ファイルの権限と名前の束縛 (2026-10-12)

SE-19・SE-21・SE-20・SE-54・SE-79・SE-4・SE-17・SE-18・SE-22・SE-75・SE-77 の 11 件を直した。
区分は、SE-4 が low、残りの 10 件が要確認である。確定 (medium) の件はこの段に無い。
段 1 と同じく、要確認の件は欠陥が今のコードで出ることを見てから直した方針だが、再開をはさんだので記録の濃さは件ごとに違う。
コミットメッセージに「直す前のコードで見た」と書いた件 (SE-20・SE-54・SE-79・SE-4・SE-17・SE-18・SE-22・SE-75・SE-77) はそのとおりである。
SE-19・SE-21 は直す前の失敗の確認をメッセージに書いておらず、SE-21 は SE-19 の部品が欠陥を閉じているのを確かめて、再生する試験を足した形になる。

件は 3 つの束に分かれる。
名前と ino の束縛 (SE-19・SE-21・SE-20・SE-54・SE-79) は、認可した時点と作用の時点が別のトランザクションで、間に別の要求が名前を付け替えられる件と、木の深さを利用者が選べる件である。
共通部品 2 として `unlink_child_if`・`remove_empty_directory`・`rename_entry_if` を `MetadataStore` に足し、FUSE と Web・WebDAV・AI チャットの削除・移動の全部をこれに通した。
名前だけで外す・動かす関数を api・vfs・ai_chat から呼ぶのは、ソースを読む試験で禁じている。
共通部品 3 として、木を辿る関数の反復化と、移動・改名・コピーへのパス長の上限を入れた。
権限の判定の取りこぼし (SE-4・SE-17・SE-18・SE-77) は、見えない物の大きさ・`'*'` の効き方・最後の書き手・状態コードの差から、見えない物の存在や中身が漏れる件である。
名前の表現の件 (SE-22・SE-75) は、fs の uuid が衝突する件と、WebDAV の一覧の XML が壊れる件である。

決めること 3 (SE-22) は推奨の案のとおり、`fs<バックエンドの番号>-<ino>` の形にした。代案 (uuid は変えず、複数が答えたら断る) は取っていない。移行の手順は書いていない。

| SE | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SE-19 | 83934d8b、d9e67666 | 認可 (lookup・authorize_unlink・nlink の読み取り) と作用 (`unlink_child`・`rename_entry`・`remove_inode`) が別のトランザクションで、名前だけで外していた。間に別の要求が名前を別の ino に付け替えると、認可していない子の名前を外し、移動し、事前に読んだ nlink で別名の残る inode を番号ごと消した。共通部品 2 を SQLite・オブジェクトストレージ・ルーティングの各ストアに足し、FUSE の unlink・rmdir・rename と Web・WebDAV・AI チャットの削除・移動を、認可した ino を渡して呼ぶ形にした。名前が別の ino を指していれば何も変えずに断る (`NameChanged`)。最後の名前かどうかとフォルダが空かどうかは、名前を外すのと同じ書き込みで数え直す。FUSE の rename が既存の名前を置き換えるときは、置き換えと移動を 1 つのトランザクションにする。WebDAV の上書きの退避と戻し、コピーが失敗したときの後始末、アップロードの置き換えの確定も認可した ino に結ぶ。fs バックエンドの空のフォルダの削除は `AT_REMOVEDIR`。d9e67666 は確認役の指摘 (下) の 3 件を直した | `common/metadata.rs`、`stores/metadata_store_sqlite.rs`、`storage/routing_metadata_store.rs`、`storage/object_storage_backend.rs`、`storage/local_fs_backend.rs`、`vfs/def.rs`、`vfs/dir.rs`、`vfs/file.rs`、`vfs/link.rs`、`api/files.rs`、`api/webdav.rs`、`api/upload.rs`、`ai_chat/operations.rs`、`common/source_scan.rs`、`docs/AI_Chat.md` |
| SE-21 | 83934d8b、d87bc462、d9e67666 | 空の確認と行の削除が別のトランザクションで、確認の後に入ったエントリを外部キーの連鎖で名前ごと失わせる件。欠陥は SE-19 の `remove_empty_directory` (名前の ino・空の確認・名前と行の削除が 1 つのトランザクション) で閉じている。d87bc462 は、調査の手順どおりに再生する試験を足した (確認の後に入ったフォルダとファイルは `NotEmpty` で断られて名前を保つ。行が消えた後の移動は外部キーで拒まれ、名前のない inode は残らない)。d9e67666 は、fs バックエンドで空のフォルダの削除のあとに `remove_inode_data` が、同じパスに作り直されたフォルダを `remove_dir_all` で消す窓を塞いだ (下) | `stores/metadata_store_sqlite.rs`、`storage/local_fs_backend.rs`、`storage/routing_metadata_store.rs`、`vfs/dir.rs`、`api/files.rs` |
| SE-20 | cc9f0a55 | `delete_name` (Web・WebDAV・AI チャットの丸ごと削除) は、認可の後に配下へ入ったエントリを権限確認なしに消した。認可は配下を 1 度しか読まず、フォルダの移動は中身を確かめないので、認可の後に他人の見えないファイルを入れたフォルダを配下へ移すと、FUSE の `rm -rf` が断る削除が通った。`delete_name` に uid を渡し、走査で各エントリに着いた時点で `check_visible` と `may_take_name_out` (`authorize_entry_below`、`authorize_unlink` の配下の走査と共通) を確かめる。見えない・親に Write が無い・sticky で消せないエントリに当たったらそこで止め、そのエントリと祖先を残して 403 (`DELETE_REFUSED`) を返す。上書きアップロード・WebDAV の上書きとコピーの後始末・フォルダ作成の上書きも uid を渡す | `api/files.rs`、`api/util.rs`、`api/upload.rs`、`api/webdav.rs` |
| SE-54 | 8c29b31c | フォルダの木を 1 段 1 フレームの再帰で辿る 5 つの関数 (disk-usage・写真の起動時の走査・`delete_name`・batch-copy・WebDAV COPY) を、作業リストの反復にした (ZIP の `walk_directory` も同じ形)。パス長の上限 (SD-12) はフォルダの作成 4 か所だけが測り、移動とコピーは測らなかったので、利用者が深さを選べる木で 2 MiB のスタックがあふれ、FUSE・SMB を含むプロセスごと落ち、起動時の写真の走査が同じ木を辿り直して再起動でも戻らなかった。移動・改名は `rename_in` が部分木の最長のフォルダのパスを書き換えの前に測り、`RenameOutcome::PathTooLong` で断る (FUSE は `ENAMETOOLONG`、Web・WebDAV は 400、AI チャットは移動できない旨)。コピーは先頭で部分木 (見えるフォルダだけ) を測り、作る各フォルダも `ensure_new_folder_fits` を通す。SE-20 の権限確認は走査の各エントリに同じ順で残した | `api/files.rs`、`api/webdav.rs`、`api/system.rs`、`api/photos/assets.rs`、`api/util.rs`、`api/test_support.rs`、`ai_chat/operations.rs`、`common/metadata.rs`、`common/names.rs`、`stores/metadata_store_sqlite.rs`、`vfs/file.rs` |
| SE-79 | 798d76ce | AI チャットの `create_directory` が、Web の mkdir・MKCOL・アップロードのフォルダ作成が掛けるパス長の上限 (4096 バイト) を通らず、255 バイトの名前を 20 段つないだ絶対パスを承認 1 回で作れた。`plan_create_directory` が足りない段を上から `ensure_new_folder_fits` (最初の段) と `ensure_path_fits` (続く段) で測り、上限を超えるなら確認のカードを作る前に `Path too long` で断る。`execute_create_directory` は承認時に plan を立て直すので同じ検査を通り、段ごとの作成の直前にも親から測り直す | `ai_chat/operations.rs` |
| SE-4 | fa8ecf69 | フォルダの大きさ (オブジェクトストレージの再帰の合計) が、呼び手に見えない子孫ファイルの合計を含んで返り、ACL の Read でフォルダを共有された利用者が size の差し引きから、見えないファイルの総量と増減を知れた。合計を呼び手ごとにした。管理者には全ファイルの合計を、それ以外には `check_visible` がファイルに与える条件 (所有者・ACL の Read が uid か `'*'`・物理ストレージの迂回) を満たすファイルだけを足す `get_recursive_sizes_visible_to` を、SQLite・オブジェクト・ルーティングの各ストアに足した。キャッシュの鍵は (呼び手, ino)、一覧の先読みも同じ uid で温める。共有 (公開ページ・アルバム) は作成者の uid で数える | `api/files.rs`、`api/shares.rs`、`common/metadata.rs`、`storage/object_storage_backend.rs`、`storage/routing_metadata_store.rs`、`stores/metadata_store_sqlite.rs` |
| SE-17 | 15a24437 | 共有への匿名アップロード (書き手 `NOBODY_UID`) のページの相対参照が、共有の外にある `'*'` の読めるファイルへ解けた (`../../team/roster.csv` が 200)。`check_visible` が `NOBODY_UID` には ACL の `'*'` を効かせず、子孫経由の可視も名前の行だけを見る `is_visible_via_descendants_named` にした。FUSE の `wildcard_applies` と同じ規則で、`util.rs` の「u32::MAX はどの ACL 主体にも当たらない」という前提が `'*'` についても成り立つ | `api/util.rs`、`api/files.rs` |
| SE-18 | c6080b44、d9e67666 | FUSE・SMB の書き込みモードの open が、書かなくても「内容の最後の書き手」を置き換え、相対参照の作者制限 (SR-12) が外れた (B が相対参照を書いた HTML を A が touch や `O_RDWR` の open で開くだけで、A の非公開ファイルまで B の参照が解けた)。書き手の記録を open から外し、内容が変わるとき (write・fallocate・`O_TRUNC` の open) に記録する。write ごとに記録するので、先に開いたハンドルで後から書いた内容も書いた人の名前で残る。open・write・fallocate は reply を作れない試験のため `*_inner` に分けた。d9e67666 は `note_content_writer` の doc を直した | `vfs/file.rs`、`vfs/def.rs`、`common/metadata.rs`、`stores/metadata_store_sqlite.rs` |
| SE-22 | 5a8a842e、d9e67666 | fs バックエンドの合成 uuid は絶対パスの 48 ビットのハッシュで、バックエンドの番号を含まず、`get_inode_by_uuid` が設定の順の最初の一致を返したので、別のバックエンドが同じ ino を持つと、q のファイルの uuid が p のファイルに解けた。uuid を `fs<バックエンドの番号>-<ino>` の形にし、`RoutingMetadataStore::get_inode_by_uuid` はその 1 つのバックエンドだけに問い合わせる。`LocalFSBackend` は自分の形の uuid しか受けず、10 進の ino の受け付けをやめた。`CollabSession` に本文を読んだ global ino を持たせ、接続・接続中の再判定・保存・ディスクからの同期のたびに、uuid を引き直した inode と照合する。d9e67666 はコメントを正した (下) | `api/editor_collab.rs`、`api/test_support.rs`、`storage/local_fs_backend.rs`、`storage/routing_metadata_store.rs` |
| SE-75 | 8bd02485 | WebDAV の PROPFIND の応答に、XML の Char の外の文字や予約の処理命令 `xml` がそのまま入り、そのフォルダの一覧が適合する XML パーサで読めなくなった (親フォルダに Write のある利用者が U+FFFE の名前を作る・項目に Write のある利用者が PROPPATCH で `<?XML x?>` を置く・FUSE で制御文字の値や名前空間を setxattr する、のどれでも全員に非整形式)。`xml_escape` が Char の外の文字を U+FFFD に置き換え、`is_well_formed_fragment` と PROPPATCH の要求が target を大小文字を問わず `xml` とする処理命令を断る (保存済みの値は文字列として出す)。`parse_dead_prop_xattr_key` は名前空間に Char の外の文字を含む dead prop を一覧に出さず、FUSE の setxattr も断る。`validate_component_name` は U+FFFE・U+FFFF も断る (`is_forbidden_name_char` を 1 か所にし、Google Drive の表示名の書き換えも同じ表を使う) | `api/webdav.rs`、`common/names.rs`、`storage/google_drive_backend.rs` |
| SE-77 | 3a7da02c | 共有の作成・一覧 (`/files/:ino/shares`) が、見えない inode に 403、無い inode に 404 を返し、連番の inode 番号のどれが存在するかを、副作用の無い GET の `list_shares` だけで知れた (SR-54 が `write_denial` にまとめたとき、この経路は取り残された)。`create_share` は `util::write_denial` の状態コードを返し、`list_shares` は `check_visible` が偽なら 404、見えて読めないときだけ 403 にする。トークンから引く `handle` の `can_write` は番号を探る入口ではないので触っていない | `api/shares.rs` |

### 方針の表と違うところ

- **SE-19: fs バックエンドの rename over は、既定の実装では通らなかった** (d9e67666)。確認役の指摘で分かった。方針は共通部品 2 の `rename_entry_if` を 3 つのストアに足すだけだったが、既定の実装は `unlink_child` (fs では何も消さない) のあとに `NOREPLACE` の rename をするので、エディタの一時ファイルから本体への保存 (rename over) が必ず `EEXIST` で失敗した。`LocalFSBackend` に専用の実装を足し、置き換え先を `renameat2` 1 回で置き換える。
- **SE-19: FUSE の `link` は `link_existing_child` を通す** (d9e67666)。方針にない部品である。最後の名前を外すコミットから `remove_inode` までの間に足された名前が `ON DELETE CASCADE` で消えるので、`remove_inode` を条件付きにせず、名前を足す側で閉じた (名前の数の確認と追加を 1 つの書き込みで行い、名前が 0 なら `ENOENT`)。
- **SE-22: 衝突の照合を増やしていない**。48 ビットのハッシュの衝突が同じバックエンドの中で起きても、`BackendAccess::stamp` が 1 つのバックエンドの全エントリに同じ owner と ACL を付けるので、権限を越えない。`CollabSession.ino` の照合はバックエンドをまたぐ混同を防ぐもので、バックエンド内の衝突は検出しない。コメントにそう書いた。

### 確認役の指摘

段の実装のあとに確認役が指摘した 8 件のうち、7 件は実在で d9e67666 にまとめて直し、1 件は指摘の前提を退けてコメントだけ直した。
直した 7 件は次のとおり。

- SE-19: fs バックエンドの rename over が必ず `EEXIST` で失敗する (上)。
- SE-19: 最後の名前を外してから `remove_inode` までに足された名前が、連鎖で消える (上)。
- SE-19: Web の改名・一括移動、WebDAV の MOVE、アップロードの置き換え、AI チャットの移動に `NameChanged` の回帰試験が無い。WebDAV の `move_inode_to_destination` (名前を付け替えた後に呼ぶと 409、別の inode は動かない) と、アップロードの `commit_upload_target` (ステージ名が別のファイルに替わると 409、そのファイルは改名されない) に足した。残りの 3 つは、認可と実行の間に差し込む手段が無く、決定的な試験にならないので足していない。
- SE-21: fs でフォルダを消したあとの `remove_inode_data` が、同じパスに作り直されたフォルダを `remove_dir_all` で消す。`removes_directory_with_its_name` を足し、フォルダが名前ごと消えるバックエンドでは `rmdir` と `remove_entry` が `remove_inode_data` を呼ばない。窓そのものの競合は決定的に再現できないので、フラグの値と実際にフォルダが消えることを試験にした。
- SE-18: `note_content_writer` の doc コメントが「open ごと」のまま。
- SE-22: `CollabSession.ino` と試験のコメントが、バックエンド内の衝突も防ぐかのように書かれている。照合は増やさず、コメントを正した (上)。
- SE-22: research の要約に、直した SE-22 の文が現在形で残っている。外した。

退けたのは、SE-22 の照合がバックエンド内のハッシュ衝突を検出しないことを権限の越境とみなした部分である。検出しないのは指摘のとおりだが、越境という前提が成り立たない (上の「方針の表と違うところ」)。

### テスト

- 段の終わりの検査: コンテナ (rag-system-dev) で `cargo check --bins --locked` と `cargo clippy --all-targets --no-deps --locked -- -D warnings` が通った。`bash -n async-setup.sh`・`check-settings-registry.sh`・`check-proxy-routes.sh`・`check-doc-links.py` (233 ファイル、壊れたリンク 0) も通った。この段はフロントを触っていないので、lint・`tsc -b` は流していない。
- 全件のテスト (`cargo test --lib`・vitest) は、GitHub の CI が使えなくなり所有者が省いてよいと言ったので、段の終わりには流していない。d9e67666 の時点で実装役が `cargo test --lib` を流し、1323 件が通ったと記録している。その後 HEAD までに Rust のコードを変える commit は無い。
- SE-77 は、`create_share`・`list_shares` の 2 か所だけを元に戻した状態で `an_inode_the_caller_cannot_see_answers_as_one_that_is_not_there` が失敗する (見えない inode の一覧が 404 のはずが 403) のを確かめ、直した後に通る。

### 気づいた別の問題

- **SE-19 の rename over (d9e67666) は、直す前のコードで失敗することを確かめていない**。再ビルドを省き、回帰試験を修正前のコードで落とす確認 (赤の確認) を行っていない。
- **FUSE の `link` の経路そのものの試験は無い**。reply を作れないので、`link_existing_child` のストアの試験だけがある。
- **Web の `rename_file`・`batch_move_files`・AI チャットの `execute_move_file` の `NameChanged` は、回帰試験が無い**。認可と実行の間に差し込む手段 (フック) が無く、決定的な試験にならなかった。
- **SE-21 の `remove_inode_data` の窓は、競合の試験が無い**。決定的に再現できないので、フラグの値と結果だけを見ている。
- **SE-19・SE-54 の断りは、Web・WebDAV で 409 (`NameChanged`)・400 (パス長) を返す**。SPA がこの状態コードの文言を出せるかは、画面で確かめていない。
- **段の途中で、ホストのディスクの空きが 1.2 GB まで減った** (`/` が 100%、SE-77 の実装役の報告)。コンテナの cargo の target と `/root` のログが大きい。段の終わりの時点では 23 GB 空いていて 98% である。次の段のビルドで足りなくなるおそれがある。

### 次のセットアップで確かめること

dev の rag-backend は再起動もデプロイもしていない。以下は、次に dev のバックエンドを入れ替えたあとに確かめる。

- **SE-19・SE-21**: FUSE (`/mnt/rag`) で、エディタ (vim・nano・Collabora の保存) が一時ファイルから本体へ rename over で保存できること。フォルダを消して同じ名前で作り直しても、新しいフォルダの中身が残ること。`rm -rf` と `mv` が今までどおり通ること。
- **SE-20**: 別の利用者の見えないファイルを入れたフォルダを、Web から丸ごと削除すると 403 になり、そのファイルとフォルダが残ること。自分のファイルだけのフォルダは今までどおり消えること。
- **SE-54**: 深いフォルダ (数百段) の削除・disk-usage・コピーが通り、パス長を超える移動・改名・コピーが断られること。バックエンドが落ちないこと。
- **SE-22**: dev に旧形式の fs の uuid (10 進の ino) を持つ共同編集のセッションやリンクがあれば、新しい形 (`fs<n>-<ino>`) でしか解けない。移行は計画しない方針なので、開き直しで足りるかを確かめる。fs バックエンドが 2 つ以上あれば、同じ ino のファイルを別々に開いて、それぞれの本文が出ること。
- **SE-75**: U+FFFE を含む名前のファイルを WebDAV (`PUT`) で作ろうとすると断られ、フォルダの PROPFIND が Windows の Explorer・macOS の Finder で開けること。
- **SE-77**: 他の利用者の私的なファイルの inode 番号と、存在しない番号に対して `GET /files/<ino>/shares` が同じ 404 になること。
