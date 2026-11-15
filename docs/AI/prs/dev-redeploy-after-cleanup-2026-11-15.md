# dev (`ai-router-dev`) への配備と実機の確認: E7・名残の削除のあと (2026-11-15)

対象は main の HEAD `beebff8` で、前回の配備 (E6: `aa25bca`、[embedding-not-resident-e6-2026-11-15.md](embedding-not-resident-e6-2026-11-15.md)) のあとに入った次のもの。

- E7 ([embedding-not-resident-e7-2026-11-15.md](embedding-not-resident-e7-2026-11-15.md)): 見た大きさを持つ `model-sizes.json`、後ろの候補のプローブ失敗の WARN を debug に。
- ベンチマークの印の欄の削除 ([benchmark-leftovers-removed-2026-11-15.md](benchmark-leftovers-removed-2026-11-15.md))。
- 呼ぶ所の無い GPU の排他の持ち・用途の割り当て・RAG-System の設定の表などの削除 ([dead-code-rag-system-remnants-2026-11-15.md](dead-code-rag-system-remnants-2026-11-15.md)・[dead-code-after-chat-split-2026-11-15.md](dead-code-after-chat-split-2026-11-15.md))。

**コードは変えていない** (実機の確かめだけ)。進捗表の ✅ は付けていない。dev の DB (`router.db`) は**作り直していない** (作り直しは要らなかった)。

## 配備

- ホストの作業ツリーは main の HEAD `beebff8` で、追跡されるファイルの変更は無かった (`git status` は未追跡の `docs/NewBackends/` だけ)。
- `git archive HEAD` を `~/ai-router-2026-11-09-clean` (`dev-source` のマウント元) へ入れ替え、1 コミット (`6a6f84f`) にした (git の外の `ai-router-dev.toml`・`*.secrets.env`・`vendor/` は残した)。
- `DEV_PUBLIC_BIND_ADDRESS=10.172.186.1 ./ai-router-setup.sh --dev` を `~/claude-heavy.sh` の枠 (`CARGO_BUILD_JOBS=3`・`HEAVY_MEM=6G`) で流した。**`rc=0`・4 分 36 秒** (ほかの重い仕事が枠を使っていたので、最初の約 4 分は枠待ちで、そこは入っていない)。コンテナは作り直さず、`/etc/ai-router/ai-router.toml` に `embedding_mb` は無い (`grep -c` 0)。ルーターは `version="0.5.0"` で通常どおり起動した。
- 配備の前に保存したもの: `/v1/capabilities` と `/admin/endpoints` (と `/admin/arbiter`)。比べるため、Ollama の行 `dev-qwen3-nb` (`qwen3:1.7b`) を管理 API で足してから保存した (この行は最後に外した)。

## 結果

| # | 項目 | 結果 |
| --- | --- | --- |
| ① | 全サービス active・`systemctl --failed` が空・ルーターが普通に起動・消した設定を読む警告が無い・E7 の WARN が消えた | ✅ ほぼ。`ai-clip`・`ai-embedding`・`ai-face`・`ai-kokoro`・`ai-loopback-guard`・`ai-router`・`ai-searxng`・`ai-separator`・`ai-whisper`・`ai-yomitoku`・`ai-convert.socket` が active、`--failed` は空。`ai-router` の新しい起動の journal は INFO 3 行だけ (警告以上は 0 件で、消した設定・欄を読む警告・エラーは無い)。E7 が直した `skipping candidate that failed the startup probe` は消えた。**ただし `native_binaries` の `probe rejected the native binary … backend=vulkan detail="probe listed no usable vulkan device"` の WARN は `ai-embedding` の起動のたびに 1 行残る** (下の「見つけたこと」の 1)。`dev` の別の WARN は、setup 中のコンテナの `console-getty`・`networkctl` (この機械の docker・LXD の部品) だけ |
| ② | 最初の地元の LLM の行の `/v1/capabilities` の `images` | ✅ **変わらない**。下の表 |
| ③ | E7: `model-sizes.json` が書かれる・再起動の直後の最初の埋め込みが使用中のチャットの後ろで待たずに載る | ✅ 下の「E7 の実測」 |
| ④ | 管理画面が開き、行の編集・arbiter の画面が出る | ✅ 下の「管理画面」 |
| ⑤ | 埋め込み・whisper・文字起こし・`/v1/chat/completions` (Ollama) | ✅ 下の「通し」 |
| ⑥ | アプリ用のトークンで `/v1/capabilities`・ほかのコンテナから届く | ✅ 一部。下の「アプリのトークン」 (ほかのコンテナの中からは試していない) |
| (3) | DB の作り直し | 作り直していない (②③④⑤⑥ が通った) |

### `images` の前後 (②)

`/v1/capabilities` の `rows` のうち `kind: llm` の行 (rag-system のトークン)。配備の前 (E6 の build `aa25bca`) と後 (`beebff8`):

| 行 | 前 | 後 |
| --- | --- | --- |
| `6600b5867acd` Ollama `gemma4:e4b` (表の最初の地元の LLM の行) | `images` の欄なし (`context_length` も無い) | **同じ (欄なし)** |
| `dev-qwen3-nb` Ollama `qwen3:1.7b` (比べるために足した行) | `images: false`・`context_length: 32768`・`thinking: toggle`・`tools: true` | **同じ** |
| `d9226245-…` OpenAI 互換 `Qwen3.8Flash-Next` (別の機械) | `images: false`・`context_length: 131072` | **同じ** |

- **変わった行は無い。** `gemma4:e4b` は dev の Ollama に**入っていない** (`ollama list` は `qwen3:1.7b` だけ。journal に `the model gemma4:e4b is not on its server, and the router does not pull models` の WARN が、配備の前のほかの呼び手の要求で出ていた)。入っていないのでサーバーは画像の可否を答えず、前も後も欄が出ない。つまり「割り当てを消したので、サーバーが答えないときの最初の行の `images` が『受ける』から『分からない』に変わりうる」点は、この dev では前から「欄なし」で、**この配備で見える差にはならなかった**。Ollama が答える行 (`qwen3:1.7b`) は変わらない。
- 元の行の表 (`/admin/endpoints` の `rows`) は、足した行を外したあと、配備の前と**完全に同じ** (9 行・鍵は `api_key: ""` のまま保たれた)。

### E7 の実測 (③)

- **`model-sizes.json`**: `<data_dir>/model-sizes.json` (`/srv/ai-data/router/model-sizes.json`) が、ルーターの起動の直後から**書かれた** (権限 0600・`version: 1`)。最初は `upscaler` (1,610,612,736) の 1 行 (起動の巡回で見た)。チャット・埋め込みを使ったあとの巡回 (約 10 秒) で、次の 3 行になった:
  - `embedding` · `identity: "http://127.0.0.1:6900|bge-m3-q8_0.gguf"` · `size: 767557632`
  - `ollama` · `identity: "http://127.0.0.1:11434|qwen3:1.7b"` · `size: 5112583945`
  - `upscaler` · `identity: ""` · `size: 1610612736`
  - `/api/ai/status` が名乗る `model` (`bge-m3-q8_0.gguf`) と識別が合っている (E7 の記録が「実機で確かめること」と書いた点)。
- **対照** (`model-sizes.json` を消して、ルーターと `ai-embedding` を起こし直し、`qwen3:1.7b` のストリームの途中で `interactive` の埋め込み 2 件を頼む): チャットは 3 秒で最初のバイト・13.4 秒で終わり、**埋め込みの 1 件目は 13.16 秒かかった** (チャットの終わりまで待った。E6 の場面 B と同じ)。2〜4 件目は 0.01〜0.02 秒。
- **E7 の効果** (`model-sizes.json` が前の実行で書かれたあと、同じ手順: `ai-embedding` を再起動して子を下ろし、`ai-router` を再起動し、チャットのストリームを 6 秒たったところで埋め込み):

  | 場面 | 埋め込みの 1 件目 | 2〜4 件目 | チャット |
  | --- | --- | --- | --- |
  | 対照 (ファイル無し) | 13.16 秒 (チャットの終わりまで待った) | 0.01〜0.02 秒 | 13.4 秒で終了 |
  | E7 (ファイルあり) | **2.13 秒** (子の冷たい起動の時間。チャットの終わりは待たない) | 0.01 秒 | 7.7 秒で終了 (1 件目の応答は 8.13 秒) |

  E7 の実行では、チャットの終わり (7.7 秒) より前の 6 秒の時点で頼んだ埋め込みが、チャットの後ろで待たずに載った (`/admin/arbiter` に `embedding` と `ollama · qwen3:1.7b` の 2 行が同じグループに居た)。失敗は 0 件で、journal の警告も 0 件。予算は**狭めていない** (12.3 GB の既定のまま。両方の大きさが分かっていれば同時に載る場面なので、狭める必要が無かった)。
- ルーターの再起動で、`ai-router` の journal に `model-sizes.json` の読み書きの警告は出ていない。

### 管理画面 (④)

`http://127.0.0.1:28191/ui/` を、`apps/e2e-kit/chrome.mjs` の CDP のハーネス (読むだけ・書き込みしない) で開いた。管理トークンは `ai_router token create` で新しく作り (値はどこにも書かない)、終わりに取り消した。

- サインイン後のトークン一覧に `admin`・`rag-system` ほかが出た。
- エンドポイントの画面: gpu1 の 8 行と V100 の 1 行 (`Qwen3.8Flash-Next`)・接続の状態 (オンライン)・モデルの状態 (`bge-m3` は読み込み済み・ほかは未読み込み) が出た。
- 順番待ちの画面: `gpu1`・モデルに使える量 12 GiB・待っている要求 0・載っているモデル `embedding` 732 MiB と `ollama · qwen3:1.7b` 4.8 GiB の表・窓・窓を待つ要求の欄が出た。**「占めている相手」の欄は無い** (E7 前の削除どおり)。画像を見て確かめた (`arbiter.png`)。
- ページのコンソールの異常は 0 件 (`/favicon.ico` の 401 だけは、管理画面が配られる側の既存の挙動で、キットも無視している)。headless Chrome は終わったら残っていない。

### 通し (⑤)

- 埋め込み (`POST /v1/embeddings`・`bge-m3`): 200・1024 次元。冷たい起動の 1 件目 2.1 秒、あとの 1 件は 0.01〜0.02 秒。
- チャット (`POST /v1/chat/completions`・`dev-qwen3-nb`): ストリームは 200 でチャンクが流れ、非ストリームも 200 (0.55 秒)。
- 読み上げ (`POST /v1/audio/speech`・kokoro) で作った wav (24 kHz・16 ビット・約 168 KB・17.3 秒、冷たい起動込み) を、文字起こし (`POST /v1/audio/transcriptions`・whisper) に渡した: 200・`{"text":"Hello, this is a test of the transcription service."}` (5.6 秒、冷たい起動込み)。入力と一致した。

### アプリのトークン (⑥)

ホストから `curl http://10.172.186.1:28190` で読んだだけ (ほかのコンテナには入っていない)。

- `/healthz`: 200・`version: 0.5.0`。トークン無しの `/v1/capabilities` は 401。
- `rag-system`・`rag-index`・`ai-chat-dev` のトークンの `/v1/capabilities` が答えた (`rag-system` と `ai-chat-dev` は行 10・`rag-index` は行 8 で、方針どおり `rag-index` の範囲が狭い)。
- `rag-system-dev`・`ai-chat-dev` の中からの到達は、**中に入って確かめていない** (指示のとおり、このコンテナには触れない)。同じ URL にホストから届くことと、`ai-router-dev` の公開アドレス (`10.172.186.1:28190`・LXD の proxy) が起きていることまで。journal には、そちらから届いた要求の痕跡 (配備の前の、呼び手が分からない `gemma4:e4b` の要求) があるが、配備のあとに届いた要求は見ていない。

## 見つけたこと

1. **E7 の WARN の直しは半分で、`probe rejected the native binary … backend=vulkan` が残る**。E7 は `select_launches` の `skipping candidate that failed the startup probe` を debug にし、この行は消えたが、`native_binaries.rs` の `probe rejected the native binary … detail="probe listed no usable vulkan device"` の WARN は、`ai-embedding` の起動のたびに (CUDA が通る機械でも) 出る。動作には影響しない。直すなら、前の候補が通ったあとの失敗を debug にするのと同じ考えで、`native_binaries` の呼び手 (候補を順に試す側) から水準を決める。**直していない**。
2. **`ai-embedding` を起こした直後 (約 0.4 秒) に止めると、止めるのに 90 秒かかる** (`State 'stop-sigterm' timed out. Killing.`)。再現した: `systemctl start --no-block ai-embedding; sleep 0.4; systemctl stop ai-embedding` が 1 分 30 秒。落ち着いたあとの `systemctl restart ai-embedding` は 1.1 秒。起動の途中 (`ExecStartPost` の `curl` が待っている間・Rust のシグナルの受け口を入れる前) に来た SIGTERM を、`PrivatePIDs` の PID 1 の既定どおり捨てて、次の SIGKILL まで止まらないのだと思われる (メモリの `PrivatePIDs のユニットの本体は PID 1 でハンドラの無い SIGTERM を捨てる` と同じ型)。今回の配備でも、`--dev` のセットアップが、起動の途中のユニットに止めを送り、約 90 秒余計にかかった。本物の問題は「起動直後の stop の遅さ」だけで、データを壊しはしない。whisper など他の Rust のサービスで同じかは見ていない。**直していない**。
3. **`ai_router token list` は取り消したトークンも `revoked` の行で残す** (今回作って取り消した管理トークンの行が残る)。仕様どおりで、害は無い。
4. **dev の Ollama に `gemma4:e4b` が入っていない** (`ollama list` は `qwen3:1.7b` だけ)。dev の表の最初の LLM の行 (`Gemma4-E4B`) は、状態は `up` でも、チャットを頼むと `the model gemma4:e4b is not on its server` で失敗する。前からの状態で、この配備とは関係しない。

## 見られなかったこと

- `rag-system-dev`・`ai-chat-dev` のコンテナの中からの到達 (触れない指示)。
- 予算を狭めた場面 (E6 の場面 C) と、窓付きの `204` の再現 (E7 は予算を狭める必要が無かった。窓の試験は、E6 の確かめと、コードの試験が見ている)。
- 識別が変わったとき (`model` の名乗りが違うとき) の見積りの取り下げの実機 (試験だけ。実機で別の埋め込みのモデルに替えていない)。
- 30 日の古さ・掃除・書き込みの失敗の実機 (試験だけ)。
- `images` の「答えないサーバーの行」が、実際に「画像を受ける」から「分からない」に変わる場面 (この dev には、サーバーが答えない行があるが、前から欄なしだった。変わる条件の行は無い)。
- ホストの冷たいディスクでの起動 (E6 と同じ)。

## dev の状態

- **新しい build (`beebff8`) を載せたまま**。全部 active・`systemctl --failed` は空・`/v1/capabilities` は 200・`model-sizes.json` は 3 行で残した (配備の一部の挙動。次の再起動で使われる)。`router.db` は作り直していない。
- 戻したもの: 足した行 `dev-qwen3-nb` (行は元の 9 行・鍵は保たれた)・コンテナの `/root/` に置いた管理トークンと行の JSON・作った管理トークン (取り消した)。`ai-router.toml` と systemd の drop-in は触っていない。Ollama の `qwen3:1.7b` は前からある。
- ルーターと `ai-embedding` を何回か再起動したので、`ai-chat-dev`・`rag-system-dev` からは数秒間だけ届かなかった (止めた時間は数秒で、終わりに `/healthz` と `/v1/capabilities` が答えることを確かめた)。
- トークン (`rag-system`・`rag-index`・`ai-chat-dev`・作った管理トークン) の値は、この文書に書いていない。
- `~/ai-router-2026-11-09-clean` は HEAD `beebff8` の写し (コミット `6a6f84f`)。
