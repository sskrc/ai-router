# チャットの生成物を行の下に出し、要らない表示を消した (2026-10-28)

調査: `chat-media-output-and-noise-2026-10-28.md`。方針: `chat-media-output-and-noise-2026-10-28.md` (plan)。
前の段: `chat-tool-trace-quiet-2026-10-28.md` (呼び出しを 1 行にした)。

## 何が変わったか

| 指摘 | 原因 | 後 |
| --- | --- | --- |
| 生成・分離・高解像度化・変換のジョブが全部「変換ジョブ」 | サーバーのジョブの行は `{job_id, kind, source, output_name}` なのに、画面は `source_path`・`source_label` を読んでいた (どれにも無いので既定の「変換ジョブ」) | 名前は作るファイル → 元のファイル → 呼び出しの名前。アイコンは種類ごと (転送の窓と同じ)。状態は訳語 (待機中・n%・完了・失敗・取り消し)。棒は動いている間だけ |
| 「実行しました · フルアクセスで自動実行」 | 済んだ操作も確認のカードの枠で出していた | カードは押すのを待つ間と実行中だけ。済んだ操作はツールの 1 行で、要約・差分・結果のパスは行を開くと見える。却下は行の下に「却下しました」、失敗は赤の文 |
| 「詳細を表示」 | 開発用の表示 | ボタンと `buildMessageRawDetails`・`Message.rawDetails`・`Message.context` を消した。サーバーも `metadata` の `raw_outputs`・`tool_trace`・`context`・`mode` と、そのためだけに持っていた `raw_outputs`・`final_context`・`transcript` を消した |
| 添付を付けると、利用者の吹き出しにシステムプロンプトが出る | 画面が「添付ファイルがあります。…」の前置きを利用者の言葉に付けて `text` で送り、サーバーはそれを本文として記録していた (開き直すと全文が出る。題名もそこから作っていた) | 画面は利用者の言葉だけを送る。添付の一覧と「この画像・このファイル・これ」の指す先の一文は、サーバーがモデルに渡す文 (`request_message_content`) にだけ入れる。本文が空なら依頼の行は「添付ファイルの内容を確認してください。」 |
| 音楽が吹き出しの上に出る・ブラウザの既定のプレーヤー | 989dcc87 より前の版は、開き直すと生成物を吹き出しの先頭の添付として出した。プレーヤーは `<audio controls>` | 生成物は呼び出しの行のすぐ下 (989dcc87 から)。音声は `MiniAudioPlayer`: エクスプローラの音楽プレーヤーの丸い再生ボタン (`PlaybackToggleButton`) を、スペクトラムを描く暗い正方形 (`--media-ground`、色はエクスプローラのスペクトラムと同じ色相の傾き) に乗せ、横にファイル名・等幅の時間・シークバー・消音。1 つ鳴らすと他は止まる。利用者の録音にも使う |
| 生成画像をいい感じに・押して拡大 | `object-fit: cover` で縦 300px に切っていた | 切らずに全体を縦 360px まで。複数枚は横に並べて 220px まで。押すと拡大 (`ZoomableImage`) |
| (同じ指摘から) フォルダに保存した生成・分離・高解像度化の出力がチャットに出ない | ジョブの行は進み具合だけで、出力 (`UserJob.outputs`) を使っていなかった | 終わったジョブが作った画像と音声を、ジョブの行の下に同じ形で出す (`jobOutputAttachments`。ブラウザが描けない HEIC・TIFF と動画は出さない) |
| 画像と音声で present_files を促す | 生成・分離の説明・手引き・結果の文に「present_files で見せます」 | 消し、「チャット欄に出ます / 聴けます」とした。present_files は禁止していない |

## 変えたもの

| 何 | どこ |
| --- | --- |
| 添付の一覧と前置き、空の本文の依頼 | `ai_chat/prompt.rs` の `request_message_content` (テスト `the_model_is_told_of_the_files_and_the_record_keeps_the_words`)。画面の `requestTextWithAttachments` と訳語 3 つを消した |
| `metadata` を出典・提示ファイル・文脈の使用量だけに | `ai_chat/runtime.rs` の `send_metadata_and_done`・`mod.rs`・`agent_step.rs` |
| present_files を促す文 | `ai_chat/schema.rs`・`tool_spec.rs`・`generation.rs`・`separation.rs` |
| 詳細を表示を消す | `ChatMessage.tsx`・`ChatMessage.module.css`・`chatMessages.ts`・`chatStreamEvents.ts`・`chatTypes.ts` |
| 操作の状態 (`operationStatus`・`awaitsUser`)、済んだ操作は畳める行 | `traceTimeline.ts` (テスト 3 件)、`ToolTraceView.tsx` の `renderOperationCard`・`renderOperationOutcome` |
| ジョブの行 | `ToolTraceView.tsx` の `renderJobs`、`useJobRows.ts` (`JobRow` に種類・元・出力・失敗の理由)、`chatTypes.ts` の `ToolJobFields` (サーバーの形) |
| ジョブの出力 | `chatAttachments.ts` の `jobOutputAttachments` (テスト) |
| 小さなプレーヤー | `MiniAudioPlayer.tsx`・`.module.css` (新規)。生の色はスペクトラムのデータなので `viewerColors.test.ts` の許可に理由付きで足した |
| 画像と添付 | `MessageAttachments.tsx`・`.module.css`。誰も渡していなかった `compact` を消し、`flush` (行の下で下の余白なし) を足した |
| 訳語 | `chat.progress.queued`・`completed` を足し、使わなくなった `chat.details.*`・`chat.operations.executed`・`autoFull`・`autoAlways`・`failed`・`chat.progress.ffmpegJob`・`imageUpscaleRunning`・`chat.toolTrace.jobDetails` を消した |
| 利用者向けの説明 | `docs/ai-features.md`・`docs/AI_Chat.md` (「生ログと詳細表示」を「生ログ」に) |
| e2e | `scenarios/chat.mjs`: `ch-media` をサーバーの形のジョブ (変換 3・高解像度化・分離・フォルダに保存する生成、終わった出力のファイルを `/api/fs/files/:uuid` で返す) と、チャットに置いた画像 2 枚と曲に。`ch-ops` で済んだ操作の差分を開く。`ch-thread` から詳細を開く手順を消した。`checks/chat.mjs`: `approvals` は「実行」の数が減ることで確かめ、`panels-per-conversation` は詳細の代わりにまとめた行で確かめる |

## 判断

- **済んだ操作に枠を残さない。** 押すものの無いカードは、ツールの出力と同じく開けば見える形で足りる。カードの「実行」で済んだものも同じ。
- **ジョブの出力もチャットに出す。** ユーザーは「画像・音声はチャット欄にあるので present_files を促さない」とした。フォルダに保存する生成・分離・高解像度化も、終わればジョブの行の下に出るので、モデルの文は全部「チャット欄に出ます」にそろえた。
- **プレーヤーはエクスプローラの部品を借りる。** 再生ボタンは `PlaybackToggleButton` をそのまま使い、スペクトラムは同じ描き方を小さくした。音は解析器を通すので、同じオリジンのファイルだけを渡す (チャットの添付と `/api/fs/files/:uuid`)。
- **前置きはモデルへの文だけ。** 記録は利用者の言葉と、モデルが読んだ文 (`prompt` の列) を別に持つので、前置きを画面から送る理由は無かった。既にある会話の本文 (前置き入り) は書き直さない (移行のコードは書かない方針)。

## 検証

- `cargo test -p fs --lib ai_chat` 310 件が通った。`cargo clippy -p fs --lib` は警告 0。
- `tsc --noEmit`・eslint (`src/components/AIChat`) が通った。vitest の AIChat・locales・theme・`src/__tests__` は 372 件中 371 件が通った。落ちた 1 件は `styleConventions` の `Photos/PersonDetailView.tsx` で、この変更の前から HEAD で落ちている (前の段の記録と同じ)。
- e2e のチャットの台本 19 件が全部通った (作業ツリーを本番ビルドして模擬の API で)。
- 画面は `ch-media` (dark・light・スマホ幅)、`ch-ops`・`ch-attachments`・`ch-thread`・`ch-trace`・`ch-stream-running` (dark) を高さ 2,600px で撮って見た: ジョブの行に種類のアイコンと名前、終わった高解像度化・生成の画像と分離の 2 つの音が行の下に出る。チャットに置いた画像 2 枚は横に並び、曲は小さなプレーヤー。済んだ操作は 1 行で、開くと差分。利用者の録音も小さなプレーヤー。
- 本物のエンジン (dev) では通していない。音を鳴らしてスペクトラムが動くのも、模擬の場面では確かめていない (再生は利用者の操作が要る)。

## 次のセットアップで確かめること

- dev で画像を添付して送り、開き直しても利用者の吹き出しが自分の言葉だけであること。題名も前置きにならないこと。
- 音楽を作り (`output=chat`)、小さなプレーヤーで鳴らしてスペクトラムが動くこと。2 つ目を鳴らすと 1 つ目が止まること。
- 分離・フォルダに保存する生成が終わると、ジョブの行の下に出力が出ること。

## 追記: dev で音楽が出ず、ダウンロードが開いた (21:30)

ユーザーの報告: dev で `generate_music` (チャット欄) のあと、行の下に音が出ず、ブラウザのダウンロードが開いた。リロードすると音は出る。

- 原因は dev のバックエンドが古かったこと。動いていたのは 17:48 に作った `fs` で、989dcc87 (19:50) の前の版だった。画面は作業ツリーをそのまま配る Vite なので新しく、サーバーだけが古い。古い版は `output=chat` の生成を `save_to_storage: false` のジョブとして返すので、ジョブの行には出力の uuid が無く (行の下に何も出ない)、転送の窓が一時ダウンロードとみなしてブラウザに落とした。生成物は会話の添付にも入るので、リロードすると吹き出しに出た。
- dev で `cargo build --release --bins` (CARGO_TARGET_DIR は `/var/lib/rag-system/dev/backend-target`) を流し、`rag-backend.service` を入れ直した (21:27)。スキーマ (`stores/schema/metadata.sql`) は 17:48 から変わっていない。
- 古い版で作った会話は、生成物を吹き出しの先頭の添付として持つ。answer の添付 (どの行も描かなかったもの) は、トレースの後・本文の前に描くようにした (`ChatMessage.tsx`)。利用者の添付は今までどおり言葉の前。
