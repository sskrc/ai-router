# チャットの移転先の案内を、廃止した sskrc/ai-chat から RAG-System に直す (sskrc/ai-router#6、2026-11-24)

元: sskrc/ai-router#6。チャットは 2026-11-14 の A1 で `sskrc/ai-chat` へ分けたが、2026-11-20 に ai-chat を廃止して RAG-System (`sskrc/RAG-System-2`) へ戻した (RAG-System の `ai-chat-move-back-2026-11-20.md`)。AI-Router のコードとビルドは ai-chat に頼っていない (Issue の調べのとおり)。利用者に出るメッセージ・コメント・文書が、まだ ai-chat を移転先として案内していたので直した。

書き換え先は、RAG-System の手元の木 (`a1003d57`) で確かめた事実だけを使った:

- チャットのクレートは `apps/backend-rs/chat/{harness,contract,sandbox-broker,base}` (クレート名は `ai-harness`・`ai-host-contract`・`ai-chat-sandbox-broker`・`ai-chat-base` のまま)。ターンのループは fs のプロセスの中で動き、アプリのトークン・短いトークン・SDK は戻さずに消した (J1)。chat-ui は `apps/frontend-web/src/chat/` で、パッケージとしては配らない (J5)。
- 道具とハーネスの文書は RAG-System の `docs/AI_Chat.md`・`docs/chat-harness.md`。`chat-protocol.md` は写していない。
- `run_code` のサンドボックスと yt-dlp は RAG-System のインストーラ (`setup/container/65-code-sandbox.sh` ほか) が入れ、yt-dlp は RAG-System の `scripts/hashed-locks.py` が固める (J8・J9)。
- `ai-chat-base` が持っていた AI-Router の基盤の写し (converter・ffmpeg ほか) は、C11 で rag-core に寄せられ、指紋の表は RAG-System の側から無くなった (`ai-chat-move-back-c11-2026-11-20.md`)。チャットの uid の束 (3,100,000〜) は `chat/base` が今も書く。

## 名前の書き分け

コード・インストーラ・スクリプトは、AI-Router を呼ぶアプリの名前を書かない (番人 `ai_router_says_nothing_of_the_app_that_calls_it`、`ai-router-rag-remnants-2026-11-07.md` の §4。`docs/` は読まない)。そのため、**文書は RAG-System (`sskrc/RAG-System-2`) を名指し、コードとスクリプトは「AI-Router を呼ぶアプリ (the app)」と書く**。どちらも ai-chat を移転先として案内しない。最初はコードにも RAG-System と書いて、この番人に止められた。

## 変えたこと

- **利用者に出るメッセージ**: 設定ファイル・トークンの方針にチャットの欄があるときの添え書き (`router/src/util.rs`)、インストーラの `AI_ROUTER_EXTRA_TOML` の `[turns]`・`[harness]` の断り (`setup/container/92-ai-router.sh`) を「チャットは AI-Router を呼ぶアプリのもの」(英語は `the chat is the app's own, the app that calls AI-Router`) に。試験 (`chat_removed.rs`・`setup_files.rs`) は、その文を言い、ai-chat を言わないことを見る。
- **番人とコメント**: `router/src/guards.rs` (`the_chat_is_not_in_ai_router` の説明と失敗の文。クレート名の一覧 `ai-chat-base` ほかは識別子なので変えない)、`router/src/cors.rs`、`core/src/converter.rs` (チャットの uid の束はアプリの側も書く)、`apps/backend-rs/Cargo.toml`、`apps/ai-types/src/testing/routerSource.ts`、`scripts/pack-packages.sh`・`pack-crates.sh`・`hashed-locks.py`・`vendor-packages.py`、`.github/workflows/ci.yml`。
- **`core/src/guards.rs`**: 「ai-chat の `base/src/guards.rs` と同じ指紋の表を両方が持つ」と書いていたが、その表は C11 で無くなった。表はここにだけ残り、変更は手でアプリの基盤の crate (この crate の写しの元。場所は repo-split の記録の「ずれの恐れがある写し」) へ運ぶ、と直した (`CARRY` の文も)。指紋そのもの・試験の中身は変えていない。
- **文書**: `README.md`・`CLAUDE.md`・`docs/ai-router.md` (「チャットは ai-chat に分けた」の節を「チャットは RAG-System のもの」にし、分けて戻した経緯を 1 文で書いた。この節へのリンクは無かった)・`docs/setup.md`・`docs/ai-features.md`・`docs/connect-apps.md`・`docs/api/README.md`・`docs/api/reference.md`・`docs/api/glossary.md` (「ai-chat」の行は「廃止したチャットサーバー」として残した)。README の過去の版の「順番」(v0.4.0・v0.5.0) は当時の事実なので「RAG-System。当時は ai-chat も」とした。
- `docs/AI/` の過去の計画・記録は、当時の経緯として残した (Issue のとおり)。

## 試験

インストーラを変えたので、CLAUDE.md の決まりどおり `cargo test --workspace`・`scripts/check-shell.sh`・`python3 -m unittest discover -s scripts/tests` を流した。ほかに `cargo clippy --workspace --all-targets -- -D warnings`・`scripts/check-doc-links.py`。結果は、この記録のコミットの時点ですべて通っている。
