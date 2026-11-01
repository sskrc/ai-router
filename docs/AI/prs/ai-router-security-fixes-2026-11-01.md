# AI-Router のセキュリティの見直しの直し (2026-11-01)

方針: [ai-router-security-fixes-2026-11-01.md](../plan/open/ai-router-security-fixes-2026-11-01.md)。調査: [ai-router-security-review-2026-11-01.md](../research/open/ai-router-security-review-2026-11-01.md)。

この文書は、直した順に積む。各項目に、欠陥・直した場所・確かめ方を書く。

## RS-1 yt-dlp のツールを確認カードの規則に載せた

- 欠陥: `yt_dlp_info`・`yt_dlp_search`・`yt_dlp_download` は、会話が何かを読んだ後でもカードなしで外のサイトへ URL や検索語を送り、ダウンロードできた (`router/src/turns/media.rs` の行に承認の指定が無かった)。
- 直し: 行の `HostToolSpec` に承認を足した。調べる・検索するは `AfterRead` (読んだ後はカード)、ダウンロードは `Always` (常にカード)。カードは `RouterMedia::call` の `Preview` が作る (`outbound_card`)。「常に許可」の鍵は `yt_dlp_info:<host>`・`yt_dlp_search:<検索元>`・`yt_dlp_download:<host>` で、1 つのサイトの許可が別のサイトに及ばない。ダウンロードの行は `ToolClass::Outbound` にした (プロンプトの「先に確認するツール」に入る)。
- 同じ道で見つけた別の欠陥: `harness/src/agent_step.rs` の `route` は、ツールを呼ぶ前に、そのツール自身の読みで `has_read` を立てていた。そのため、呼び手のツールでも「読むツールの `after_read`」は、その会話で初めての読みでも常にカードになった。`run_host_call` に呼ぶ前の値 (`had_read`) を渡すようにした。
- 確かめ: `the_model_uses_yt_dlp_when_the_operator_allows_it` (読む前の調べるは動く・検索はカード・クリックで動く・ダウンロードもカード)、`a_yt_dlp_download_is_a_card_unless_the_user_allowed_it` (読む前でもダウンロードはカード・`full` と「常に許可」の鍵では動く・私設アドレスは断られる)。`cargo test -p ai-router -p ai-harness` 全通過。
