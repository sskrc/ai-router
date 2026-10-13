# セキュリティの精査の修正 (2026-10-12〜)

[security-review-2026-10-12.md](../research/done/security-review-2026-10-12.md) の SE-n を直した記録。
方針と進捗は [security-review-fixes-2026-10-12.md](../plan/done/security-review-fixes-2026-10-12.md)。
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

## 段 3: 公開共有 (2026-10-12)

SE-2・SE-6・SE-36・SE-35・SE-68・SE-74 の 6 件を直した。
区分は、SE-2 が medium、SE-6 が low、残りの 4 件 (SE-36・SE-35・SE-68・SE-74) が要確認である。
要確認の件は、確かめのテストを先に書いて今のコードで欠陥が出ることを見てから直した。
SE-36 だけは、直した後の本体に置き換えているので、直す前の本体を一時的にテストモジュールへ置いて見た。
SE-2 は、直す前のコードに試験だけを足して、削除と改名が共有の外の名前に働くのを見た。
SE-6 は確定の件だが、新しい試験 6 本のうち 4 本が直す前に落ちるのを見てから直した。

件は 3 つの束に分かれる。
ハードリンクで 1 つの inode が複数の名前を持つとき、共有の中の名前と外の名前を取り違える件 (SE-2・SE-6・SE-36) は、共通部品 4 で閉じた。
`share_scope` の `resolve_named_entry` が、共有の根から歩いた (親, 名前) を `NamedEntry` として返す。
削除・改名 (SE-2) はこの (親, 名前) に対して行い、パスの表示 (SE-6) は `get_path_below` で根の下の名前から作り、相対参照 (SE-36) は根を下限にして歩く。
受け取ってから確かめるまでに変わる件 (SE-35) は、アップロードの本文を読み終えた後の見直しである。
数え方の件 (SE-68・SE-74) は、重い読みの門の鍵が経路の綴りで割れる件と、パスワード試行の予算が照合中の試行を数えない件である。

決めること (PLAN の「着手前に決めること」) は、この段では推奨の案のとおりにした。
細部の 2 点だけ、案の範囲の中で選んでいる。
SE-2 は、uuid の要求を「最初の名前が共有の中にあるときだけ通す」(今の `ensure_under_share_root`) のままにし、path の要求だけを (親, 名前) に束ねた。
SE-6 は、共有の中に名前が複数あるとき、根の下の名前の辞書順の最初の 1 本を選ぶ。

| SE | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SE-2 | 4ee9ab6e、90732ffc | 書き込みの公開共有からの削除・改名 (`DELETE /files`・`POST /files/rename`) が、inode を共有の中の名前で引いても、作用はその inode の最初の名前 (`parent_id`・`name`) に掛かった。ハードリンクで共有の外のフォルダの名前が先に来ると、共有の中の `a.txt` を指した DELETE が外の `b.txt` を消して `a.txt` が残り、改名は外の名前を変えた。`share_scope` に `resolve_named_entry` を足し、path は共有の根から歩いた (親, 名前) を持つ `NamedEntry` を返す。対象は `parent_id` と `name` をその親と名前に置き換えた写しにする。`files.rs` の `delete_file`・`rename_file` を `delete_named_inode`・`rename_named_inode` に分け、公開共有の経路はそれに写しを渡す (`authorize_unlink` と `delete_name` の ino 束縛はそのまま働く)。uuid の要求は最初の名前が共有の中のときだけ通す。根 (空の path・`/`・根の uuid) は 400 のまま。直す前のコードで、削除と改名の試験が落ちる (外の名前が消える・変わる) のを見た。直した後は、外のフォルダの番号が小さい・大きい両方で、共有の中の名前だけに働く。90732ffc は確認役の指摘で、試験のコメントの定数 (`CLONE`=50 と外のフォルダの番号 10・100) の食い違いを直した | api/shares.rs、api/files.rs |
| SE-6 | b0e4dfe9、90732ffc | 公開共有でハードリンクされたファイルを開くと、AI レポートの `path` と選択 ZIP の項目名が `get_path` の 1 本 (辞書順の最初) から作られ、共有の根の接頭辞に合わなければ絶対パスのまま返った。共有の外のフォルダ (`a-archive`) が辞書順で先に来ると、`/a-archive/report.pdf` や `a-archive/other.txt` が出た。`MetadataStore` に `get_path_below(ino, dir_ino)` を足し (既定は `get_path` の接頭辞の除去。SQLite は `inode_paths` の根の下から最初の 1 本、ObjectStorageBackend は転送、RoutingMetadataStore は両方が同じバックエンドのときそこへ渡す)、`share_relative_path` が使い、根の下に名前が無ければ 404 にする。直す前のコードで、新しい試験 6 本のうち 4 本が落ちた。90732ffc は確認役の指摘で、AI レポートの `filename` を表示する `path` の最後の段にした (`report_projection` の共有向けの腕) | api/shares.rs、api/ai.rs、common/metadata.rs、stores/metadata_store_sqlite.rs、storage/object_storage_backend.rs、storage/routing_metadata_store.rs |
| SE-36 | 813a38be、90732ffc | 公開共有の相対参照 (uuid+path) の解決が、共有の根の外まで歩き、歩行中の 400・404 と、外へ出て戻る経路の 200 から、共有の外の名前の有無と種類が分かった (`../outside.txt/x` が 400、`../無い名前/x` が 404、`tex/../../shared/inside.txt` が 200)。作成者が管理者なら VFS 全体の名前の有無が匿名の訪問者に分かった。`resolve_shared_relative` を、起点のファイルのあるフォルダまでの根からの列を持って歩く作りにし、根の `..` は 404、名前は共有の `share_lookup` だけで引き (共有の外のフォルダは読まない)、無い名前・見えない名前・ファイルの中へ入る段はどれも 404 `File not found` にした。アルバム共有は合成の 1 フォルダから歩く。参照の形の検査 (空・絶対・長すぎの 400) は木に依らないので `files.rs` の `relative_steps` に切り出して共有した。結果の最初の名前が共有の中にある検査 (`ensure_under_share_root`) は、`resolve_named_entry` のために残した。直す前の本体で、`../outside.txt/x` が 400、根を越えて戻る参照が 200 になるのを見た。90732ffc は確認役の指摘で、アルバム共有の試験と、旧実装と結果が分かれる参照 2 本の試験を足し、古い doc を直した | api/shares.rs、api/files.rs |
| SE-35 | 819dfe4d | 書き込みの公開共有へのアップロード (`POST /public/shares/:token/upload`) が、本文の受信中に共有が削除・期限切れ・作成者の離脱・範囲の外への移動を受けても、本文の後に共有を確かめ直さず取り込んだ (上書きなら既存のファイルを置き換えた)。本文を読み終えた後、`load_writable_parent` の前に `ensure_share_writable_dir` を呼び直し、断られるか、得たフォルダが最初の親と違えば (409)、一時ファイルを消して断る。取り込みも上書きの置き換えもこの後なので、同じ判定に入る。直す前に、本文を途中で止めて挟む試験 6 本のうち 5 本 (共有の削除・期限切れ・上書き・範囲外への移動・フォルダの入れ替え) が 201 になって落ちた。妨げが無い対照だけ通った | api/shares.rs |
| SE-68 | 96c5785b | 重い読みの門 (`heavy_read`) の共有ごとの上限が、経路の生の段を鍵にし、百分率符号で書き分けた同じ共有のトークン (`%30` と `0`) が別の共有として数えられた。リンクを持つ閲覧者が送信元を分けて書き分けると、共有の上限 (3 枠、ZIP は 8 枠) を越えて門の枠を取れた。`heavy_read` に `ShareKey` (`Requester` の全部の複製が共有するセル) と `settle_share` を足し、`load_public_share_record` が共有を引いた直後に DB の `share.token` で鍵を置き直す。枠の札は数えた時点の鍵を持ち、後から鍵が変わっても数えた鍵で返す。共有を引かない経路 (WOPI など共有の層の外) では何もしない。`enter` を呼ぶ公開共有のハンドラが、全部先に共有を引くことを grep で確かめた。直す前のコードで、`%30` の綴りの要求の鍵が復号した値と違うまま残る試験が落ちた | common/heavy_read.rs、api/shares.rs |
| SE-74 | 631d3b6c、90732ffc | パスワード試行の予算 (公開共有・公開ページの SD-13、WebDAV の SR-9) が、記録済みの失敗だけで判定し、記録は Argon2 の枠待ち・LDAP の bind の後だったので、同時に届いた試行が予算を超えて全部照合された。`common/util.rs` に `reserve_password_attempt` と `PasswordReservation` を足し、予算の判定と全部の鍵への加算を 1 つのロックの中で行う。間違いなら数を残し、正しいときと照合しなかったときは戻す。照合が始まった後に落とされた試行は数を残し、順番待ちの間に落とされたものは戻す。`check_link_password` は送信元の予算とリンクの数を同時に予約し、`webdav_login_with` も送信元・名前・組の 3 鍵を予約する。旧 `password_rate_limited(_with)`・`note_failed_password` は呼び手が無くなったので外した。直す前のコードで、同時の誤った試行 24 件が全部照合される・WebDAV の同時の 24 件が全部ディレクトリに届く・照合中に落とした 10 件の数が 0 のままなのを見た。90732ffc は確認役の指摘 (下) | common/util.rs、api/util.rs、api/mod.rs |

### 方針の表と違うところ

方針の表と違う実装は無い。

- **SE-2: uuid の要求は、path の要求と違い (親, 名前) に束ねていない**。uuid は `ensure_under_share_root` (最初の名前が共有の中にあるとき) のまま通す。最初の名前が共有の外にあるハードリンクは、uuid では削除も改名もできず 404 になる。誤って断るだけで、共有の外の物には作用しない。直すなら、`get_path_below` で根の下の名前を選ぶ別の変更になる (下の「気づいた別の問題」)。
- **SE-36: アルバム共有の相対参照は、アルバムの一覧の中だけを歩く**。以前は写真の実フォルダの兄弟を名前で引けたが、今は引けない。共有の外の名前に届く経路を閉じる件なので、そうなる。

### 確認役の指摘

段の実装のあとに確認役が指摘した 6 件は、全部実在で 90732ffc に直した。退けた指摘は無い。

- SE-2: 試験の seed の doc と削除の試験のコメントが、定数 (`CLONE`=50、外のフォルダ 10・100) と合っていなかった。コメントを「外のフォルダの番号が `CLONE` より小さければ最初の名前は共有の外、大きければ中」に直した。試験の挙動は変えていない。
- SE-6: AI レポートの `filename` が、`path` が共有の中の名前を出すのに、共有の外の名前 (`draft-name.pdf`) を出した。`report_projection` の共有向けの腕で、`filename` を表示する `path` の最後の段にした。持ち主向けは従来どおり inode の名前である。`/metadata` の `name` と download の `Content-Disposition` も `inode.name` を使うが、これは別件で今回は含めない (下)。
- SE-36: アルバム共有の相対参照を通す試験が無かった。`a_reference_in_an_album_share_walks_from_the_album` を足した。アルバム内の別の写真と `./` は通り、実フォルダの兄弟・アルバムの根での `..`・外へ出て戻る経路・アルバムに無い写真を起点にした参照は 404 になる。
- SE-36: `resolve_relative_inode` と `resolve_named_entry` の doc が、共有がそれを使うと読める古い記述のままだった。共有は根を下限にする別の歩行 (`resolve_shared_relative`) を使うと書き直した。
- SE-36: `a_reference_from_a_hard_linked_file_stays_in_the_share` の期待が旧実装でも同じで、欠陥を捉えなかった。旧実装と結果が分かれる参照 2 本 (`../../../a-archive/other.txt/x` は旧は 400、新は 404。`../../../alice/shared/mine.txt` は旧は 200、新は 404) を足した。旧実装の挙動はコードを読んで確かめたもので、旧コードに戻しての実行はしていない。
- SE-74: 予約が照合中の試行を送信元の予算 (10) に数えるので、キャッシュが冷えているとき、正しいパスワードの同時の WebDAV ログインの 11 件目から 429 になった (631d3b6c が入れた退行)。同じ送信元の同じ資格情報の照合を 1 本にまとめた (`webdav_login_with` が資格情報の指紋と送信元で飛行中の照合を持ち、後から来たものはその答えを待つ。待った側は予約も数えもしない)。同じ推測は 1 回の推測なので、推測する側の得にならない。照合役が落ちたときは待った側に Unavailable を渡す (数えない)。待ちの上限は 30 秒。同時に冷えたキャッシュへ来る異なる資格情報の正しいログインが 10 本を超える場合 (NAT の背後の複数の利用者) は、まだ予算に数える。試験の送信元 `198.51.100.x` は `failed_logins_are_throttled` の鍵と重なって全件実行で落ちたので、`100.64.74.x` に移した。

### テスト

- 段の終わりの検査: コンテナ (rag-system-dev) で `cargo check --bins --locked` が通った。`cargo clippy --all-targets --no-deps --locked -- -D warnings` は警告 0 で通った (HEAD 90732ffc。cargo は 0.2 秒で Finished を返した。同じソースでの直前の clippy の結果が最新だったためで、検査し直してはいない)。`check-doc-links.py` は 233 ファイル、壊れたリンク 0 だった。
- この段はフロントと構築のスクリプト・設定を触っていないので、lint・`tsc -b`・`bash -n`・`check-settings-registry.sh`・`check-proxy-routes.sh` は流していない。
- 全件のテスト (`cargo test --lib`・vitest) は省略した (所有者の指示。GitHub の CI が使えなくなったので、全件は省いてよいと言われている)。各実装役は絞り込んだ試験を流している。SE-2 は `api::` の 395 件、SE-6 は 104 件、SE-36 は `shares::` の 66 件と `api::files::` の 75 件、SE-35 は `public_` の 37 件、SE-68 は 34 件、SE-74 は 25 件が通った。確認役の指摘の後は、同時の試験が全件実行で鍵の重なりから落ちたのを直したので、全件の実行はこの段でも流していない。
- SE-74 の実機 (認証を有効にした環境) での同時の verify と WebDAV の確かめは流せていない (下)。

### 気づいた別の問題

- **公開共有のダウンロード名・ZIP の項目名・`/metadata` の `name` が、path の枝でも `inode.name` (ハードリンクでは最初の名前) を使う**。最初の名前が共有の外にあると、その名前が訪問者に見える (`attachment_disposition(&inode.name)`、`collect_share_zip` の名前、download の `Content-Disposition`)。SE-6 の確認役の指摘で `filename` だけ直した。残りは `NamedEntry`・`walk_shared_path` の (親, 名前) か `get_path_below` で揃えられる。plan には起こしていない。
- **uuid の要求は、最初の名前が共有の中のときしか通らない**。`resolve_shared_inode_by_uuid` と `ensure_under_share_root` は、親の連鎖を inode の最初の名前 (`parent_id`) でたどる。最初の名前が共有の外にあるハードリンクは、共有の中にも名前があっても 404 になる。情報は漏れず、誤って断るだけ。SE-6 の `share_relative_path` は uuid の解決のとき、判定 (`ensure_under_share_root`) と表示 (`get_path_below`) で別々に名前を選ぶので、共有の中に名前が 2 本あると表示の名前が訪問者が辿った名前と違いうる (どちらも共有の中なので漏れは無い)。
- **GoogleDriveBackend・LocalFSBackend は `get_path_below` の既定 (`get_path` は 1 名) を使う**。複数の名前を持たない構造なので問題は無いが、ハードリンクを持たせるなら override が要る。
- **本文の受信に時間の上限が無い**。バックエンドの `axum::serve` にも Caddy の生成にも timeouts が無く、遅い送信で一時ファイルと 16 MiB の予約を長く掴める。SE-35 で欠陥自体は閉じたが、共有の削除では `share_upload_usage` の行が `ON DELETE CASCADE` で消えるので、削除後も持っている塊の中の本文は DB を呼ばずに一時ファイルへ書かれ続ける。段 10 (容量) で扱う余地がある。
- **経路の綴りの違いで鍵がずれる型は、共有の門のほかにもありうる**。TOKEN を生のパスから取る箇所 (`share_requester_scope` 以外) は見ていない。本番の Caddy が `%30` を復号して渡すかは配備の事実で、確かめていない (直しは綴りによらず効く)。
- **SE-74 の順番待ち (pace) は、リンクの数が 20 以上の試行だけを待たせる**。多数の送信元に分けた同時の群れは、リンクの 21 件目以降が 1 秒刻みの順番待ちに入るだけで、上限は 15 秒の待ちだけである。既存の設計のままで、変えていない。WebDAV の成功時、組の数は同時に走る同じ組の他の試行の予約も含むので、それらの分も送信元から戻って見える。同じ組の失敗しか戻らないので、悪用の余地は増えないと見た。
- **SE-74 の異なる資格情報の同時のログイン**は、上の確認役の指摘のとおり、冷えたキャッシュに 10 本を超えて来ると予算に数える。
- **段 2 の気づきと同じく、ホストの空きが少ない**。この段の終わりの時点で `/` は 99% (18 GB 空き) である。次の段のビルドの前に target の掃除が要るかもしれない。

### 次のセットアップで確かめること

dev の rag-backend は再起動もデプロイもしていない。`async-setup.sh`・設定・スキーマは触っていない。以下は、次に dev のバックエンドを入れ替えたあとに確かめる。

- **SE-2**: 書き込みの公開共有 (ダミーの共有) で、共有の外のフォルダにもハードリンクのあるファイルを、共有の中の名前で削除・改名し、共有の外の名前とファイルが残ること。
- **SE-6・SE-36**: 同じハードリンクのファイルを共有の中から開いたとき、AI レポートの `path` が共有の根からの相対で出ること。共有の外を指す相対参照 (`../` で根を越える・無い名前・外のファイルの中へ入る) が、どれも同じ 404 になること。アルバム共有の写真から、アルバムの中の別の写真への相対参照が引けること。
- **SE-35**: 書き込みの共有へ大きなファイルを送っている最中に共有を削除すると、201 でなく断られ、一時ファイルが残らないこと。
- **SE-68**: 同じ共有のトークンを `%30` などで書き分けた要求が、共有ごとの上限 (3 枠) を共有すること。
- **SE-74**: 認証を有効にした検証環境で、ダミーのパスワード付き共有を作り、1 つの送信元から誤ったパスワードの verify を 30 件同時に送って、401 が 10 件以下・残りが 429 になること。WebDAV はダミーの試験用アカウントで同様に同時の Basic ログインを送り、Authentik のイベントログの失敗 bind 数が 10 以下であること。正しいパスワードの同時のログインが、キャッシュが冷えていても 429 にならないこと。

## 段 4: 写真 (2026-10-13)

SE-1・SE-5・SE-24・SE-37・SE-57・SE-69・SE-55・SE-56 の 8 件を直した。blocked・partial の件は無い。
区分は、SE-1 が medium、SE-5 が low、残りの 6 件 (SE-24・SE-37・SE-57・SE-69・SE-55・SE-56) が要確認である。
SE-1 と SE-5 は確定の件だが、SE-5 は直す前の挙動を、共有の部分を一時的に素通しに戻して試験を流し、4 本が落ちるのを見てから直した。
要確認の件は、回帰の試験を先に書いて、今のコードで欠陥が出ることを見てから直した。
SE-24 は新しい試験 2 本のうち 1 本が直す前に落ちた。SE-37 は SR-94 の試験に足した「uid 0 の共有の購読者」の確認が落ちた。
SE-57 は 14 本目の公開の購読が 429 になって落ちた。SE-69 は 3 本のうち 2 本が落ちた。SE-55 は 2 本が落ちた。
SE-56 は偽の AI サービスを使う試験で、落とす入力の子が 12 回配られても退避されないのを見た。

件は 3 つの束に分かれる。
見える・見えないの規則 (SE-1・SE-5・SE-24) は、人物が全員に見える件と、公開共有の絞り込みが共有の外のフォルダ名に当たる件と、名前を失った共有の根が作成者の写真全体に広がる件である。
SE-1 は `visibility.rs` の補助関数 `person_is_admins_or_creators` に集め、人物の一覧・グループ・名前の解決・SSE・AI チャット・詳細の全部が同じ規則を通る。
SE-5 は `PhotoAssetQuery` にサーバーだけが決める `PathMatch` (Absolute・BelowRoot・Hidden) を足し、q・place・dir_prefix を訪問者に見えるパスで評価する。
SE-24 は `share_root_path` で「パスが無い」と「根」を分け、`load_public_share` も名前を失った根を断る。
公開共有の SSE と走査の門 (SE-37・SE-57・SE-69) は、他人のライブラリの人物の id が匿名の購読者に流れる件と、公開の購読が作成者本人の枠を使う件と、類似グループの一覧が重い読みの門の外にある件である。
入口と配り直し (SE-55・SE-56) は、検索語に上限が無い件と、サービスを落とす入力の子が退避されず再配達され続ける件である。

決めること (PLAN の「着手前に決めること」) は、この段では推奨の案のとおりにした。方針の表と違う実装は無い。

- **SE-55 の上限の数**: PLAN は「検索語の長さとユニークなトークンの数に上限」とだけ書いている。検索語は trim 後 512 文字 (CLIP の text encoder にそろえた)、重複を除いたトークン 256 個、`moment_for_query_ms` の照合は先頭の 64 トークン (`MOMENT_TOKENS_MAX`) にした。
- **SE-56 の復帰の待ち**: 固定値で、設定表には足していない。30 秒で入れ、確認役の指摘で 120 秒に伸ばした (下)。

| SE | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SE-1 | 6688129e | クラスタを 1 本も持たない人物が、問い合わせなしで全員に見えた。顔クラスタの統合・付け替え (`merge_clusters`・`assign_cluster_to_person`・`replace_person_clusters`) でクラスタが 0 本になった人物の名前と別名が、写真の権限の無い利用者の一覧に出た。`person_is_admins_or_creators` (管理者か `person_creator` が uid) を足し、`person_has_visible_assets`・`visible_people`・`person_writable` がこれを使う。作成者の記録が無い人物 (API の外で作ったもの) は管理者だけ。公開共有の人物の経路は共有内の写真の要約で絞るので変えていない。直す前の `visibility.rs` で新しい試験が `person 4 is in 1000's list` で落ちた。クラスタの無い人物が全員に見える前提だった既存の 2 つの試験 (SR-94 の SSE と SR-22 の変更の権限) は新しい規則に直した。他人の空の人物を変更しようとすると、403 でなく 404 になる (見えない人物は 404) | api/photos/visibility.rs、api/photos/events.rs、api/photos/mod.rs |
| SE-5 | c266797a、ff0ae608 | 公開共有の写真の q・place・dir_prefix(es)・語の検索が、共有より上のフォルダ名に当たり、共有の外の名前が分かった。`PathMatch` を足し、q と place の LIKE は、フォルダの共有では根を取り除いた相対パス (根の下に無い名前はファイル名だけ)、アルバムの共有ではファイル名だけに掛ける。SQL の式と Rust の `visible_path` が同じ結果になることを、日本語と引用符を含む根も使って試験で突き合わせた。dir_prefix は、フォルダの共有では根を前に付け (`..` を含むものは何にも当たらない)、アルバムの共有では捨てる。語の検索の lexical 索引は文書が上 2 段のフォルダ名を持つので、`search_fts_seen_as` が同じ unicode61 のメモリ内 FTS5 で、当たりを訪問者に見える文書でもう一度確かめる。直す前に 4 本が落ちた。ff0ae608 は確認役の指摘 (下) | stores/photo_store/{mod,sql,assets,search}.rs、api/photos/{search_unified,assets}.rs、api/shares.rs |
| SE-24 | d30abf13、ff0ae608 | 開いたハンドルが残ったまま unlink された共有の根 (名前を失った根) で、`share_photo_scope_for_inode` の範囲が「/」(作成者の写真全体) に広がった。`util::get_full_path` は「パスが無い」と根フォルダを同じ「/」で返すので使わず、`share_root_path` (`metadata.get_path` をそのまま返し、None と根を区別する) を足した。`share_photo_scope_for_inode` は Result を返し、None は 404、Err は 500 にする。`load_public_share` も根の inode にパスが無ければ 404 で断るので、写真以外の経路 (情報・内容・ダウンロード) も名前を失った根を配らない。根フォルダ自体の共有は従来どおり全体を範囲にする。直す前のコードで、unlink 後の `get_public_photo_asset` が範囲外の asset に 200 を返した | api/shares.rs |
| SE-37 | 1fe3dab3 | `photo_event_relevant` の、写真に紐づかない `PeopleChanged` を外す腕が、`scope_root` の条件を管理者の判定の内側に置いていた。作成者が管理者のフォルダ共有では腕が外れて汎用の腕が true を返し、他人のライブラリの人物・クラスタの id が匿名の購読者に流れた。`scope_root` のある購読者を外す腕を管理者の判定より前に出し (`SimilarityChanged` の `asset_id` None と同じ形)、`photo_event_as_seen_by` にも同じ腕を置いて二重にした。直す前のコードで、SR-94 の試験に足した「uid 0 の共有の購読者」の確認が true を返して落ちた | api/photos/events.rs、api/photos/mod.rs |
| SE-57 | 3bf277f7 | 公開フォルダ写真共有の SSE (`stream_public_photo_events` のフォルダの枝) が、作成者の `owner_headers` で `stream_photo_events` を呼び、作成者本人の `PhotoStreamSlot` (1 人 16 本) を使っていた。訪問者が作成者のギャラリーの購読を食い潰せた。アルバムの枝と同じく `photo_event_stream` を直接 `Sse` (keep_alive 付き) で包み、公開の購読は `PublicStreamSlot` (共有ごと 64・送信元ごと 8) だけで数える。`photo_explorer_enabled` の確認は枝の前の `ensure_photo_share_context` が引き続き行う。回帰の試験は 20 の別の送信元から公開の購読を開いて内側の状態コードが全部 200 であること、そのあとで作成者のギャラリーと作成者の別のフォルダ共有の購読も開けることを確かめる。直す前は 14 本目の公開の購読が 429 になった (並行する他の試験が同じ uid の枠を持つので 16 本目ではなく 14 本目)。既存の SD-74 の試験は外側の `Ok` だけを見ていたので、新しい試験は内側を見る | api/shares.rs |
| SE-69 | 4d457652、ff0ae608 | 公開共有の類似グループ一覧 (`list_public_photo_similarity_groups`) だけが、SD-29 で兄弟の公開写真走査ルートに課した重い読みの門と作業スレッドへの退避を通らず、同期 SQLite の走査 (群 200 × 項目 21 の判定) を async ワーカー上で同時実行数の上限なしに行った。顔クラスタの一覧と同じく `share_heavy_read` の中に入れた。枠 (全体 4・送信元 2・共有 3) を超えた要求は待って 503 になり、走査は `spawn_blocking` の上で動く。試験は、枠が空いていれば 200、使い切れば 503、`fill_page` を呼ぶ共有の一覧が全部 `share_heavy_read` の中にあることのソース検査 (次に足す一覧も対象) の 3 本。直す前は 3 本のうち 2 本が落ちた。ff0ae608 は確認役の指摘 (下) | api/shares.rs |
| SE-55 | cc32e8dd | 写真検索の入口が検索語の長さにもトークンの数にも上限を置かず、文字起こしのモーメント照合 (`moment_for_query_ms`) が (クエリのトークン数 × チャンク数 × 動画 60 本) に比例して共有 CPU を使えた。`check_query` を足し、トリム後 512 文字と、重複を除いたトークン 256 個までを超えたら 400 にする。呼ぶのは `run_page_with_debug` (所有者と共有の統一検索)・`ranked_assets_with_debug` (チャットの道具)・`search_assets` (ギャラリーの検索) の先頭と、共有の `search_public_photo_assets` (人物の要約と重い読みの門より前)。`moment_for_query_ms` は先頭の 64 トークンだけを探す。直す前は 513 文字・257 トークン・20 万文字の検索語が 200 になった。試験は 4 本で、前 2 本が直す前に落ちた | api/photos/{search_unified,assets,mod}.rs、api/shares.rs、common/transcription.rs |
| SE-56 | f65e46b0、dc5a6959 | 写真インデックスの face・CLIP の子タスクが、解析の失敗の直後に AI サービスが接続を拒むと、失敗したタスク自身の attempt も戻して返した。サービスのプロセスを終わらせる入力が `DEFAULT_MAX_ATTEMPTS` で退避されず、約 60 秒ごとに再配達されて rag-face・rag-clip を落とし続けた。`analyze_inputs_individually` は送る前に毎回到達を確かめ、落ちていれば残りは送らず「送らなかった」位置を返し、送ったリクエストがエラーになった直後に応答しなければ、その 1 枚を「落とした疑い」の位置として返す。バッチが失敗したときは、1 枚ずつ送る前に上限付きでサービスの復帰を待つ (`wait_for_photo_service`)。結果の振り分け (`settle_photo_results`) は、疑いのある 1 枚を `fail(..., true)` で数え、その後ろと送らなかったタスクだけを `release` (attempt を戻す) する。到達確認は `PhotoIndexAiClient::reachable` に集めた。直す前のコードで、4 件のうち 1 件がサービスを落とす入力のとき、その子が 12 回配られて退避されないのを見た。dc5a6959 は確認役の指摘 (下) | workers/photo_index_worker.rs、stores/task_queue_store.rs (試験用の helper 2 つ) |

### 確認役の指摘

段の実装のあとに確認役が指摘した 7 件のうち、6 件を直し、1 件は一部だけ緩和して残した。退けた指摘は無い。

- SE-5 (medium): 公開共有の語の検索 (`search_fts_seen_as`) が重い読みの門を通らず、隠れた当たりが続くと 3000 件まで 1 件ごとに全文を読んで走査した。`lexical_candidates` は、共有 (`PathMatch` が Absolute でない) のときだけ `heavy_read` の枠を取り、取れなければ語の検索器だけを外す (残りの 2 つは答える。3 つとも落ちれば既存どおり 503)。走査の上限 `SEARCH_SEEN_SCAN_MAX` は 3000 から 1200 (300 件のページ 4 つ) にし、最後のページは上限で切る。ページごとに作り直していたメモリ上の FTS5 表は 1 つにして足していく。1 件ごとの全文の取得を避ける案は、AND 検索の判定に全文が要るので採らなかった (ff0ae608)。
- SE-5 (low): 上限のコメントとコミットメッセージが「3000 は共有全体」と誤っていた (`SCOPE_REFS_MAX` は共有の大きさの上限ではない)。コメントを書き直し、c266797a のメッセージは履歴なので変えず、ff0ae608 のメッセージに訂正を書いた。**この縮退は許容している**: 共有の名前と同じ語で、隠れた当たりが 1200 件を超えるほど大きな共有でだけ、見える当たりが欠ける。
- SE-24 (low): `nameless_share_root_tests` が `share_photo_scope_for_inode` の None の腕を単独では捉えなかった (`load_public_share` が先に 404 にする)。名前を失った根の inode を直接渡して 404 になる検査を足した。500 になる Err の腕は、metadata を壊さないと作れないので試験に足していない (ff0ae608)。
- SE-69 (low): ソース検査 `every_share_listing_that_pages_the_photos_runs_in_the_gate` が、最初の `#[cfg(test)]` (3954 行の定数) で本体を切り、`shares.rs` の先頭約 3950 行しか見ていなかった。最初の試験モジュールの始まりで切るようにした (ff0ae608)。
- SE-56 (medium): `settle_photo_results` の Err の腕が、失敗したタスクの後ろで再びサービスの到達を確かめ、前に別の失敗タスクがあると、落とした 1 枚自身が数えられずに release された。claim が [壊れた画像, 落とす入力] のとき、壊れた画像を失敗にした後の確かめ直しがサービスの再起動中に当たり、落とす入力を attempt を戻して返した。到達の確かめ直しをやめ、release は落とした 1 枚の後ろと送らなかった入力だけにした。回帰の試験は、偽のサービスに error を返す入力を足して、落とす入力が 5 回以内に親へ届くことを確かめる (直す前の形では 10 回配られた) (dc5a6959)。
- SE-56 (low, 試験): `tasks_that_were_never_sent_keep_their_attempts` の `sent.is_empty()` は、落ちている間は何も記録されないので何も確かめていなかった。偽のサービスが落ちている間もリクエストの先頭の 1 行を記録するようにし、バッチの POST 1 本のあとに 1 枚ずつの POST が一度も出ないことを数える。待ちの上限は `analyze_prepared_photo_tasks` の引数にして、試験は 3 秒で済ませる (dc5a6959)。
- SE-56 (low, 30 秒): **一部だけ緩和して残した**。バッチを落としたサービスが復帰の待ちの上限内に戻らないと、落とした 1 枚が誰にも数えられず、claim 全体が attempt を戻して返る。待ちの上限を 30 秒から 120 秒に伸ばし、前提 (復帰が上限以内) と、超える配備では落とす入力が数えられないまま配り直されうることを `PHOTO_SERVICE_RECOVERY_WAIT` のコメントに書いた。既定の `RestartSec=5` では通常起きない。根本は、サービスが戻らないままバッチの中の落とした 1 枚を特定する設計 (二分探索や、待ちが尽きたときの claim 全体の fail) で、無実のタスクを巻き込むので方針の範囲を超える (dc5a6959)。

### テスト

- 段の終わりの検査: コンテナ (rag-system-dev) で、HEAD dc5a6959 に対して `cargo check --bins --locked` が通った。`cargo clippy --all-targets --no-deps --locked -- -D warnings` は警告 0 で通った。
- この段はフロントと構築のスクリプト・設定を触っていない (差分は `apps/backend-rs` と `docs/AI` だけ) ので、lint・`tsc -b`・`bash -n`・`check-settings-registry.sh`・`check-proxy-routes.sh` は流していない。
- 全件のテスト (`cargo test --lib`・vitest) は省略した (所有者の指示。GitHub の CI が使えなくなったので、全件は省いてよいと言われている)。各実装役は絞り込んだ試験を流している。SE-1 は `photo` の 171 件と `ai_chat:: person people` の 234 件、SE-5 は `api::shares`・`api::photos`・`stores::photo_store`・`stores::media_metadata` の 201 件、SE-24 は `share` の 106 件と `api::` の 430 件、SE-37 は `api::photos::` の 59 件、SE-57 は `public_stream_tests`・`photos::events`・`share_` の 97 件、SE-69 は `shares::` の 87 件、SE-55 は `photos::`・`shares::`・`transcription::` の 157 件、SE-56 は `photo_` の 119 件と `task_queue` の 25 件が通った。確認役の指摘の後は、SE-5 と SE-56 の実装役がそれぞれの試験を流している。
- SE-56 の実装役が `photo_` を全部まとめて流したとき、`stores::photo_store::tests::a_page_of_a_clusters_faces_counts_only_the_faces_the_gate_shows` が 1 回だけ落ちた (left [44] right [41])。単独では通る。この段は `photo_store` の該当の試験に触れておらず、並列で流したときの時間か共有状態の依存と見ている。原因は調べておらず、全件の実行はしていない。
- 実機 (dev に入れ替えた後) での確かめは流せていない (下)。

### 気づいた別の問題

- **クラスタが 0 本になった人物を、ストアが削除も非公開化もしない** (SE-1)。今回は読み取りの規則で閉じたので、作成者でも管理者でもない者が自分の写真だけの人物を他人に取られて空になると、その人物は誰にも見えなくなる。人物を消す API が無いので掃除の手段もない。空になった人物の整理 (削除か、取った側への統合) は別の件として決める必要がある。
- **`person_is_admins_or_creators` は、クラスタの無い人物ごとに `person_creator` を 1 回引く** (`visible_people` の中)。管理者は短絡し空の人物も少ないが、数千あると 1 覧ごとに数千回の読みになる。増えるなら `created_by` をまとめて引く関数にできる。
- **`share_relative_photo_path` が、資産のパスが共有の根の下に無いとき** (ハードリンクで共有外の名前が `MIN(path)` になるとき)、`unwrap_or(asset_path)` で絶対パスをそのまま応答の `virtual_path` と `share_path` に出す。SE-5 の照合は根の下に無いパスをファイル名だけにしたので入力側は漏れないが、応答側はまだ出る。段 3 の「気づいた別の問題」にある、ダウンロード名・ZIP の項目名・`/metadata` の `name` と同じ型で、`get_path_below` で揃えられる。plan には起こしていない。
- **`util::get_full_path` は「リンクの無い inode」を「/」で返す設計**で、ほかの呼び手 (`ai_chat/grep_tool.rs`・`fs_helpers.rs`・`tools.rs`・`operations.rs`・`api/ai.rs`・workers) も、名前の無い inode を根として扱いうる。範囲の絞り込みに使うもの (特に `grep_tool` の `root_path`・`fs_helpers` の `dir_path`) が SE-24 と同じ型の欠陥でないか、段 8 で点検する価値がある。アルバム共有の根 (`build_album_share_inode`) は inode を持たないので SE-24 の対象外だった。
- **lexical 索引の BM25 の順位と、text 系 (bge-m3) の検索器の lexical 加点の順位に、隠れたフォルダ名の影響が残る** (SE-5)。当否は漏れないが、順位に隠れた名前が効く。当否ではなく順位の差なので直していない。
- **`GET /assets` の q (`ListAssetsQuery`) は SQL の LIKE だけで、長さの上限を確かめていない** (SE-55)。検索語の入口の上限は `check_query` を呼ぶ 4 か所だけである。`moment_for_query_ms` の上限は仕事量が O(64×チャンク数×60) に収まることだけで保証していて、チャンク数 (`post_transcription` が件数を検証しない) 側の上限は SE-55 の範囲外で残る。
- **`list_public_photo_assets` (500 件を項目ごとに判定) と owner 側の `list_similarity_groups` (`faces.rs`) は、まだ重い読みの門の外で async 上の同期の走査をしている** (SE-69)。`asset_index_visible_for_user` は項目ごとに `get_user_index_settings` (3 クエリ) を読み直し、1 要求で最大約 4,200 項目の判定になる。1 要求の間だけ設定を使い回せば読みの量が減る。
- **同じ形の試験の見落としが他の共有の SSE にありうる** (SE-57)。SD-74 の試験は外側の `Ok` だけを見ていた。`PhotoExplorer.tsx` の `EventSource` の `onerror` はログを出すだけで、429 で失敗した購読を作り直さず利用者にも表示しない (サーバー側の枠の食い合いは直したが、フロントの再接続は直していない)。
- **`photo_event_relevant` の `AssetDeleted` は、`deleted_photo_was_seen_by` が管理者なら常に true を返す** (共有の範囲は `photo_basic_event_matches` で絞っている)。作成者が管理者の共有で、範囲内の削除の通知に管理者向けの扱いが混ざらないかは SE-37 の範囲外で未確認。
- **サービスを落とす入力がバッチの先頭付近にあると、後ろの正常な子は、その入力が数えられて退避されるまで「送らなかった」として返される** (SE-56)。`DEFAULT_MAX_ATTEMPTS` で有限だが、その間は後ろの子が最大 5 周遅れる。落とした入力を後回しにする並べ替えは行っていない。AI ノードのゲートウェイ (Caddy) 越しの配備では、止まった上流に 502 などの HTTP 応答が返り到達可能と判定されるので、落とす入力のたびに attempt が数えられる (以前から数えられていた)。
- **ホストの空きが少ない**。この段の終わりの時点で `/` は 98% (19 GB 空き) である。次の段のビルドの前に target の掃除が要るかもしれない。

### 次のセットアップで確かめること

dev の rag-backend は再起動もデプロイもしていない。`async-setup.sh`・設定・スキーマは触っていない。以下は、次に dev のバックエンドを入れ替えたあとに、読み取りだけで確かめる。

- **SE-1**: 作成者の記録が無い人物 (自動で作られたもの) でクラスタが空のものが、管理者以外に見えなくなること。写真の権限の無い利用者の人物の一覧に、他人の空の人物が出ないこと。
- **SE-5**: dev の公開共有 (フォルダとアルバム) で、共有より上のフォルダ名を q・place に入れても 0 件になること。共有内のファイル名・サブフォルダ名では従来どおり当たること。
- **SE-56**: 実機で rag-face か rag-clip を止めたときの journal に `photo batch failed; retrying the images individually` が出た後、復帰を待って 1 枚ずつ送ること。`released tasks back to the queue` が送っていないタスクだけになること。

## 段 5: 応答のキャッシュ指示 (2026-10-13)

SE-26・SE-25・SE-27 の 3 件を直した。3 件とも要確認で、blocked・partial の件は無い。
どれも、ログイン済みの本文・パスワード付きの共有・パスワードか期限のある公開ページの応答に Cache-Control が無く、URL だけをキーにする前段の共有キャッシュ (CDN やキャッシュ付きのプロキシ) が、ある訪問者向けの応答を Cookie の無い訪問者に返しうる件である。
SE-26 の `files/:uuid/:filename` は末尾を無視するので、`x.css` や `x.jpg` を付けると拡張子で保存する前段に乗る。
要確認の件なので、回帰の試験を先に書き、今のコードで欠陥が出ることを見てから直した。
SE-26 は本文の 200 と 206・WOPI トークン・`user/info`・Cookie なしの 401 のどれにも Cache-Control が付かないのを見た。
SE-25 はパスワード付きの共有の info が `private, no-cache` だけで `no-store` も `Vary: Cookie` も無いのを見た。
SE-27 は解錠したパスワード付きページの 200 に Cache-Control が無い (`None`) のを見た。

共通部品 5 を 2 つの層に分けた。
`build_router` の `default_cache_control` は、Cache-Control を持たない応答に `private, no-cache` (定数 `CACHE_PRIVATE_REVALIDATE`) を付ける。CORS の層の内側にあり、ハンドラが自分で付けた指示は触らない。
パスワード付き・期限付きの応答に `private, no-store` と `Vary: Cookie` を足すのは、共有では `route_layer` の `keep_password_share_out_of_caches` (SE-25)、公開ページでは `published_file_builder` (SE-27) である。

決めること (PLAN の「着手前に決めること」) は、推奨の案のとおりにした。方針の表と違う点が 1 つある。

- **SE-27 の「それ以外のページも `private`」**: PLAN は `private` とだけ書いている。どちらも無いページには `private, no-cache` (`CACHE_PRIVATE_REVALIDATE`) を付けた。SE-26 の既定と同じ指示にそろえ、公開停止・所有者の離脱・fetch metadata の判定が前段の写しで飛ばされず、毎回オリジンに届くようにするため。NEEDS-VALIDATION.md も「または no-cache」としている。

| SE | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SE-26 | 1236ab26、8b21d87f | ログイン済みの API 応答 (ファイル本文・WOPI トークン・`/api/v1/internal/*` の JSON) に Cache-Control が無かった。`build_router` に `default_cache_control` の層を 1 つ足し、Cache-Control の無い応答に `private, no-cache` を付ける。サムネイル・チャット添付・パスワード画面の `no-store` のようにハンドラが自分の指示を付けた応答には触れない。CORS の層の内側に置いたので、本文・WOPI トークン・JSON・401 は全部この層を通る。定数 `CACHE_PRIVATE_REVALIDATE` を `pub(crate)` で出し、SE-25・SE-27 が同じ指示を使う。直す前のコードで、`files/:uuid` (`/x.css`・`/x.jpg`・`/x.pdf`・`/notes.txt` の末尾) の 200 と 206・WOPI トークン・`user/info`・Cookie なしの 401 のどれにも Cache-Control が付かないのを見た。直した後は全部が `private, no-cache` を 1 つだけ持ち、自前の指示は 2 つにならない。8b21d87f は確認役の指摘 (下) | api/mod.rs |
| SE-25 | 939c7194 | パスワード付きの共有の応答 (info・`/share` の HTML・content・download・metadata・thumbnail・wopi-token) は `share_<token>` Cookie で可否と中身が変わるのに、SE-26 の `private, no-cache` だけで `no-store` も `Vary: Cookie` も無かった。共有の公開ルート全体 (`shares::public_router`) と wopi-token のルートに `route_layer` の `keep_password_share_out_of_caches` を置いた。パス引数 (axum が復号した token、`/share/*path` は最初の空でない区間) で共有を引き、パスワードがあれば Cache-Control を `private, no-store` に置き換えて `Vary: Cookie` を足す。復号後の token で引くので `%30` のような綴りでも同じ共有になる。パスワードの無い共有は触らず、ハンドラの指示か `default_cache_control` の `private, no-cache` のまま。試験は上の 9 経路を Cookie の有無の両方で確かめ、解錠した info と wopi-token が 200、未解錠の wopi-token が 401 で URL だけでは区別できないこと、パスワードの無い共有に `no-store` も `Vary: Cookie` も付かないことも確かめる。直す前は info が `private, no-store` に一致せず落ちた | api/shares.rs、api/mod.rs |
| SE-27 | 0846b1f5 | `published_file_builder` (本文の 200・206・index・生成した一覧が通る 1 か所) が Cache-Control も `Vary: Cookie` も付けず、401 のパスワード画面だけが `no-store` だった。ページの可否は `page_<slug>` Cookie と現在時刻で変わるので、前段が解錠した訪問者や期限内の応答を、Cookie の無い訪問者や期限後にも返しえた。`published_file_builder` と `published_file_response` に `PublishedPage` を渡し、パスワードか期限のあるページは `private, no-store` と `Vary: Sec-Fetch-Site, Sec-Fetch-Dest, Cookie` を付ける。どちらも無いページは `private, no-cache` を付ける。試験は、パスワード付き (全体の 200・Range の 206・index・生成した一覧) と期限付き (200・206) が `private, no-store` と `Vary: Cookie` を持ち、どちらも無いページ (単一ファイルの 200・206 と index) が `private, no-cache` で Vary に Cookie を含まないことを確かめる。本文を持たない応答 (401 のパスワード画面・308 のスラッシュ補正・410・404・403) は `default_cache_control` が覆う | api/pages.rs |

### 確認役の指摘

SE-26 に 2 件の指摘があり、1 件を直し、1 件を退けた。

- 試験が、ハンドラ自前の指示に層が触れない約束を確かめていなかった: 実在した。サムネイルの検査は拡張子 txt で 415 に着き (自前の指示を持たない)、`/pages/nope/` の 404 も自前の指示を持たず、どちらも `len()` の数だけを見ていたので、層が `contains_key` の判定を外して `private, no-cache` で上書きする形に壊れても通った。サムネイルがまだ無い `a.jpg` の 404 (`files.rs` が `no-store` を付ける) が `["no-store"]` ちょうど 1 つであること、415 は `private, no-cache` であることを確かめる形に直し、曖昧な `/pages/nope/` の検査は外した。判定を外した形では `no-store` が `private, no-cache` に置き換わって試験が落ちるのを見た (8b21d87f)。
- `default_cache_control` の doc コメントの最終文が、SE-25・SE-27 が未修正の時点では事実と違う: 退けた。確認役が見たのは 1236ab26 の時点で、SE-25 (939c7194) と SE-27 (0846b1f5) が入った今は、コメントは事実どおりである。

### テスト

- 段の終わりの検査: コンテナ (rag-system-dev) で、HEAD 8b21d87f に対して `cargo check --bins --locked` と `cargo clippy --all-targets --no-deps --locked -- -D warnings` が通った (警告 0)。`check-doc-links.py` は 233 ファイル、壊れたリンク 0 だった。
- この段はフロントと構築のスクリプト・設定を触っていない (差分は `apps/backend-rs` と `docs/AI` だけ) ので、lint・`tsc -b`・`bash -n`・`check-settings-registry.sh`・`check-proxy-routes.sh` は流していない。
- 全件のテスト (`cargo test --lib`・vitest) は省略した (所有者の指示。GitHub の CI が使えなくなったので、全件は省いてよいと言われている)。各実装役は絞り込んだ試験を流している。SE-26 は `api::` の 440 件、SE-25 は `api::shares`・`api::wopi`・`api::auth_middleware_tests`・`api::tests` の 115 件、SE-27 は `api::pages` の 12 件が通った。8b21d87f の後は `answers_without_a_cache_directive_are_private` が通っている。
- 実機 (dev に入れ替えた後) での確かめは流せていない (下)。

### 気づいた別の問題

- **期限だけがある共有の応答は `private, no-cache` のままである** (SE-25)。`keep_password_share_out_of_caches` はパスワードのある共有だけに `no-store` を付ける。期限 (`expires_at`) だけがある共有では、期限後に前段へ残った写しが返りうる。plan の行は「パスワード付き」だけなので入れていない。公開ページの期限は SE-27 で `no-store` にした。
- **`verify_public_page` (`POST /api/v1/public/pages/:slug/verify`) は `Set-Cookie` 付きの応答に Cache-Control を明示しない** (SE-27)。`default_cache_control` の `private, no-cache` に任せている。`Set-Cookie` のある応答は共有キャッシュが保存しないのが普通で、実害は見ていないが、`no-store` を明示するほうが堅い。
- **パスワード付きの共有の写真のプレビュー・サムネイルは `no-store` になり、ブラウザが画像を再取得する** (SE-25)。意図した性能の代償である。

### 次のセットアップで確かめること

dev の rag-backend は再起動もデプロイもしていない。`async-setup.sh`・設定・スキーマは触っていない。前段にキャッシュ付きのプロキシや CDN を置く配備でだけ意味がある。以下は、次に dev のバックエンドを入れ替えたあとに、読み取りだけで確かめる。

- **SE-26**: ログインしたブラウザ A で `/api/fs/files/<uuid>/x.css` を開き、Cookie の無いブラウザ B で同じ URL を開く。ヒット表示が出ず 401 になること。応答に `Cache-Control: private, no-cache` が付くこと。
- **SE-25**: パスワード付きの共有の info と `/share/<token>` が、Cookie 付きの要求でも `Cache-Control: private, no-store` と `Vary: Cookie` を持つこと (`curl -I`)。パスワードの無い共有には付かないこと。
- **SE-27**: パスワード付き (または期限付き) の公開ページの `/pages/<slug>/<file>` が、`Cache-Control: private, no-store` と `Vary: ..., Cookie` 付きで返ること。どちらも無いページは `private, no-cache` で `Vary` に Cookie を含まないこと。

## 段 6: 変換器・子プロセス・AI サービスの分離 (2026-10-13)

SE-39・SE-40・SE-41・SE-42・SE-43・SE-15・SE-38・SE-29 の 8 件を直した。8 件とも要確認で、blocked の件は無い。
ただし SE-15 と SE-38 は、件のうち塞いだ経路だけを直した partial である (下の「partial の件」)。
要確認の件なので、回帰の試験を先に書き、今のコードで欠陥が出ることを見てから直した。
SE-39 は直す前のコードで、変換器が作った共有メモリ・メッセージキュー・セマフォと `/run/lock` のファイルがホストに残るのを見た。
SE-40 は新しい試験が落ち、変換器から nvidia0・dri・fuse・console が見え、groups に video 相当の gid が付くのを見た。
SE-41 は補助グループなしの nobody が `/dev/nvidia0` を rw で開けるのを dev で確かめ、新しい試験も落ちた。
SE-42 は symlink の `<uuid>` の先へバックアップが書け、置き場が `/tmp/rag_ai_edit_backups` のままなのを試験で見た。
SE-43 は `post_json_value` が 307 を辿って成功してしまうのを見た。
SE-15 は 5 件中 3 件が落ちた (env だけのキーが応答の値になる・型違いの値が採られる・表が無い)。
SE-38 は `ai_unit_sandbox_lines` の出力に `PrivatePIDs` が無いのを見た。SE-29 は smb.conf の 4 行が無いのを見た。

どれも、同じ機械の上の別の主体 (変換器・MCP サーバー・AI ワーカー・smbd・AI のバックアップを置く場所) とのあいだで、名前空間か信頼の境がまたがっている件である。
SE-39・SE-40・SE-41 は共通部品 6 (私有の名前空間と最小の `/dev`) で直した。
変換器の IPC 名前空間と `/run` の 1777 のディレクトリ (SE-39)、GPU を使わない変換器の私有の `/dev` と補助グループ (SE-40)、stdio の MCP サーバーの私有の `/dev` (SE-41) である。
SE-43 は SE-15 と同じく、トークンを付けた要求の相手を信用しすぎる件で、段 9 の共通部品 7 の前提になる。

決めること (PLAN の「着手前に決めること」) は、推奨の案のとおりにした。推奨と違う点は 4 つあり、理由は下に書いた。

- **SE-38 (専用の利用者より PrivatePIDs)**: PLAN は「専用の利用者 (rag-embed) か、rag-ai の全ユニットに `PrivatePIDs=yes`」と 2 案を並べる。後者を採った。専用の利用者は GPU のグループ・`/run/rag-system/native-backends/llama` の持ち主・ループバックのガードの規則まで触る範囲が広く、シグナルで止められるという根には `PrivatePIDs` だけで足りるため。Ollama だけは従来のまま (4 つ目の引数 `keep-pids`)。
- **SE-40 (`with_gpu` の作り)**: コマンドは構築時に `pre_exec` を持つので、`with_gpu` は構築後に呼べるメソッドにし、共有の `AtomicBool` を子が起動時に読む形にした。結果は PLAN の案と同じである。
- **SE-41 (縮退しない)**: 変換器の私有のマウントは、名前空間が作れないときに元の `/dev` へ縮退する。stdio の MCP サーバーは `MountPlan` を通せない (rust-mcp-transport がコマンドを起動し、`pre_exec` を差し込めない) ので、`unshare` と `sh` の短い手順で同じ `/dev` を作り、作れなければサーバーを起動しない。失敗側に倒した。
- **SE-42 (`prepare_private_dir` を掛ける所)**: 掛けたのは、置き場の最後の分岐 (`$RAG_DATA_DIR/ai_backups`) だけにした。`AI_EDIT_BACKUP_DIR` と object のプールの下は、運用者が決めた置き場なので、持ち主や親の権限を厳しく見ると NFS などで AI の編集が止まるおそれがある。`<uuid>` のディレクトリと各ファイルの確かめ (symlink 拒否・自 uid・`O_EXCL`) は、どの置き場にも掛けた。

そのほか、SE-39 は `/run`・`/dev` の 1777 のディレクトリを、空の読み取り専用 tmpfs ではなく `SCRATCH_PLACES` と同じワークスペースの重ねにした (変換器が `/run/lock` に書いても失敗せず、ワークスペースとともに消える)。
`/dev/mqueue` の張り直しが失敗したときは、バックエンドの queue を見せたままにせず、空の tmpfs で覆う。
SE-40 の GPU を明示する呼び手は、実装役の時点では 3 か所 (ffmpeg のハードウェア変換・hwaccel の探査・realesrgan) だった。
確認役の指摘で、写真の動画プレビューの av1_nvenc の試行と、`FS_THUMBNAIL_FFMPEG_HWACCEL` を明示したサムネイルの ffmpeg を足し、**5 か所**になった。plan の SE-40 の行と f4821491・07830085 のコミットメッセージの「3 か所」は、そのままである。

| SE | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SE-39 | f4821491、81819ec1 | 変換器は `unshare(CLONE_NEWNS)` だけで IPC 名前空間をバックエンドと共有していたので、SysV の共有メモリ・メッセージキュー・セマフォ、POSIX メッセージキュー、`/run/lock` のファイルが、ワークスペースの破棄と uid の返却を越えて残った。`MountPlan::enter` の `unshare` に `CLONE_NEWIPC` を足し、`/dev/mqueue` を変換器自身の IPC 名前空間から張り直す (効かなければ空の読み取り専用 tmpfs で覆う)。マウント名前空間を作れるかの探りも `CLONE_NEWIPC` を含める。`/run` と `/dev` の下の誰でも書けるディレクトリ (3 段まで・リンクは辿らない) は、変換器の起動の前に `world_writable_dirs` で見つけ、`/tmp` と同じくワークスペースを重ねる。scratch の場所・`/dev/mqueue`・ワークスペースと重なる所は除く。81819ec1 で、探索を `world_writable_dirs_in` に切り出し、幅優先 (浅い所が先) にして、4096 件で打ち切るときは `tracing::warn!` を出す。共通部品 6 の土台 | `common/converter_sandbox.rs`、`common/converter.rs` |
| SE-40 | 07830085、81819ec1 | 変換器の `/dev` と GPU 用の補助グループを、GPU を明示した変換器だけに絞った。`Converter` に `with_gpu` を足し、指定の無い変換器は `MountPlan` が作る私有の最小の `/dev` (null・zero・full・random・urandom・tty の bind、fd・stdin・stdout・stderr のリンク、ワークスペースを重ねる shm と SE-39 の mqueue の置き場。`PrivateDevices=yes` に当たる) で動く。補助グループも自分の uid の 1 つだけにして video・render を外す。GPU を明示するのは、ffmpeg のハードウェア変換 (`build_ffmpeg_command` の hw が Some のとき)・hwaccel の探査 (`device_works`)・realesrgan (`upscaler()` に切り出し、CPU 指定でないとき) の 3 か所に、81819ec1 で写真の動画プレビューの av1_nvenc の試行 (`VideoPreviewEncoder::uses_gpu`・`video_preview_ffmpeg`) と、hwaccel を名指しした `FS_THUMBNAIL_FFMPEG_HWACCEL` のサムネイル (`thumbnail_ffmpeg`) を足した 5 か所。broker 経由の変換器は `with_gpu` を断る。`async-setup.sh` は `rag-backend.service` の上の注記を書き直しただけ (動作は変えていない) | `common/converter.rs`、`common/converter_sandbox.rs`、`common/hwaccel.rs`、`workers/ffmpeg_worker.rs`、`workers/image_upscale_worker.rs`、`api/files.rs`、`api/photos/preview.rs`、`async-setup.sh` (注記のみ) |
| SE-41 | 6db8f4a4 | stdio の MCP サーバーは `setpriv` で rag-mcp に降りるだけで、コンテナの `/dev` (セットアップが 0666 で付けた GPU のノード) が見えたままだった。`env` の後・`setpriv` の前に `unshare --mount --ipc --propagation=private -- sh -c STDIO_PRIVATE_DEV` を挟み、root のうちに私有のマウント・IPC 名前空間を作って `/dev` を tmpfs に差し替える (SE-40 の変換器の `/dev` と同じ中身。作業場所は `/run/rag-mcp-dev.XXXXXX` で、移したあとに rmdir する)。`set -eu` なので差し替えが失敗したらサーバーは起動しない。順は `env`→`unshare`→`sh`→`setpriv`→サーバーで、環境を空にしてから降りる順 (SD-64) は保つ。起動口は `create_mcp_client` の `stdio_launch` 1 か所で、ツール一覧の取得とツール呼び出しの両方がここを通る | `ai_chat/mcp.rs` |
| SE-42 | a3888564、81819ec1 | AI の編集・削除のバックアップの置き場が、object のプールが無い構成で `/tmp` の決まった名前 (`rag_ai_edit_backups`) になり、root が持ち主も symlink も確かめずに書き込み・追記・削除していた。最後の分岐を `$RAG_DATA_DIR/ai_backups` (無いときは temp_dir の `rag-ai-backups`) に変え、この分岐だけ `prepare_private_dir` で 0700 にして、他人が先に作っていたら操作を止める。コピーは `write_backup_file` に切り出し、`<uuid>` ディレクトリは 0700 で作って symlink でも他人の物でもないときだけ使い、`.bak` は `O_EXCL`・`O_NOFOLLOW`・0600 で新しく作る。`index.jsonl` は `O_NOFOLLOW`・0600 で開き、自分の通常ファイルのときだけ追記する。`prune_backups` は symlink を数えず、`.bak` だけを消す。81819ec1 で、置き場の 3 分岐を `backup_root_choice` に切り出して private 化の旗を試験し、`prune_backups` が symlink を数えず残すことも試験に足した | `ai_chat/safety.rs`、`docs/AI_Chat.md` |
| SE-43 | 80365450、81819ec1 | 索引ワーカーの `BackendClient::new` は redirect の方針を持たず、reqwest の既定 (最大 10 回・別ホストへも・`X-Internal-Token` と `X-User-ID: 0` を付けたまま・307/308 は本文も再送) で 3xx を辿っていた。`redirect(Policy::none())` を足し、3xx は呼び手に見えるエラーにした。81819ec1 で、同じ型の抜けがあった索引ワーカーの `QdrantClient` (api-key とチャンクが別ホストへ辿られる) にも足した | `workers/rag_index_worker/backend.rs`、`workers/rag_index_worker/qdrant.rs` |
| SE-15 | 9f0430ab | AI ワーカーの `fetch_remote_config` が、認証のないループバックの応答の全キーを型も見ずに設定へ重ねていた。採るキーを `AiWorkerConfigResponse` の 5 つ (bool 4 つと `AI_OCR_DEVICE`) に限り、型が合うときだけ採る (型違いはそのキーの既定のまま、本体がオブジェクトでなければ何も変えない)。モデルの場所・`trust_remote_code`・アイドルの時間・顔検出の大きさ・デバイスの方針は env だけから読む。**採るキーの絞り込みだけで、相手確認は未着手** (remaining.md 40) | `apps/ai-worker/ai_worker_common.py`、`apps/ai-worker/tests/test_remote_config_keys.py` |
| SE-38 | 2573a293、81819ec1 | `ai_unit_sandbox_lines` に `PrivatePIDs=yes` を足し、rag-ai の 5 ユニット (埋め込み・yomitoku・face・clip・whisper) が互いを `/proc` で見られず、シグナルも送れないようにした。乗っ取られた解析器が llama-server を止めて 6900 を取る経路を、止める側から塞ぐ。Ollama の drop-in だけは 4 つ目の引数 `keep-pids` で従来のまま。rag-index-worker も同じ関数を通るので付く (自分の uid なので害はない)。**ポート 6900 を、ユニットが止まっている間に取れる残りは塞いでいない** (remaining.md 41)。81819ec1 で `async-setup.sh` のコメントの指し先を直した | `async-setup.sh`、`common/convert_broker.rs`、`common/app_config.rs` |
| SE-29 | 80cbd446 | smb.conf の `[global]` に `dos filetimes = no`・`store dos attributes = no`・`map archive = no` (store dos attributes を切ると持ち主の x ビットが動くので)・`dos filemode = no` を書き、smbd が FUSE に断られたあと `become_root` して時刻と `user.DOSATTRIB` をやり直す経路 (FUSE には uid 0 として届き、持ち主・ACL の判定を通る) を閉じた。SMB でも時刻を変えられるのは持ち主と管理者だけになる。代わりに DOS 属性 (読み取り専用・隠し) は保存されない。docs/sharing.md にこの理由と結果を書いた | `async-setup.sh`、`api/smb.rs`、`docs/sharing.md` |

### partial の件

- **SE-15 (相手確認)**: 採るキーの絞り込みで、モデルの場所・`trust_remote_code` などを応答から切り離した。残るのは、AI ワーカーがバックエンドのループバックの相手を確かめないことで、5 キー自体 (OCR や顔検出を切るなど) と、設定の取得で AI トークンが相手に渡ることが残る。根本は、root 所有の Unix ソケット、または nft の `socket cgroupv2` で `rag-backend.service` 以外への接続を断る手段を足すこと。remaining.md 40 に残した。
- **SE-38 (6900 の取り合い)**: `PrivatePIDs` は、シグナルで埋め込みサーバーを止める経路を塞ぐ。しかし rag-ai のユニットは、埋め込みサーバーが止まっている間 (セットアップの再起動・クラッシュ・起動前) に `127.0.0.1:6900` を bind できる。塞ぐには、待ち受けを持ち主の決まった Unix ソケットにするか、専用の利用者に分けるか、whisper.nft と同じ cgroup 限定の nft が要る。remaining.md 41 に残した。
- **SE-29**: smbd を実際に動かして `become_root` の再試行が起きなくなったことは見ていない (下の「テスト」)。

### 確認役の指摘

9 件の指摘があり、9 件とも実在したので直した (81819ec1)。退けた件は無い。

- **SE-39 の探索が 4096 件で黙って打ち切られ、深い 1777 を覆わないまま変換器が起動する (fail-open)**: 探索を `world_writable_dirs_in` (根と件数を引数に取る) に切り出し、幅優先にして、限度で打ち切るときは `tracing::warn!` を出す。深さ 1〜3 の 1777 が見つかること・深さ 3 の先・ワークスペース・場所は除外・1777 の下は見ないこと・限度が小さくても浅い方は返り深い方は返らないことを、tempdir の試験で確かめる。
- **SE-39 の試験が、`world_writable_dirs` が常に空を返しても通る**: 上の tempdir の試験は、空を返す実装では落ちる。ホストの試験にも「`/run/lock` が 1777 なら見つかったものに含まれる」を足し、統合試験は `/run/lock` が 1777 でなければ skip する。
- **SE-40 の写真の動画プレビューの av1_nvenc に `with_gpu` が無く、私有の `/dev` で必ず失敗して CPU の VP9 に黙って落ちる**: NVENC の試行にだけ `with_gpu` を付けた (試験 `only_the_nvenc_attempt_has_the_gpu`)。
- **SE-40 の `FS_THUMBNAIL_FFMPEG_HWACCEL` を明示すると、サムネイルの ffmpeg が GPU を開けず、ソフトウェアに落ちて設定が黙って効かなくなる**: `thumbnail_ffmpeg(hwaccel)` で、hwaccel が Some のときだけ `with_gpu` を付ける (試験 `a_named_hardware_accelerator_gets_the_gpu`)。
- **SE-42 の `prune_backups` の試験が、リンクを数えず残すことを確かめていない**: 刈り込み後に `0.bak` のリンクが残ること、通常の `.bak` がちょうど 2 件に減っていること (リンクを数えると `0.bak` が先に消えて落ちる) を assert した。
- **SE-42 の `edit_backup_root` の最後の分岐だけ private 化する旗が試験されていない**: `backup_root_choice` に切り出し、3 分岐の (パス, 旗) を直接 assert する。自明だった assert は置き換えた。
- **SE-43 の `QdrantClient` にも redirect の方針が無い**: plan の範囲外だが 1 行で直せるので採り、`a_redirect_is_not_followed_with_the_api_key` で 307 がそのまま返り、転送先が 1 回も叩かれないことを確かめる。
- **SE-15 の相手確認が未着手なのに、research の節が消えて残りの記録が無い**: remaining.md に 40 番を足した (上の「partial の件」)。
- **SE-38 の 6900 のポートの残りの記録が無い**: remaining.md に 41 番を足し、`async-setup.sh` のコメントの SR-74 (API キーの件で誤り) の指し先を直した。

### テスト

- 段の終わりの検査 (仕上げ役): コンテナ (rag-system-dev) で、HEAD 81819ec1 に対して `cargo check --bins --locked` と `cargo clippy --all-targets --no-deps --locked -- -D warnings` が通った (警告 0)。ホストで `bash -n async-setup.sh`・`scripts/check-settings-registry.sh`・`scripts/check-proxy-routes.sh` が通り、`apps/ai-worker/tests/test_remote_config_keys.py` の 5 件が通った。
- `scripts/check-doc-links.py` は、段の終わりに壊れたリンク 1 件を報告した。remaining.md の索引の 41 番が、見出し `127.0.0.1:6900` の slug (`1270016900`) と違う綴り (`127001-6900`) を指していて、81819ec1 で入った段 6 の変更が原因だった。44965b9c で直し、233 ファイル・壊れたリンク 0 になった。
- この段はフロント (lint・`tsc -b`) を触っていない (差分は `apps/backend-rs`・`apps/ai-worker`・`async-setup.sh`・`docs`) ので流していない。
- 全件のテスト (`cargo test --lib`・vitest) は省略した (所有者の指示。GitHub の CI が使えなくなったので、全件は省いてよいと言われている)。各実装役は絞り込んだ試験を流している。SE-39・SE-40 は `common::converter`・`converter_sandbox`・`hwaccel`・`ffmpeg_worker`・`image_upscale_worker` を含む `common::`・`workers::` の 489 件、SE-41 は `stdio` の 7 件、SE-42 は `ai_chat` の 236 件、SE-43 は `rag_index_worker` の 61 件、SE-38 は `convert_broker` の 12 件と `async-setup.sh` を読む試験のモジュールの 372 件、SE-29 は `smb::` の 9 件が通った。81819ec1 で足した試験の結果は、仕上げ役は流し直していない。
- SE-40 の `image_upscale_worker` の試験 `the_model_runs_in_the_mounts_it_is_given` は、バイナリがコンテナの既定の場所に無いので skip になる。`AI_IMAGE_UPSCALE_BINARY`・`AI_IMAGE_UPSCALE_MODEL_DIR` で `/srv/rag-data/tools/realesrgan-ncnn-vulkan` を指して実行し、通るのを確かめた。
- 実機 (dev に入れ替えた後) での確かめと、`async-setup.sh` を流しての確かめは流せていない (下)。SE-38 の `PrivatePIDs` は、ユニットの文字列の検査までで、別ユニットのプロセスからシグナルが届かないことは観測していない。SE-29 は生成した smb.conf と `testparm` の実効値までで、smbd を動かして `become_root` の再試行を再現する確認はしていない。

### 気づいた別の問題

- **realesrgan-ncnn-vulkan (dev に入っている版) は、CPU の指定 (`-g -1`) に `invalid gpu device` と答えて終わる** (SE-40 の読みで見つけた)。root で全てのデバイスが見える状態でも同じで、この段より前からの欠陥である。`binary_device_arg` が Cpu のときに渡す `-g -1` が使えず、`AI_IMAGE_UPSCALE` の CPU 指定は動かない。別件として直す。
- **dev の realesrgan は Vulkan の llvmpipe (ソフトウェア) を選ぶ**。root で自動のときに、小さな画像で `vkWaitForFences failed -4` を出す実行が 1 回あった (試験経由の nobody の実行は通る)。GPU の ICD がコンテナに無いためと思われるが、確かめていない。
- **GPU 周辺のライブラリ (OpenCL など) を使いうる変換器 (ImageMagick・LibreOffice など) は、私有の `/dev` では CPU に落ちる** (SE-40)。今のところ試験にも実機にも影響は見ていない。
- **マウント名前空間を作れない環境 (非 root・`CAP_SYS_ADMIN` なし) では、私有の `/dev` は作れず、groups だけが外れる** (SE-40)。ノードが 0666 のままなら開ける。`mount_namespaces_work` の失敗のログには、GPU のノードも見える旨を足した。
- **私有の `/dev` に `/dev/pts`・`/dev/ptmx` は入れていない** (SE-41)。変換器と同じで、pty を使う MCP サーバーは動かない。必要になったら devpts の `newinstance` を足す。
- **`a_stdio_server_does_not_run_as_root` が、並列で流した 1 回だけ、サーバーの fd に 0 1 2 のほかに 3 を見て落ちた** (SE-41)。その後 200 回近く流して再現せず、原因は特定できていない。並列の別の試験が絡む競合の疑いで、直す前のコードでも起きうるかは未確認。
- **rag-system-dev では `/dev/mqueue` が、コンテナ自身の IPC 名前空間ではなく別の名前空間の mqueue をマウントしている** (SE-39。master:16 の bind)。コンテナの中の `mq_open` で作った queue が `/dev/mqueue` に出ないので、mqueue の残りはファイルで見ても分からず、名前を指定した `mq_open` で確かめる。
- **`AI_EDIT_BACKUP_DIR` と object のプールの下の `ai_backups` には `prepare_private_dir` を掛けていない** (SE-42)。置き場の先が symlink の場合は `create_dir_all` が辿る。運用者の設定か root 所有のプールの下という前提である。`.bak` のモードは、元ファイルの mode を写すものから 0600 に変わった (復元は root の手作業なので影響は無い)。
- **`.claude/worktrees/agent-aa51d3f19ffef4b31` に古い `safety.rs` の写しが残っている** (SE-42)。作業ツリーの外の残骸で、触っていない。
- **メディア・埋め込みの HTTP クライアントにも redirect の方針が無い** (SE-43)。`workers/media_jobs.rs` の内部 API クライアント (内部トークンを付ける宛先は自分のバックエンド)・`common/embedding_native.rs` の埋め込みクライアント・`workers/rag_index_worker/whisper.rs` の起動待ち (`reqwest::Client::new()`、トークンは付けない) である。同じ型の抜けなので、段 9 の共通部品 7 を触るときに合わせて見る。
- **FUSE が uid 0 を、持ち主・ACL の判定なしで通す点はそのまま** (SE-29。`attr.rs`・`def.rs`・`inode.rs`)。今回は smb.conf で再試行を止めただけで、将来 smbd に別の root 再試行が増えると同じ穴が戻りうる。plan の代案 (FUSE が uid 0 を通す範囲をバックエンド自身の要求に絞る) は行っていない。
- **同じ uid のサービスが互いの `/proc` を見られない状態は、rag-ai のユニットどうしに限る** (SE-38)。ほかに同じ uid を共有する組があるかは調べていない。
- **ホストの python3 には numpy が無く、`apps/ai-worker/tests` のうち `ai_worker_common` だけを読む試験しか流せない** (SE-15)。`test_gpu_selection.py` などは集めるときに落ちる。

### 次のセットアップで確かめること

dev の rag-backend は再起動もデプロイもしていない。dev の変換器・MCP・索引ワーカーは、次のデプロイまでこの段の直しが入っていない。`async-setup.sh` は流していない。

- **SE-39**: 変換中 (動画のサムネイル生成など) に `readlink /proc/$(pgrep -n ffmpeg)/ns/ipc` と `/proc/$(systemctl show -p MainPID --value rag-backend)/ns/ipc` が違う値であること。journal に「a mount namespace and an IPC namespace for the converters cannot be made」が出ていないこと (LXD の版によって `CLONE_NEWIPC` が拒まれると、変換器はバックエンドのマウントと IPC のまま動く)。変換中に `nsenter -m -t <ffmpeg の pid> findmnt /dev/mqueue` で mqueue が張り直されていること。`find /run /dev -maxdepth 3 -type d -perm -0002` で `/run/lock` のほかに誰でも書けるディレクトリがあるか (あれば変換器からはワークスペースに見える)。`awk 'FNR>1 && $8>=3000000 && $8<3004096' /proc/sysvipc/shm` と `ls -ln /dev/mqueue /run/lock` で、プールの uid の残り物が増えていないこと。変換器の通常の動作 (ffmpeg・ImageMagick・exiftool・realesrgan・GPU の hwaccel) が、IPC 名前空間を分けた後も失敗しないこと。
- **SE-40**: 変換器の `/proc/<pid>/mountinfo` に `/dev` の tmpfs と `/dev/null` などの bind だけが見えること。動画を `ffmpeg_convert` でハードウェア変換して成功し、journal に `ffmpeg hardware acceleration: cuda` が出ること (探査が失敗して software になっていたら、`with_gpu` の経路の不具合を疑う)。写真・動画のサムネイル・プレビュー・索引 (ソフトウェアの ffmpeg) と、yt-dlp の後処理 (`ytdlp_post` の ffmpeg・ffprobe) が今までどおり動くこと。`av1_nvenc` の動画プレビューが GPU で作られること。高解像度化 (realesrgan、自動モード) が dev の GPU か llvmpipe で動くこと。GPU が付いた本番の機があるなら、ホストの `lxc config device show` とコンテナの `ls -l /dev/dri /dev/nvidia* /dev/kfd` の記録は、NEEDS-VALIDATION.md の「配備での確かめ方」のとおり所有者が取る (この直しはノードの権限に依らず効く)。
- **SE-41**: stdio の MCP サーバー (`AI_MCP_CONFIG_JSON` に transport が stdio のもの) を 1 つ設定し、ツール一覧の取得とツール呼び出しが通ること、サーバーの中で `ls /dev` が最小の名前だけになること。コンテナに `unshare` (util-linux) と `/bin/sh` があり、`/run` が root で書けること (dev では確認済み)。
- **SE-42**: dev で `RAG_DATA_DIR` (`/srv/rag-data`) の下の `ai_backups` が root 所有・0700 で作られること。dev は object のプールが既定なので、プールの無い構成 (`FS_BACKENDS` に fs だけ) で AI の編集を 1 回承認し、`/srv/rag-data/ai_backups/<uuid>/*.bak` と `index.jsonl` が 0600 で書かれ、`/tmp/rag_ai_edit_backups` が作られないこと。
- **SE-43**: dev の rag-index-worker.service を入れ替えた後、OCR (yomitoku) と `api/ai/load`・`unload` が通常どおり成功し、索引のログに 3xx 由来のエラーが出ないこと。
- **SE-15**: 次のセットアップ後、rag-clip・rag-yomitoku・rag-face の journal に `Failed to fetch remote config` が増えていないこと。管理画面で OCR・顔検出・類似写真・意味検索のスイッチと OCR の装置を変えると AI ワーカーに反映されること (5 キーが引き続き採られること)。
- **SE-38**: `systemctl show -p PrivatePIDs,User rag-llama-embedding rag-yomitoku rag-face rag-clip rag-whisper rag-index-worker` が、どれも `PrivatePIDs=yes` であること。ollama は `PrivatePIDs=no` のままであること。全ユニットが起動すること (特に rag-llama-embedding の `ExecStartPost` の curl での待ち・rag-whisper の `ExecStartPre=+nft` と whisper-server の子プロセスと変換 broker への接続・GPU を使う rag-clip・rag-face・rag-yomitoku の CUDA・NVML の空き VRAM 選択)。rag-face の中から rag-llama-embedding の主プロセスが見えないこと (`nsenter -t <rag-face の MainPID> -p -m ps` に llama-server が出ない)。`ss -ltnp 'sport = :6900'` の持ち主が rag-llama-embedding の cgroup であること。
- **SE-29**: `FS_SMB_ENABLED=true` の dev で `configure_samba` が通り、`/etc/samba/smb.conf` の `[global]` に 4 行が入り、smbd が再起動して active になること。コンテナの `testparm -sv` で 4 つとも No と出ること。可能なら、読めるだけの利用者 B が smbclient で他人のファイルの時刻と HIDDEN 属性を変えようとして `NT_STATUS_ACCESS_DENIED` になり、持ち主 A が FUSE から見た時刻と `user.DOSATTRIB` が変わらないこと。持ち主自身が SMB で mtime を変えられること、通常のファイルの作成・書き込み・削除が SMB から従来どおりできること。

## 段 7: Collabora と Caddy (2026-10-13)

SE-51・SE-52・SE-53 の 3 件を直した。3 件とも要確認で、blocked・partial の件は無い。
ただし SE-53 は、直した結果のうち「文書の中身がエンジンに取得させる動き」を実際に拒むところまでは再現できていない (下の「partial の件」ではなく「テスト」に書いた限界)。
要確認の件なので、欠陥が出るのを先に見てから直した。
SE-51 は、直す前に生成した Caddyfile を dev の Caddy 2.6.2 に載せ、上流をスタブにして、`POST /cool/get-thumbnail` と `/cool/get-thumbnail/png` がそのまま上流に届くのを見た。`/cool/convert-to/../ws` や `/cool/convert-to%2f..%2fclipboard` も届いた。
SE-52 は、dev の coolwsd (`COLLABORA_IMAGE` と同じ像) を docker の公開ポート越しに既定の設定で試し、`POST /cool/convert-to/pdf` が PDF を返すのを見た (送信元が docker のゲートウェイで、既定の `net.post_allow` の 172.16/12 に入る)。
SE-53 は、coolwsd の起動ログ (Adding trusted LOK_ALLOW host) で、直す前の取得先が 192.168/16・172.16/12・10/8・localhost・ループバックなど 14 件あるのを読み、回帰の試験 2 本が直す前に落ちるのを見た。

3 件は同じ根の続きである。公開サイトの Caddy は `/cool*` を丸ごと coolwsd に中継し、coolwsd は WOPI を通らずに文書を受ける REST (convert-to・get-thumbnail など) を送信元のアドレスでしか絞らない。Caddy と docker を通った要求の送信元は private に見えるので、アプリの認証も WOPI のトークンも無しに、Office エンジンに任意の文書を開かせて描かせられる。
SE-51 が Caddy の入口、SE-52 が coolwsd の REST の送信元、SE-53 が文書の中身が指す外部データの取得先とコンテナの出口を閉じる。
3 件を重ねて、Caddy が閉じ損ねても coolwsd が拒み、coolwsd が通しても出口が閉じている形にした。

決めること 5 (PLAN の「着手前に決めること」) は、推奨の案のとおり、拒否リストでなく許可リストにした。推奨と違う点は 3 つあり、理由は下に書いた。

- **SE-51・SE-52 (照合を復号後の整理していないパスで行う)**: PLAN の「許可リスト」の中の選び方である。Caddy の `path` マッチャは整理した後のパスを見るので、`/cool/convert-to/../ws` が許可の `/cool/ws` に当たったうえで、coolwsd には整理しない綴りのまま渡る。そこで許可表の照合は `vars_regexp` で `{http.request.uri.path}` (復号した、整理していないパス) に対して行い、`.` と `..` の段・隠しファイル・`/browser/<ハッシュ>/admin*` (大文字小文字を問わない) は許可より先に 403 にする。`/hosting/capabilities` は、アプリが使わない (クライアントの bundle.js・global.js にも、実際に開いて数えた要求 207 件にも無い) ので通さない。
- **SE-53 (`lok_allow` は WOPI ホストだけ)**: PLAN の行は許可リストを「WOPI ホストと Caddy のゲートウェイだけに明示する」と書く。`lok_allow` はゲートウェイを入れず、WOPI ホストだけにした。WOPI ホストは coolwsd が `storage.wopi` から暗黙に加えるので、添字なしと 0〜7 の全部を何にも一致しない値 `a^` で上書きするだけで足りる。`a^` にしたのは、空の値の扱いが確かめられず、`0.0.0.0/32` は Linux でループバックに届くため。REST の送信元 (`post_allow`) は SE-52 でループバックだけにしてあるので、ここにもゲートウェイは加えていない。
- **SE-53 (office の出口の規則は独立の nft の表)**: 規則は DOCKER-USER でなく、ガードの `static.nft` に別の表 `inet rag_office_guard` として置いた。コンテナ自身のアドレス宛 (host-gateway の先) は forward (DOCKER-USER) を通らず input を通るので、input と forward を両方持つ自前の表が要る。既存のガードの読み込みと起動の確認 (`start_loopback_guard`) に乗せた。

| SE | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SE-51 | 19b1af5b | Collabora への中継を、拒否リスト (`CADDY_BLOCKED_PATHS`、危険な名前 7 つだけを 403) から許可リスト (`CADDY_COLLABORA_ALLOWED`) に替えた。`caddy_proxy_handle` の collabora の枝は、`/browser`・`/hosting`・`/cool` の handle の中に route を作り、(1) `CADDY_COLLABORA_DENIED` (`.` と `..` の段・隠しファイル・`/browser/<ハッシュ>/admin*`) を先に 403、(2) 許可表 1 行ごとに method と `vars_regexp {http.request.uri.path}` の名前つきマッチャ+`reverse_proxy`、(3) 最後に `respond 403`、とする。許可表は 6 行 (`GET,HEAD /hosting/discovery`・`GET /cool/ws`・`GET,POST /cool/clipboard`・`POST /cool/<WOPISrc>/insertfile`・`GET,HEAD /cool/<WOPISrc>/download/<id>`・`GET,HEAD /browser/<hex>/` 以下の静的資材)。版が上がって増えた入口も閉じたままになる。回帰の試験を 2 つ足した。`collabora_is_proxied_to_the_allow_list_only` は script の関数から 3 つの handle を作って構造と表の形を見る。`a_real_caddy_passes_what_the_collabora_client_asks_for_and_nothing_else` は実際の Caddy (2.6 以降。無ければ skip) をスタブの上流の前に立て、アプリの入口 11 件が届き、REST・管理・整理がずれる綴り 48 件が 403 になるのを見る。`scripts/check-proxy-routes.sh` に許可表の検査 (行の形・経路の下にあること・アプリの入口 8 件が通ること・危ない綴り 39 件が通らないこと) を足した | `async-setup.sh`、`common/app_config.rs`、`scripts/check-proxy-routes.sh` |
| SE-52 | 5e6b4de7 | SE-51 で Caddy 側は閉じたので、残りの coolwsd 側の `net.post_allow` を閉じた。compose の collabora の `extra_params` を `collabora_extra_params` 1 か所に出し、`net.post_allow.host` の添字 0〜7 の全部をループバック (`127.0.0.1/32`、添字 1 だけ `::1/128`) に上書きした。上書きは添字ごとなので、既定の 5 件より多く書き、版が上がって増えた既定も閉じたままにする。アプリはこの REST を呼ばない (WebSocket・insertfile・download・clipboard は `post_allow` の対象でない) ので、coolwsd 側のもう 1 枚の壁になる。dev の同じ像で、直した引数だと convert-to・get-thumbnail・extract-link-targets・render-search-result が 403、`/hosting/discovery` は 200。表計算を headless Chrome で読み取りで開いて、WebSocket・書き出し・画像の挿入が 200 のまま (拒否 0 件)。回帰の試験 `collabora_post_allow_is_loopback_only` は、script から関数を取り出して動かし、添字の連番・値がループバックだけ・8 件以上・ssl の 2 項目・compose がこの関数を通っていることを見る。`check-proxy-routes.sh` にも同じ形の検査を足した (値を `10.0.0.0/8` にした変異と件数を減らした変異で NG になるのを見た) | `async-setup.sh`、`common/app_config.rs`、`scripts/check-proxy-routes.sh`、`docs/architecture.md` |
| SE-53 | cd67077d、1553a67a | (1) `net.lok_allow` (文書の中身が出させる取得先。イメージの既定は 192.168/16・172.16/12・10/8・ループバック・localhost で、`net.post_allow` の host と WOPI ホストも暗黙に加わる) の添字なしと 0〜7 を `a^` にし、`net.post_allow[@allow]=false` で REST の host が取得先に加わるのを外した。直した後の実効値は `a^` と WOPI ホストだけ。(2) SE-52 の取りこぼしを同じ commit で直した: 添字なしの `net.post_allow.host` は `host[0]` と別の鍵で、既定の `192.168.0.0/16` が残り、docker が 192.168.x のブリッジを作った配備では convert-to・get-thumbnail が 200 を返した (dev で 192.168.201.0/24 のブリッジ越しに、直す前 200・直した後 403)。添字なしの鍵もループバックにした。(3) セットアップが `ragstack_office` を作り (compose は external)、ブリッジ名を知って、ガードの `static.nft` に `rag_office_guard` 表を足した。ブリッジから来る新しい接続は、アプリのポート (`FS_WOPI_CALLBACK_URL` のポート) をこのコンテナ自身のアドレス宛にだけ通し、それ以外の input と forward は reject する。dev の実ブリッジに表を入れ、host-gateway:28080 は届き (HTTP 403)、別のポート・LXD ブリッジ・外 (1.1.1.1:80) は閉じ、Collabora の WebSocket で WOPI の CheckFileInfo と GetFile を通して文書が開くことを見てから表を外した。1553a67a は確認役の指摘 2 件への対応で、docker が引けないとき `rag_office_guard` が `static.nft` から黙って消えうる件を `write_loopback_guard` の `require` で止め、WOPI ホストが別の機械の名前のときの名前解決を `wopi_host_address` と compose の `extra_hosts` で解いた (下の「確認役の指摘」)。回帰の試験は `collabora_external_data_is_closed`、`the_office_network_only_reaches_the_app_port`、1553a67a の `the_office_table_follows_the_wopi_url`・`the_office_network_is_required_where_it_has_been_made`。`logging.rs` の `println` 許可表に、SE-51 の試験が足した `eprintln` 1 件が無く `cargo test --lib` の `source_tree_logs_through_tracing_not_the_console` が落ちていたのも足した | `async-setup.sh`、`common/app_config.rs`、`common/logging.rs`、`scripts/check-proxy-routes.sh`、`docs/architecture.md` |

### 確認役の指摘

実装役の返却に、確認役の指摘が 4 件あった。直したのが 3 件、退けたのが 1 件、先送りが 1 件 (SE-51 の 2 件目) である。

- **SE-51/1 (plan の SE-52 が ⬜ のまま、research の SE-52 の節が古い根のまま)**: 退けた。確認役が見たのは 19b1af5b の時点で、5e6b4de7 が plan の SE-52 を ✅ にし、research の節を外した。今のツリーでは両方とも済んでいる。
- **SE-51/2 (19b1af5b のコミットメッセージの「45 件」が、試験の denied の一覧の件数と合わない)**: 実在した。push 済みのメッセージは直さない。19b1af5b の時点の一覧を数え直すと **48 件** (allowed は 11 件) で、上の表の SE-51 の行は 48 件と書いた。`check-proxy-routes.sh` の「危ない綴り 39 件」は別の表 (grep の検査) の数である。コードと文書には誤りが無い。
- **SE-53/1 (docker が引けないと `rag_office_guard` の表が `static.nft` から黙って消え、再起動後は表が無いまま Collabora が出口を持つ)**: 実在した (1553a67a)。`office_network_bridge` は docker が無い・止まっている・`ragstack_office` が引けないときに空を返し、`write_loopback_guard` はそれを空の表として書いていた。`start_loopback_guard` の確認は `static.nft` に表があるときだけ見るので、この経路は検出されない。`write_loopback_guard` に引数 `require` を足し、`guard_office_table_for_setup` が require のときブリッジが引けなければ `die` する。require で呼ぶのは `write_loopback_guard_early` と `write_systemd_services` で、どちらも並列の段 (`write_support_compose`) のあと。確認役の「初回は docker のインストール前に走るので空で正しい」は誤りで、`install_docker` も `write_support_compose` も早い段で済んでから呼ばれる。`install_ollama` (並列の段) の呼び出しは `ragstack_office` を作るジョブと並ぶので require を付けず、従来どおり空でよい。ai ノードは対象外。
- **SE-53/2 (WOPI ホストが別の機械の名前のとき、docker の名前解決が forward の reject に当たって名前が引けない恐れ)**: 実機では確かめていない (別の機械を名前で指す構成が dev に無い)。ただ、docker の組み込み DNS の上流への問い合わせはコンテナ側の netns から出るので、forward の `ct state new reject` に当たりうる。確かめられない分、名前解決を要らなくする案にした (1553a67a)。`wopi_host_address` (`getent ahostsv4` の先頭 1 つ、ループバックは除く) を compose と guard の両方が使い、WOPI ホストが `host.docker.internal` でも IPv4 リテラルでもなく解決できるとき、compose の collabora の `extra_hosts` に「名前:アドレス」を足し、guard の forward もその 1 つだけにした。既定の構成 (`host.docker.internal`) では何も変わらない。
- **SE-53/3 (試験が `guard_office_table_for_setup` と `office_network_bridge` を呼ばず、ポートの取り出しを壊しても落ちない)**: 実在した (1553a67a)。`run_setup_function` を `setup_function_text` と `run_setup_functions` (複数の関数と差し替えの前置き) に分け、新しい試験 `the_office_table_follows_the_wopi_url` が、ブリッジ・getent・die・log を差し替えて動かす。既定の URL は 28080 で forward なし、https でポート無しは 443、http でポート無しは 80、userinfo 付きの別の機械はその 1 つのアドレスだけ forward され 127.x は入らない、引けない名前は WARNING のみ、ブリッジ無しで require 無しなら空・require ありなら止まる、ai ノードは止まらない、を見る。ポートとホストの取り出しは python の `urlparse` の `wopi_callback_target` に出し、userinfo や IPv6 リテラルが host に混ざらない。

### テスト

- 段の終わりの検査 (仕上げ役): コンテナ (rag-system-dev) で、HEAD 1553a67a に対して `cargo check --bins --locked` と `cargo clippy --all-targets --no-deps --locked -- -D warnings` が通った (警告 0)。ホストで `bash -n async-setup.sh`・`bash -n scripts/check-proxy-routes.sh`・`scripts/check-settings-registry.sh`・`scripts/check-proxy-routes.sh` が通り、`./async-setup.sh settings --toml` の出力が `docs/settings-reference.toml` と一致した。`scripts/check-doc-links.py` は 233 ファイル・壊れたリンク 0 件だった (prs の節を足す前)。
- この段はフロント (lint・`tsc -b`) を触っていない (差分は `apps/backend-rs`・`async-setup.sh`・`scripts/check-proxy-routes.sh`・`docs`) ので流していない。
- 全件のテスト (`cargo test --lib`・vitest) は省略した (所有者の指示。GitHub の CI が使えなくなったので、全件は省いてよいと言われている)。各実装役は絞り込んだ試験を流している。SE-51 は新しい 2 件 (実際の Caddy 2.6.2 を起動し、skip でないことも確認)、SE-52 は `common::app_config` の 19 件、SE-53 は `common::` の 336 件 (失敗 0・無視 2) と `collabora_`・`the_office_network`・`the_support_services`・`the_setup_table` の 8 件が通った。1553a67a で足した試験の結果は、仕上げ役は流し直していない。
- SE-51: dev の Collabora (固定の像) の前に、生成した Caddyfile の Caddy 2.6.2 を立て、headless Chrome で表計算を読み取りで開き、書き出し (downloadas) と画像の挿入 (insertgraphic) まで試した。クライアントの要求 207 件 (`WS /cool/ws`・静的資材・`/cool/<WOPISrc>/download/<id>`・`POST /cool/<WOPISrc>/insertfile`) は全部 200 で、許可表に落ちて 403 になったものは 0 件だった。スタブの上流での約 60 件の探りは、許可の想定が上流に届き、拒否の想定が全部 403 になった。
- SE-52・SE-53: 実際の coolwsd で、既定と直した引数の応答 (REST の 200 が 403) と起動ログの実効値 (`LOK_ALLOW`・`post_allow`) を比べた。ダミーの WOPI ホストを立てて、直した引数の coolwsd に WebSocket で load を送り、CheckFileInfo と GetFile を通して文書が開くこと (success) も見た。`nft -c -f` で生成した表の構文を dev で検査した。
- **流せなかったもの**: SE-53 の WEBSERVICE・リンク画像は、`convert-to` で取得そのものが起きる様子を作れなかった (直す前の既定でも、ダミーの待ち受けに要求が届かなかった)。取得が実際に拒まれることは実効設定の読み取りまでで、取得の挙動の前後比較はできていない。読み込み時の取得が読み取り専用でも起きるか (共有の訪問者に広がるか) も未確認。SE-51 の Caddy の `vars_regexp {http.request.uri.path}` は 2.6.2 で確かめた。本番の Caddy は 2.7 以降 (`proxy_protocol` の listener wrapper が要るため) で、手元には無い。`async-setup.sh` は流していない (所有者の指示)。実機のブラウザでの確認は、dev に入れ替えていないので流していない。

### 気づいた別の問題

- **SE-52 の取りこぼしを SE-53 で見つけた**: 添字なしの `net.post_allow.host` は `host[0]` と別の鍵で、既定の `192.168.0.0/16` が残っていた。SE-52 の試験は docker のゲートウェイ (172.x) でしか見ていなかった。上の表のとおり cd67077d で直した。
- **SE-51 の試験が足した `eprintln` が `logging.rs` の `println` 許可表に無く、`cargo test --lib` の `source_tree_logs_through_tracing_not_the_console` が落ちていた**。HEAD に残る前に cd67077d で許可表に足した。この段で入った失敗で、前からのものではない。
- **coolwsd が WOPI ホスト (アプリ自身、`host.docker.internal:28080`) を外部データの取得先に暗黙に加えるのは残る**。アプリが認証なしで返す GET があれば、文書の中身からそれを読みうる。Caddy 側のアプリのポートの扱いは SE-14 の規則 (`X-Rag-Proxy`) の範囲で、ここでは手を付けていない。
- **`COLLABORA_IMAGE` を上げて coolwsd の既定の `net.post_allow` の件数が 8 を超えると、9 件目以降は開いたままになる**。いまは `async-setup.sh` のコメントと architecture.md に「版を上げたら件数を確かめる」と書いただけで、機械の検査は無い (イメージが手元に無い CI では見られない)。
- **`write_loopback_guard` の `static.nft` の組み立ては、古い版が置いた `rag_office_guard` 表を消さない**。office のネットワークが無くなった配備では表が残りうる。今の配備には起きない。
- **dev の Vite (`apps/frontend-web/vite.config.ts`) の `/browser`・`/hosting`・`/cool` の中継は許可表を持たない** (dev 専用の素通し)。`check-proxy-routes.sh` は経路の一致だけを見る。dev の Caddy (`/etc/caddy/Caddyfile`) は古い生成物で、`/cool*` の拒否表も `X-Rag-Proxy` も無い。次のセットアップで新しい形になる。
- **dev の共有 Collabora に、読み取りで開いた表計算のセッションと、書き出し・画像挿入の要求を送った**。書き込みは無く、ファイルは変わっていない。dev のコンテナのディスクは 99% (空き 18GB) だった。

### 次のセットアップで確かめること

dev の rag-backend は再起動もデプロイもしていない。`async-setup.sh` は流していない。dev の Caddy・Collabora・ガードは、次のセットアップまでこの段の直しが入っていない。

- **SE-51 (Caddy)**: 生成された `/etc/caddy/Caddyfile` の `/browser*`・`/hosting*`・`/cool*` の handle が `route { @..._denied ... respond 403 / @..._N ... reverse_proxy @..._N / respond 403 }` の形になっていること。`caddy validate` が通り、reload が成功すること (本番の Caddy は 2.7 以降。`vars_regexp {http.request.uri.path}` と method の名前つきマッチャが通るか)。公開サイトの口 (`APP_SERVICE_PORT`) に対して、`POST /cool/get-thumbnail`・`/cool/convert-to/pdf`・`GET /cool/getMetrics`・`/cool/adminws`・`/hosting/capabilities`・`/browser/<hash>/admin/admin.html`・`POST /cool/convert-to/../ws` が 403 になること。`GET /hosting/discovery` が 200 になり、`/system/office-status` が operational を返すこと。
- **SE-51 (実機のブラウザ)**: Office のプレビュー (docx・xlsx・pptx) を開いて、読み込み・編集・保存・ダウンロード (PDF の書き出し)・画像の挿入・コピー&貼り付けがそれまでどおり動くこと。F12 のネットワークに 403 が混ざっていないこと (許可表から漏れた入口が無いか。特に Writer・Impress で増える静的資材と、版のハッシュが hex 以外の像で更新したとき)。共有の公開ページから Office を開いたときも同じ。
- **SE-52・SE-53 (coolwsd)**: 生成された `/opt/rag-system/deploy/support-services/docker-compose.yml` の collabora の `extra_params` に、ssl の 2 項目と `--o:net.post_allow.host[0]`〜`[7]`・添字なしの `net.post_allow.host`・`net.lok_allow` の添字なしと `[0]`〜`[7]`・`net.post_allow[@allow]=false` が入っていること。`docker compose` で collabora が再作成されて healthy になること。起動ログ (`docker logs ragstack-collabora-1`) の Adding trusted LOK_ALLOW host が `a^` の行と WOPI ホスト (`host.docker.internal`) の 1 行だけで、192.168.0.0/16・172.16.0.0/12・10.0.0.0/8・localhost・127.0.0.1/32 が無いこと。
- **SE-53 (ネットワークとガード)**: `docker network inspect ragstack_office` が成功し、compose が external で使えていること (既存の compose 作成のネットワークをそのまま使うので、network の設定の違いで up が止まらないこと)。`nft list table inet rag_office_guard` に input と forward の 2 つの chain があり、`iifname` が office のブリッジ (`office_network_bridge` の出力、既存なら `br-<id の先頭 12 文字>`) であること。`systemctl status rag-loopback-guard` が成功し、`restart`・`stop` で表が消え、起動で戻ること。docker が止まっているときにセットアップが `die` で止まること (`write_loopback_guard_early` と `write_systemd_services`)。
- **SE-53 (Collabora の実機)**: ブラウザで Office 文書 (表計算・文書) を開いて編集・保存・画像の挿入・書き出しが動くこと (WOPI の戻りがアプリのポートだけで通ること)。Collabora のログに WOPI 接続の失敗が無いこと。`FS_WOPI_CALLBACK_URL` を `host.docker.internal` 以外 (別の機械の名前や IP) にしている配備では、そのホストが引けて `extra_hosts` と forward の `ip daddr` に入ること (引けないとセットアップのログに WARNING が出る)。
- **イメージの更新時**: `COLLABORA_IMAGE` を上げたら、`/browser/<ハッシュ>` の形 (`init-uri-prefix`) と `/cool/ws` の経路が変わっていないこと (`a_real_caddy_passes_...` の許可の例を実機の要求に合わせ直す)、coolwsd.xml の `net.post_allow` と `net.lok_allow` の host の数が 8 件以下か、起動ログの LOK_ALLOW に `a^` 以外が増えていないこと。

## 段 8: AI チャットと RAG (2026-10-13)

SE-16・SE-31・SE-32・SE-33・SE-34・SE-76・SE-78・SE-67 の 8 件を直した。8 件とも要確認で、blocked・partial・not_a_defect の件は無い。
要確認の件なので、回帰の試験を先に書き、直す前のコード (または直しだけを一時的に外した状態) で欠陥が出るのを見てから直した。
SE-16 は、metadata が後から身元のキーを上書きする動きと、点 id を見ない検索の動きに一時的に戻した試験 2 本が落ちた (payload の uuid が `u-target` になり、運び役向けの id のヒットが通った)。
SE-31 は、承認した委任の子が行を呼び続け、強制ログアウトのあとも要求が 2 件から 6 件に増えた。
SE-32 は 3 本が落ちた (カードと違うサーバーへ解決される・素の公開名の持ち主が歩く順で入れ替わる・signature が 64 回で 50 通りに割れる)。
SE-33 は別の行のターンで承認したカードの結果が渡った。SE-34 は `inputs` の形でカードが `None` になった。
SE-76 は成功の結果に `u:p@` 付きの `Search URL` が出た。SE-78 は停止後のカードが `Physical file not found` まで進んだ。
SE-67 は 20 万行のファイルに 200 行の SEARCH を渡すと、上限なしで約 7 秒走って「見つかりません」まで進んだ。

8 件は、AI チャットの「利用者が承認した操作」と「利用者の書いた派生データ」が、承認した本人の意図や索引の身元の外へ届く件の続きである。
承認した操作の縛り (SE-31・SE-32・SE-33・SE-34・SE-78) は、カードを承認したあとの実行が、承認の時点で見た対応・止めた状態・結果の宛先・読みの分類と食い違う件だった。
SE-31 は、承認した task_delegate の子がログアウトで止まらない件、SE-32 は、MCP のカードが公開名だけで可変の名前表を引き直す件、SE-33 は、結果が名指しした行でなくターンの行のモデルへ渡る件、SE-34 は、run_code の別名キーが読みの分類を外れる件、SE-78 は、変換の停止スイッチを承認時に見直さない件である。
外へ出る物と入る物 (SE-16・SE-76) は、利用者が書ける frame-captions の metadata が索引の点の身元を上書きする件と、web_search の成功結果が SearXNG の内部アドレスを配る件である。
重い走査 (SE-67) は、edit_file_replace の照合が共有の tokio ワーカーの上で上限なしに走る件である。

決めること (PLAN の「着手前に決めること」) は、この段の件には含まれない。方針の表と違う実装が 3 つある。

- **SE-16 (metadata から検索が補うキーも外す)**: PLAN は finalize_units で予約キーを後から書く形と、検索側の点 id の突き合わせの 2 つだった。両方入れたうえで、検索が補う・まとめに使う `source_key`・`path`・`indexed_path`・`current_filename`・`current_path` も metadata から外した。`source_key` を入れると他の点の候補を押しのけられ、同じ経路で候補の差し替えができるため。
- **SE-76 (出所で断つ)**: PLAN は「`search_url` を外し、モデルへの tool メッセージと承認したカードの応答にも見出し落としを掛ける」だった。`searxng_search_payload` が検索の URL を返さない形にして、要約の `Search URL` の行と `structuredContent.search_url` を出所で作らなくしたので、見出し落としの掛け足しは要らなくなった。`runtime.rs` の見出し落としは、古い保存済みトレース向けにそのまま残した。
- **SE-32 (持ち主でない側は常に接尾辞付き)**: PLAN の表は、カードの結び付けと順序に依らない公開名・signature だった。同じ識別子に潰れるサーバー (「メール」と「カレンダー」はどちらも `server`) では、設定の名前が最小のものだけが素の公開名を持ち、ほかは常に接尾辞付きにした。持ち主が発見に失敗した回に、もう一方が素の名前を取って別のサーバーへ移る経路を、順序の固定だけでは塞げないため。

| SE | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SE-16 | 1e0e4267 | 利用者が書ける frame-captions の単位の metadata が、索引の点のペイロードの `uuid`・`owner_uid`・`acl_principals` などを後から上書きできた (別のファイルの uuid の点を作って検索の候補に載せる)。(1) 索引ワーカーは、点のペイロードを組む処理を `finalize_units` から `unit_point_payload` に切り出し、単位の metadata を先に入れて、身元のキー (`uuid`・`filename`・`unit_index`・`unit_type`・`modality`・本文系・`owner_uid`・`acl_principals`・`timestamp`・`schema_version`) を後から書く。検索が補う `source_key`・`path`・`indexed_path`・`current_filename`・`current_path` は metadata から外す。`caption_*`・`frame_*`・`ocr_*`・`chunk_*` などは従来どおり載る。(2) 点 id の式を `common::qdrant::rag_point_id` の 1 か所にまとめ (worker の `make_point_id` はこれを呼ぶ)、`score_dense_hits` が `point_id_matches_payload` で、payload の `uuid`・`unit_index`・`unit_type` から作り直した id とヒットの id を比べ、食い違うもの・id や `unit_index`・`unit_type` の無いものを捨てる。改名後の再インデックスとバッチのキャプション子タスクの再利用分も、同じ `finalize_units` を通る。既存テストのヒットには id を足した | `ai_chat/rag_search.rs`、`common/qdrant.rs`、`workers/rag_index_worker/ingestion.rs`、`workers/rag_index_worker/qdrant.rs` |
| SE-31 | cfd13242、fdfd07a9 | 承認した `task_delegate` の実行 (`execute_operation`) がチャットのターンと同じ止め方に掛かっていなかった。`execute_operation` が `SessionBinding` と `NoAuthBinding` を受け取り、`SessionTurnGuard::acquire(None, uid)` で利用者の下に載せ (`stop_turns_of` が届く)、spawn した中で `bind_turn_to_session` と `run_turn_bound` を通して `execute_pending_operation` を回す。`run_subagent` のループは各段と各道具の前で `turn_stopped` を見て止まり、`execute_task_delegate_operation` は止まっていたら報告を返さずエラーにする (応答は 400、カードは戻るので再承認できる)。確認役の指摘で、子の `dispatch_tool` も実行中に止まるようにした (下) | `ai_chat/runtime.rs`、`ai_chat/subagent.rs` |
| SE-32 | 96c8b88e、9d30bc7a | MCP の承認後の実行 (`McpHost::execute_operation` → `execute_mcp_call`) は、公開名 `exposed_name` だけで可変な名前表を引き直し、カードの `target.server`・`target.tool`・`approval_key` を照合していなかった。名前表は `HashMap` の反復順で作り直され、`allow_tools`・`deny_tools` の並びで `config_signature` も揺れた。(1) `card_matches_mapping` を足し、引き直した対応の server・tool・`approval_key` がカードの値と違えば、またカードがそれらを持たなければ、何も起動せず日本語のエラーで断る (確認役の指摘で `kind` も照合する)。(2) `refresh` はサーバーを名前順に回す。(3) 同じ識別子に潰れるサーバーは、設定の名前が最小のものだけが素の公開名を持ち、ほかは常に接尾辞付き (`plain_name_owners`・`register_discovered_tool`)。(4) `McpServerSpec::to_value` で `allow_tools`・`deny_tools` も並べ替え、signature を安定させた | `ai_chat/mcp.rs` |
| SE-33 | 257f248a、fdfd07a9 | 承認した `read_tool` と `task_delegate` のカードの結果は、カードが名指しした行 (`read_tool` は `arguments.chat_model_id`、`task_delegate` は `arguments.parent_model_id` で null なら既定の行) でなく、続きのターンの `request.model_id` の行のモデルへ渡っていた。`operation_followup` に `runs_on_named_row` を足し、カードの行と続きのターンの行 (`request.model_id`、無ければ既定の行) の id を比べる。違うとき、名指しした行が表に無いときは、結果とエラー文は渡さず、「別のモデル宛てに承認された」旨の固定の文 (日英) と専用の outcome (`withheld`) の system 文だけを渡す。行を名指ししないカード (書き込み・検索など) は従来どおり。名指しした行が表から消えているときは既定の行に落とさず保留にする (利用者が見ていない行へ渡るため)。確認役の指摘で、委任のカードの `parent_model_id` は `run_task_tool` が `selected_chat_model` で解決した行の id にした (下) | `ai_chat/followup.rs`、`ai_chat/runtime.rs` |
| SE-34 | 75068350 | `run_code` のハンドラは入力ファイルを `input_files`・`inputs`・`files` の 3 キーから読むのに、読み取りの分類 `reads_storage` は `input_files` だけを見ていたので、`inputs`・`files` の形ではカードが出ず `tool_reads` も false で `has_read` が立たなかった。ハンドラが読むキーの集合 `RUN_CODE_INPUT_KEYS`・取り出し `run_code_input_paths`・判定 `run_code_reads_inputs` を `run_code.rs` の 1 か所にまとめ、ハンドラ・表示 (`run_code_call_detail`)・`reads_storage` (カードと `has_read` の両方) が同じキーを見る。判定は read ツールの対象と同じ広さで値を読む (入れ子の配列・`path` を持つ object も数える)。空の配列はどのキーでも入力なし | `ai_chat/approval.rs`、`ai_chat/run_code.rs`、`ai_chat/runtime.rs` |
| SE-76 | f8521d94 | `searxng_summary` が 2 行目に `Search URL: <SEARXNG_URL>/search` を書き、同じ値を `structuredContent.search_url` にも入れていた。この要約がモデルへの tool メッセージと承認した `web_search` カードの応答の context になり、失敗文の URL を伏せる処理 (SC-50) も、状態の URL を管理者だけにする処理 (SR-24) も通らなかった。`searxng_search_payload` が検索の URL を返さず `Value` だけを返すようにし (画像検索の呼び出しも合わせた)、要約から `Search URL` の行を、`structuredContent` から `search_url` を外した。`docs/AI_Chat.md` に 1 段落足した | `ai_chat/searxng.rs`、`docs/AI_Chat.md` |
| SE-78 | 8029776d | `ffmpeg_convert` のカードは、承認したときに管理者の停止スイッチ `media_conversion_enabled` を見直さず (確認はカード作成時の `dispatch_tool` とツール一覧だけ)、止めた後でも、止める前に出たカードを承認すれば変換ジョブが始まった (Web の変換 API は 403)。`execute_ffmpeg_operation` の先頭で見直し、止まっていれば `MEDIA_CONVERSION_DISABLED` (「Media conversion is disabled」、カード作成時と同じ文。`tools.rs` の `dispatch_tool` もこの定数に揃えた) で断る。見直しは `execute_pending_operation` の `ffmpeg_convert` の分岐が呼ぶ 1 か所なので、承認クリックの経路 (`execute_operation`) も自動承認も通る | `ai_chat/operations.rs`、`ai_chat/tools.rs` |
| SE-67 | f182382a、918254d7 | `edit_match::locate` は完全一致に外れると strategy 2〜5 がファイルの全開始位置を走査し、作業量が行数 × SEARCH の行数 (anchor はさらに行長の 2 乗) に比例するのに、上限も時間の予算もなく、提案時 (`tools.rs`) と承認後の実行 (`operations.rs`) の両方で `spawn_blocking` に載らず共有 tokio ランタイムのワーカーの上で同期に走った。`locate` に作業量の予算 `WorkBudget` (`MATCH_WORK_LIMIT` = 1600 万単位。開始位置ごとに 1、行の長さ 32 バイトごとに 1、strategy 4 は確保の重さで 4 倍、anchor は Levenshtein のセル数) を付け、尽きたら一致なしでなく `MatchWorkExceeded` を返して部分的な結果を使わず、固定の文 (`EDIT_NOT_APPLIED`) で断る。呼び手は `prepare_edit_replace_text_blocking` で `spawn_blocking` に載せる (`locate` の呼び手は `fs_helpers.rs` の 1 か所)。失敗後のヒント `search_mismatch_hint` も同じ予算で止める。確認役の指摘で、SEARCH 側の trim・窓の課金・ブロックごとの予算・置換の組み立てにも予算が届くようにした (下) | `ai_chat/edit_match.rs`、`ai_chat/fs_helpers.rs`、`ai_chat/tools.rs`、`ai_chat/operations.rs` |

### 確認役の指摘

実装役の返却に、確認役の指摘が 9 件あった。9 件とも実在し、直した。退けたものは無い。

- **SE-31 (子の `dispatch_tool` が実行中に止まらない、fdfd07a9)**: 最初の直しは、子のループが各段と各道具の「前」で `turn_stopped` を見るだけで、走り始めた 1 本の道具は、自分の完了かタイムアウトまで利用者の uid で動き続けた。`dispatch_tool` を `tokio::select!` で `until_turn_stopped()` と競わせ、止まったら道具を drop して `error=stopped` で抜けるようにした。承認した委任の子が SearXNG の応答待ち (60 秒) の `web_search` を走らせている最中にログアウトし、答えが 5 秒以内に返り検索の接続も解放される試験を `runtime.rs` に足した。`select` を外すと失敗した。`SEARXNG_URL` を環境で変える試験は `SEARXNG_ENV_TEST_LOCK` で SE-76 の試験と順番にした。
- **SE-32 (`card_matches_mapping` が `McpToolMapping.kind` を比べない、9d30bc7a)**: 同じ (server, tool) で `kind` だけが違う対応 (同じサーバーの本物の `read_resource` ツールと `resource_read` のメタツール) へ公開名が移ると、カードの引数が別の種類の呼び出しの引数として実行されえた。カードの `target.kind` と今の対応の `kind` も照合し、カードに `kind` が無ければ断る。断る文にも `kind` を出す。`kind` だけ違う対応と `kind` の無いカードの試験を足し、照合を外すと失敗するのを見た。
- **SE-33 (委任の `parent_model_id` が解決済みの行でなく生の `request.model_id`、fdfd07a9)**: 表から消えた id をクライアントが送り続けると、既定の行で動く正当なターンなのに続きの報告が `withheld` になり続けた。`run_task_tool` が `selected_chat_model` で解決した行の id をカードの key と `parent_model_id` に使う。副作用として、`request.model_id` が null の委任の key に既定の行の id が入るようになり、以前の「常に許可」の key は 1 回だけ一致せず、カードが出直る。消えた id・null・正しい id の 3 通りで card から follow-up まで通す試験を `followup.rs` に足した (直す前は失敗)。
- **SE-67 (SEARCH 側の trim、918254d7)**: strategy 2 (`trim_end`)・3・5 (`trim`) の SEARCH 側の行を窓ごとに trim し直す作業が予算に載らず、末尾に 10 万バイトの空白を持つ SEARCH 行で止められなかった。走査の外で 1 回だけの前計算にした。末尾・先頭に 10 万バイトの空白を持つ SEARCH 行と 5 万行のファイルの試験 (5 秒以内) を足した。直す前は 60 秒以上かかり終わらなかった (中断した)。時間を測る試験なので、遅い機械では余裕を見る必要がある。
- **SE-67 (`common_indent` の課金)**: strategy 2 の窓の課金が行数だけで、長い空白行を含む窓の `common_indent` が予算に載らなかった。ファイルの行ごとの `line_cost` の累積和を前計算し、窓の課金を窓の行の長さの合計にした。長い空白行を窓に含み、そのあとで一致するファイルの試験 (制限 8000 で Err、十分なら indentation で一致) を足した。最初に書いた試験は旧コードでも通ったので、ヒットが後ろにある形に直した。
- **SE-67 (`the_match_does_not_hold_a_runtime_worker` が何も捕まえていない)**: `#[tokio::test]` の本体はワーカーでなく呼び出し元のスレッドで動くため、同期に戻しても通った。呼び出しを `tokio::spawn` したタスクの中で行い、ticker が先に動いてから始め、その間の tick が 3 以上であることと、照合が 40ms 以上かかったことを確かめるようにした。`spawn_blocking` を同期呼び出しに差し替えると失敗することを確かめた。
- **SE-67 (`the_hint_after_a_miss_stops_at_the_same_limit` が直す前でも通る)**: 予算の有無を区別していなかった。`search_mismatch_hint_within(text, search, limit)` を作り、予算が十分なら `Some`、絞ると `None` になる 2 つの入力 (1 本目の走査・2 本目の走査それぞれ) の試験に置き換えた。入力は予算で結果が変わるよう手計算で作った。ヒントの予算の課金を外した形での実行確認はしていない (入力が予算の有無で結果の変わるものであることを計算で確かめただけ)。
- **SE-67 (ブロックごとに新しい `WorkBudget`)**: パッチの SEARCH/REPLACE ブロックの数だけ予算が掛け算になった。`locate` が `&WorkBudget` を受け取る形にし、`apply_edit_replace_blocks` が 1 回の編集で 1 つを作って全ブロックで共有する。ブロックごとに全ファイル走査になる 400 ブロックのパッチが「作業量」で断られ、3 ブロックは通る試験を足した (直す前は失敗)。ブロック数そのものと、完全一致のブロックごとの O(ファイル) の走査には上限を付けていない。
- **SE-67 (`replace_range` のループ)**: `replace_all` で 1 文字の SEARCH だと一致ごとに文字列の残りをずらし、一致数 × ファイルサイズに比例した。一致 (昇順・重ならない) を 1 回の走査で新しい `String` に組み立てるようにした。100 万行のファイルで `a`→`bb` の `replace_all` が 3 秒以内で結果が正しい試験と、indentation の一致が複数ある場合の試験を足した。直す前は 21 秒かかり失敗した。置換後の全体の大きさ (一致数 × 置換の長さ) の上限は付けていない。

### テスト

- 段の終わりの検査 (仕上げ役): コンテナ (rag-system-dev) で、HEAD fdfd07a9 に対して `cargo check --bins --locked` と `cargo clippy --all-targets --no-deps --locked -- -D warnings` が通った (警告 0)。あわせて `cargo test --lib --locked ai_chat::` を 2 回流し、2 回とも 241 件が通った (失敗 0)。
- この段が触ったのは `apps/backend-rs` の Rust と `docs` だけ (`async-setup.sh`・設定・スクリプト・フロントは触っていない) なので、`bash -n`・`check-settings-registry.sh`・`check-proxy-routes.sh`・フロントの lint・`tsc -b` は流していない。
- 全件のテスト (`cargo test --lib` の全部・vitest) は省略した (所有者の指示。GitHub の CI が使えなくなったので、全件は省いてよいと言われている)。各実装役は絞り込んだ試験を流している。SE-16 は `rag_index_worker`・`ai_chat::rag_search`・`common::qdrant` の 73 件、SE-31 は `ai_chat::` の 220 件、SE-32 は `ai_chat::mcp` の 17 件、SE-33 は 224 件、SE-76 は 226 件、SE-78 は 227 件、SE-67 は 233 件が通った。
- 実機の確認は流していない。dev の rag-backend と rag-index-worker は再起動もデプロイもしていないので、この段の直しは dev の次のデプロイまで入らない。Qdrant を使う試験と、実際の SearXNG・MCP サーバー・ブラウザを使う確認は、どの件も流していない。

### 気づいた別の問題

- **`ai_chat::mcp::stdio_env_tests::a_stdio_server_does_not_run_as_root` が、SE-34 と SE-67 の実装役の `ai_chat::` の実行で 1 度失敗した** (最後の assert の `descriptors` が `0 1 2 3` で、期待は `0 1 2`)。仕上げ役が HEAD で単独と `ai_chat::` の全体 (2 回) を流したところ、いずれも通った。この段が触っていない stdio の起動の試験で、並行して動く別の試験や、コンテナに別のプロセスが走っていた時間帯の影響による揺れとみられる。原因は切り分けていない。段の終わりの全件のテストを流すときに出たら、この件として扱う。
- **すでに Qdrant に入っている付け替え済みの点 (payload の `uuid` が運び役と違うもの) は、再インデックスでは消えない** (SE-16)。古い点の削除が payload の `uuid` で絞るため。検索側は id の突き合わせで捨てるようになったが、点そのものは標的の uuid の一覧 (`api/ai.rs` の `scroll_index_points`) に混ざったまま残る。dev に実害の点があるかは調べていない。再インデックスか標的の削除で消える。検索側の id の突き合わせは `unit_index` や `unit_type` を持たない古い形の点も捨てるので、古い版で作った点が稼働系にあるなら再インデックスが要る (稼働系は dev のみ)。
- **`POST /files/<uuid>/metadata/frame-captions` は、単位の中身 (`unit_type`・metadata のキーなど) をまだ検証しない** (AR-26 の範囲)。SE-16 で、保存された値は索引の点の身元を変えられなくなったが、書き手は自分のファイルの派生テキストを任意に書ける。
- **承認した操作の実行の束縛は、`task_delegate` の子のループにだけ効く** (SE-31)。ほかの種類の承認した操作 (yt-dlp・ファイル編集・MCP 呼び出しなど) は `turn_stopped` を見ないので、実行の途中でセッションが終わっても、その操作自体は最後まで走る (実行前のセッション確認は従来どおり)。停止の旗は uid 単位の登録 (`active_turns`) なので、承認の実行は会話の id で引く停止ボタン (`stop_turn`) からは止められない。ログアウト・強制ログアウト・去った利用者の掃除の経路だけが対象。
- **`followup.rs` の `WEB_SEARCH_KIND` のカード (承認した検索の結果、最大 16,000 文字) と、`mcp_call`・`write_file` など行を名指ししない他のカードの結果も、続きのターンの `request.model_id` の行へ渡る** (SE-33)。SE-33 の対象は `read_tool` と `task_delegate` だけなので触っていない。検索カードは `approval_key` に行の集合を持つが、`arguments` には受け手の行が無く、同じ形の束縛はできない。`has_read` は `followup.is_some()` で立つので、結果を保留した続きのターンでも立つが、カードの出やすい側に倒れるだけなので直していない。
- **MCP のカードには 6 時間の寿命があり、SQLite に残る** (SE-32)。直したあと、再起動で公開名の持ち主が変わった古いカードは、別のサーバーへ移らず、日本語のエラーで失敗する。利用者は呼び出しからやり直す必要がある。意図した挙動だが、画面の文言は未確認。
- **`common_tool_call_detail` (`runtime.rs`) の `run_code` の表示用キー一覧は、まだ手書きで 3 キーを持つ** (SE-34)。表示だけで安全には関わらないので `RUN_CODE_INPUT_KEYS` には寄せていない。別名キーの `run_code` のカードを承認したあとの実行 (`execute_read_tool_operation`) は同じ判定を通るので実行できるはずだが、試験で確かめたのはカードを作る側まで。
- **SearXNG の応答本文 (`message`) は 240 文字まで失敗文に入る** (SE-76)。SearXNG が自分の内部アドレスを本文に書く構成だと、`without_urls` の正規表現に頼る形になる。直接 `Err` を作る箇所は無いことは確かめた。
- **変換の停止スイッチの見直しは呼び手ごとに持つ形のまま** (SE-78)。Web の変換 API・チャットの承認・`image_upscale` の 3 つは見直しを持つが、動画の変換の実行器そのものと `start_job` には確認が無く、新しい呼び手を足すときに忘れやすい。
- **`edit_file_replace` のブロック数と `edit_file_lines` の照合は上限が無いまま** (SE-67)。ブロック数 × 予算ではなく 1 回の編集で 1 つの予算にしたが、ブロック数そのもの・完全一致のブロックごとの O(ファイル) の走査・置換後の全体の大きさには上限が無い。`edit_file_lines` は `locate` を使わず今回の対象外。
- **着手時、SE-78 の修正とテストが作業ツリーに未コミットで既にあった**。前の実行が途中で切れたものとみられ、中身は手順どおりだったので引き継ぎ、見直しを一時的に外して欠陥が出るのを確かめ直してから戻した (8029776d)。

### 次のセットアップで確かめること

`async-setup.sh` はこの段で触っていない。dev の rag-backend と rag-index-worker は再起動もデプロイもしていないので、この段の直しは dev の次のデプロイで入る。

- **SE-16 (デプロイ後)**: 既存のインデックスの点の id が `rag_point_id` と一致していること (`search_rag` が従来どおり出典を返すこと)。`unit_index`・`unit_type` を持たない古い形の点があれば検索から落ちるので、再インデックスする。
- **SE-32 (任意)**: dev で、どちらも `server` に潰れる名前 (例「テスト甲」「テスト乙」) のダミーの stdio MCP サーバーを 2 つ定義し、同名の echo ツールを持たせる。素の公開名のカードを作ってから、持ち主でない側を無効にしたり、持ち主を無効にしたりして承認する。カードの server と違えば断られ、持ち主でない側は常に接尾辞付きの名前になること。
- **SE-33**: dev で `confirm_reads=true` の行を 2 本 (X・Y) 用意し、ask モードで `read_file` のカードを X に出させる。会話のモデルを Y に替えてから承認し、続きのターンの tool メッセージにダミーの中身でなく「別のモデル宛て」の文が入ること。同じ行のままなら従来どおり中身が渡ること。委任の「常に許可」は、`request.model_id` が null だった key が 1 回だけ出直る。
- **SE-76**: 管理者が `SEARXNG_URL` に認証情報・秘密のパス・内部ホスト名を入れていなかったかを見直す。この修正のあとは成功の結果から出なくなるが、MCP の状態の画面には管理者向けにまだ出る。
- **SE-78**: 会話で `ffmpeg_convert` のカードを出し、管理画面で「メディア変換」を無効にして保存し、そのカードを承認して `Media conversion is disabled` のエラーになること (`job_id` が付かないこと)。終わったらスイッチを戻す。
- **SE-67**: dev で、ファイルに 1 文字の行を数十万行置いて `read_file` させ、無関係な SEARCH (数百行) で `edit_file_replace` を呼ばせる。作業量が上限を超えた旨の文で短い時間のうちに断られること、`top -H` でバックエンドのスレッドが長く CPU を占有しないこと。通常の大きさのファイルのインデント違い・空白違いの編集は従来どおり一致すること。

## 段 9: AI サービスの応答の読み (2026-10-13)

SE-60・SE-61・SE-62 の 3 件を直した。3 件とも要確認で、blocked・partial・not_a_defect の件は無い。
要確認の件なので、回帰の試験を先に書き、直す前のコードで欠陥が出るのを見てから直した。
欠陥の確かめには、本文が終わらない局所のサーバー (`common/http.rs` の `endless_server`、最大 64 MiB で止まる) を使った。
SE-60 は 11 件の回帰試験が、上限 (16 MiB か 1 MiB) を超えて 64 MiB まで読むか、期限まで返らずに落ちた。
SE-61 は、改行の無い 64 MiB を送って黙る相手で期限まで返らず、上限を 1 バイト超える 1 行の後に `success` が続くと `Ok` になった。
SE-62 は 4 件 (backend の成功側・失敗側、Ollama、whisper-server) が、上限なしで読み続けて 8 秒の期限で落ちた。

3 件は、AI サービス (Ollama・AI ワーカー・Whisper サーバー・埋め込みサーバー) の応答を、上限なしにメモリへ読む件の続きである。
止めるのは要求の期限 (2 秒〜1 時間) だけで、相手が本文を送り続けると、その間バックエンドのメモリが増えた。
SE-60 は root のバックエンドの非ストリームの応答、SE-62 は rag-index ワーカーの応答、SE-61 は Ollama の pull の進捗ストリームの 1 行である。
3 件は共通部品 7 (上限付きの読みの徹底) で直した。`common/http.rs` の `read_capped` の系列に通し、失敗の本文は `read_error_body` (64 KiB) で切る。
通常の応答は 16 MiB の `AI_RESPONSE_MAX_BYTES`、状態・死活の応答は新しい 1 MiB の `AI_STATUS_MAX_BYTES` で切る。
共通部品 7 のもう 1 つの柱は、AI の応答を読む所の一覧 (`BOUNDED_READ_FILES`) と、reqwest の `.json()`・`.text()`・`.bytes()` の直読みを禁じるテストである。

決めること (PLAN の「着手前に決めること」) は、この段の件には含まれない。推奨と違う選択は無い。
SE-60 と SE-62 は、読む側のプロセスで分けた (root のバックエンドが SE-60、rag-index ワーカーが SE-62)。
直読み禁止のテストの一覧には、SE-60 が root のバックエンドのファイルを、SE-62 がワーカーのファイルを足した。
SE-62 は `get_json` (自分のバックエンドの応答も読む汎用の GET) にも 16 MiB の上限を掛けた。別ノードの AI ゲートウェイから `fetch_remote_config` が読むためで、推奨の範囲内である。
Ollama の pull (`stream:false`) の本文は状態の 1 件なので、16 MiB でなく 1 MiB にした。

| SE | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SE-60 | 98027461、ae838f66 | root のバックエンドが AI サービスの非ストリームの応答を `json()`・`text()`・`bytes()` で丸ごと読み、止まるのが要求の期限だけだった。`common/http.rs` の上限付きの読みに通した。16 MiB (`AI_RESPONSE_MAX_BYTES`) で読むのは、チャットの画像の説明 (Ollama `/api/chat`)・Whisper の文字起こし・埋め込みサーバー・起動ベンチマーク (OCR・顔・写真の埋め込み・Ollama・AI ワーカーの準備待ち)。失敗の本文は `read_error_body`。新設の 1 MiB (`AI_STATUS_MAX_BYTES`) で読むのは、`/api/ps` (`gpu_group`・`runtime`・`media` の `whisper_busy`)・`/api/version`・AI ワーカーの `/api/ai/status` の probe・`service_health` の probe・起動ベンチマークの状態の読み。`read_json_as_capped` と `read_status_json` を足し、起動ベンチマークの 7 か所の重複した読みは `read_answer` 1 か所にまとめた。共通部品 7 のテストとして `replies_of_ai_services_are_read_through_the_bounded_readers` を足した (一覧のファイルの本番コードに直読みがあると落ちる)。ae838f66 は確認役の指摘の直しで、走査が `#[cfg(test)]` の項目だけを除くようにし、一覧同士の突き合わせを足した (下) | `common/http.rs`、`ai_chat/attachments.rs`、`ai_chat/media.rs`、`ai_chat/runtime.rs`、`ai_chat/startup_benchmarks.rs`、`ai_chat/status_payload.rs`、`api/service_health.rs`、`common/embedding_native.rs`、`common/gpu_group.rs`、`common/transcription.rs` |
| SE-61 | 1d4b58f4 | Ollama の pull の進捗ストリーム (`pull_model_streaming`) は自前の `Vec<u8>` で行を切り、1 行にも全体にも上限が無く、改行の来ない行を溜め続けた (チャンクごとに頭から走査し直すので CPU も行の長さの 2 乗)。`Vec<u8>` を `ByteLineBuffer::with_max_line` (`PULL_LINE_MAX_BYTES` = 64 KiB) に替え、行が上限を超えたら `a line of the stream is longer than N bytes` で pull の失敗にした。最後の改行の無い行は `finish()` で読む。進捗の行は解析して捨てるので、合計の上限は付けない。共通部品 7 のテストに、`bytes_stream()` を呼ぶファイルは `ByteLineBuffer` (か、それを持つ `StreamAccumulator`) を通すという規則を足した。`model_pull.rs` に試験を 3 本足した (終わらない行で 8 秒以内に失敗し登録が消える・上限を 1 バイト超える行の後の `success` も失敗・`\r\n` の 50 行と上限ちょうどの行と改行の無い末尾の `success` は完走する) | `ai_chat/model_pull.rs`、`common/http.rs` |
| SE-62 | 6f42e048、ae838f66 | rag-index ワーカーが AI サービスの応答を `json()`・`text()`・`bytes()` で丸ごと読み、止まるのが要求の期限 (20 秒〜1 時間) だけだった。`BackendClient` の `post_json_value` と `post_multipart_value` (OCR・`api/ai/load`・`unload`・`tasks/claim`) は新しい `read_post_reply` 1 か所で 16 MiB、失敗の本文は `read_error_body`。`get_json` も 16 MiB。`post_json` と `download_to_temp` の失敗の本文も `read_error_body`。Ollama の `show` とキャプションと whisper-server の `/inference` (`read_inference_reply` に切り出した) は 16 MiB。pull (`stream:false`) は 1 MiB で、読めなかった・上限を超えた応答は Err にした (以前は読み失敗を成功扱いにしていた)。AI の応答を読む所の一覧に、ワーカーの `backend`・`ocr`・`ollama`・`scheduler`・`whisper` を足した。`backend.rs` の `download_to_temp` の `bytes_stream` は自分のバックエンドからのファイルの取得 (行に切らない) なので、一覧のテストの `FILE_DOWNLOADS` の例外に理由を書いた。`endless_server` に `serve_answering`・`serve_answering_with_status` (特定の要求だけ短く答え、残りは終わらない本文) を足した。ae838f66 は確認役の指摘の直しで、`get_bytes`・`get_bytes_prefix` の失敗の本文を 64 KiB で切るようにし、`download_to_temp` の注記を正した (下) | `common/http.rs`、`workers/rag_index_worker/backend.rs`、`workers/rag_index_worker/ollama.rs`、`workers/rag_index_worker/whisper.rs` |

### 確認役の指摘

実装役の返却に、確認役の指摘が 4 件あった (SE-60 が 2 件、SE-62 が 2 件)。3 件は実在して直し、1 件は注記だけを直して挙動の変更は退けた。4 件とも ae838f66 で扱った。

- **SE-60 (直読み禁止のテストが最初の `#[cfg(test)]` で走査を切る)**: 実在した。`startup_benchmarks.rs` は `cfg(test)` を 3 つ、`runtime.rs` は 6 つ持ち、`startup_benchmarks.rs` は 1872 行以降の約 500 行の本番コードが走査の外だった。`without_test_code` を足し、`#[cfg(test)]` の付いた項目 (`mod`・`use`・`const` など) だけを、その終わりの `}` か `;` まで落とす。文字列・raw 文字列・文字リテラル・コメント中の括弧は数えない。回帰試験は 2 本で、合成のソースが、テストの `mod`・`use`・`const` を落としつつ後ろの直読み 3 件を拾うことと、実ファイルでテストの目印が残らず `startup_benchmarks.rs` の `spawn_startup_benchmarks`・`build_resolved_benchmarks` が残ることを見る。`startup_benchmarks.rs` の最初のテストの後ろに `r.json::<(u8, u8)>().await` を一時的に足したところ、検査が line 1671 で落ちた (旧方式なら見落とす位置)。ファイルは戻した。新しい走査範囲で実在の直読みは出なかった。
- **SE-60 (`BOUNDED_READ_FILES` が `AI_SERVICE_FILES` と突き合わされず、正規表現が型引数の括弧を見ない)**: 実在した。両方を `tests` の定数に出し、読まない 3 つ (`api/mod.rs`・`api/test_support.rs`・`common/http.rs`) を除く `AI_SERVICE_FILES` の各項目が `BOUNDED_READ_FILES` に入っていることを assert した。正規表現は `direct_read_pattern()` にまとめ、型引数を `::<[^;{}]*?>` に緩めた。`.json::<(A, B)>()`・`.json::<Vec<(A, B)>>()` の入れ子の山括弧と、`.await` の前の改行を合成のソースで拾うことを確かめた。「`src` を全部歩いて自動で対象にする」案は、AI 以外の reqwest の呼びが大量に混ざり誤検出になるので採らず、一覧同士の突き合わせにした。
- **SE-62 (`get_bytes`・`get_bytes_prefix` が失敗ステータスの本文を呼び手の上限まで読む)**: 実在した。上限は文書と画像で 256 MiB で、その本文がエラー文字列に入った。失敗ステータスを先に見て `read_error_body` (64 KiB) でエラーにし、成功のときだけ `max_bytes` で読む。`an_endless_error_body_is_cut_at_the_error_limit` に、上限 40 MiB の `get_bytes`・`get_bytes_prefix` を 500 の終わらない本文に当てる 2 件を足した。`read_capped` を旧実装に戻すと 41943092 バイト読まれて落ちるのを確かめてから直した。
- **SE-62 (`download_to_temp` と `FILE_DOWNLOADS` の注記が不正確で、`Content-Length` の無い本文は上限なしにディスクへ書き続ける)**: 注記の不正確さは実在した。空き容量との照合 (`refuse_if_too_large`) は `Content-Length` があるときだけで、長さの無い終わらない本文は idle タイムアウトでしか止まらない。`download_to_temp` の doc コメントと `FILE_DOWNLOADS` の注記を、その通りに書き直した。書いた合計の上限は入れなかった。決める値が無く (動画は数 GB ありうる)、空き容量から導く値は設計の決めごとになるため。元は自分のバックエンドで、SE-80 で所有者を確かめた loopback の listener に限り、`files` の応答は `Content-Length` を持つ。メモリでなくディスクだけの話で、PLAN の範囲 (AI の応答のメモリ読み) を超えるので、挙動は変えず注記だけ正した。上限が要ると判断するなら別件にする。

### テスト

- 段の終わりの検査 (仕上げ役): コンテナ (rag-system-dev) で、HEAD ae838f66 に対して `cargo check --bins --locked` と `cargo clippy --all-targets --no-deps --locked -- -D warnings` が通った (警告 0)。あわせて `cargo test --lib --locked` を `common::http`・`model_pull`・`rag_index_worker`・`an_endless`・`replies_of_ai`・`startup_benchmarks` の範囲で流し、106 件が通った (失敗 0)。
- `scripts/check-doc-links.py` は 233 ファイルで壊れたリンク 0 件だった。
- この段が触ったのは `apps/backend-rs` の Rust と `docs` だけ (`async-setup.sh`・設定・スクリプト・フロントは触っていない) なので、`bash -n`・`check-settings-registry.sh`・`check-proxy-routes.sh`・フロントの lint・`tsc -b` は流していない。
- 全件のテスト (`cargo test --lib` の全部・vitest) は省略した (所有者の指示。GitHub の CI が使えなくなったので、全件は省いてよいと言われている)。各実装役は絞り込んだ試験を流している。SE-60 は `common::`・`ai_chat::` の関連と `api::service_health` を含む 377 件 (元から ignored の 2 件を除く)、SE-61 は 7 件と `ollama` の既存の試験、SE-62 は `rag_index_worker`・`common::http`・`gpu_group`・`transcription`・`embedding_native` の 90 件が通った。
- 実機の確認は流していない。dev の rag-backend と rag-index-worker は再起動もデプロイもしていないので、この段の直しは dev の次のデプロイまで入らない。実際の Ollama・Whisper・AI ワーカー・埋め込みサーバーを相手にした確認は、どの件も流していない。

### 気づいた別の問題

- **Qdrant の応答の読みは上限なしのまま**: `common/qdrant.rs` の 6 か所、`workers/rag_index_worker/qdrant.rs` の 7 か所、`api/ai.rs` の scroll (839・847 行付近) が、reqwest の `json()`・`text()` で読む。Qdrant は同じノードの保存先で AI サービスではなく、3 件の対象外とした (`common/http.rs` のコメントに理由を書いた)。直読み禁止の一覧にも入れていない。同じ型の欠陥だが脅威は弱い。
- **AI サービス以外の応答の直読みも残る**: SearXNG の応答 (`ai_chat/searxng.rs` の 286・300 行付近、SE-45 で `support_client` にしたが上限は無い)、Collabora の HTML の中継 (`api/system.rs` の `response.bytes()`)、Nominatim (`api/photos/places.rs`)、`api/pages.rs`、`bootstrap/google_oauth.rs`、`workers/media_jobs.rs` の `LeaseGrant`。どれも AI サービスでなく、この段の範囲外である。
- **pull はチャットの停止 (`until_turn_stopped`) を見ない** (SE-61): ログアウトやターンの停止のあとも、相手が進捗を送り続ける限り pull が続く。進捗の行は短いのでメモリは増えないが、タスクとコネクションが残る。最小の直しの範囲外なので触っていない。
- **同じモデルの pull が並んでも 1 本にまとめない** (SE-61): `PullRegistration::start` は登録を上書きするだけで、引き金のたびに pull が重なりうる (調査の文書に既出)。
- **`BackendClient::download_to_temp` は、`Content-Length` の無い (chunked の) 応答だと空き容量の事前検査が効かない** (SE-62): idle タイムアウトの間は書き続けられる。相手は自分の root のバックエンドなので優先度は低い。
- **whisper-server の `/inference` は、上限超えのとき `returned invalid JSON: the response is larger than ...` と出る** (SE-62): 文言が少し紛らわしい。
- **直読み禁止のテストが見るのは、`ai_client` を使うファイル (`AI_SERVICE_FILES`) と、`BOUNDED_READ_FILES` の一覧のファイルだけ**: `ai_client` を使う新しいファイルは、`AI_SERVICE_FILES` に無ければ落ち、足せば `BOUNDED_READ_FILES` にも入れないと落ちる。ただし AI サービスを `ai_client` 以外の自前の reqwest クライアントで呼ぶファイルは、一覧に足さない限り走査の外である (rag-index ワーカーのファイルは SE-62 で一覧に足した)。
- **`startup_benchmarks.rs` の `se60_tests` の `sample_file` が、`/tmp` に 1 バイトのファイルを残す** (テストの後始末をしていない)。
- **`ollama_model_status` (`runtime.rs`) の読みの置き換えには専用の回帰試験が無い**: チャットの 1 ターンの間 `/api/ps` を 500 ms ごとに最大 240 回読むループで、試験が重いため書かなかった。直読みの禁止テストと、`read_status_json` の試験 (`gpu_group`・`media`) で守っている。

### 次のセットアップで確かめること

`async-setup.sh` はこの段で触っていない。dev の rag-backend と rag-index-worker は再起動もデプロイもしていないので、この段の直しは dev の次のデプロイで入る。

- **SE-60・SE-62 (デプロイ後)**: チャットの画像の説明 (Ollama)・音声や動画の文字起こし (Whisper)・RAG のインデックス (埋め込み)・rag-index-worker の OCR・キャプション・文字起こしが、従来どおり完了すること。rag-index-worker のログに `the response is larger than` が出ないこと。上限は 16 MiB と 1 MiB で、ふつうの応答より十分大きい。
- **SE-60 (任意)**: 管理画面の状態の画面 (`/system/services`・AI の状態) が従来どおり出ること。GPU グループの判定 (`/api/ps`) と Whisper の使用中の表示が変わらないこと。
- **SE-61 (任意)**: dev で、存在しないモデルの Ollama pull を起こし (自動 pull が走るチャットのモデル)、進捗が出て完走すること。

## 段 10: 容量・共同編集・アーカイブ (2026-10-13)

SE-58・SE-59・SE-63・SE-64・SE-65・SE-66 の 6 件を直した。6 件とも要確認で、blocked・partial・not_a_defect の件は無い。
要確認の件なので、回帰の試験を先に書き、直す前のコードで欠陥が出るのを見てから直した。例外は SE-59 の WebDAV COPY の 507 の試験で、直した後に足した (同じ経路の `import_into` の試験で代えた)。
直す前の確認で、SE-58 は下限 2^60 でも `receive_upload` が `Ok` を返し、SE-59 は 5 件 (複製・`import_file`・batch-copy・変換・高解像度化の開始) でコピーが通りジョブが作られた。
SE-63 は更新の件数だけで abort 3 件と 142 MB の確保 1 件、SE-64 は兄弟 2000 個の更新が約 2 秒かけて `Ok` を返した。
SE-65 は件数の多すぎるヘッダが前検査を通り、SE-66 は出力 2 本の coder の後ろに 1 GiB の辞書を置いた encoded header が通った。

6 件は 3 つの話に分かれる。
SE-58・SE-59 は、空き容量の下限 (`DiskFloor`) が通常のアップロードにしか掛かっておらず、サーバーが作るバイト (複製・変換・チャットの受け取り) が下限を割れた件である。
SE-63・SE-64 は、共同編集の Yjs の更新 (yrs 0.24.0) の復号と統合が、更新の宣言する件数と構造のまま確保・走査し、短い更新 1 本でバックエンドごと落とせた件である。
SE-65・SE-66 は、7z の前検査 (`sevenz_open`) が、ヘッダの宣言する件数と coder の添字で crate の確保と食い違った件である。

決めること (PLAN の「着手前に決めること」) の 6 (yrs) と 7 (7z) は、推奨の案を採った。
yrs は `[patch.crates-io]` で、registry の 0.24.0 に直しを入れた `apps/backend-rs/vendor/yrs` を使う。直しは `scripts/patches/yrs-bounded-decode.patch` にあり、素の 0.24.0 に当てると vendor と同じになることを確かめてある (取り込み直しても残る)。
7z は、前検査を crate の確保の比に合わせる案の枠の中で、encoded header を一律の長さで抑えず、前検査の側で伸長して件数を数える案を採った (SE-65)。一律の上限は約 300 倍の比を抑えるのに 3.5 MiB 前後まで下げる必要があり、数万件の普通の 7z が開けなくなるためである。そのため `lzma-rust2` 0.20 を直接の依存に足した (`sevenz-rust2` が使うのと同じ版・同じ feature)。
SE-64 は PLAN の案 (更新の大きさと項目数の上限) の範囲を広げた。ブロック数の上限だけでは、上限の内でも兄弟の走査が 2 乗で伸び、2000 ブロックで 2 秒かかるためで、yrs の中に歩数の予算 (`work_limit`) を足した。これも上のパッチに残した。

| SE | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SE-58 | a4911d61、53e6dc0e | `DiskFloor` を `api/upload.rs` から `common/disk_floor.rs` に移した (共通部品 8)。書き先の下のディスクを測る `DiskFloor::enter_at(dir, incoming)` を足した。チャットの音声・動画の受け取り (`receive_upload`) は `.part` を作る前に pool の `ai-chat-uploads/<uid>` のディスクを測って 507 で断り、チャンクごとに数える。データ URL の添付 (`write_attachment_bytes`。`run_code` の図と動画フレームも同じ関数) は、pool ごとに本文の大きさを見込んで測り、下限を割るなら書かずに次の pool へ進む (全部断られたら false)。`DiskFloor` を使う書き手の本番コードに `DiskFloor::enter` があることをソースで突き合わせる試験を足した。53e6dc0e は確認役の指摘の直しで、数と予約を測るディスク (`st_dev`) ごとに持つ `DiskMeter` にした (下) | `common/disk_floor.rs` (新規)、`common/mod.rs`、`api/upload.rs`、`api/shares.rs`、`ai_chat/uploads.rs`、`ai_chat/persistence.rs` |
| SE-59 | f00f39c6、53e6dc0e、4a320cbf | サーバー側で作るバイトを `DiskFloor` に通した。`StorageFull` (型付きエラー)・`is_storage_full`・`admit_server_write` を足し、中身を複製する `ObjectStorageBackend::import_into` と `LocalFSBackend::import_file` は、ブロブを作る前にディスクを測って下限を割れば `StorageFull` で断る (同じディスク上の移動は書くバイトが無いので見ない)。これで batch-copy・WebDAV COPY・変換や高解像度化の出力の取り込みが一度に守られる。`batch_copy_files` は inos を 1000 件までにし (超えたら 413)、重複を除き、下限で断られたら残りを skipped にして打ち切り、1 件も写せなければ 507 を返す。WebDAV COPY は 507。変換 (`StartRefused::DiskFull`) と高解像度化 (`StartError::DiskFull`) は、ジョブを作る前に作業ディレクトリのディスクを測って 507。yt-dlp (チャットの承認済み操作) は、始める前と取り込む 1 ファイルごとに測る。`FS_UPLOAD_MIN_FREE_BYTES` の説明を実態に合わせた。53e6dc0e は確認役の指摘の直しで、書き込みの予約 (`ServerWrite`)・変換の実行中の監視・AI の編集前バックアップを足した。4a320cbf はフロントの分割と文言 (下) | `common/disk_floor.rs`、`storage/object_storage_backend.rs`、`storage/local_fs_backend.rs`、`api/files.rs`、`api/webdav.rs`、`api/convert.rs`、`api/ai.rs`、`workers/ffmpeg_worker.rs`、`workers/image_upscale_worker.rs`、`ai_chat/operations.rs`、`ai_chat/safety.rs`、`hooks/batchCopy.ts`、`hooks/useFileOperations.ts`、`async-setup.sh`、`docs/settings-reference.toml` |
| SE-63 | 7e0454e4、df17599c | yrs 0.24.0 の復号が、更新の中の件数をそのまま確保に使っていた。`Read` に `remaining()` と `check_count(件数, 1 件の最小バイト数)` を足し、残りの入力に収まらない件数は `EndOfBuffer` の Err にした。`IdRange` の範囲数・`Update` のクライアント数・ブロック数・JSON と Any の内容・Any の配列と連想配列・`StateVector`・`AwarenessUpdate` の確保の前で呼ぶ。調査の文書の根 (`IdRange`) のほか、同じ文書の「別の根本原因」のクライアント数と、調べて見つけた Any の配列・連想配列 (2^44 件はどのホストでも確保が断られて abort する) も塞いだ。df17599c は確認役の指摘の直しで、`Any::decode` の入れ子の深さに `MAX_ANY_DEPTH` (128) を足した (下) | `Cargo.toml`、`Cargo.lock`、`vendor/yrs` (`src/encoding/read.rs`・`src/updates/decoder.rs`・`src/id_set.rs`・`src/update.rs`・`src/block.rs`・`src/any.rs`・`src/state_vector.rs`・`src/sync/awareness.rs`)、`api/editor_collab.rs` (試験)、`scripts/patches/yrs-bounded-decode.patch` (いずれも `apps/backend-rs` 下。パッチは `scripts/`) |
| SE-64 | c0b6cf84、df17599c | 右起点がそれぞれ違う兄弟のブロックを並べた更新で、衝突の走査が全兄弟をたどり、2000 個 (20 KB) で約 2 秒、8000 個 (80 KB) で約 31 秒 (debug) かかった。これを tokio のワーカー上でセッションのロックを持ったまま同期実行していた。統合を `spawn_blocking` に出し、ロックは `lock_owned` で取って仕事と一緒に持たせた。同時に走るのは全セッションで 4 本まで。vendor/yrs に `work_limit` を足し、1 回の呼びで読むブロック数 (20 万) と衝突の走査の歩数 (100 万) を数え、尽きたら文書を以後の編集を断つ状態にして `DOCUMENT_TOO_COMPLEX` を返す。依存の欠けた更新は Store の pending に溜まり、更新のたびに全部が merge し直されるので、断って pending を捨てる。`schedule_idle_cleanup` はセッションのロックをテーブルを持たずに待つ。df17599c は確認役の指摘の直しで、`parent_sub` のキーの鎖と `Move` の走査にも歩数を数え、エディタが作らない形の更新を統合の前に断る `Update::holds_only_text_edits` を足した (下) | `api/editor_collab.rs`、`vendor/yrs` (`src/work_limit.rs`・`src/block.rs`・`src/update.rs`・`src/lib.rs`)、`Cargo.toml`、`scripts/patches/yrs-bounded-decode.patch` |
| SE-65 | 02cfff6d | 7z の前検査 (`sevenz_open::read`) が、ヘッダの宣言する件数も読むようにした。plain header は FilesInfo までの件数を数える。encoded header は LZMA・LZMA2・copy の単一 coder なら、前検査の側で伸長して同じ数え方をする。ファイル・folder・sub-stream は zip と同じ 20 万件 (`MAX_ENTRIES`) まで。crate が確保する量の見込み (件ごとの費用の合計) は 128 MiB (`MAX_HEADER_MEMORY`) まで。読めない方式の encoded header は伸長後 1 MiB まで。7-Zip で作った 15 本 (plain・encoded・非 solid・BCJ・delta・PPMd・15 万件など) は前検査の前後で結果が同じで、21 万件は断られる | `common/sevenz_open.rs`、`Cargo.toml`、`Cargo.lock` |
| SE-66 | 89fbcc6e | `check_headers` は encoded header の各 coder の unpack size を、前の coder の出力ストリームの通し番号で読み、crate (coder の番号で読む) と別の要素を見ていた。添字を crate と同じ coder の番号 (`Folder::unpack_size_at`) にし、入出力が 1 本でない coder を含む encoded header を前検査で断る。入出力が全部 1 本なら 2 つの添字は一致するので、7-Zip が書く encoded header は変わらない | `common/sevenz_open.rs` |

SE-66 は SE-65 の件数の検査とは別の欠陥である (SE-65 は単一 coder の encoded header だけを伸長するので、添字の違いは出ない。多 coder の encoded header の添字は SE-66 が直した)。

### 確認役の指摘

確認役の指摘が 13 件あった (SE-58 が 3 件、SE-59 が 6 件 (4a320cbf と 53e6dc0e に分かれる)、SE-63 が 2 件、SE-64 が 2 件)。13 件とも実在して直した。退けた件は無いが、3 件は提案の通りでなく別の形で直した (SE-59 の `RLIMIT_FSIZE`、SE-64 の差分送信、SE-64 の 20 万の上限を上げない扱い)。

- **SE-58 (再測定の数が全プロセスで 1 本)** (53e6dc0e): 実在した。プールがステージングと別のディスクにある配置では、ステージング側のアップロードが数をリセットし続ける間、チャットの受け取りは開始時の 1 回しか測られなかった。数と予約を持つ `DiskMeter` を `st_dev` ごとに持つ (`meter_for`) ようにした。試験は `each_disk_counts_its_own_writes`。
- **SE-58 (チャンクごとの `floor.wrote` の配線の試験が無い)** (53e6dc0e): 実在した。測る値を台本にできる `LooksForTest` を足し、開始時は通り最初の再測定で下限を割る受け取りが 507 で止まり `.part` が残らないことを見る。直す前に落ちることは、本番のコードを一時的に壊す確認が分類器に断られたので確かめていない。
- **SE-58 (`FS_UPLOAD_MIN_FREE_BYTES` の説明が測る場所の変更を反映していない)** (53e6dc0e): 実在した。`async-setup.sh`・`docs/settings-reference.toml` (`settings --toml` が一致することを確認)・`disk_floor.rs` の doc に、プールの下のディスクも別々に測ること、AI の編集前バックアップも 507 で断ること、変換は実行中も見ることを書いた。
- **SE-59 (変換・高解像度化の下限が入口の 1 回だけ)** (53e6dc0e): 実在した。ffmpeg が data ディスクへ直接書く出力は下限を割れた。変換は実行権を取った直後と 2 秒ごとに出力先のディスクを見て、割ったら ffmpeg を止めて出力を消し、HW の再試行もせずに Failed にする。予約は待ち行列の間も持つ。高解像度化はモデルの出力が data ディスクの外にあるので、書き出す (`copy_out`) 直前に実際の大きさで通し、断られたら小さいタイル・CPU の再試行をせずに終える。提案の `RLIMIT_FSIZE` を絞る案でなく出力の監視を採った (複数ジョブが同じディスクを使うため)。監視は予約を引かない純粋な下限で、割った後の取りこぼしは最大 2 秒分の書き込みである。
- **SE-59 (`admit_server_write` が予約せず、N 本同時なら全部通る)** (53e6dc0e): 実在した。`admit_server_write` は `ServerWrite` (RAII) を返し、先に予約してから測る。`DiskFloor::ensure` は予約を空きから引く (アップロードの再測定も)。ほぼ同時の 2 本が両方断られることはありうるが、保守側である。
- **SE-59 (batch-copy の上限 1000 件超でフロントが分割せず、413・507 も汎用の失敗)** (4a320cbf): 実在した。`batchCopy.ts` の `chunkInos` で 1000 件ずつの要求に分け、途中で失敗してもそこまでにコピーできた分を返す。507 は `hooks.copyNoSpace`、413 は `hooks.copyTooMany` の文言にした (ja・en)。1000 がバックエンドの `MAX_BATCH_COPY_INOS` と同じ値であることを、`files.rs` を読む試験で突き合わせる。vitest (batchCopy 5 件と locales 4 件)・tsc・eslint が通った。
- **SE-59 (AI チャットの編集前バックアップが下限を通らない)** (53e6dc0e): 実在した。`write_backup_file` が `io::copy` の前に元の大きさで通す。書き手の一覧の試験に `ai_chat/safety.rs` を足した。
- **SE-59 (三連引用符の紛れ込みと SD-19 のコメントの位置)** (53e6dc0e): 実在した。直した。
- **SE-59 (`convert_media`・高解像度化の 507 の腕と yt-dlp の検査が試験されていない)** (53e6dc0e): 実在した。ハンドラを実ファイルと `FloorForTest` で呼ぶ試験を 1 本ずつと、yt-dlp の検査を `admit_ytdlp_start`・`admit_ytdlp_take_in` に切り出した試験を足した。
- **SE-63 (`Any::decode` の入れ子の深さに上限が無い)** (df17599c): 実在した。`Any::decode` は配列と連想配列の中で自分を呼び、1 段 2 バイト (`[117, 1]`) で入れ子が深くなるので、数十 KB の更新が数万段になるとスタックを使い切り (SIGSEGV)、バックエンド (Web・WebDAV・FUSE) ごと落ちた。件数での確保を塞いだ根とは別の根で、調査・方針に記録が無かったため、この指摘で見つかった別の根として prs に書く。`MAX_ANY_DEPTH` (128、`serde_json` と同じ) を超えたら `UnexpectedValue` にした。試験は、128 層は読め 129 層と 2000 層は断ること、10 万段の更新を子プロセスで試すこと (`any_array_deep`・`any_map_deep`)。パッチは素の 0.24.0 に当てて vendor と一致することを確かめて作り直した。
- **SE-63 (上流への報告文の「5 バイトの v1 更新」は 8 バイトの誤り)** (df17599c): 指摘どおり 8 バイト (1+1+1+5) だった。誤った文言はリポジトリのどのファイルにも無い (実装役の説明のみ)。試験のコメントに 8 バイトと書いて残した。上流への報告文は「8 バイトの v1 更新 `[0x00, 0x01, 0x00, 0xff, 0xff, 0xff, 0xff, 0x0f]`」にする。
- **SE-64 (`work_limit` が衝突の走査 1 か所しか数えない)** (df17599c): 実在した。`parent_sub` 付き・origin 無し・クライアント ID が全部違う項目の並びで、キーの鎖を毎回先頭まで左へたどり (約 n^2 歩、2 万個・約 300 KB で 4×10^8 歩)、`Move` の範囲走査も数えず、統合のスロット (全セッション共通の 4 本) を握った。二重に塞いだ。`Item::integrate` の 2 つの左たどりと `Move` の `integrate_block`・`find_move_loop`・`delete` の 1 歩ごとに `take_scan_step` を呼ぶ。さらに `Update::holds_only_text_edits` で、テキストの本文・削除済みの区間・書式・埋め込み以外、`parent_sub` 付き、`text` 以外の根の更新を、統合の前に `DOCUMENT_NOT_TEXT` で断って文書を閉じる (`merge_client_state` も同じ経路)。本物の編集 (挿入・削除・埋め込み・書式の全状態) は断られない。
- **SE-64 (`MAX_UPDATE_BLOCKS` (20 万) の根拠が測られていない)** (df17599c): 測った。置換 1 件が 3 ブロック、1 ブロックが復号後に約 0.45 KB で、20 万は 1 セッションの約 6.6 万か所の別々の編集にあたり、限度のときのメモリは 1 回約 90 MB を同時 4 本である。上げるとメモリが増えるので上限は変えず、定数のコメントに根拠を書いた。限度を超えた保存は `FileExplorer` の `handleSave` が通常の PUT に落とすので、保存できなくなりはしない。提案の差分送信・既知のブロックを数えない作りにはしなかった (保存の全状態が差分と変わらず、既知のブロックを数えない形は復号時に `Skip` へ置き換える大きな作り直しになるため)。

### テスト

- 段の終わりの検査 (仕上げ役): コンテナ (rag-system-dev) で、`cargo check --bins --locked` と `cargo clippy --all-targets --no-deps --locked -- -D warnings` が通った (警告 0)。
- 同じ検査で `scripts/check-settings-registry.sh` が NG になった。原因はこの段で、SE-63 の試験が `editor_collab.rs` に足した定数 `COPY` (値 `RAG_SE63_COPY`) が、`rag_index_worker/child.rs` の同名の定数 `COPY` (値 `RAG_SR38_UNDUMPABLE_COPY`) と値が食い違い、検査が「同名で値が食い違う定数」として両方を解決せず、env 名を静的に決められない呼び出し (c) が 2 件になったことだった。段 9 の終わり (7a002da3) では (c) は OK である。定数を `SE63_COPY` に改名して名前を一意にし、許可表に `RAG_SE63_COPY` を足した (79467f38)。直した後は (a)(b)(c)(e)(f) とも OK で、`an_update_claiming_more_than_it_holds_is_refused_not_allocated` も通り、clippy も警告なしで通った。
- `bash -n async-setup.sh`・`scripts/check-proxy-routes.sh` は通った。`scripts/check-doc-links.py` は 233 ファイルで壊れたリンク 0 件だった。
- フロント: `tsc` (`tsconfig.app.json`・`tsconfig.node.json`、`--noEmit`) は 0 件、`eslint .` は error 0 件 (warning 194 件は `no-explicit-any` などの既存のもの)。`tsc -b` そのものは `node_modules/.tmp` が別の所有者で書けず、型検査と別に `tsBuildInfoFile` を逃がして流した。
- 全件のテスト (`cargo test --lib` の全部・vitest の全部) は省略した (所有者の指示。GitHub の CI が使えなくなったので、全件は省いてよいと言われている)。各実装役は絞り込んだ試験を流している。SE-58 は 117 件、SE-59 は `api::`・`storage::`・`workers::`・`ai_chat::`・`common::` の 1264 件のうち 1263 件、SE-63 は `editor_collab` 35 件、SE-64 は `editor_collab` 40 件と `collab` 50 件、SE-65 は `sevenz_open` 17 件と 7z 関連 32 件、SE-66 は `sevenz_open` 20 件と `archive` 15 件が通った。df17599c は `editor_collab` 45 件を含む 773 件が通った。
- 実機の確認は流していない。dev の rag-backend は再起動もデプロイもしていないので、この段の直しは dev の次のデプロイまで入らない。

### 気づいた別の問題

- **`common::hwaccel::tests::the_probe_reaches_the_gpu_a_converter_without_one_does_not`** (SE-59 の実装役が絞り込みの中で失敗を報告): 単独で流すと通る (仕上げ役が確認)。GPU の到達を見る試験で、並行の試験や dev の GPU の状態に左右されるとみられる。この段の変更とは関係が見えないが、直す前のコードで落ちるかは確かめていない。
- **SE-58・SE-59 の下限は「最後の余白」を守るだけ**: チャットの送信と変換・高解像度化の出力には、利用者ごとの件数・総量・同時数の上限が今も無い。下限までは 1 人で埋められる (通常のアップロードも同じ)。変換・高解像度化の出力は、保存しない場合も 24 時間作業ディレクトリに残る。
- **yt-dlp のダウンロードの先 (converter の `Workspace`) と Google Drive バックエンドの `import_file` には下限を掛けていない**: 前者は /tmp 側かデータディスクかが配備で決まる。後者はローカルのディスクに書かない。
- **`file_staged_upload` の `move_file` は、rename が失敗すると copy に落ち、そこは `DiskFloor` を通らない**: 仮置きと会話の添付は同じ pool の中なので、通常は rename が通る。
- **`write_attachment_bytes` が全 pool で下限に断られると false を返すが、`record_attachments` の呼び元は行を残したまま警告するだけ**: 下限の下では、何も指さない行ができうる。
- **yrs 0.24.0 の `Read::read_string` は `from_utf8_unchecked` を使う** (SE-63): 不正な UTF-8 が入った更新は検査なしで `&str` になり、未定義動作の入口になりうる。ブロックの文字列・キー・JSON・親の名前がすべてこの経路で、今回は直していない。上流への報告に足す価値がある。
- **yrs の `Range<u32>::decode` は `clock + len` を検査なしで足す** (SE-63): debug では panic、release では wrap して start > end の範囲になる。削除集合の範囲を使う側が壊れないかは未確認。
- **`vendor/yrs` は registry の yrs 0.24.0 の写しなので、`cargo audit` (`scripts/audit-deps.sh`) は yrs を path 依存として見る** (SE-63): yrs に勧告が出ても registry の版の更新では直らない。vendor を取り込み直し、パッチを当て直す必要がある。0.27.3 も `IdRanges::decode` が同じ形なので、版を上げるときはパッチの当て直しを確かめる。
- **work_limit は走査の歩数だけを数える** (SE-64): `conflicting_items.clear()` が `HashSet` の容量分の時間を使う点や、ブロックの分割 (`splice`) の作業量は数えていない。ブロック数 20 万・歩数 100 万・同時 4 本は見積もりで決め、release での所要時間は測っていない。歩数を使い切るとその文書は閉じたセッションとして残り、書き込み権のある利用者 1 人が、自分が開けるファイルの共同編集を落とせる (SC-8 と同じ性質)。
- **yrs の復号は、宣言したブロック数をバイト数で抑えるだけ** (SE-64): `work_limit` の外で `Update` を復号する所はこのリポジトリには無いことを grep で確かめたが、将来足す所は `work_limit` の `with` を通す必要がある。
- **7z の前検査と crate の読みの間にファイルを差し替えられると、前検査をすり抜ける** (SE-65): SD-2 から続く作りの限界である。encoded header は前検査で 1 回、crate がもう 1 回伸長するので、32 MiB のヘッダの伸長が 2 回走る (`heavy_read` の枠の中)。20 万件を越える 7z は一覧にも取り出しにも使えなくなった (zip と同じ上限)。上限を上げるときは `MAX_ENTRIES` と `MAX_HEADER_MEMORY` の両方を見る。
- **`check_block` (取り出しの前の block 検査) は件数の検査の対象外** (SE-65): 1 folder の展開量そのもの (取り出しで確保する量) は SD-2 の範囲のまま。
- **ホストのルートのディスクが一時 100% になった** (SE-66 の実装役の報告): 内訳は他セッションのスクラッチパッド計 32G と `apps/backend-rs/target/debug/incremental` の 32G (古い `fs-*` が 162 個)。6 時間より古い incremental だけコンテナ内で消して 26G 空けた。cargo を回し続けると再発する。仕上げ役の時点でも `/` は 98% (空き 19G) だった。

### 次のセットアップで確かめること

`async-setup.sh` は SE-59 で `FS_UPLOAD_MIN_FREE_BYTES` の説明の文言だけを変えた (値は同じ。流していない)。dev の rag-backend は再起動もデプロイもしていないので、この段の直しは dev の次のデプロイで入る。

- **SE-58・SE-59 (セットアップ)**: 設定表の `FS_UPLOAD_MIN_FREE_BYTES` の説明が変わっただけで、`docs/settings-reference.toml` と `backend.env` の雛形が食い違わないこと (`./async-setup.sh settings --toml` が `docs/settings-reference.toml` と一致することは実装役が確認済み)。
- **SE-58 (配備の確認、所有者が読む)**: 稼働中の `storage_pools` の先頭の path・`metadata.db` のあるディレクトリ・`FS_UPLOAD_TEMP_DIR` (無ければ `$RAG_DATA_DIR/tmp/uploads`) が同じファイルシステムか (`stat -f -c '%i %T'`)。`FS_UPLOAD_MIN_FREE_BYTES` が 0 でないか。デプロイ後に、チャットで音声・動画を上げて受け取りが従来どおり通ること。
- **SE-59 (デプロイ後)**: `FS_UPLOAD_MIN_FREE_BYTES` を空きより大きな値にして backend を再起動した状態 (所有者が試すとき) で、`/api/fs/files/batch-copy`・WebDAV COPY・変換 (`/api/fs/convert`) が 507 になること。ふつうの値に戻して、フォルダの一括コピーが 1000 件を超える選択でも通ること。
- **SE-63 (ビルド)**: `async-setup.sh` の `cargo build --release --bins --locked` が、更新した `Cargo.lock` と `vendor/yrs` (yrs が registry でなく path 依存) で通ること。ソースの転送の tar が `vendor` ディレクトリを落としていないこと (除外の表に `vendor` は無いことは確認済み)。
- **SE-63・SE-64 (デプロイ後)**: 共同編集が今までどおり動くこと (2 つのブラウザで編集・貼り付け・全置換・保存・同期)。`DOCUMENT_TOO_COMPLEX` や「依存する内容が無い」エラーが出ないこと。ブラウザのコンソールで、`session_id` が変わったときの `adoptServerDocument` の流れが保たれ、pending を断るようにしたことで 400 になる経路が増えていないこと。範囲の件数だけが大きい短い更新 (base64 で `AAEAB/////w`) を WebSocket の `doc_update` で送って `Invalid doc update` が返り、`journalctl -u rag-backend` に `memory allocation of` が出ないこと。journal に `spawn_blocking` での統合の panic (`Failed to apply doc update`) が出ていないこと。直す前のバイナリを稼働している機械があれば、`journalctl -u rag-backend | grep 'memory allocation of'` で過去に起きたかを読める。
- **SE-65・SE-66 (デプロイ後)**: dev の次のビルドが `Cargo.lock` の `lzma-rust2` の 1 行増えただけで通ること。dev で 7z の一覧と 1 件の取り出しを、encoded header の通常の 7z と plain header の 7z で 1 回ずつ試し、これまでと同じに開くこと。出力 2 本の coder の後ろに 1 GiB 辞書の LZMA coder を置いた作り物の 7z を一覧すると、前検査のエラー (`more than one input or output stream`) で返り、backend の RSS が増えないこと。

## 段 11: クライアント (SPA・モバイル) (2026-10-13)

SE-3・SE-8・SE-44・SE-48・SE-47・SE-45・SE-46・SE-49・SE-50 の 9 件を直した。
区分は、SE-3 が medium、SE-8 が low、残りの 7 件が要確認である。blocked・partial・not_a_defect の件は無い。
どれも SPA かモバイルアプリの中で閉じた欠陥で、Rust のバックエンドは触っていない。
Mermaid・電子書籍・Netron・fit・FBX と USD・ファイル一覧の drop は、細工したファイル 1 つか別の文書から来たドラッグ 1 つで、アプリの window に外への取得や `Object.prototype` への書き込みを起こさせる口だった。
モバイルの自動削除 (SE-50) は、同期先に書ける別の利用者が同じ長さの別の中身へ差し替えても、端末の原本が消える口だった。
要確認の件は、回帰の試験を先に書いて直す前のコードで欠陥が出る (または落ちる) のを見てから直した。SE-3 は本物の mermaid を使う試験で、SE-47 は実機の Chrome でも、直す前の `view.js` では目印が要素になり記録用サーバーに要求が届くのを見た。

決めること (PLAN の「着手前に決めること」) の 8 (Netron)・9 (パーサの Worker)・10 (モバイルの自動削除) は、推奨の案を採った。ただし 9 のうち FBX だけは代案にした (下の表の下)。
8 は、`netron-hardening.patch` に TextView・TensorView・DocumentationSidebar の直しを足し、CSP (`NETRON_CONTENT_SECURITY_POLICY`) を `async-setup.sh` の `/netron/*` のヘッダと `index.html` の meta の両方に付けた。
9 は、`.fit` と USD(A)・USDZ の解析を、ファイルごとに作って捨てる専用の Worker に移した (STEP の `stepImport` と同じ形)。
10 は、同期のときの mtime と ctime を記録し、削除の直前にサーバーの今の値と全部合うときだけ消す形にした。サーバーは触っていない。

| SE | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SE-3 | e5d06ad0、561d420d | Mermaid の組み立てを、アプリの window から opaque origin の隠し枠 (`sandbox="allow-scripts"`、`/mermaid-frame.html`) に移した。mermaid は組む途中に node の img を `new Image().src` と生きた文書の `<image href>` に渡して取りに行くので、出来上がった SVG にしか掛からない `withoutDisallowedSvgResources` では止められなかった。枠のページは meta の CSP (`default-src 'none'`・`script-src 'self'`・`style-src 'unsafe-inline'`・`img-src data: blob:`) で、ネットワークの画像も接続も許さない。mermaid は `vite.config.ts` の `mermaidFramePlugin` が 1 本の IIFE に束ね、枠の入口は `window.origin` が `'null'` で親が別のときだけ動き、親の origin と source を見て図を 1 つずつ組む。設定 (`securityLevel` strict など) は枠が固定して palette だけを受け取る。アプリ側は自分で作った枠の返事だけを信じ、返った SVG には前どおり `withoutDisallowedSvgResources` を掛ける。確認役の指摘で、図の組み立てをアプリ側でも 1 つずつ待ち行列に通し (30 秒は枠が受け取った時点から数える)、枠の入口の本体を `startFrame` に切り出して試験した | `components/Markdown/GrowiMarkdownPreview.tsx`、`components/Markdown/mermaidFrameClient.ts`、`mermaidFrame/` (`protocol.ts`・`render.ts`・`frame.ts`・`entry.ts`)、`public/mermaid-frame.html`、`vite.config.ts`、`docs/architecture.md` |
| SE-8 | 4d7c864a、f5292288 | base の無い `createAssetResolver` が、参照を正規化した結果ではなく書かれたままの文字列を返していた。相対参照も含めて `BLOCKED_ASSET_URL` (`data:,`) を返す。`TextEditor` を `fileUuid` 無しで呼ぶのは `GzipPreview` だけで、これだけだと `.md.gz` の相対画像が全部止まる。そこで `TextEditor` に `assetBaseFileUuid` を足し (リゾルバの基点にだけ使う)、`GzipPreview` が元の `.gz` の `fileUuid` と `shareToken` を渡す。画像は `.gz` と同じフォルダから、共有なら共有の経路で解ける。確認役の指摘で、基点が `TextEditor` の中でリゾルバに届くことを本物の `TextEditor` で試験し、HTML の取り込みは `fileUuid` のあるファイルだけに戻した | `Viewers/Common/siblings.ts`、`Viewers/Code/TextEditor.tsx`、`Viewers/Specialized/GzipPreview.tsx` |
| SE-44 | 2f9be0d1 | `sanitizeBookSection` は DOMPurify を `documentElement` にだけ掛け、`withPolicyInXhtml` は Document 全体を `XMLSerializer` で書き出すので、章のルートより前の `xml-stylesheet` 処理命令 (とコメント) が出力の先頭に残り、head に入れるオフラインの方針の meta より前に来ていた。直列化の前に、Document の子のうち doctype と根以外 (処理命令とコメント。根の後ろのものも) を取り除く | `utils/bookSanitize.ts` |
| SE-48 | e1755a4e | `withPolicyInXhtml` は最初の head の先頭に CSP の meta を入れるだけで、head より前の兄弟 (body・`link rel=stylesheet`・`@import` の style・根直下の img・svg の image) が文書順で meta より前に残っていた。head (無ければ作ったもの) を必ず根の最初の子へ移してから、その先頭に meta を入れる。根の start tag は meta より前に読まれるので、根の `style` 属性 (`background: url(...)`) も取り除いた。SE-44 と合わせて、文書順の最初は doctype・根・head・meta になる | `utils/bookSanitize.ts` |
| SE-47 | bd674e8a、17cab864 | Netron の `view.js` の 3 か所の `innerHTML` を直した。TextView の code・bold の書式は `view.escape` に通し、TensorView の `tensor.toString()` と layout・encoding のメッセージは `textContent` にし、DocumentationSidebar は名前・属性名・入出力名・型・option・range・制約・例を `view.escape` に通す (markdown の生成器が作る description はそのまま HTML)。CSP (`NETRON_CONTENT_SECURITY_POLICY`) を足し、`FRONTEND_OWN_POLICY_FILES` の `/netron/*` のヘッダと `index.html` の meta の両方に付けた。直しは `netron-hardening.patch` に足し、上流の 3 ファイルに当てると作業ツリーと `cmp` で一致することを確かめた。確認役の指摘で、生成器 (`markdown.Generator`) が `<code>`・`<pre>`・`<kbd>`・`<script>` の開きタグの後ろの text をエスケープしていなかった別の口も `_tokenizeInline` で塞いだ | `public/netron/view.js`、`public/netron/index.html`、`scripts/patches/netron-hardening.patch`、`async-setup.sh` |
| SE-45 | dc8f0177、498fa8bc | `.fit` の解析 (fit-file-parser 3.1.3) を SPA のメインスレッドで動かすと、細工した開発者フィールドの名前 (`__proto__`) で `Array.prototype` に書けた。解析を専用の Worker に移した。`fitParse.ts` (Worker の中だけで動く)、`fitImport.worker.ts`、`fitImport.ts` (`.fit` 1 件ごとに Worker を作り、答え・エラーのどれでも `terminate` する) を新設し、`GeoMapPreview` は parser を読み込まず結果の点と sessions だけを受け取る。Worker は同一オリジンの `/assets/fitImport.worker-*.js` で、本番の CSP のまま動く (Caddy も `async-setup.sh` も変更は要らない)。確認役の指摘で、`importFit` が buffer を transfer するため、props の `initialData` を渡すと detach されて再実行が `DataCloneError` になる休眠中の欠陥を、写しを渡す形と `postMessage` 失敗時の `terminate` で直した | `Viewers/Specialized/GeoMapPreview.tsx`・`fitParse.ts`・`fitImport.ts`・`fitImport.worker.ts` |
| SE-46 | fed17546 | three 0.183 の FBXLoader と USD(A) の解析器をメインスレッドで動かすと、ファイルの選んだ名前 (`__proto__`) で `Object.prototype` に書けた。USD(A)・USDZ は専用 Worker に移した (`usdParse.ts` が `USDLoader.parse` の読む側、`usdImport.worker.ts`・`usdImport.ts`)。ページ側は返った `specsByPath` と assets から `USDComposer` で場面を組む。FBX は Worker に移せず、ローダーに渡す前の予約名の事前検査にした (`fbxReservedNames.ts`。下の「方針の表と違うところ」)。実物の FBX 41 件 (38 MB) で誤検出は 0 だった | `Viewers/Specialized/ThreeDPreview.tsx`・`fbxReservedNames.ts`・`usdParse.ts`・`usdImport.ts`・`usdImport.worker.ts`、`types/three-usd.d.ts` |
| SE-49 | 9f4f58b5、63186818 | `isInternalDrag` は `types` に `application/json` があるかだけを見ており、一覧の空き・フォルダ行・パンくずの drop が `getData` の JSON をそのまま移動対象にしていた。別の文書から来た同じ型のドラッグで、利用者の知らないうちに inode を移せた。新規の `internalRowDrag.ts` が、行の dragstart で inode の一覧と payload をメモリに記録し、window の capture で dragend・blur・次の dragstart・drop の直後に消す。3 か所は同じ関数で記録から inode を取り、記録が無いか payload が記録と違えば何も移さない。確認役の指摘で、本物の `FileList`・`FileGrid` で dragstart から drop まで通す試験 (`rowDragPath.test.tsx`) を足した。実装は変えていない | `FileExplorer/utils/internalRowDrag.ts`・`droppedFiles.ts`・`useFolderDropTargets.ts`、`Components/Breadcrumbs.tsx`・`FileList.tsx`・`FileGrid.tsx` |
| SE-50 | c4d8e656、43f6278a | モバイルの自動削除は、削除の直前に記録した inode が File で大きさが同じかだけを見ていたので、同期先に書ける別の利用者が同じ長さの別の中身へ PUT すると端末の原本が消えた。サーバーの Inode JSON は mtime・ctime を既に返し、書き込みはどちらも動かす (ctime は誰も戻せない) ので、アプリ側だけで直した。`SyncRecord` が同期のときの mtime・ctime を持ち、`CleanupService.sameFile` が種類・大きさ・mtime・ctime の全部一致 (時刻 0 は信用しない) を見て、合わないものは消さず、件数を結果の文に出す。`sync_state.json` は版 3 に上げ、時刻の無い版 2 は読まない (次の同期でサーバーと照らし直す)。確認役の指摘で、結果の文に何が変更に当たるか (回転・移動・名前や共有の変更を含む) を書いた | `apps/mobile-app/lib/models/inode.dart`・`services/sync_store.dart`・`services/sync_engine.dart`・`services/cleanup_service.dart` |

### 方針の表と違うところ

- **SE-46: FBX は Worker に移さず、名前の事前検査にした** (決めること 9 の代案)。推奨は「FBX と USD(A) を専用の Worker に移す」だが、`FBXLoader.parse` は木の解析 (`TextParser`・`BinaryParser`、どちらも export されていない) と、テクスチャ (画像の復号に DOM が要る) と `Object3D` の組み立てを 1 回の呼び出しで行い、`Object3D` は structured clone で渡せない。ローダーごとは Worker に移せず、分けるには three の pnpm patch が要る (コンテナでの install とロックの更新が要る規模)。事前検査 (`fbxReservedNames.ts`) は、ローダーが読むのと同じバイト列でノード名の置かれる位置だけを調べ、`__proto__`・`constructor`・`prototype` と `Object.prototype` の名前 13 種があれば Error にする。ローダーの読む名前の上位集合なので回避できず、`Model::prototype` のような名前の中の語は通る。FBXLoader の他の二段書き込みは grep で洗い、`node[subNode.name][id]` と `currentNode[nodeName][id]` の 2 か所だけだと確かめた。USD(A) は推奨どおりに Worker へ移した。
- **SE-3: 枠の CSP は Caddy のヘッダでなく、枠のページの meta に付けた** (推奨の案どおりの形で、置き場所だけ)。X3D の枠と同じ形である。dev と本番の両方で効き、`async-setup.sh` を変えずに済む。本番では SPA の CSP ヘッダと meta の両方が効く (積集合)。
- **SE-8: 基点は `fileUuid` でなく、新しい prop `assetBaseFileUuid` で渡した**。PLAN は「`GzipPreview` は元の `.gz` の `fileUuid` と `shareToken` を `TextEditor` に渡す」だが、`TextEditor` の `fileUuid` は編集・共同編集の経路、`NetronPreview` (`isModel && fileUuid`)、プレビュー・viewMode の保存の鍵にも使われ、`.gz` の uuid を渡すと内側の拡張子によってモデルの表示が `.gz` の bytes を読む。目的 (`.gz` と同じフォルダから相対参照を解く。共有ならその経路で) は同じに満たしている。
- **SE-47: Netron の CSP は `img-src 'self' data: blob:`** (決めること 8 の推奨どおり)。副作用として、モデルの説明文 (ONNX の `doc_string` など) の https の画像は表示されなくなる。
- **SE-3: 同じオリジンの画像は図に使えなくなった** (振る舞いの変更)。枠の CSP は `img-src data: blob:` なので、同じオリジンの画像 (`A@{ img: "/api/fs/files/<uuid>/content" }` など) を名指す図は、図ごと「The source image cannot be decoded」のエラー表示 (ソース付き) になる。推奨の案どおりで欠陥ではない。画像を使うなら `data:` にする。`docs/architecture.md` の Mermaid の項に書いた。アプリ側の方針 (`isLocalImageSrc`・`allowImageSrc`) は第 2 の層として残る。エラー文言そのものは変えていない (mermaid の文言を書き換えると誤診の元になる)。
- **SE-50: 判定は記録の側の根までは塞がない** (決めること 10 の推奨の範囲)。mtime と ctime の比較は「同期した後の差し替え」だけを見分ける。下の「気づいた別の問題」に記録の側の根を書いた。

### 確認役の指摘

確認役の指摘が 11 件あった (SE-47 が 2 件、SE-3 が 3 件、SE-8 が 3 件、SE-45 が 1 件、SE-49 が 1 件、SE-50 が 1 件)。11 件とも実在し、直すか書いた。退けた件は無い。判定を変えなかった件が 1 件あり (SE-50)、2 件は欠陥でなく書き漏れだった (SE-3 の同じオリジンの画像、SE-8 の件数表)。

- **SE-47 (生成器 `markdown.Generator` が開きタグの後ろの text をエスケープしない)** (17cab864): 実在した。`_tokenizeInline` の text の腕が、`<code>`・`<pre>`・`<kbd>`・`<script>` の開きタグの後ろでは `match[0]` をそのまま返し、`<code> <img/src=x onerror=...>` が関数の `doc_string` 経由で要素として DOM に入った。常に `this._escape(match[0])` を通す形にした (html の token は描画側で `_encode` 済みなので、text も同じ扱いになる)。`netron-hardening.patch` は素の上流に当てると `view.js`・`browser.js`・`index.html` が作業ツリーと一致することを確かめ直した。`netronSinks.test.ts` に、4 種の開きタグ x 5 種の要素 (img・svg・meta refresh・iframe・link) を summary・description・属性/入力/出力の description に置く試験と、コード span の `<` が読める試験を足し、直しを戻すと新しい 2 件が落ちることを確かめた。
- **SE-47 (「生成器の description は今までどおり出す」試験が敵対的な入力を与えていない)** (17cab864): 実在した。上の試験を documentation sidebar の節に足して、3 経路 (summary・description・属性/入力/出力の description) で確かめた。
- **SE-3 (同じオリジンの画像が止まり図全体がエラー表示になることが書かれていない)** (561d420d): 実在した (推奨の案どおりなので欠陥でなく書き漏れ)。`docs/architecture.md` と `GrowiMarkdownPreview.tsx`・`mermaidResources.test.tsx` のコメントに書いた (上の「方針の表と違うところ」)。
- **SE-3 (図ごとの 30 秒の timer が postMessage の時点から数えられ、重い図 1 つの後ろの普通の図も同時に切れる)** (561d420d): 実在した。枠は 1 つずつしか組まないので、20〜30 秒かかる図の後ろに並んだ図の timer も同じ頃に切れ、`discardFrame` が pending の全部を「did not respond」で reject していた。`renderMermaid` にアプリ側の待ち行列を足し、前の図が決着してから次を枠に渡す。30 秒は枠がその図を受け取った時点から数え、timeout で枠を捨てても落ちるのは組んでいた 1 件だけで、後ろの図は新しい枠で組まれる。`mermaidFrameClient.test.ts` に 2 件を足し、直す前の実装で 2 件とも落ちることを確かめた。
- **SE-3 (枠の入口の「動く側」の経路の試験が無く、`mermaidRenderIsolation.test.tsx` のコメントが実態と合わない)** (561d420d): 実在した。入口の本体を window・appOrigin・mermaid を引数に取る `startFrame` (`mermaidFrame/frame.ts`) に切り出し、`entry.ts` は呼ぶだけにした。`mermaidFrame.test.ts` に偽の window で 5 件 (READY は親へアプリの origin だけに送る、origin が opaque でない・空・自分が親なら何も返さない、source や origin や形が違う要求に何も返さない、正しい要求に id 付きで RESULT・ERROR を返す、図を 1 つずつ組む) を足した。`mermaidRenderIsolation.test.tsx` の冒頭は、jsdom は枠を読まないので本物の mermaid は動かず、枠に図が渡ることとアプリの window が画像を取りに行かないことを見る試験だと直した。
- **SE-8 (`TextEditor` の `assetBaseUuid = fileUuid ?? assetBaseFileUuid` がリゾルバに届く試験が無い)** (f5292288): 実在した。`GzipPreview` の試験は `TextEditor` を差し替えていたので、綴りや prop の取りこぼしで `.md.gz` の相対画像が全部 `data:,` になっても通った。`textEditorAssetBase.test.tsx` は Monaco だけを差し替えた本物の `TextEditor` で、相対画像が `files/<uuid>/relative`・共有では共有の経路に解けること、基点が無ければ別のホストの綴りも相対画像も出ないことを見る (`assetBaseUuid` を `fileUuid` だけにすると 2 件が落ちる)。
- **SE-8 (`.html.gz` が兄弟ファイルを HTML に埋め込むようになり、NV-11 の経路が開く)** (f5292288): 実在した。`assetBaseFileUuid` は Markdown の画像を解く入口として足したもので、HTML の取り込み (`inlineHtmlAssets`) まで広げる意図は無かった。取り込みの effect の条件と cache の鍵を `fileUuid` に戻し、`.html.gz` は前どおり兄弟ファイルを埋め込まない (先頭の `..` が共有の外へ解ける経路を開かない)。`fileUuid` のある HTML は前どおり埋め込むことも試験にした。
- **SE-8 (research の件数表の low の行が古い)** (f5292288): 実在した。SE-8 が本文から消え、low が SE-9・10・11 の 3 件だけになったので、内容の列を「確定。ビューアの解析 3 件 (EAGLE・KiCad・VCD)」にした。
- **SE-45 (`importFit` が buffer を transfer するので、props の `initialData` を渡すと detach される)** (498fa8bc): 実在した (今の呼び手では起きない休眠中の欠陥)。`initialData` 由来の `.fit` は写し (`slice(0)`) を渡し、fetch 由来はそのまま transfer する。`importFit` は `postMessage` の失敗でも Worker を `terminate` して reject する (executor の中の throw は `done` を通らなかった)。`geoMapFitBuffer.test.tsx` と `fitImport.test.ts` に試験を足し、写しを外すと落ちることを確かめた。
- **SE-49 (`beginRowDrag` の呼び出しと window capture の clear の順序を通す試験が無い)** (63186818): 実在した。既存の `foreignRowDrag.test.tsx` は `beginRowDrag` を自分で呼ぶだけなので、`handleDragStart` が `setData` に戻っても、移動が全部黙って効かなくなる退行を捕まえられなかった。実装は変えず、本物の `FileList` と `FileGrid` で dragstart から drop まで通す `rowDragPath.test.tsx` (10 件) を足した。`FileList` の `beginRowDrag` を `setData` に戻すと 3 件が落ちることを確かめた。
- **SE-50 (持ち主自身の回転・移動・共有の変更でも「変更されていた」になり、以後ずっと自動削除の対象にならない)** (43f6278a): 挙動は実在するが、安全側に倒れるだけで誤削除ではなく、推奨の案 (mtime と ctime の比較) の範囲内なので、判定は変えていない。結果の文を「サーバー側で変更されていた (回転・移動・名前や共有の変更を含む) N 件は端末に残しました」にした。確認役の案の「同期履歴を消して同期し直す」は書かなかった。履歴を消した次の同期は、サーバーにある同名・同サイズのファイルをそのまま同期済みとして記録し直すので、同期先に書ける別の利用者の差し替えも基準になり、SE-50 が防いだ誤削除への道を文が案内することになる。

### テスト

- SE-3: `mermaidRenderIsolation.test.tsx` (本物の mermaid を使う回帰テスト。アプリの window への `img.src` と `<image href>` を記録し、チャットと file プレビューの両方の props で拒む URL が出ないこと)。直す前のコードで 2 件とも落ちた (URL が 2 回ずつ渡る)。ほかに `mermaidFrameClient.test.ts` (待ち行列・timeout・作り直し)、`mermaidFrame.test.ts` (枠のページの CSP・`render`・入口が動かない条件・`startFrame`)、`mermaidResources.test.tsx`。実機の Chrome (dev の Vite を CDP で開き、`/api/*` は全部失敗させた) で、枠の中では外部の画像を名指す図が 1 件も取得されず (listener のログが空、図は「The source image cannot be decoded」)、`data:` の画像・通常の図・シーケンス図・style 行は描け、アプリの window での同じ操作は listener に 2 件届く (測り方が効くことの対照)、枠のページを単独で開くと何も返さず、本番と同じ SPA の CSP ヘッダを付けた使い捨てのサーバーで配った枠でも描けることを確かめた。
- SE-8: `siblings.test.ts` (base 無しの 8 つの綴り `'/\\host'`・`'\\\\host'`・`'/'`+タブ+`'/host'`・https・`//` ほかが `data:,` になること、`data:`・解決済み URL は通ること)、`gzipPreviewAssetBase.test.tsx` (`GzipPreview` が基点と `shareToken` を渡すこと)、`textEditorAssetBase.test.tsx`。直す前のコードで 4 件が落ちた。
- SE-44・SE-48: `bookSanitize.test.ts` (32 件)。処理命令・コメントを根の前後に置いた 8 形、head の先頭の meta、根が html でない章の HTML 包み、整形式でない章の HTML 経路 (SE-44。直す前に 9 件が落ちた)。body 先・`link` 先・`@import` の style 先・根直下の img・svg の image・body と link の後に head・処理命令との組・根の style (SE-48。直す前に 8 件が落ちた)。
- SE-47: `netronSinks.test.ts` (10 件。shape・dataType・denotation・stride、文字列配列の値、関数の名前・属性名・入出力名ほか、CSP の値の一致、生成器の 4 種の開きタグ x 5 種の要素)、`caddyFrontendPolicy.test.ts`。直す前の 7 件が落ちた。実機の Chrome で、shape に img・`link rel=stylesheet`・目印要素を書いた `.safetensors` を開き、直す前の `view.js` では目印が要素になり、記録用サーバーに `/img-shape` と `/css` の要求が届くのを見た。直した後は文字として出て要求は 0 件、通常の `.safetensors` はスタイル・グラフ・サイドバーとも崩れずに開いた。
- SE-45: `fitImportIsolation.test.ts` (細工した `.fit` が解析した realm の `Array.prototype` に `'7'` を書くこと、`worker_threads` の中で動かすと汚れが worker 側に閉じること、`GeoMapPreview` が fit-file-parser を読み込まないこと)、`fitImport.test.ts`、`geoMapFitBuffer.test.tsx`。コンテナで `vite build` (lib の最小設定) して `fitImport.worker-*.js` が import を持たない単体の module (267 KB) として出ること、そのビルド済みの chunk を worker 風の scope で細工した `.fit` に流して汚れが chunk の realm に閉じることを確かめた。
- SE-46: `threeParsePollution.test.ts` (直す前の three が ASCII FBX・バイナリ FBX・USDA・`.usdz` の 4 種で `Object.prototype` に書くこと。`ThreeDPreview` の 2 件は直す前に落ちた)、`fbxReservedNames.test.ts`、`usdParse.test.ts` (`USDLoader.parse` と同じ場面になること、`worker_threads` の中で解析するとページ側が汚れないこと)、`usdImport.test.ts`。実物の FBX 41 件 (unity のキャッシュ。バイナリ 38 件・ASCII 3 件) で誤検出 0 を確かめた。`vite build` で `usdImport.worker-*.js` が単体の module として出ることを確かめた。
- SE-49: `foreignRowDrag.test.tsx` (直す前に 3 件が落ちた)、`rowDragPath.test.tsx` (10 件)、`droppedFiles.test.ts`。
- SE-50: `cleanup_test.dart` (14 件)・`sync_store_test.dart`。`sameFile` を旧判定に戻すと、時刻だけ動いたファイルが削除可になる 3 件が落ちる。
- 段の終わりの検査 (仕上げ役): ホストで `eslint .` (error 0 件。warning 194 件は `no-explicit-any` などの既存のもの)、`tsc -p tsconfig.app.json --noEmit` と `tsc -p tsconfig.node.json --noEmit` (どちらも 0 件。`tsc -b` そのものは `node_modules/.tmp` が別の所有者で書けないので、型検査だけを `--incremental false` で流した)。`apps/mobile-app` で `flutter analyze` (指摘 0 件)。`bash -n async-setup.sh`、`scripts/check-settings-registry.sh` (全項目 OK。`LLAMA_API_KEY` の「許可リストにあるがコードから読まれていない」の注意は前からのもの)、`scripts/check-proxy-routes.sh`、`scripts/check-doc-links.py` (233 ファイル、リンク切れ 0)、`./async-setup.sh settings --toml` が `docs/settings-reference.toml` と一致すること、`netron-hardening.patch` が作業ツリーに逆向きに当たること (`git apply --check -R`)。
- 段 11 の直前 (55db5206) から HEAD までの変更は、`apps/frontend-web`・`apps/mobile-app`・`async-setup.sh`・`scripts/patches/netron-hardening.patch`・`docs/` だけで、Rust (`apps/backend-rs`) は触っていないので、`cargo check --bins`・`cargo clippy` は流していない。
- 全件のテスト (`cargo test --lib` の全部・vitest の全部) は省略した (所有者の指示。GitHub の CI が使えなくなったので、全件は省いてよいと言われている)。各実装役は絞り込んだ試験を流しており、SE-47 は vitest 全体 (154 ファイル 1524 件)、SE-45 は全体 1532 件、SE-46 は全体 1565 件、SE-49 は全体 1572 件が通った (実装役が個別に流したもので、仕上げ役は流していない)。SE-3 の実装役も全体 1491 件が通った。
- 実機の確認のうち流していないもの: 本番ビルド (`pnpm build`) と実際の Caddy での配信 (SE-3・SE-45・SE-46)、実ブラウザでの `.fit`・FBX・USDZ の表示 (SE-45・SE-46)、ブラウザが XSLT を実際に適用するか・meta より前の取得を実際に出すか (SE-44・SE-48)、ONNX・`.npy` の実ファイル (SE-47)、Android・iOS の実機と dev のサーバー (SE-50)。dev の rag-backend は再起動もデプロイもしていない (Rust は変えていない)。

### 気づいた別の問題

- **SE-50: 記録の側の根は残る**。`chooseRemoteName` は同じ名前・同じ大きさの既存ファイルを、中身を見ずに前回送った写真として記録する。月のフォルダに書ける別の主体が、初回同期の前に同じ名前・大きさのファイルを置いておくと、その時点の mtime・ctime が基準になり、削除の根拠になる。サーバーに内容のハッシュが無い限り見分けられない (決めること 10 の代案。スキーマとアップロード経路の変更が要る)。持ち主の uid を記録して照らす弱い緩和はありうるが行っていない。
- **SE-50: 同期後にサーバー側で改名・移動した写真は、自動削除の対象から外れ続ける**。ctime は改名・移動・chmod でも動く。同期は記録が合う写真を飛ばすので、記録は更新されず、端末に残り続ける。結果の文に件数は出るが、記録を作り直す手段は「同期履歴の消去」だけで、消去すると上の記録の側の根が戻る。
- **SE-46: FBX は Worker に移せていない**。three を上げたときに、`FBXLoader` が別の二段書き込みを足していないかを grep で見直す (`fbxReservedNames.ts` の冒頭に書いた前提は `nodeName in currentNode` と `node[subNode.name][id]` の 2 か所)。根本は上流への報告 (own 判定か `Object.create(null)`) か、three の pnpm patch で `TextParser`・`BinaryParser` を export して Worker に移すこと。
- **SE-46: `usdParse.ts` は `USDLoader.parse` の読む側の写し**なので、three を上げて `USDLoader` の分岐 (zip の根レイヤーの選び方など) が変わると写しが古くなる。`usdParse.test.ts` が同じ場面になることを比べているが、USDC (クレート) の試料は無く比べていない。
- **SE-46: `USDComposer` は USDZ 内に無い外部のテクスチャ参照を `DefaultLoadingManager.resolveURL` で解き、そのまま取りに行く** (前の `USDZLoader` と同じ挙動で、今回は変えていない)。SE-8 の `createAssetResolver` のような止め方は USD には入っていない。ページの CSP は `img-src` を持たない (SD-5 の決定 2) ので、必要なら別件で見る。
- **SE-45: `fitParse.ts` が返す sessions は、parser が作った任意のキーのオブジェクトをそのまま clone で返す**。ページ側は `JSON.stringify` して表示するだけで、`__proto__` という own キーが入っていても structured clone は own property として作るので汚れない。将来 sessions を spread や `Object.assign` で別のオブジェクトへ移す人がいると、同じ型の問題が戻る。
- **SE-47: DocumentationSidebar の `entry.title` を `innerHTML` に入れている** (View の `sidebar._update`)。今は固定の文字列だけを渡すが、モデル由来の文字列を渡す呼び手を足すと SE-47 と同じ形になる。`TextView` の `code`・`bold` と `ValueView` の `_info`・`_bold`・`_code` の閉じタグが上流の綴りのまま (`<code>...<code>`・`<b>...<b>`) 閉じていないのは、見た目だけで危険ではないので直していない。
- **SE-44: 多層防御として、ファイル・共有の内容の配信 (`files.rs` の `guard_user_content_with`) が、`pages.rs` の `fetched_as_app_script` と違って `Sec-Fetch-Dest: xslt` の同一オリジン取得を拒まない** (調査の文書の N33 の提案)。今回は SPA 側だけで、バックエンドは触っていない。`bookSanitize.ts` は章の DOCTYPE をそのまま書き出す (`XMLSerializer` は内部サブセットを出さないが、doctype の再構築までは行っていない)。
- **SE-48: `sanitizeBookSection` は、接頭辞付きの根 (`<h:html xmlns:h=...>`) の XHTML の章で、DOMPurify が「root node is forbidden and cannot be sanitized in-place」で断って例外になる** (前からの挙動)。章が開けなくなるだけの安全側だが、`section.load` が例外で落ちるので本の表示が壊れる。根の start tag の属性は `style` 以外も meta より前に読まれる。他に取得を起こす属性は見つけていない。
- **SE-3: 枠から返った SVG は、これまでの mermaid の出力と同じく `withoutDisallowedSvgResources` を通すだけで `dangerouslySetInnerHTML` に入れている**。mermaid 自身が壊されて任意の SVG を返せる場合に備えた、アプリ側の追加の無害化 (DOMPurify の SVG プロファイルなど) は入れていない。`foreignObject` を使う図種を壊さないかの確認が要るため。枠は 1 つを全図で使い回すので、mermaid の状態汚染が図を越えて残りうる (30 秒の無応答で捨てるだけ)。file プレビューの `.mmd` や ```` ```mermaid ```` で、同じ origin の相対パスの img を使っていた図は、これまで描けていたものがエラー表示になる。そうした使い方は調べていない。要るなら、アプリ側で自分の origin の画像だけを `data:` に埋めてから枠に渡す手がある。
- **SE-3: `vite.config.ts` の tsx プレビューの cache まわりを共通化していない**。`app_config.rs` のテストが `vite.config.ts` に `join(process.env.XDG_CACHE_HOME, 'tsx-preview-runtime')` の文字列があることを見ているので、既存のプラグインには触れず、`mermaidFramePlugin` は同じ書き方で独立に持たせた (cache の読み書きの小さな重複が残る)。
- **SE-8: `TextEditor` が `fileUuid` 付きで `isModel` の拡張子 (`model.pbtxt.gz` など) を開くと、`NetronPreview` が `.gz` の中身でなく `.gz` の元ファイルの bytes を読む**。`assetBaseFileUuid` を別の入口にして避けたので `GzipPreview` では起きないが、将来 `fileUuid` を `GzipPreview` から渡すとこの罠に入る。`siblings.ts` 26 行の `no-explicit-any` の警告は前からある。
- **SE-49: dragend が届かない場合 (ドラッグ元の行が再描画で DOM から外れる) は、記録が次の dragstart・drop 後・blur まで残る**。その間は payload が記録と一致する drop しか通らないので、別のドラッグの番号は移せないが、記録は厳密に dragend で消えるわけではない。
- **ビューアの試験の流し方**: `apps/frontend-web/node_modules` が `rag-frontend-dev` 所有で、ホストの vitest と `tsc -b` は書き込めず失敗する。vitest はコンテナ (rag-system-dev) の中で、`.ts` を `worker_threads` で直接読む試験はコンテナの node に type stripping が無いので `typescript.transpileModule` して `data:` URL で読む形にした。
- **SE-3 の実装役は、自分の未コミットの変更を戻すために `git checkout vite.config.ts` を 1 回流した**。共有の作業ツリーの規則 (checkout 禁止) に反する操作で、他の人の変更は無く影響は出なかった。SE-8 のコミットメッセージの本文は、シェルのエスケープでバックスラッシュが二重に出ている (内容は読み取れる。履歴は書き換えない)。

### 次のセットアップで確かめること

`async-setup.sh` は SE-47 で `NETRON_CONTENT_SECURITY_POLICY` を足し、`FRONTEND_OWN_POLICY_FILES` の `/netron/*` に付けた (流していない)。ほかの件は SPA かモバイルアプリだけの変更である。dev の Vite は変更を自動で読み直す。

- **SE-47 (セットアップ後)**: Caddyfile の書き出しの後で、`curl -sI http://<dev>/netron/index.html` の応答ヘッダに `Content-Security-Policy` があり、`NETRON_CONTENT_SECURITY_POLICY` と同じ値であること (meta の CSP と合わせて効く)。本番相当 (Caddy の `file_server`) で実際に `.safetensors`・`.npy`・`.onnx` を開き、グラフ・サイドバー・「書き出し」(`data:` 画像) がヘッダ付きでも崩れず、DevTools の Console に CSP 違反が出ないこと。モデルの説明文の https の画像が表示されなくなったことは、決めること 8 の副作用である。Netron を再ベンダリングするときは `git apply scripts/patches/netron-hardening.patch` が通り、`index.html` の meta と `async-setup.sh` の値が `netronSinks.test.ts` で一致すること。
- **SE-3 (本番ビルド)**: `pnpm build` が `dist/libs/mermaid-frame/mermaid-frame.js` (約 3.4 MB) を出力し、`public/` を `dist/` へ hard-link する工程と衝突しないこと。本番の Caddy が `/mermaid-frame.html` と `/libs/mermaid-frame/mermaid-frame.js` を app の handle (SPA の CSP ヘッダ付き) で配ること。ヘッダ付きでも枠が描けることは使い捨てのサーバーで確かめたが、実際の Caddy と本番ビルドでは未確認。AI チャットに ```` ```mermaid ```` を含む回答を出し、図が描け、DevTools で `/mermaid-frame.html` の iframe が `sandbox="allow-scripts"` であること、外部の img を名指す図が取得されずエラー表示になることを見る。再セットアップ後に cache ディレクトリ (`/var/lib/rag-system/dev/frontend-cache/mermaid-frame/`) が書けること。
- **SE-45・SE-46 (本番ビルド)**: `/assets/fitImport.worker-*.js` と `/assets/usdImport.worker-*.js` が出て、SPA の CSP (`script-src 'self'`・`worker-src 'self' blob:`) のまま Worker として起動すること。細工した `.fit` と普通の `.fit` の両方を `GeoMapPreview` で開き、トラックが描かれ、開いた後で `Object.getOwnPropertyNames(Array.prototype)` に数字のキーが増えていないこと。通常の `.fbx` (バイナリと ASCII) と `.usdz` がこれまでどおり表示されること。ダミーの `.fbx` (`__proto__` の節) は「This FBX names a node ...」のエラー表示になり、`__proto__` だけの行の後にグループを置いた `.usdz` を開いた後も `Object.prototype.hasOwnProperty('<マーカー名>')` が false のままであること。
- **SE-44・SE-48**: 先頭に `xml-stylesheet` 処理命令を持つ XHTML 章の EPUB/MOBI、先頭に body を書いた章を持つ EPUB (`.azw3` に改名したもの)、骨格に処理命令を持つ AZW3 を dev の電子書籍プレビューで開き、章が描かれ、開発者ツールのネットワークに外部への要求が出ないこと (読み取りだけ)。
- **SE-49**: 別ウィンドウのページから `application/json` を載せたドラッグを落としても `batch-move` の要求が出ないこと。アプリ内の行ドラッグ (一覧の空き・フォルダ行・パンくず) は今までどおり移動できること。
- **SE-50 (所有者が実機で)**: 新しいビルドの配布が要る (サーバーの変更は無いので、デプロイ・再起動は不要)。更新後の最初の同期で、版 2 の `sync_state.json` が読まれず全写真をサーバーと照らし直すこと (初回同期と同じ負荷)。調査の文書の nv-39 の手順 (ダミーのアカウント A・B、B が同じバイト数の別の内容を PUT、A の端末で「今すぐ整理」) で、OS の削除確認にその写真が出ず、結果の文に「サーバー側で変更されていた 1 件は端末に残しました」と出ること。

## 段 12: ビューアの負荷 (2026-10-13)

SE-9・SE-70・SE-71・SE-10・SE-11・SE-72・SE-73 の 7 件を直した。
区分は、SE-9・SE-10・SE-11 が low、SE-70・SE-71・SE-72・SE-73 が要確認である。blocked・partial・not_a_defect の件は無い。
どれも細工した 1 つのファイルをビューアが開くとき、ファイルが宣言する数 (層の数・ビット幅・SIZE・入れ子の深さ) や、名前・文字列の長さが、読み込みや毎フレームの描画の仕事を 2 乗または掛け算で膨らませ、タブの主スレッドを止める欠陥である。
直し方は、ほぼ同じ型にそろった。宣言された数や深さに上限を置き、超えたら既存の「一部のみ描画」(clipped) か error 付きの feature に倒す。仕事を数える予算 (ExpansionBudget・MAX_SCH_FRAME_WORK) には、図形の個数でなく点・文字の数の重みを渡す。探索は 1 回だけ作る Map と Set から引く。
Rust のバックエンドと `async-setup.sh` は触っていない。変更は SPA のビューア (`ic/`・`vcd/`・`sequence/`・`Specialized/` の Vox) とその試験だけである。
どの件も、回帰の試験を先に書いて、直す前のコードで落ちる (または仕事の回数が上限を超える) のを見てから直した。SE-71 は 160000 文字の `=` の無い名前の並びが 18.6 秒、SE-11 は幅 400 万の値の書式化 20 回が 1.9 秒、SE-10 は銅箔層 4000 の基板が 1.9 秒かかった。いずれも node 上の vitest での計測で、ブラウザの主スレッドの実時間は見ていない。

決めること (PLAN の「着手前に決めること」) に、この段の項目は無い。SE-72 の直し方だけは、PLAN の表が「上限で挟むか、固定にする」の 2 案を挙げていて、上限で挟む案を採った (下の表の下)。

| SE | コミット | 何を変えたか | どこ |
| --- | --- | --- | --- |
| SE-9 | d1c4870c、af145b7d | EAGLE 回路図の symbolResolver が、名前の探索 (devicesets・symbols・gates・devices) と device の connects を鍵ごとに `.find` で引き直していたので、1500 deviceset で子の読みが 227 万回、1500 ゲートで 452 万回になった。ライブラリ・deviceset・device ごとに最初に引くとき 1 回だけ Map にし (同名は `.find` と同じく最初の 1 つ)、結果は part の object ごとに覚えた。新しい symbol は、polygon の頂点数 (curve 付きは 16 倍)・その他の図形 1 つ 1・symbol 自身 1 の重みを `MAX_SCH_SYMBOL_POINTS` (400,000) の予算から引いてから作り、尽きたあとの部品は missing として描く。読み込みの切り捨ては `SchDoc.loadClipped` に分け、`drawSch` が毎フレーム書き直す clipped と合わせた。確認役の指摘で、variant と key の文字数も 16 文字 1 点で予算から引くようにした (下の「確認役の指摘」) | `ic/eagleXml.ts`、`ic/kicadSch.ts`、`ic/kicadDraw.ts`、`ic/__tests__/eagleSchematicResolver.test.ts` |
| SE-70 | 059483a4、af145b7d | SD-37 の予算が、部品 1 個を `children.length + 1` と数え、polygon・polyline の点の数を数えなかった (回路図は図形 1 個を 1)。`packageWeight` を足し、部品 1・polygon は頂点の数 (curve 付きの頂点は 16)・curve 付き wire は 25・そのほかは 1 として、パッケージごとに WeakMap で 1 回だけ数える。回路図側は `symFrameWork` (部品 1・pin 1・poly は点の数・そのほかは 1) を symbol ごとに覚えて `MAX_SCH_FRAME_WORK` に足す。`drawSch` の共通経路にあるので、EAGLE・KiCad の S 式・KiCad の旧形式のどの入口でも同じ重みで止まる。確認役の指摘で、text と pin の名前・番号の長さも 16 文字 1 点で重みに足し、`drawText`・`textWidth`・`textBB` は 4096 文字で切るようにした | `ic/eagleXml.ts`、`ic/kicadDraw.ts`、`ic/kicadText.ts`、`ic/__tests__/eagleExpansion.test.ts` |
| SE-71 | 3c32243a、af145b7d | xmlLite の `readAttrs` の属性の正規表現が、`=` の続かない名前文字の並びの各位置から照合を始め、長さの 2 乗になった。名前の前に、直前が名前の文字でないことの後読み `(?<![\w:.-])` を足し、並びの先頭でだけ照合を始める。途中から始まる照合は、先頭から始めた照合が失敗するときにだけ成り立つので、読む属性の結果は変わらない。確認役の指摘で、xschem の `props` の正規表現にも同じ後読みを入れた (名前は最初の英字から取る従来の結果を保つ) | `ic/xmlLite.ts`、`ic/xschemParser.ts`、`ic/__tests__/xmlLimits.test.ts`、`ic/__tests__/xschem.test.ts` |
| SE-10 | 7a7e6dc8、af145b7d | KiCad 基板の `parsePCB` が、宣言された銅箔層を上限なしに積み、`expandLayers` が図形ごとに `indexOf` で重複を除いていたので、層数の 2 乗の仕事と層数倍の格納になった (98.6 KB・銅箔層 4000 で約 1.9 秒)。銅箔層を `MAX_COPPER_LAYERS` (64、KiCad は 32) で、宣言された層の総数を `MAX_DECLARED_LAYERS` (256) で切り、超えたら `PcbDoc.clipped` を立てて既存の「一部のみ描画」に乗せた。`expandLayers` の重複除去は挿入順を保つ Set にした。32 層の基板の展開の結果と順は変わらない | `ic/kicadPcb.ts`、`ic/__tests__/kicadPcbLayers.test.ts` |
| SE-11 | dfbbbf31、af145b7d | VCD の `$var` のビット幅が宣言どおりに保持され、値のラベルを書式化するたびに幅に比例した文字列とループが走った (20 変数・幅 100 万の 1 フレームが約 1.2 秒)。parser で幅を `boundedCount` で `MAX_VAR_WIDTH` (65536) に切り、`vcdFormat.ts` は `MAX_FORMAT_BITS` (4096) を超える幅では下位 4096 ビットだけを書式化して先頭に … を付ける。値の語が幅より長いときは小文字化の前に切り、`valueClass` の色も表示と同じ下位 4096 ビットで決める。16 進のループは配列に積んで join する。4096 以下の幅の結果は変わらない。確認役の指摘で、real・string の値も 256 文字で切るようにした | `vcd/vcdParser.ts`、`vcd/vcdFormat.ts`、`vcd/__tests__/vcd.test.ts` |
| SE-72 | 8942c021 | VoxPreview の床のグリッドの分割数が、SIZE (uint32) と並べたモデルの数で決まる外接箱の最大辺からそのまま出ていた (108 バイトで 30 億、SIZE 256 のモデル 20000 個で約 260 万。ヒープ不足は catch に入らない)。`voxParser.ts` に `voxPlacements` (モデルの並べ方を 1 か所に) と `voxGridFor` (置いた位置から外接箱・size・divisions を出す) を足し、divisions を `MAX_GRID_DIVISIONS` (200) で挟んだ。`VoxPreview` は同じ並べ方を使い、遠くに並ぶときは camera の far を辺に合わせて伸ばす。補助として `parseVox` は SIZE の各辺を `MAX_VOX_SIZE` (256) に挟む。普通のモデルのグリッドは変わらない | `Specialized/voxParser.ts`、`Specialized/VoxPreview.tsx`、`Specialized/__tests__/voxParser.test.ts` |
| SE-73 | 24d8206b | GenBank の location を読む `readExpr` が入れ子の深さを数えず、各段が下の span を写すので、仕事が (深さ x span の数) になった (深さ 5536 x 2 万 span で 7.8 秒)。`readExpr` に深さを渡し、operator (join・order・bond・one-of・complement・gap) の入れ子が `MAX_LOCATION_DEPTH` (32) を超えたら `LocationSyntaxError` にした。超えた location は error 付きで spans が空の feature になり、ほかの feature は読まれる。段数は入れ子に沿って数え、兄弟の数では増えない。EMBL など他の入口も同じ関数を通る | `sequence/location.ts`、`sequence/__tests__/parse.test.ts` |

`Specialized/` と `ic/`・`vcd/`・`sequence/` は、`apps/frontend-web/src/components/FileExplorer/Viewers/Specialized/` の下を指す。

### 方針の表と違うところ

- **SE-72: グリッドは固定にせず、上限で挟んだ**。PLAN の表は「上限で挟むか、他のビューアと同じく固定にする」の 2 案で、推奨と違う選択ではない。ボクセルの外接箱に合わせた床の大きさを保つため、挟む案を採った。普通のモデルの size・divisions は従来と同じ (試験で確認)。
- **SE-10: 宣言された層の総数にも上限 (`MAX_DECLARED_LAYERS` = 256) を足した**。PLAN の直し方は銅箔層の 64 と Set だけだが、調査の「最小の修正」にある「宣言された層の総数にも同じ上限」を取った。必須ではないが、行の数も 100 KB 級のファイルで止まらないようにするためで、実際の KiCad の層は約 60 なので影響しない。
- **SE-9: 予算に symbol の構築の重みを使った**。点の重みは SE-70 と同じ考え方 (polygon は頂点数、curve 付きは 16 倍) を使い、symbol 内の curve 付き wire は arc 1 件になるので 1 で数えた。SE-70 の「curve 付きの wire は 25」は回路図の net の wire (`segmentWires`) の話で、そちらは SE-70 で直した。上限は基板側の `MAX_PACKAGE_SHAPES` と同じ 400,000 にした。
- **SE-11: parser の `MAX_VAR_WIDTH` は PLAN に数が無かったので 65536 にした**。

### 確認役の指摘

確認役の指摘が 6 件あった (SE-9 が 1 件、SE-70 が 1 件、SE-71 が 1 件、SE-10 が 2 件、SE-11 が 1 件)。6 件とも実在した。退けた件は無い。すべて af145b7d で直した。

- **SE-9 (予算が図形の点にしか掛からず、複数ゲートの deviceset では variant と key が名前の全長ぶんゲートごとに作られて残る)**: 実在した。20 KB の deviceset 名 x 1000 ゲート x 各 1 instance で、`index.syms` の鍵だけで 20,006,890 文字が残り `loadClipped` も立たなかった。variant と key の文字数を 16 文字 1 点で予算から引くようにした。key は `take` の前に作る。通常の名前 (数十文字) は 3〜5 点で、通常の回路図は切られない。
- **SE-70 (text の長さと行数に上限が無く、部品数 x 文字列の長さが読み込みの `textBB` と毎フレームの `fillText` に掛かる)**: コードから実在を確認した。ブラウザでの停止そのものは観測していない (確認役も同様)。重みに text と pin の名前・番号の長さを足し、`drawText`・`textWidth`・`textBB` を 4096 文字で切る 2 本立てにした。2000 部品 x 100 KB の text の基板は clipped になり、1000 部品 x 100 KB の text の KiCad シンボルは 1 フレームの `fillText` が 780 回前後で止まる。
- **SE-71 (xschem の `props` の正規表現が同じ 2 乗の形)**: 実在した。C/T/B/N 行の末尾の `{...}` に `=` の無い 16 万字の並びを置くと 20 秒かかった。確認役は別の直し方を求めたが、手書きの走査にはせず、同じ結果を返す後読みの正規表現にした (`1abc=5` が `abc=5` になる従来の結果を保つ)。PLAN の SE-71 の行に範囲を広げた旨を書いた。
- **SE-10 (`expandLayers` の線形性を見る試験が `indexOf` 版に戻しても通る)**: 実在した。名前を 10 万個 (一意 5 万) にし、`indexOf` 版では 3.7 秒かかって落ち、Set 版では 500 ms 以内に通ることを確かめた。先頭 3 層の順の表明も足した。ソースは変えていない。
- **SE-10 (調査の要約表の low の説明が古い)**: 実在した。件数 1 に合わせて説明を直した (確認役の指摘で明示された修正なので調査の文書を触った)。この後 SE-11 が直ったので、いまの low の行は件数 0 のまま説明の文だけが残っている。medium の行も同じ状態で、件数表の説明は件数が 0 になった行では直していない。
- **SE-11 (real・string 型の変数の長い値が `formatReal` でそのまま返り、`fitText` が全長を測る)**: 実在した。`MAX_FORMAT_BITS` は vec・bit 側にしか掛かっていなかった。`MAX_FORMAT_CHARS` (256) で入口を切り、超えたら … を付ける。100 万文字の string 値 3 つを 1 フレーム描くと、直す前は `measureText` に 100 万文字が渡り、直した後は 257 文字以内である。

### テスト

- SE-9: `eagleSchematicResolver.test.ts` (8 件)。時間でなく子の読みの回数を数える。直す前は 1500 deviceset で 227 万回、1500 ゲートで 452 万回で、`MAX_SCH_SYMBOL_POINTS` が無く 600 ゲート x 1000 線の symbol が 60 万点を保持した (4 件が落ちた)。pad 番号がゲートごとに保たれること、curve 付き頂点が 16 倍の重みで切られること、普通の回路図が切られないことも見る。確認役の指摘で、長い deviceset 名の試験を 2 件足した。
- SE-70: `eagleExpansion.test.ts` (新規 7 件に text の 4 件を足した)。直す前に基板の curve 付き polygon・直線の polygon・curve 付き wire は clipped にならず、EAGLE の回路図は `lineTo` 2,004,006 回、KiCad の回路図は 1,999,000 回だった (5 件が落ちた。普通のパッケージと symbol が切られない 2 件は直す前から通る対照)。text は直す前に 3 件が落ちた。
- SE-71: `xmlLimits.test.ts` に、`=` の無い長い並び・空白だけの並び・`=` の後に値の無い並び・短い名前の繰り返しが 500 ms 以内に終わること、通常の属性 (引用符 2 種・引用符なし・`=` 前後の空白・連結・`xlink:href`・実体参照・値の無い名前) の結果が変わらないことを足した (直す前は 2 件が落ちた)。`xschem.test.ts` に同じ形の試験を足した。
- SE-10: `kicadPcbLayers.test.ts` (5 件。上限と clipped・総数の上限・32 層が切られない・順と重複除去・長い一覧が線形)。直す前は 2 件が落ちた。
- SE-11: `vcd.test.ts` の `declared bit width (SE-11)` (5 件) と real・string の 2 件。直す前は書式化 1926 ms・1 フレーム 1192 ms で落ちた。
- SE-72: `voxParser.test.ts` (4 件。SIZE 4e9 の切り詰め・20000 モデルが 500 ms 以内で divisions 200 に収まること・普通のモデルが従来と同じこと・ボクセル無し)。直す前は `MAX_GRID_DIVISIONS` と `MAX_VOX_SIZE` を一時的に無効な値にして 2 件が落ちるのを見た (divisions 2,599,998)。
- SE-73: `parse.test.ts` (complement 2000 段 x 5000 範囲が error 付きで 50 ms 以内に返ること・join 5536 段が上限の error になること・32 段は読めて 33 段は拒むこと・兄弟 200 個は切られないこと・実データの 2〜3 段の形が従来と同じ spans を返すこと)。直す前は 3 件が落ちた。
- 段の終わりの検査 (2026-10-13、HEAD af145b7d): `tsc -b` (コンテナ rag-system-dev。ホストは `node_modules/.tmp` が rag-frontend-dev 所有で書き込めない) がエラー 0 件、`eslint .` (ホスト) がエラー 0 件・警告 194 件 (すべて前からの `no-explicit-any` などで、この段のファイルは警告 0 件)、`scripts/check-doc-links.py` が 233 files・0 broken。段の中の各件の実装役は、Specialized (ic・vcd・sequence・Vox) の vitest をコンテナで流して通した (最後の確認役の指摘の後は Viewers の vitest 948 件)。この段は Rust と構築のスクリプトを触っていないので、cargo・clippy・`bash -n`・`check-settings-registry.sh`・`check-proxy-routes.sh` は流していない。全件のテスト (cargo test --lib・vitest の全部) は省略した (所有者の指示)。

### 気づいた別の問題

- **EAGLE の回路図の予算は、ファイル全体で共有する**。`eagleSchematic` は `loadClipped` をシート単位で立てるが、予算はファイル全体で共有する。シート 1 で尽きるとシート 2 以降もすべて印が付く。後のシートがキャッシュだけで足りても印が付くが、安全側なので直していない (SE-9)。
- **KiCad の PCB のフットプリント (`kicadPcb.ts`) の polygon・poly の点は、SE-70 の予算 (`MAX_PACKAGE_SHAPES`) の外にある**。SE-70 の経路は EAGLE の基板と回路図だけで、KiCad の PCB は点の数が部品の数に掛かる形が残っていないか調べていない。
- **SE-70: ブラウザでの停止そのものは観測していない**。text の長さが部品の数に掛かる形は、コードの読みと node 上の試験で確かめた。
- **SE-71: `readAttrs` の呼び手は `parseXml` 1 か所だけ**で、xmlLite の使い手 (`eagleXml`・`eagleBin`) の試験も通る。ブラウザ (Chromium) の主スレッドでの実測は node 上の vitest だけで、所有者が 40 KB・80 KB のダミー `.sch` を dev で開く確かめは未実施。
- **SE-72: `Box3.setFromObject(instanced)` とカメラの中心はまだ three の箱を使う**。20000 モデルのような遠い並びでは中心・カメラ位置が非常に遠くなり、float の精度で見え方が荒れうる (崩れるだけで負荷の問題ではない)。モデルの数 (XYZI チャンクの数) の上限は入れていない。ボクセル 0 個のモデルは `MAX_VOX_VOXELS` の予算に入らず、`models` 配列と `voxPlacements` の仕事がファイルの大きさに比例する (線形で、実害は小さい)。
- **SE-73: `readExpr` は operator ごとに `c.s.slice(c.i)` で残りの文字列を切って正規表現を当てている**。V8 では slice が安いので 30 万片の join の試験 (SD-86) は速いが、エンジンによっては片の数の 2 乗になりうる。location の継続行の連結 (`parse.ts` の `feat.loc`) と feature の数には上限が無く、深さの上限で 1 feature あたりの仕事は (32 x span の数) に収まったが、feature の数に比例する仕事の係数は残る。
- **SE-11: `VcdPreview` の値の列 (カーソル位置) は `useMemo` で全行を書式化する**。書式化 1 回の仕事は上限で一定になったが、行の数は読み込んだ変数の数まで増えうる。また `valueClass` は下位 4096 ビットだけで色を決めるので、4096 ビットより上の x/z だけが違う巨大な値は色が x にならない (表示と一致する意図的な選択)。
- **ホストの `tsc -b` は書き込めず落ちる**。`apps/frontend-web/node_modules/.tmp` が rag-frontend-dev 所有で、tsbuildinfo を書けず TS5033 (EACCES) になる。ホストでは `tsc -p tsconfig.app.json --noEmit --incremental false` で代わりに確かめ、`tsc -b` はコンテナで流した。
- **他セッションの headless Chrome が残っている** (pid 2139281、別の会話のスクラッチパッド `.../a0248853-.../ui/out/chrome-soDhWU`)。この段の作業のものではないので触っていない。

### 次のセットアップで確かめること

`async-setup.sh`・設定・スキーマはこの段で触っていないので、セットアップ側の確認は無い。dev の Vite は変更を自動で読み直す。所有者が dev の SPA で確かめる場合は次のとおり。

- **SE-9・SE-70**: 調査の文書の nv-59 の手順。36 KB の EAGLE 基板と 108 KB の KiCad 回路図を自分だけが見えるフォルダに置き、EcadPreview で開いて「図形が多いため一部のみ描画しています」が出ることと、パン 1 回の描画時間を見る。巨大な EAGLE 回路図も同じ表示になる。
- **SE-71**: 40 KB・80 KB のダミーの `.sch` (`=` の無い名前の並び) を開いて、タブが止まらないこと。
- **SE-72**: 108 バイトの 2 モデルのダミー `.vox` と、SIZE 256 の多数のモデルの `.vox` を VoxPreview で開き、タブが止まらず、エラー表示に戻らず描画されること。
- **SE-73**: complement を数千段入れ子にして内側に約 1 万個の範囲を置いた 200 KB 程度のダミー `.gbk` を開き、タブが止まらず、その feature だけが `operators nested more than 32 deep` の error で出て、ほかの feature が読まれること。

## 締め (2026-10-13)

80 件のうち 79 件を直し、方針の進捗表は全段 ✅ (79/79) になった。SE-23 は、管理者の共有が管理者の権限で動くのは仕様だという所有者の判断 (2026-10-12) で、行わない。
方針 ([security-review-fixes-2026-10-12.md](../plan/done/security-review-fixes-2026-10-12.md)) と調査 ([security-review-2026-10-12.md](../research/done/security-review-2026-10-12.md)) を done に移した。調査の文書に残る節は、行わない SE-23 だけである。
記録と実際のコミットの突き合わせでは、SE-1〜SE-80 (SE-23 を除く) のすべてが、15fb0d8b の後のコミットのメッセージに出てくることを確かめた。

直さなかった範囲と、段ごとの「気づいた別の問題」のうち残るものは、remaining.md に新しい番号で移した。

| 番号 | 内容 |
| --- | --- |
| 40・41 | SE-15・SE-38 の残り (段 6 の時点で足した) |
| 42 | 見ていない範囲 (網羅の点検役 c6 が挙げた 5 つ・開き直した 1 単位・結論を出さずに閉じた 2 つ・精査の限界) |
| 43 | 公開共有のハードリンクの名前が、共有の外の名前を出しうる (SE-2 の残り) |
| 44 | AI サービス以外の応答の上限なしの読みと、redirect の方針 (SE-60 の残り) |
| 45 | root を通す所と、同じ uid で同居するサービスの残り (SE-29 の残り) |
| 46 | サーバー側の小さな欠陥 (キャッシュ・容量・共同編集・AI チャット・写真・試験の揺れ) |
| 47 | クライアント側の小さな欠陥 (モバイル・3D・Netron・Mermaid・ビューアの負荷) |

SE-23 は remaining.md の「仕様として確定した制限」に書いた。実機で確かめていない項目は、同じ文書の「実機確認が残っている修正」から、各段の「次のセットアップで確かめること」を指した。
調査の文書の件数表は、直した後の状態に書き直した (low と medium の行が 0 件のまま説明の文だけ残っていた)。方針の「79 件のうち 69 件は要確認」は、SE-23 を含む数だったので 68 に直した。

### 全体の検査

GitHub の CI は使えず、全件のテストは所有者の指示で省いた。流したのは軽い検査だけで、結果は次のとおり。

- Rust (コンテナ rag-system-dev): `cargo check --bins` 終了 0・`cargo clippy --all-targets --no-deps -- -D warnings` 終了 0 (警告 0)。この締めでは Rust のソースを触っていないので、clippy は段の途中のビルドの結果が使われ、0.21 秒で終わった。
- フロント: eslint はエラー 0 (警告 194、既存の `no-explicit-any` など)。`tsc -b` はコンテナで終了 0 (ホストは `node_modules/.tmp` が rag-frontend-dev 所有で書き込めない)。
- 構築: `bash -n` (async-setup.sh と scripts/*.sh) は全部通り、`check-settings-registry.sh` と `check-proxy-routes.sh` は終了 0、`check-doc-links.py` は 233 ファイルで切れたリンク 0。
- 流していない: `cargo test`・vitest・pytest の全件、dev での実機の確かめ (バックエンドの再起動・デプロイ・`async-setup.sh` の実行はしていない)。
