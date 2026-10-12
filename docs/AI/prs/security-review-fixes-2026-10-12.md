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
