# Web 検索を、チャット以外の呼び手にも出すための事実 (2026-11-07)

> 2026-11-15: この調査から出た修正 (方針 [ai-router-web-search-2026-11-07.md](../../plan/done/ai-router-web-search-2026-11-07.md) の W1〜W9) は全部入ったので、`done/` に移した。

利用者の問い (11-07): Open Design に組み込むことを考えると、SearXNG は ai-chat に同梱するより、AI-Router の側に置いたほうがよいのではないか。`yt-dlp` はどこに入るのか。

この文書は事実だけを書く。方針は [ai-router-web-search-2026-11-07.md](../../plan/done/ai-router-web-search-2026-11-07.md) が持つ。

## 1. Open Design のつなぎ方

- Open Design (nexu-io、Apache-2.0) は、手元のコーディングエージェントの CLI (Claude Code・Codex・Cursor Agent・Gemini CLI・OpenCode・Qwen Code・GitHub Copilot CLI) を見つけて、生成のエンジンとして動かす。CLI が無ければ、利用者の鍵で Anthropic の API に落ちる ([SourcePulse](https://www.sourcepulse.org/projects/28859130)・[Jimmy Song](https://jimmysong.io/ai/open-design/)・[mcblang/open-design](https://github.com/mcblang/open-design))。
- 自前のエージェントを持つので、ai-chat の組み込み先ではない。AI-Router につなぐなら、エージェントの CLI を AI-Router の互換 API に向ける形になる。

## 2. エージェントの Web 検索は、API の提供者のサーバーが動かす

- Claude Code は、`ANTHROPIC_BASE_URL` の先を Anthropic の形の口として扱う。Anthropic に送るのと同じ見出しと本文の欄を送る ([Claude Code の LLM gateway protocol](https://code.claude.com/docs/en/llm-gateway-protocol))。
- Claude Code の WebSearch は、Anthropic の API のサーバー側の `web_search` ツールを使う。ゲートウェイの側でこれを受けないと、WebSearch は動かない。LiteLLM は、この要求を代わりに受けて検索を動かす仕掛け (`websearch_interception`) を持ち、検索の提供元に SearXNG を選べる ([LiteLLM の手引き](https://docs.litellm.ai/docs/tutorials/claude_code_websearch))。

## 3. Anthropic のサーバー側の `web_search` の取り決め

出典は [Anthropic の Web search tool の文書](https://platform.claude.com/docs/en/agents-and-tools/tool-use/web-search-tool) (2026-11-07 に読んだ)。

- **版:** `web_search_20250305` (基本)・`web_search_20260209` (動的な絞り込みを足した)・`web_search_20260318` (`response_inclusion` を足した)。`20260209` 以降は、`allowed_callers` の既定が `["code_execution_20260120"]` で、検索をコードの実行の中から呼ぶ。直に呼ぶには `allowed_callers: ["direct"]`。
- **定義の欄:** `type`・`name` (`web_search`)・`max_uses`・`allowed_domains` か `blocked_domains` (両方は 400)・`user_location` (`type: approximate`・`city`・`region`・`country`・`timezone`)・`allowed_callers`・`response_inclusion`。
- **応答のブロック:** `server_tool_use` (`id` は `srvtoolu_…`・`name`・`input.query`)、`web_search_tool_result` (`tool_use_id`・`content` は `web_search_result` の並び)。`web_search_result` は `url`・`title`・`encrypted_content`・`page_age`。
- **引用:** 常に有効。文のブロックの `citations` に `web_search_result_location` (`url`・`title`・`encrypted_index`・`cited_text` は 150 字まで)。
- **続きの会話:** 呼び手は、受け取ったブロックを、`encrypted_content` も含めてそのまま送り返す。API はそれを読み戻して、検索の結果を文脈に戻す。欠けたり書き換えられたりしていれば 400。
- **失敗:** 応答は 200 のまま、`content` に `web_search_tool_result_error` (`error_code`: `too_many_requests`・`invalid_tool_input`・`max_uses_exceeded`・`query_too_long`・`request_too_large`・`unavailable`)。結果が 0 件なら、空の並び。
- **使用量:** `usage.server_tool_use.web_search_requests`。
- **止まり方:** 長い検索は `stop_reason: "pause_turn"` で止まり、呼び手はそのまま送り返して続ける。サーバー側のツールと呼び手のツールを同じ並列の呼び出しで呼んだときは、`stop_reason: "tool_use"` で検索を動かさずに返し、次の要求で動かす。
- **ストリーム:** `server_tool_use` のブロックと、その `input_json_delta` が流れ、検索の間は止まり、`web_search_tool_result` のブロックが来る。
- **モデルの一覧:** Models API の `capabilities.server_tools.web_search.supported` で、使えるかが分かる。

## 4. 今の AI-Router と ai-chat

- AI-Router の Anthropic 互換 API は、`input_schema` の無いツール (サーバー側のツール) を `unsupported_tool` で断る (`router/src/anthropic_wire.rs:100-103`。コメントは「A tool Anthropic runs for the caller … the router runs none」)。
- AI-Router のサービスの系統 (`contract/src/ai_services.rs` の `ServiceKind`) は `llm`・`embedding`・`whisper`・`ocr`・`faces`・`clip`・`tts`・`separation`・`upscale`・`image-gen`・`music` で、検索は無い。
- ハーネスの `harness/src/searxng.rs` (853 行) は、道具の定義・SearXNG への問い合わせ (`searxng_search_payload`)・結果の画像のサムネイルを外のサイトから取ってくる処理 (`attach_thumbnails`・`fetch_thumbnail`) を持つ。サムネイルの取得は、検索の結果にある任意の URL へ出ていく。
- `yt-dlp` を使うのは、チャットの道具 (`router/src/turns/ytdlp.rs` の `yt_dlp_info`・`yt_dlp_search`・`yt_dlp_download`) だけである。AI-Router の本体と RAG-System は使わない (RAG-System にはコメントと試験に名前が出るだけ)。`yt-dlp` は、モデルが選んだ任意のサイトから取ってきて、その中身に ffmpeg をかける。
- RAG-System のインストーラは、D2 の段 5 (acebccb9) まで、SearXNG を次の形で入れていた (`setup/container/30-support-services.sh`): Docker の compose で SearXNG と Valkey・イメージはダイジェストで固定 (`SEARXNG_VERSION`)・`settings.yml` はインストーラが書き 0600 (`secret_key`)・`limiter: false`・`json` の形を許す・ポート 8080 を 127.0.0.1 で。段 5 で外し、ai-router のインストーラには引き継がなかった。
