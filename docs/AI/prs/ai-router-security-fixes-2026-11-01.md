# AI-Router のセキュリティの見直しの直し (2026-11-01)

方針: [ai-router-security-fixes-2026-11-01.md](../plan/open/ai-router-security-fixes-2026-11-01.md)。調査: [ai-router-security-review-2026-11-01.md](../research/open/ai-router-security-review-2026-11-01.md)。

この文書は、直した順に積む。各項目に、欠陥・直した場所・確かめ方を書く。

## RS-1 yt-dlp のツールを確認カードの規則に載せた

- 欠陥: `yt_dlp_info`・`yt_dlp_search`・`yt_dlp_download` は、会話が何かを読んだ後でもカードなしで外のサイトへ URL や検索語を送り、ダウンロードできた (`router/src/turns/media.rs` の行に承認の指定が無かった)。
- 直し: 行の `HostToolSpec` に承認を足した。調べる・検索するは `AfterRead` (読んだ後はカード)、ダウンロードは `Always` (常にカード)。カードは `RouterMedia::call` の `Preview` が作る (`outbound_card`)。「常に許可」の鍵は `yt_dlp_info:<host>`・`yt_dlp_search:<検索元>`・`yt_dlp_download:<host>` で、1 つのサイトの許可が別のサイトに及ばない。ダウンロードの行は `ToolClass::Outbound` にした (プロンプトの「先に確認するツール」に入る)。
- 同じ道で見つけた別の欠陥: `harness/src/agent_step.rs` の `route` は、ツールを呼ぶ前に、そのツール自身の読みで `has_read` を立てていた。そのため、呼び手のツールでも「読むツールの `after_read`」は、その会話で初めての読みでも常にカードになった。`run_host_call` に呼ぶ前の値 (`had_read`) を渡すようにした。
- 確かめ: `the_model_uses_yt_dlp_when_the_operator_allows_it` (読む前の調べるは動く・検索はカード・クリックで動く・ダウンロードもカード)、`a_yt_dlp_download_is_a_card_unless_the_user_allowed_it` (読む前でもダウンロードはカード・`full` と「常に許可」の鍵では動く・私設アドレスは断られる)。`cargo test -p ai-router -p ai-harness` 全通過。

## RS-2 確認の省略を、トークンの方針で許す形にした

- 欠陥: `approval_mode: full` と `always_allow` は呼び手の言い分で、トークンの方針にも運用者の設定にも、禁じる手段が無かった (`turns/settings.rs` が `Settings::default()` で `ai_chat_full_access_enabled` を常に true にしていた)。
- 直し: 方針に `skip_confirmation` (既定 false) を足した。`false` のトークンが `full` か `always_allow` を書くと、ターンを始めず 403 `approval_mode_not_allowed` (黙って `ask` にしない。`decisions` のターンも同じ)。`ask` は誰でも使える。
- 短いトークン: 書かなければ `false`。`narrow.skip_confirmation: true` は、元のトークンが持つときだけ。方針の文書の「`false` にだけ狭められる」より固い。画面に渡す短いトークンが、元のトークンの信頼を既定で引き継がないようにした。
- 管理 API は方針をそのまま保存するので変更なし。管理画面にチェック欄とチップを足した。`docs/ai-router.md` の表・エラーの表・短いトークンの表を直した。
- セットアップ: `rag-system` のトークンに `true`。既存のトークンの方針を当て直すため、CLI `ai_router token set-policy <id|名前> --policy <file>` を足し (秘密は変わらない)、`make_first_ai_router_tokens` が毎回、セットアップの書いた方針を当てる。
- 例 (`apps/example-minimal-chat`): 画面から来る `auto_approve_kinds` を `always_allow` にしない。
- 確かめ: `skipping_confirmation_is_for_the_token_that_may` (full・大文字小文字・`always_allow`・決定のターンを断る・`ask` は通る・短いトークンの 4 通り)、`a_live_token_is_given_another_policy_and_keeps_its_secret`、`cargo test -p ai-router -p ai-harness -p ai-router-client`、clippy。RAG-System のチャットの実機 (dev) は、dev に反映してから確かめる (下の「dev」)。

## RS-3 SDK の短いトークンの広さを、書かせるようにした

- 欠陥: `SessionTokens` は `narrow` を書かないと、アプリのトークンと同じ広さの短いトークンを作った。例のサーバーはそれを `GET /api/short-token` で、署名の無い cookie の持ち主に配り、README と例のコメントは「絞ってある」と書いていた。
- 直し: `narrow` を必須にした (型と実行時の検査。同じ広さは `'inherit'` と書く)。`ChatBackend` で `sessionTokens` を書かなかったときは、`CHAT_NARROWING` (`services: ['llm']`・組み込みのツールなし・MCP なし)。狭いトークンを作れなかったときに、アプリの広いトークンで動かす逃げ道は、狭めを書いたときは塞いだ。
- 例: `src/narrowing.ts` に狭め (`CHAT_NARROWING` にファイルの容量と回数) を書き、`ChatBackend` に渡した。画面が使わない `GET /api/short-token` は消した (認証なしの cookie の持ち主に配る道が無くなる)。`check.mjs` の短いトークンの確かめは、SDK で作ったトークンがアプリのトークンより狭いこと・別のトークンを作れないこと・`approval_mode: full` を断られること・`/admin` を読めないことに替えた。
- 文書: SDK の README と `docs/ai-router.md` の「絞ってある」の文を、実装のとおりに書いた (広さは書いたもの・渡すのはログインを確かめた利用者にだけ・確認の省略は別に許す)。
- 確かめ: SDK の `vitest` 69 件 (`narrow` なしの拒否・既定の狭め・書いた広さ・逃げ道が無いこと)・`tsc`・`eslint`、`pnpm check:example` (本物の `ai_router` と headless Chrome。13 件通過)。
