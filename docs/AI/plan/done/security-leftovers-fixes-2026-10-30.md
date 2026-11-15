# セキュリティの精査の残り (39・42・45〜47) の直し (2026-10-30)

> 2026-11-15: 進捗表の全段が ✅ (47a は「行わない」) になったので、`done/` に移した。これは RAG-System の同じ名前の文書の写しで、RAG-System の側も同じ日に `done/` へ移した (RAG-System の `docs/AI/plan/done/`)。

元の調査: [security-leftovers-remaining-2026-10-31.md](../../research/open/security-leftovers-remaining-2026-10-31.md) (39 と 46 の 7z は済んで [security-leftovers-remaining-2026-10-26.md](../../research/done/security-leftovers-remaining-2026-10-26.md) に残した)。番号は元のまま。
各項目の詳しい事実は、[security-review-fixes-2026-10-12.md](../../prs/security-review-fixes-2026-10-12.md) の該当する段の「気づいた別の問題」にある。

38 (Collabora の同じオリジン) は 10-27 に運用者が受け入れ、行わないと決めた。46 の「AI チャット」は 10-30 に [chat-stop-and-follow-2026-10-30.md](chat-stop-and-follow-2026-10-30.md) の CS2 で済んだ (prs [chat-operation-stop-2026-10-30.md](../../prs/chat-operation-stop-2026-10-30.md))。調査 `security-leftovers-remaining-2026-10-26.md` の 46「AI チャット」の分け方は、この方針を行う別のセッションが 46 の残りと一緒に直す。

## 方針

### 39. root のバックエンドの中で読む、利用者のファイルのパーサの残り

- 10-26 に C / C++ のもの (RAR・SQLite・zstd) と 7z の見出しを、変換用の利用者の子 `rag_parse` に出した。同じ形で、残りを `rag_parse` に出す: 7z の項目の展開 (`sevenz-rust2`)・`delharc`・`cab`・`icns`・PE のアイコン・利用者のファイルを読む `image` のデコード。
- 渡すのは作業場所の写し (RAR・SQLite と同じ)。写しを読むので、7z の前検査と読みの間の差し替え (46 の 7z) も無くなる。
- yrs (共同編集) は外に出さない。セッションの状態がバックエンドのメモリにあり、更新を受けるたびに木を持ち続けるので、1 回ごとに子へ渡す形にならない。量の上限 (SR-28 など) と作業量の上限で抑える。残る検査は 46c。
- 出さなかったもの: 索引ワーカー (`rag_index_worker`、利用者 `rag-index`) の `prepare_indexable_image_bytes` は、root でない別のプロセスなので対象にしない。管理者だけが置くブランディングの画像 (`api/branding.rs`) と、ImageMagick・ffmpeg・heif・JxrDecApp が書いた PNG・TIFF の読み戻し (変換器の出力) は、利用者の書いたファイルそのものではないので、バックエンドの中のままにした。

### 45. root を通す所と、同じ uid で同居するサービス

- 45a: FUSE が uid 0 を、持ち主・ACL の判定なしで通す範囲を、バックエンド自身の要求だけに絞る。smbd など別の root の要求は、利用者として判定する。
- 45b: 同じ uid を共有するサービスの組を洗い、互いの `/proc` を見られるものに `PrivatePIDs=yes` (か同じ効果) を付ける。
- 45c: coolwsd が WOPI ホスト (アプリ自身) を外部データの取得先に加える件。アプリが認証なしで返す GET を洗い、文書の中身から読めて害になるものを塞ぐ。

### 46. サーバー側の小さな欠陥

- 46a SMB と強制ログアウト: SMB の有効化に、キャッシュでなくその場で確かめたサインイン (`webdav_login_verified`) を求める。強制ログアウトの `forget_user` の完了を待てるようにする。`pdbedit -x -u` の終了コードを手元の Samba で確かめ、非 0 の版でも行が残らない形にする。
- 46b 容量: チャットの送信 (添付) と、変換・高解像度化・生成の出力に、利用者ごとの同時数と量の上限を付ける。今ある容量の仕組み (空きの下限・共有の割り当て) に載せる。
- 46c 共同編集: `work_limit` に `conflicting_items.clear()` とブロックの分割の作業量も数える。歩数を使い切った文書が、閉じたセッションとして残らない形にする。vendor の yrs の `read_string` (`from_utf8_unchecked`)・`Range<u32>::decode` (検査なしの足し算)・`Any::decode` の入れ子の深さに、検査と上限を入れる (上流への報告は所有者が行う)。
- 46d 写真: クラスタが 0 本になった人物を消せるようにする (SE-1)。`list_public_photo_assets` と `list_similarity_groups` を重い読みの門に入れる。lexical 索引の文書に、隠れたフォルダの名前を入れない (SE-5)。PhotoExplorer の SSE が 429 で失敗した購読を作り直す。
- 46e GPU と変換器: realesrgan の CPU 指定 (`-g -1`) が動かない件を直す (動かせないなら設定で CPU を選べないようにする)。私有の `/dev` に `/dev/pts` を入れ、pty を使う MCP サーバーを動かす。`AI_EDIT_BACKUP_DIR` の先が symlink なら断る。

### 47. クライアント側の小さな欠陥

- 47a モバイルの自動削除 (SE-50): サーバーが内容のハッシュを返せるかを確かめ、返せるなら自動削除の基準に使う。Flutter の試験を流せないなら、行わないと決めて理由を書く。
- 47b 3D: `USDComposer` が USDZ の中に無い外部のテクスチャを取りに行かないようにする。three を上げたときの見直し (FBX・`usdParse.ts`) は、版を上げる段の話なのでコメントに残す。
- 47c Netron・電子書籍・XSLT: DocumentationSidebar の `entry.title` を文字として入れる。`guard_user_content_with` が `Sec-Fetch-Dest: xslt` の同じオリジンの取得を拒む。接頭辞付きの根の XHTML の章で `sanitizeBookSection` が例外にならない。
- 47d Mermaid: 枠から返った SVG を、アプリの側でも無害化してから入れる。
- 47e ドラッグ: dragend が届かないときに、記録が次の操作まで残らない。
- 47f ビューアの負荷: EAGLE の回路図の予算をシートごとに。KiCad PCB のフットプリントの polygon・poly の点を `MAX_PACKAGE_SHAPES` の予算に入れる。VoxPreview の遠い並びの精度と XYZI チャンクの数の上限。GenBank の `readExpr` の切り出し・location の継続行・feature の数の上限。VcdPreview は見える行だけを書式化する。

### 42. 4 回目の精査で見ていない範囲

挙げた範囲を読み、欠陥が確かめられたら直す。読んだ範囲と結論をこの文書に書く。

- 42a: 動画のキーフレームを 1 回の AI 解析にまとめて送るときの大きさ。可視性の再計算が書き込みの接続を占める時間。アップロードの後の派生物が、容量の下限と共有の割り当てに数えられているか。
- 42b: 同じオリジンで配る外部のスクリプト (EmulatorJS・Ruffle・Scratch の GUI) が、DOM から設定を読む道具にならないか。
- 42c: DXF と 3MF の展開の予算が点と三角形を数えているか。3D ビューアが `Object.prototype` に書かれた値を読んで害になる箇所。fit-file-parser が書いた値を読む箇所。
- 42d: WebDAV の Basic のサインインで、LDAP が確かめた名前と、uid を決める NSS の名前が、同じアカウントを指すか。

精査そのものの限界 (稼働中の環境・上流のソフトウェアの実行時の挙動) は、静的に読む範囲の外なので残る。

## 進み具合

| 段 | 内容 | 状態 |
| --- | --- | --- |
| 39 | 残りのパーサを `rag_parse` に出す (7z の差し替えも) | ✅ 10-31: 7z の項目の展開 (写しで渡す)・LHA・cab (一覧)・icns・PE のアイコン・ANI・利用者の画像の `image` のデコード (サムネイル・顔の切り出し・写真の解析・高解像度化) を `rag_parse` に出した。`parse_helper` の試験 9 件 (7z の項目・LZH と cab・icns・画像・写しで渡すことの検査) と `pe_icon`・`ani_cursor`・`archive` の試験が、rag-system-dev で本物の `rag_parse` を通って 60 件通過 (ホストでは同じ試験が本体の中の代わりの経路で通る)。番人 `libunrar_and_the_preview_are_named_in_the_helpers_files_only` に delharc・cab・icns・7z のデコーダ・PE のアイコン・ANI・`ImageReader::open` を足した。`cargo test -p fs --lib` は 1572 件通過で、落ちるのは前から落ちる 2 件だけ。yrs は外に出さない (下)。[prs](../../prs/parsers-to-rag-parse-2026-10-31.md) |
| 45a | FUSE の uid 0 をバックエンド自身に絞る | ✅ 10-31: `Caller::of_request` が、要求元のプロセスが自分でない uid 0 を何も持たない利用者 (4294967294) に置き換える。例外は smbd の接続がルートを root で調べる getattr/access だけ。試験 `root_from_another_process_is_judged_as_a_user` と、dev で root の `ls` が断られ、一時の利用者で `smbclient` が通るのを確認 (例外なしでは `BAD_NETWORK_NAME`)。[prs](../../prs/fuse-root-from-other-processes-2026-10-31.md) |
| 45b | 同じ uid のサービスの `/proc` | ✅ 欠陥なし (10-31): `setup/container/95-units.sh`・`60-builds.sh` が書くユニットを render して uid ごとに数えた。複数のユニットが同じ uid で動くのは rag-ai (whisper・clip・face・kokoro・separator・yomitoku・llama-embedding) と rag-convert@ の実行ごとだけで、どちらも `PrivatePIDs=yes` が付いている (`ai_unit_sandbox_lines`、`rag-convert@.service`)。ollama・rag-index・rag-frontend-dev は 1 つずつ別の uid。root はバックエンドと `rag-loopback-guard` (nft を読み込むだけの一度きりで、プロセスが残らない) で、バックエンドは FUSE のマウントをホストに見せるため名前空間を持てない (`rag-backend.service` の注釈、SR-16)。コードは変えず、番人 `units_that_share_a_user_do_not_see_each_other_in_proc` (core/src/setup_script.rs、本番と dev の render) を足した |
| 45c | coolwsd の外部データと、認証なしの GET | ✅ 欠陥なし (10-31): WOPI ホストは Caddy の公開サイトそのもの (`/api/wopi` の行、`proxy-routes.json`) で、coolwsd は Cookie もトークンも持たない。認証なしで答えるのは `build_router` が user・worker・dav の外に置く経路だけ: 公開設定 (`config::public_router`)・ブランディング・利用者が公開したページ・ログインの転送・秘密を要るコールバック (OIDC の state、Drive の state、`frontchannel-logout` の sid)・共有 (自分のトークン)・WOPI (アクセストークン)・Collabora 自身の許可表の入口。どれも、どの訪問者にも見えるものだけを返す。user・worker・dav の経路は資格なしで 401/403 で、認証なしの運用 (`no_auth`) では `host_is_this_site` が `host.docker.internal` の名前の要求を 403 にする。dev で `Host: host.docker.internal:28080` を付けた `/api/fs/system/version` が 403、`/dav/` が 403、`/api/wopi/files/x` が 401、`/api/v1/worker/x` が 404、公開設定だけ 200 なのを見た。`/api/setup` は loopback 以外 403 の規則 (`80-caddy.sh`) で止まる (コンテナの橋からの要求は 127.0.0.1 でない。これは規則を読んだだけで、橋越しには試していない)。コードは変えず、番人 `the_routes_that_answer_without_a_credential_are_the_known_ones` (api/wopi.rs) を足した: 認証なしの経路を増やすと、この判断を見直すまで落ちる |
| 46a | SMB と強制ログアウト | ✅ 10-31: SMB の有効化が `WebdavLogins::login_fresh` (キャッシュを読まず、ディレクトリが今確かめたものだけ) を使う。`forget_user` が `SmbForget` を返し、強制ログアウトと辞めた利用者の掃除は SMB の行が消えてから返る。`Passdb::remove` は pdbedit が失敗しても一覧で行が無ければ成功。試験 `a_fresh_login_is_never_answered_from_the_cache`・`enabling_needs_a_fresh_check_and_a_logout_can_be_waited_for` と `api::smb`・`api::webdav_login` 24 件通過。pdbedit -x: dev の 4.23.6 とホストの 4.19.5 とも名前が無ければ 255、passdb にだけ残る名前は 4.23.6 で 0・行は消える (4.19.5 は root が要り未確認)。[prs](../../prs/smb-enable-fresh-login-2026-10-31.md) |
| 46b | 容量 (利用者ごとの上限) | ✅ 10-31: (1) チャットの録音の送信は 1 人 3 件同時・待ちは 24 件まで (429)、チャットのファイルの合計 (仮置きの録音と会話の添付・作ったもの、`ai_chat_attachments` の合計) は `ai_chat_files_max_bytes_per_user` (20 GiB、0 で検査しない) までで、始める前・本文の途中・書き終わりに測り、超えれば 507 で `.part` を残さない。(2) チャットのリクエストの添付は 32 件・合計 32 MiB・1 件 12 MiB まで (413。1 件の上限は申告の size でなく中身で測る)、利用者の合計を超える分は 507 で、ターンを作る前に断る (`start_turn`)。(3) ジョブの出力のダウンロード用の保持は `user_job_downloads_max_bytes_per_user` (10 GiB) まで: 動いているジョブが確保した分と終わったジョブの出力の実バイトを、始めるときに表の錠の中で数え、超えるジョブは `StartError::OutputQuota` (507)。同時数は SD-19 の 8 件・2 件が元からあり、足さない。試験 `a_users_chat_files_are_limited_in_all`・`a_user_has_only_so_many_uploads_on_their_way_and_waiting`・`a_request_and_a_user_carry_only_so_much`・`what_a_user_holds_for_download_is_limited` (キャンセル・失敗・消えた分は枠が戻る)。`cargo test -p fs --lib` は 1594 件通過で落ちるのは前から落ちる 2 件だけ、`check-settings-registry.sh` と `settings --toml` の差は 0。[prs](../../prs/per-user-limits-2026-10-31.md) |
| 46c | 共同編集の作業量と yrs の検査 | ✅ 10-31: (1) `work_limit::take_work` で `conflicting_items.clear()`・分割 (`ClientBlockList::insert`・`Item::splice`) の作業量も歩数から引き、尽きたら `Update::integrate`・`apply_delete` が止まる。(2) 更新が文書を使えなくした拒否 (`DOCUMENT_TOO_COMPLEX`・`DOCUMENT_NOT_TEXT`) ではセッションをテーブルから外す (`CollabManager::evict`)。(3) `read_string`・v2 の `StringDecoder` は UTF-8 を検査、`Range<u32>::decode` は `checked_add`。`Any::decode` の深さの上限は SE-63 で既に入っていた (試験もある)。パッチ `yrs-bounded-decode.patch` を更新 (素の 0.24.0 に当てて vendor と同じ)。試験 `the_work_limit_covers_the_splits_of_a_delete_set`・`the_decoder_checks_utf8_and_the_end_of_a_range` は vendor を戻すと落ちる、`a_spoiled_session_is_not_kept`。`cargo test -p fs --lib editor_collab` 47 件通過。上流への報告は所有者。[prs](../../prs/collab-work-limit-yrs-checks-2026-10-31.md) |
| 46d | 写真 (人物の削除・重い読みの門・隠れた名前・SSE) | ✅ 10-31: (1) 空の人物は `DELETE /api/fs/photos/people/:id` で消せる (`require_person_writable` で作成者と管理者だけ、顔があれば 409、確かめと削除は 1 つの書き込み)。画面は顔のない人物だけに削除ボタンと確認を出す。(2) 調査の `list_public_photo_assets`・`list_similarity_groups` は整理で名前が変わっていた: 共有の言葉なしの新しい順のページ (`run_page`) と、持ち主側も含む `PhotoAccess::heavy` を門の中に入れた。(3) 方針の「文書から外す」は、持ち主のフォルダ名での検索を失うので取らず、共有の訪問者の順位と上位の選択を、訪問者に見える文書の BM25 だけで付ける (`search_fts_seen_as_within`)。(4) SSE は `useReconnectingEventSource` (AR-91) が 429 を含む失敗の後に作り直すので欠陥なし。試験 `a_person_with_no_cluster_is_deleted_by_its_creator_or_an_admin`・`a_shares_page_without_words_waits_in_the_heavy_read_gate`・`the_owners_similarity_listing_waits_in_the_heavy_read_gate`・`the_visitors_ranking_does_not_count_hidden_folder_names`。`cargo test -p fs --lib` の `api::` 460・`photo` 182 件通過、vitest の契約の試験通過。[prs](../../prs/photo-person-delete-gate-lexical-2026-10-31.md) |
| 46e | GPU と変換器 (realesrgan の CPU・`/dev/pts`・バックアップの symlink) | ✅ 10-31: (1) CPU モードを `-g 0` + `VK_ICD_FILENAMES` (Mesa の lavapipe) に替え、CPU で本当に動く道にした。dev で `-g -1` は `invalid gpu device`、lavapipe では出力ができ、試験 `the_cpu_mode_runs_the_model_on_the_software_device` が dev で本物の converter 経由で通る。(2) 私有の `/dev` に専用の devpts と `/dev/ptmx` を足した。`a_stdio_server_has_a_dev_of_its_own` が dev で通る (pty を開く・`/dev/pts` は `ptmx` だけ)。(3) `AI_EDIT_BACKUP_DIR` の先と途中が link なら断る (`refuse_link_in_path`、試験 `a_linked_backup_directory_is_refused`)。プールとデータの既定の先は対象外。[prs](../../prs/converter-gaps-cpu-pty-backup-link-2026-10-31.md) |
| 47a | モバイルの自動削除 | ✅ 行わない: サーバーは内容のハッシュを持たない (`metadata.sql` の inodes・blobs に列が無く、`Inode` の JSON にも無い。dedup 削除後は書く経路ごとの再計算もない)。返すには全部の書き込みの経路 (FUSE・アップロード・WebDAV・Drive) でハッシュを持ち続けるか、整理のたびに全写真を読み直すかになり、このセッションの範囲の「小さな欠陥」に収まらない。今の mtime・ctime の全部一致 (SE-50) は、書き込みが ctime を動かし誰も戻せないので、同期後の差し替えを止めている。残る根 (初回同期の前に同名・同サイズを置く) は調査 47 に残す。Flutter は手元にあるが、サーバー側の変更が要るので確かめる対象が無い |
| 47b | USDZ の外のテクスチャ | ✅ `usdImport.ts` の `composeUsd` が `USDComposer` にマネージャを渡さない (`null`)。新しい `__tests__/usdComposeExternal.test.ts` は、`DefaultLoadingManager` に URL の変換を置いた状態で、中に無い外部のテクスチャを名指す USDA を組み、変換が呼ばれず `Image` も作られないことを見る。直す前の版では `['external-texture.png']` が呼ばれて落ち、直して通る。`usdParse.test.ts` も通る (全 8 件)。tsc・eslint 0 件。three を上げるときの見直し (USDComposer・FBX・`usdParse.ts`) は `composeUsd` のコメントに残した |
| 47c | Netron・電子書籍・XSLT | ✅ (1) `view.js` の `Sidebar._update` が `entry.title` を `textContent` で入れ、`netron-hardening.patch` に足した (元の版へ戻して当て直すと作業ツリーと `cmp` で一致)。`netronSinks.test.ts` の「sidebar title」2 件: 直す前は 1 件が落ち、直して 12 件通る。(2) `guard_user_content_with` は答えを組む側で要求の見出しを持たないので、拒否は 1 つの層 `middleware::refuse_xslt_fetch` (router 全体、`files.rs` の `fetched_as_xslt`) に置いた。全部の経路 (WebDAV・共有・アーカイブの取り出しも) が 1 か所で守られ、足し忘れが出ない。`cargo test -p fs --lib xslt_fetch` と `an_unknown_route` (本物の router で `Sec-Fetch-Dest: xslt` + 同じオリジンが 403、それ以外は通る) が通る。(3) `bookSanitize.ts` の `cleanedInPlace` が、DOMPurify の「root node is forbidden」を受けたら捨てて HTML として直す。`bookSanitize.test.ts` に接頭辞付きの根と HTML でも SVG でもない根の 2 件を足し、直す前は 2 件とも落ち、34 件通る。tsc・eslint 0 件。clippy は `subtitle_translate.rs` の古い指摘 1 件で止まる (触っていない) |
| 47d | Mermaid の SVG | ✅ 新しい `components/Markdown/mermaidSvg.ts` の `sanitizeMermaidSvg` (DOMPurify の SVG+HTML の表、`foreignObject` の中だけ HTML を許す、`use` は文書の中だけ、script・ハンドラ・frame・animate を落とす) を、枠の返事に `withoutDisallowedSvgResources` の前で掛けた (`GrowiMarkdownPreview.tsx`)。試験: `mermaidSvg.test.ts` 4 件 (mermaid の出力の形が残る・実行できるものが落ちる・`use`・空)、`mermaidFrameAnswer.test.tsx` (枠が実行できるマークアップを返す模擬で画面に残らない。つなぎを外すと落ちる)。`vitest run src/components/Markdown` 51 件通る。本物の mermaid 11.17.2 を headless Chrome で 8 種 (flowchart・sequence・class・ER・gantt・pie・state・mindmap) 描いて通すと、要素数・文字数・foreignObject の数が全部変わらない。tsc・eslint 0 件 |
| 47e | ドラッグの記録 | ✅ `internalRowDrag.ts` が、ドラッグ中は届かない pointer の動きで記録を終える (`pointerdown`、またはボタンの押されていない `pointermove`)。dragend は、ドラッグの元の行が描き直しで外れると届かない。新しい `utils/__tests__/rowDragRecord.test.ts` 4 件 (ボタンを押した動きでは残る・押さない動きと押下で消える・dragend も従来どおり)。つなぎを外すと 2 件が落ちる。`vitest run src/components/FileExplorer` 1272 件通る。tsc・eslint 0 件。実ブラウザのドラッグでの確認はしていない (headless では本物のドラッグを起こせない) |
| 47f | ビューアの負荷の上限 | ✅ 10-31: EAGLE の回路図は予算に断られた記号を覚え、その部品があるシートだけに印を付ける (予算はファイルに 1 つのまま。記号はシートをまたいで使い回すので、シートごとにしても作る量は減らない)。KiCad PCB の polygon の点 x 層を `MAX_PCB_POLY_POINTS` で数える。VOX は `MAX_VOX_MODELS` と並びの中央寄せ。GenBank は sticky な正規表現・`MAX_LOCATION_CHARS`・`MAX_FEATURES_PER_RECORD`。VCD は見える行だけ書式化。試験は各ファイルに足し (`ic` 179・`sequence` 61・`vcd` 39・`voxParser` 15 件が通る、GenBank の切り出しは旧コードで落ちる)、普通のサンプル 7 画面の前後の比較は差 0。[viewer-load-limits-2026-10-31.md](../../prs/viewer-load-limits-2026-10-31.md) |
| 42a | キーフレーム・可視性の再計算・派生物の容量 | ✅ 10-31: 3 つとも欠陥あり。(1) `AiService::batch` を 32 枚・32 MiB ごとの要求に切り、キーフレームを最大 1,200 枚に絞った (旧: 全部 1 要求で返事が 16 MiB を超えて失敗)。試験 `a_long_batch_is_sent_in_pieces_and_joined_in_order` ほか、ai_service_client 20 件通る。(2) `rebuild_visibility` を 200 フォルダずつに分け書き込み接続を放す。`the_visibility_rebuild_frees_the_writer_between_batches`。(3) HEIC の PNG・プレビュー・サムネイルを `derivative_room` で空き容量の下限に通す。`a_derivative_is_made_only_within_the_floor`。[prs](../../prs/security-unreviewed-42a-2026-10-31.md) |
| 42b | 外部のスクリプトと DOM | ✅ 10-31: Ruffle (opaque origin の sandbox、SC-1) と EmulatorJS (設定の入口は `EJS_*` と検証済みの query だけ) は欠陥なし。Scratch は、プロジェクトが URL で名指しした拡張を、CSP のない同じオリジンの Worker が読み込む欠陥があった。`extension-gate.js` で同梱の拡張以外を拒否。`scratchExtensionGate.test.ts` 2 件通る。実ブラウザでの読み込みは未確認。[prs](../../prs/security-unreviewed-42b-2026-10-31.md) |
| 42c | DXF・3MF・3D・fit | ✅ 10-31: 欠陥 4 件。(1) DXF の展開の予算が点を数えない → `entityCost` で点を数える。(2) 3MF の予算が三角形を数えない → `MAX_3MF_TRIANGLES`、部品を作る前に引く。(3) 分子ビューアの表と USDZ の assets が `Object.prototype` の項目に答える (MOL2 の結合の種類 `constructor` が関数になる) → プロトタイプのない表。(4) FIT の答えをページが `in` と分割代入でプロトタイプから読む → `fitShapeOf` が自分の項目だけを読む。試験: `dxfWalk`・`threeMfAssembly`・`lookupTables`・`fitShape` (直す前の形に戻すと落ちる)。vitest の Viewers 1,111 件 (2 件は負荷で落ち単独で通る)・tsc 0 件。[prs](../../prs/security-unreviewed-42c-2026-10-31.md) |
| 42d | WebDAV の名前の正規化 | ✅ 10-31: uid の食い違いは SE-13 が断っていた。残っていた穴は、ディレクトリが畳む綴り (大文字小文字・Unicode) で bind が通り、NSS が知らなければ入力と項目の名前が違うまま通ること。bind した項目の `cn` が入力と一字一句同じときだけ通す。`a_bind_under_another_spelling_of_the_name_is_refused`、`webdav_login` 15 件通る。実機の `cn` の返りは未確認 (prs に書いた)。[prs](../../prs/security-unreviewed-42d-2026-10-31.md) |
