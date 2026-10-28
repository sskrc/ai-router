# チャットの生成物の出し方と、要らない表示 (2026-10-28)

ユーザーの指摘 (10-28) を 6 つに分け、コードで確かめた事実を書く。直し方は
同じ名前の plan、修正は同じ名前の prs。

## 1. ジョブが全部「変換ジョブ」になる

ツールの結果の `jobs` は、行ごとに `job.source_path || job.source_label || t('chat.progress.ffmpegJob')`
を名前にする (`ToolTraceView.tsx` の `renderFfmpegJobs`)。`chat.progress.ffmpegJob` は「変換ジョブ」。

- フォルダに保存する生成 (画像・音楽)、音の分離 (UVR) のジョブは元のファイルを持たないか、`jobs` の行に
  `source_path` を載せないので、全部「変換ジョブ」と出る
- 状態は `${status} · ${progress}%` で、サーバーの英語の状態名 (`completed`・`failed`) がそのまま出る
- 行の名前に使えるものは画面に届いている。`useJobRows` は利用者のジョブ (`UserJob`) を持ち、
  その `kind` (`conversion`・`upscale`・`separation`・`image-generation`・`music-generation`・`dubbing`)、
  `source_name`、`outputs` (名前・uuid・`ready`) がある。今の `JobRow` は `state`・`progress`・`stage` しか返さない
- 転送の窓 (`JobMonitoringWidget.tsx`) は `kind` ごとにアイコンを変え、ジョブの名前を出す

## 2. 「実行しました · フルアクセスで自動実行」

フルアクセスか「常に許可」で走った操作の結果 (`auto_approved` と `operation_result`) は、確認のカードと
同じ枠で出る (`renderPendingOperation`)。見出しは「実行しました」、横に「フルアクセスで自動実行」
「「常に許可」で自動実行」。カードの「実行」を押して済んだものも「実行しました」の枠のまま残る。

済んだ操作には押すものが無い。中身は要約・差分・結果のパスで、ツールの出力と同じく、開けば見える形で足りる。

## 3. 「詳細を表示」

assistant の吹き出しの下のボタンで、`buildMessageRawDetails` の JSON を出す (`ChatMessage.tsx`)。
中身はモデルの生の出力・ツールの呼び出しと結果・思考・文脈・ファイル。開発中の確認のための表示だった。

- 材料は終わりの `metadata` の `raw_outputs`・`tool_trace`・`context`・`mode` (`runtime.rs` の
  `send_metadata_and_done`) と、それを入れる `Message.rawDetails`・`Message.context`。
  画面の他の所はどれも読まない
- サーバーの `ChatSessionState.raw_outputs`・`final_context` も、この `metadata` のためだけにある

## 4. 添付のシステムプロンプトが利用者の吹き出しに出る

添付を付けて送ると、画面は利用者の言葉の前に次の文を付けて `text` に入れて送る
(`chatAttachments.ts` の `requestTextWithAttachments`)。

```
添付ファイルがあります。ユーザーが「この画像」「このファイル」「この資料」「このPDF」「これ」と言う場合は、下記の添付ファイルを指します。
1. ご依頼６５-復元.png (image, image/png, 950.9 KB)

ユーザー依頼: アップロードしたキャラクターが歌っていそうな曲
```

- サーバーは `text` を利用者のメッセージの本文として記録する (`persistence.rs` の `append_message`)。
  送った直後の吹き出しは画面が持つ言葉だけを出すが、開き直すと記録の本文 (上の全文) が出る
- 会話の自動の題名も `request.text` から作る (`auto_title`) ので、題名も「添付ファイルがあります…」になる
- モデルに渡す文はサーバーが別に作る (`prompt.rs` の `request_message_content`: 「添付ファイルの解析結果:」の
  各ファイルの名前・MIME・大きさ・中身、続けて「ユーザー依頼:」と `text`)。記録には `prompt` として別の列に残る。
  画面の前置きは、サーバーの前置きと二重になっている
- 本文が空で添付だけのとき、画面は「添付ファイルの内容を確認してください。」を依頼として入れる。
  サーバーは本文が空なら依頼の行を書かない

## 5. 生成した音声と画像の出し方

- `output=chat` の生成物は、結果の `generated` を `MessageAttachments` で出す (989dcc87)。
  記録した会話では、生成物は assistant の行の添付にも入り、`attachmentsToShow` が `generated` にある id を除く
- 989dcc87 より前の版では、開き直すと生成物が吹き出しの先頭 (`MessageAttachments` は吹き出しの最初に描く)
  に出た。ユーザーが見たのはこの形とみられる。dev の版は確かめていない
- 音声は `<audio controls>` (ブラウザの既定の部品)。エクスプローラの音楽プレーヤー
  (`Viewers/Audio/AudioAnalysisPlayer.tsx`) は、丸い再生ボタン (`PlaybackToggleButton`)、ファイル名と
  等幅の時間、シークバー、音量、スペクトラム (`--media-ground` の上に、位置で色相を変える棒) を持つ
- 画像は `ZoomableImage` (押すと拡大) だが、`width: 100%; max-height: 300px; object-fit: cover` を
  インラインで渡すので、縦長や正方形の生成画像は上下が切れる
- フォルダに保存する生成・分離・高解像度化の出力は、チャットには出ない。ジョブの行は進み具合だけで、
  終わった後の出力 (`UserJob.outputs` の uuid) は使っていない

## 6. present_files を促す文

モデルへの文のうち、生成物を present_files で見せるよう促すもの:

- `schema.rs` の `generate_image`・`generate_music` の説明 (「終わったら present_files で見せます」)
- `tool_spec.rs` の両者と `separate_audio` の手引き (「承認後に保存したファイルを present_files で見せます」ほか)
- `generation.rs` の結果 (「present_files で見せられます。」)、`separation.rs` の結果 (「終わったあとに present_files で見せられます。」)

`output=chat` の生成物はチャットに出るので、促すと同じものが 2 度出る。
