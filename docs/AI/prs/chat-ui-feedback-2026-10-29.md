# チャットの使い勝手の指摘 8 件のうち 7 件を直した (2026-10-29)

調査: `chat-ui-feedback-2026-10-29.md` (research)。方針: `chat-ui-feedback-2026-10-29.md` (plan)。
残り (会話のファイルをまとめる案・答えの追従の既存の不具合): `chat-ui-feedback-remaining-2026-10-29.md` (research・plan)。

## 何が変わったか

| 指摘 | 原因 | 後 |
| --- | --- | --- |
| 答えている間、モデルと Thinking の深さを変えられない | 画面がチップを `disabled` にしていた。サーバーは毎回の要求の値で答えるので、止める理由は無かった | いつでも開ける。走っているターンはそのままで、次の送信から効く。答えている間はメニューに「次のメッセージから使います」と出る (U1) |
| コンテキストのグラフが答え終わるまで出ない | サーバーは各段の返事が終わってから使用量を送っていた | Anthropic は流れの最初の `message_start` の読んだ量をすぐ送る。ほかの API は段の初めに、送る本体から推定した値を `estimated: true` で送り、画面は薄く描く。段の終わりの本当の値で置き換える (U2) |
| 接続が切れると、もう一度承認を求められる | (1)「常に許可」がページのメモリにしか無く、読み直すと消えた。(2) カードの実行・却下の結果が記録に残らず、開き直すとカードが確認待ちに戻った (押すと 409) | (1) タブの `sessionStorage` に利用者ごとに置く。行の入った鍵 (SD-73) は消す代わりに許した会話とモデルを添え、合うものだけ送る (U3a)。(2) サーバーが実行・失敗・却下を記録のカードに書く。成功はジョブ・保存したファイル・結果を入れて `pending_operation` を外す (U3b) |
| 深さを変えると、入力欄の下の並びがずれる | チップの深さの語 (低・中・最大・Thinking なし…) の幅が違った | 取りうる語を全部同じ格子のマスに重ね、今のもの以外を隠す。幅は一番長い語で決まる (U4) |
| 「AIのできること」がスマホではみ出る | 枠に高さの上限もスクロールも無かった | ページの 45% までで、中がスクロールする (U5) |
| 空の会話の文が入力欄と重なる | 空の表示が入力欄を含む欄全体の中央に重ね置きだった | メッセージの一覧の中の中央 (`margin: auto`) に移した (U5) |
| Web 検索の画像が空の枠だけ | 画面は外の画像を読まない (SC-52) ので、サムネイルが 1 枚も描けなかった | サーバーが公開の Web だけに出る取得でサムネイルを取り、変換用の利用者の ImageMagick で長辺 320px の WebP に作り直して、ターンの行の添付にする (`thumbnail_id`)。格子はそれだけを描き、取れなかったものは出さない。件数が少なくてもタイルが横に伸びないよう、格子を `auto-fill` にした (U7) |
| 画像・動画を落とすボタンが欲しい | 無かった | 画像の札の名前の行・動画の見出し・小さなプレーヤーに、ダウンロードのボタン (`<a download>`) を置いた。添付・生成物・ジョブの出力は全部同じ部品を通る (U8) |

## 変えたもの

| 何 | どこ |
| --- | --- |
| モデルのメニュー (U1・U4) | `ChatModelMenu.tsx`・`.module.css` (`answering`・`chipWords`)、`ChatComposer.tsx`・`VoiceCallView.tsx`。使われなくなった `.chat-model-chip:disabled` を `index.css` から消した |
| ゲージ: 読んだ量を流れの途中で (U2) | `core/src/openai_compat.rs` の `StreamEvent::PromptRead`、`anthropic_compat.rs` (`message_start` で出す)、`llm.rs` の `ReplySink::prompt_read`・`LlmClient::window`・`says_prompt_first`、`ai_chat/provider.rs` (`StepEvents`)、`events.rs` の `context_event` |
| ゲージ: 段の初めの推定 (U2) | `ai_chat/agent_step.rs` (`prompt_size`・`estimate_prompt`・`MeasuredStep`)。画面は `chatTypes.ts`・`chatMessages.ts` (`estimated`)・`ContextGauge.tsx`・`index.css` (`.is-estimated`)・訳語 `chat.context.tooltipEstimated` |
| 「常に許可」の保存 (U3a) | `chatPreferences.ts` (`readAlwaysAllow`・`writeAlwaysAllow`)、`operationFollowUp.ts` (`isRowScopedKey`・`keysInScope`、`dropRowScopedKeys` を置き換え)、`useChatAgentSettings.ts` |
| カードの結果を記録に (U3b) | `stores/ai_chat_store.rs` (`PendingTake::Found` が会話の id を返す・`settle_trace_card`)、`ai_chat/safety.rs` (`TakenOperation`、失敗して戻すときも会話に結び付ける)、`persistence.rs` (`record_card_outcome`)、`runtime.rs` (`run_operation`)、`followup.rs` (却下)、画面の `chatSessionsApi.ts` (記録のカードが保存したファイルを、押した画面と同じく提示したファイルに足す) |
| 「AIのできること」・空の会話 (U5) | `ChatHeader.tsx`・`.module.css` (`OverlayScrollbar`)、`ChatThreadView.tsx`・`.module.css` |
| 検索のサムネイル (U7) | `ai_chat/searxng.rs` (`attach_thumbnails`・`fetch_thumbnail`、`run_web_search` がターンを受ける)、`image_copy.rs` (`sniffed_coder`・`thumbnail_from_bytes`)、`http_request.rs` (`redirect_target` を `pub(super)`)、`tools.rs`・`approval.rs`、`stores/ai_chat_store.rs` (`append_attachment_with_id`: バイトを書いてから行を作る)。画面は `chatStreamEvents.ts`・`chatTypes.ts` (`thumbnail_id`)、`chatMessages.ts` (`drawnSearchImages`・`attachmentsToShow`)、`traceTimeline.ts`・`ToolTraceView.tsx`・`.module.css`・`index.css` (`auto-fill`) |
| ダウンロード (U8) | `MessageAttachments.tsx` (`AttachmentDownload`)・`.module.css`、`MiniAudioPlayer.tsx` (`extra`)、訳語 `chat.attachments.download` |
| 利用者向けの説明 | `docs/AI_Chat.md` (「常に許可」・カードの記録・検索の画像・`context` イベント)、`docs/ai-features.md` |
| e2e | `scenarios/chat.mjs`: `ch-media` の検索の画像をサーバーの形 (`thumbnail_id`) に、`ch-empty-mobile`・`ch-guide-mobile` を足した (場面の中で重なり・スクロールを確かめる)。`ch-mobile` のジョブの行の文を今の訳語 (完了) に直した (前の段から落ちていた)。`checks/chat.mjs` の `thinking-depth-is-sent` に、チップの幅が変わらないことと、答えている間に開けることを足した |

## 判断

- **「常に許可」はタブの間だけ。** `localStorage` にすると、閉じたあとも残り、共用の PC で次の人に渡る (SC-70 と同じ心配)。指摘は「接続が切れると」なので、読み直しを越えればよい。
- **ゲージの推定は、本当の値が来ない API だけ。** Anthropic は段の初めに本当の値が来るので、推定を出すとすぐ書き換わってちらつく。推定は前の段の数え方に合わせるので、2 段目からは差が小さい。1 段目は 3 バイトで 1 トークン (`estimate_tokens` と同じ数え方)。
- **サムネイルは会話の添付にする。** 外の画像を画面に読ませない方針 (SC-52) を変えずに描ける。会話を消せば消え、持ち主の確認も添付の配信がする。変換は SC-25 と同じく変換用の利用者で、このプロセスはデコードしない。取得は 1 枚 2 MiB・全体 6 秒で打ち切るので、検索の結果が待たされるのは長くて 6 秒。
- **取れなかった画像は出さない。** 空の枠はリンクとしてしか働かず、指摘のとおり意味が無かった。モデルには今までどおり結果の文 (タイトルと URL) が渡る。
- **カードの記録はサーバーが書く。** 画面が `PATCH` するのでなく、実行と却下を知っているサーバーが書く。別のタブや読み直しでも同じに見える。失敗は確認待ちに戻す (今までどおり) ので `pending_operation` を残す。

## 検証

- `cargo test --workspace --lib`: fs は 1,536 件中 1,534 件が通った。落ちた 2 件 (`rag_index_worker::child` の `/proc/<pid>/environ` の権限、`documents` の soffice) は、このホストの環境に依るもので、触っていない所。rag-core は 331 件中 330 件 (落ちた `converter_sandbox` の 1 件も同じく触っていない所)。足した試験: `a_settled_card_is_written_into_the_stored_trace`・`a_cards_outcome_reaches_the_record`・`the_gauge_guesses_from_what_is_sent`・`the_conversation_gets_the_guess_before_the_answer`・`the_thumbnails_are_fetched_made_again_and_filed` (本物の ImageMagick で WebP 320×240 になる)・Anthropic の流れで読んだ量が最初に来ること。
- `cargo clippy --workspace --all-targets`: 警告は `services/subtitle_translate.rs` の 1 件だけ (触っていない所)。
- `tsc --noEmit`・eslint (`src/components/AIChat`) が通った。vitest は 2,122 件中 2,121 件が通った。落ちた 1 件は `styleConventions` の `Photos/PersonDetailView.tsx` で、前の段から HEAD で落ちている。
- e2e のチャットの台本 19 件中 18 件が通った (作業ツリーを本番ビルドして模擬の API で)。`thinking-depth-is-sent` で、チップの幅が 3 つの深さで同じ (178.8px) こと、答えている間にメニューが開いて「次のメッセージから」と出ることを確かめた。落ちた `long-opens-and-follows-at-the-bottom` は、HEAD のビルドでも 22 回中 20 回落ちる既存のもの (調査は `chat-ui-feedback-remaining-2026-10-29.md` の 2)。
- 画面は `ch-empty-mobile`・`ch-guide-mobile`・`ch-media`・`ch-composer`・`ch-mobile` (dark) を撮って見た: スマホの空の会話は入力欄の上の中央、「AIのできること」は上半分でスクロールし会話が下に残る、検索の格子は取れた 2 枚だけが小さなタイルで出る、画像の札と小さなプレーヤーにダウンロードのボタン。
- 本物の SearXNG・Anthropic・Ollama (dev) では通していない。

## 次のセットアップで確かめること

- Anthropic の行で送ると、答えが流れ始める前にゲージが出ること。Ollama の行では、薄いゲージが先に出て、答え終わると濃い値に替わること。
- 「常に許可」を押してからページを読み直し、同じ種類の操作がカード無しで走ること。カードの「実行」を押してから読み直し、カードが確認待ちに戻らないこと。
- Web 検索で画像の格子にサムネイルが出て、押すと元のページが開くこと。
- スマホで、空の会話の文が入力欄と重ならないこと。「AIのできること」がスクロールすること。
