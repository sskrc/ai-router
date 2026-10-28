# AI のエンジンが「無い」「届かない」ときの扱い (2026-10-27)

依頼: AI チャットに画像生成・音楽生成を足し、UVR (音の分離) のツールが無ければ足す。生成のエンジンが設定されていない・届かないときは、利用者にも見せず、AI にもツールとして渡さない。Whisper が無い・届かないときはマイクを消し、Whisper と読み上げのどちらかが届かないときは、送信ボタンを無効の送信ボタンにする。必要なワーカーのバックエンドが無い・届かないときに、RAG のキューをどう扱うかを決める。

この文書は事実だけを書く。直し方は [ai-feature-availability-2026-10-27.md](../../plan/done/ai-feature-availability-2026-10-27.md) (plan) にある。

## 1. 生成と分離はもうある

- エンジンの表 `deploy/ai-services.json` に、`image-gen`・`music-gen` (どちらも外のエンジン、行の URL で指す) と `separator` (`apps/ai-worker` のモード、python-audio-separator で UVR のモデルを動かす) の行がある。
- チャットのツールの表 `ai_chat::tool_spec` に `generate_image`・`generate_music`・`save_chat_files`・`separate_audio` がある ([chat-features-2026-10-22.md](../../plan/done/chat-features-2026-10-22.md) の N・R)。
- ファイル一覧の「音を分ける」(SeparationModal) も同じエンジンを使う。

UVR のツールを新しく足す必要はない。

## 2. 出し分けは「行があるか」だけで、届くかを見ていなかった

| 所 | 判断 (直す前) |
| --- | --- |
| チャットのツール (`Switch::ImageGeneration` / `MusicGeneration` / `Separation`) | `family_rows(...)` が空でないこと |
| `/jobs/capabilities` の `separation` (ファイル一覧の「音を分ける」) | 同じ |
| チャットの「できること」(ChatHeader) | 生成と分離の節が無い。ほかの節は番号の配列で出し分け、ウェブ検索と動画取得は設定に関わらず出す |
| マイク (`/ai/status` の `voice_input`) | whisper の **最初の** 行が、死活の巡回で落ちていないこと。落ちていればボタンを無効で出す |
| 声の会話 (送信ボタン) | `voice_input` と、読み上げのエンジンの答え (`/ai/speech/engine`、画面を開いたとき 1 回) で判断する。無理なときは「声の会話」のアイコンを無効で出す |

- 死活は `services::liveness` の巡回 (15 秒ごと) が `Reach` (`Up`・`Down`・`Unknown`・`Disabled`) で持つ。
- 行の選び方 (`services::row_choice`) と読み上げ (`services::speech`) は、もう `Down`・`Disabled` を使えない側に数え、`Unknown` (まだ聞いていない) を届く側に数えていた。
- チャットのツールとジョブの capabilities だけが、この結果を見ていなかった。
- 帰結: 生成のエンジンが止まっていても、AI はツールを渡されて確認のカードを作り、押すとジョブが接続の失敗で終わった。

## 3. RAG と写真のキュー

耐久キュー (`task_queue`) に乗る AI の仕事は、RAG のインデックスと写真のインデックスの 2 つ。利用者のジョブ (変換・分離・生成) と字幕の翻訳は、このキューに乗らない。始めるときに行が無ければ断る (`StartError::Disabled`)。

### 3.1 行が無い (未設定)

- 仕事を配る所は `Settings::in_effect()` を通す。行の無いサービスのスイッチは切れているものとして扱われ、その段は作られない (AR-40)。
  - RAG: ワーカーが設定を取るときに `in_effect()` を通す (`rag_index_worker/config.rs` `fetch_remote_flags`)。
  - 写真: `PhotoIndexSwitches::from_settings` が通す。
- 例外が 2 つある。
  1. **動画の文字起こし**: `plan.rs` `stages_for` は、whisper のスイッチに関わらず動画に Transcription の段を作る (字幕のトラックはモデル無しで読めるため、PA-92)。ところが段の実行役 (`stage_batch.rs` `start`) は、行が 1 つも無ければバッチを `without_endpoint` に回す。RAG ではそれが `fail_batch` で、子は失敗し、親は `partial` になる。`partial` は 6 時間ごとに拾い直される (`PARTIAL_RETRY_AFTER_SECS`) ので、whisper の行が無い構成では、動画が全部 6 時間ごとに partial を繰り返す。
     - スイッチを切っただけ (行はある) なら、`whisper.rs` の「切ってある」道で字幕だけを読み、失敗にならない。行が無いほうが、切ったときより悪い。
  2. **キャプション**: 段はスイッチ (`image_ai_processing_enabled`) だけで作られ、キャプションの行 (`caption_models`) が無くても作られる。実行役は空のキャプションで完了し、ファイルは `ok` になる。
- 行を **後から足した** とき:
  - 写真: `PhotoIndexSettings::of` が `in_effect` から作られるので、値が変われば `catch_ups.photos` が走り、足りない出力 (顔・ベクトル) を拾い直す。
  - RAG: 拾い直す仕組みが無い。行が無い間に `ok` で確定したファイル (OCR の無い画像、キャプションの無い画像、文字起こしの無い音声) は、書き換えられるまでそのまま残る。拾い直されるのは、まだインデックスしていないファイルと `partial` だけ。
- 行を **消した** とき: キューに残った段の子は、次に取られたときに `without_endpoint` で失敗する (RAG は `partial`、写真は警告付きの `ready` か `error`)。RAG の `partial` は 6 時間後に計画し直され、そのときには段が作られない。

### 3.2 行はあるが届かない

- **バッチを始める前**: `stage_batch.rs` `start` が `usable()` で届く行を探し、全部届かなければ、取り分を `release(ids, 60 秒)` で返す。`release` は試行回数を戻すので、サービスが戻るまで無期限に待つ。望ましい形。
- **バッチの途中**: 各項目の前に届くかを確かめ、落ちていれば残りを `release_batch` で返す (OCR・whisper・キャプション)。
- **送った 1 件が失敗したとき**は段で扱いが違う。
  - OCR: `fail(requeue=true)`。キューの間隔 (30×試行回数 秒) で 5 回まで試し、使い切ると失敗として親へ届き、`partial` になる。
  - whisper・キャプション: キューで試し直さず、失敗付きの結果を返し、すぐに `partial`。
  - 写真: 送った 1 件だけを数え (`fail(true)`)、送っていないものは返す。
  - 送った 1 件を数えるのは SE-56 の理由による。サービスを落とすファイルを数えずに返すと、そのファイルが永久に回り続ける。
- **埋め込みのサーバーや Qdrant が落ちているとき** (RAG の親):
  - `process_ingestion` が失敗し、`settle` が `fail(requeue=true)` する。5 回 (約 5 分) で `failed` に退避される。
  - `RagIndexOutcomes::failed` は今の内容の版に `failed` を記録する。reconcile は版が同じ行を拾わないので、ファイルが書き換えられるまで二度とインデックスされない。
  - 親を取る前に届くかを確かめる段が無い。そのため、埋め込みのサーバーが数分止まるだけで、その間に流れたファイルの索引が確定的に落ちる。
  - 削除 (`rag_delete`) と名前の変更 (`rag_repath`) も Qdrant の失敗で 5 回試して退避され、記録は無い。削除が退避されると、消えたファイルのベクトルが残る。

### 3.3 段ごとのまとめ

| 仕事 | 行が無い | 届かない (始める前) | 届かない (送った 1 件) |
| --- | --- | --- | --- |
| RAG の OCR | 段を作らない。後から足しても拾い直さない | 待つ | 5 回まで数えて試す |
| RAG のキャプション | 段を作り、空で `ok`。後から足しても拾い直さない | 待つ | すぐ `partial` |
| RAG の文字起こし (音声) | 段を作らない。後から足しても拾い直さない | 待つ | すぐ `partial` |
| RAG の文字起こし (動画) | 段を作り、失敗して `partial` を 6 時間ごとに繰り返す | 待つ | すぐ `partial` |
| RAG の埋め込み・Qdrant | (行の表の外) | 確かめずに取り、約 5 分で `failed` に固まる | 同じ |
| 写真の顔・CLIP | 段を作らない。足せば拾い直す | 待つ | 1 件だけ数える |

## 4. 字幕の翻訳と吹き替え (2026-10-27 の追加の調査)

- 入口は動画のプレイヤーの 2 つだけ: 文字起こしのパネルの言語メニュー (`SubtitleLanguageMenu`) と、吹き替えのボタン (`DubControl`)。
- 字幕の翻訳
  - 行は `services::subtitle_translate::translation_rows` の 1 つで決まる。用途の割り当て「字幕の翻訳」、無ければチャットの行。
  - 言語メニューは常に出ていた。頼んで初めて 503 (`unavailable`) が返り、「モデルが無い」と出る作りだった。
- 吹き替え
  - 分離 (伴奏)・読み上げ (声)・翻訳の LLM (台詞) の 3 つを使う。
  - サーバーの判断 `user_jobs::dubbing_offered` は、分離と読み上げの行があるかだけを見ていた。翻訳の LLM と、届くかどうかを見ていなかった。
  - ボタンは常に出ていた。読み上げが無いときは、押すと「使えません」と出るだけだった。
- 画面が読む `/jobs/capabilities` は、ページを開いてから 1 回しか聞いておらず、エンジンが止まっても戻っても画面は変わらなかった。

## 5. チャットのモデルの選択 (2026-10-27 の追加の調査)

- `/ai/status` の `models.chat.available` (`provider.rs` `chat_model_rows`) は、表の LLM の行を全部返していた。死活の巡回で落ちていた行には `reachable: false` を付けていた。
- メニュー (`ChatModelMenu`) は、その行に印と「応答なし」を付けて、選べるまま出していた (ai-liveness-polling-2026-10-16.md で決めたこと: 巡回の結果は最大 15 秒古いため)。
- 送るモデルの ID は、利用者が選んだ ID そのもの (`useChatAgentSettings` の `current`) だった。
- サブエージェントの委任先 (`delegable_rows`) は、SR-45 の外部の API の制限だけを見ていた。届くかどうかは見ておらず、落ちている行も `task` の `model_id` の一覧に出て、自動でも選ばれた。チャットの画像の説明の候補 (`resolve_image_model`) も同じ一覧を使う。

## 6. 関係する過去の文書

- `prs/architecture-review-install-switches-2026-10-17.md` (AR-40): `in_effect` を入れ、「行の無いサービスの段に残ったタスクは、試し直さない失敗で終わる」とした。
- `prs/project-audit-workers-2026-09-29.md`: PA-92 (動画の字幕)、PA-95 (一時的な失敗を `ok` で固めず `partial` にする)、PA-36・PA-140 (AI を切っている間は記録しない・切ってあれば空で済ませる)。
- `prs/security-review-fixes-2026-10-12.md` の SE-56: 届かないときの `release` と、送った 1 件を数える理由。
- `prs/ai-purpose-assignments-2026-10-26.md`: キャプションの割り当てが空なら「使わない」、生成は「行が無ければ使えない」。
