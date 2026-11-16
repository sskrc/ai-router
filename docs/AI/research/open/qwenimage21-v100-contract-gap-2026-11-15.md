# QwenImage2.1-V100 (画像生成) と AI-Router の image-gen の約束の差 (調査)

事実だけを書く (直し方は `plan/` に書く)。対象リポジトリは `sskrc/QwenImage2.1-V100` (ComfyUI で Qwen-Image 2.1 + Lightning 4 ステップ LoRA を動かす V100 用の設定とスクリプト)。
AI-Router での系統は `image-gen` (約束は [ai-service-protocols.md](../../../ai-service-protocols.md) の「共通」「ジョブ」「`image-gen`」「エンジンを替えるとき」)。

- 作った Pull Request: https://github.com/sskrc/QwenImage2.1-V100/pull/1 (ブランチ `ai-router-contract`。マージはしていない)
- 調べた日: 2026-11-15。GPU・モデルの無い機械で作ったので、**実機では動かしていない**。

## 調べる前の状態

リポジトリには `start_server.sh` (ComfyUI を `127.0.0.1:8188` で起動)・`generate.py` (ComfyUI の `/prompt` を叩く CLI)・`download_lora.sh`・README (ベンチマーク) しか無く、**AI-Router が呼べる HTTP API が 1 つも無かった**。差分表の「今まで」はほぼ全部「無い」。ComfyUI 自身は認証が無く、ジョブの取り消しの口 (`/interrupt`) は持つが、約束の形ではない。

## 差分表

| 項目 | 約束 | 今まで | 要変更 → PR での直し |
| --- | --- | --- | --- |
| `GET /api/ai/status` | `{status:"ok",loaded,busy,vram_bytes}`。モデルを載せない | 無い | 要 → 実装。`loaded` は記録、`vram_bytes` は `torch_vram_total` |
| `POST /api/ai/load` | 載せる (温める) | 無い | 要 → 512 の 1 枚を作って捨てる |
| `POST /api/ai/unload` | 下ろす。ジョブの最中は `409 busy` | 無い | 要 → `/free` を呼びメモリが戻るのを待つ |
| `GET /api/ai/about` | engine・version・model・license・credits | 無い | 要 → 実装 (`license` は `null`) |
| `POST /api/ai/generate` | JSON → `202 {job}`。範囲は表のとおり。受けない値は `400` | 無い (CLI だけ) | 要 → 実装 |
| `GET /api/ai/jobs/{id}` | `queued/running/done/failed/cancelled`・`progress`・`stage`・`error`・`outputs` | 無い | 要 → 実装。1 枚の中の進みは ComfyUI の HTTP だけでは取れず `null` |
| `GET .../outputs/{i}` | `Content-Type`・`Content-Length`・`bytes` が一致 | 無い | 要 → 実装 |
| `DELETE /api/ai/jobs/{id}` | 走っていれば GPU の仕事を止める → `204` | 無い | 要 → `/interrupt`・`/queue` の削除 |
| 認証 | 行の鍵を `Authorization: Bearer` で受け、合わなければ `401` (エンジン自身が確かめてもよい) | 無い | 要 → `QWEN_API_KEY`。鍵なしで非ループバックは起動を断る |
| 誤りの形 | `{error:{code,message}}`、message に URL・パスを入れない | 無い | 要 → 実装。ComfyUI の言葉は URL・パスを `<url>`・`<path>` に置換 |
| 上限 | 画像 1 枚 64 MiB、ジョブの出力 16 | 無い | 要 → 受けるのも 64 MiB、8 枚まで |
| 終わったジョブの保持 | 15 分以上 | 無い | 要 → 既定 30 分 (下限 15 分) |
| 画像の置き場 | (エンジンの中のこと) | `SaveImage` で ComfyUI の output に溜まる | 要 → `PreviewImage` (temp)。API は PNG を自分のディスクに置いて配る |
| `negative` | 4,000 字まで。エンジンが受けない値は `400` | グラフは `negative_prompt: ""` 固定、CFG 1.0 | 効かないので、文字が入っていれば `400` |
| `steps` | 1〜200 か `null`。受けない値は `400` | `generate.py` は 2・3・4 だけ | 2・3・4 以外は `400`、`null` は 4 |
| `width`/`height` | 64〜4096 の 16 の倍数 | `--size` で正方形だけ | 非正方形も受ける。上限は `QWEN_MAX_SIDE` (既定 1024。確かめたのは 1024x1024 まで) |

## AI-Router のクライアントとの突き合わせ (済)

AI-Router の本物の Rust のクライアント (`ai_router_core::ai_service_client::AiService`) を、PR の API (ComfyUI の模擬の前) に向けて、`probe`・`about`・鍵なし `401`・`generate_image` の `400` の読み取り・`await_job`→`fetch_job_output`→`delete_job`→`404`・実行中の cancel で DELETE・`unload`→`load` まで一通り通した。約束とクライアントの食い違いは出なかった。この確認用のプログラムは使い捨てで、ai-router には入れていない (scratchpad)。

## 約束の曖昧な点・欠けている点 (勝手に決めたこと)

1. **エンジンの 400 が利用者に届かない。** `router/src/calls.rs` の `upstream_failed` は、エンジンのどんな失敗も `502 upstream_error` にし、理由は WARN の記録に 200 字だけ残す。エンジンが範囲の外の値 (`negative` を入れた・`steps: 25`) を `400` で断ると、利用者は「上流の失敗」としか分からない。約束は「エンジンが受けない値は 400 で断る」と言うが、**断られる値を事前に知る道が無い**: `GET /v1/engines` の `image-gen` は `max_side`・`max_count` しか答えない。
2. **ネガティブプロンプトを持たないエンジンの扱い。** `POST /v1/images/generations` は `negative_prompt` を通す。蒸留 (CFG 1.0) のエンジンでは効かない。約束は「黙って変えない」とだけ言い、効かない値を断るのか無視して `warnings` に書くのかを決めていない (PR は `400` にした)。
3. **受ける `steps` の集合。** 約束の `steps` は 1〜200 だが、蒸留モデルは決まった少数の値しか意味を持たない。約束に「エンジンが受ける値の一覧」を問う道が無い。
4. **最小の辺。** 約束は 64 以上、行の設定は上限 (`max_image_side`) だけ。エンジンの下限は表せない。
5. **`cancelled` を誰が出すか。** ジョブの `state` に `cancelled` はあるが、バックエンドは取り消しを `DELETE` で表すので、エンジンが返す場面が約束に無い (`delete` したジョブは `404` になる)。PR は `DELETE` で消すだけにした。
6. **`done` でないジョブの出力の取得、範囲外の `index`。** 約束の誤りの表には対応する code が無い。PR は `404 not_found` にした。
7. **`status` の失敗の意味。** エンジンの前に立つ層 (ここでは ComfyUI の前の API) の後ろが落ちているとき、`status` を `500` にするのか、`200` で `loaded:false` にするのか約束に無い。PR は `500 failed` (巡回が「落ちている」と見るため)。
8. **`vram_bytes` の取り方。** 約束は「ドライバが見せる、モデルを動かすプロセスの量」で、PID 名前空間の前後比べを例に挙げる。ComfyUI の前に立つ別プロセスにはこれが使えない (モデルを動かすのは ComfyUI)。PR は `GET /system_stats` の `torch_vram_total` (PyTorch の確保量、CUDA のコンテキストは含まない) を使った。**実機で未確認**。
9. **`load` の時間切れ。** `unload` は AI-Router が 120 秒で待つ (`gpu_group.rs`) が、`load` の待ち時間は約束に無い。現状、router は `image-gen` の行に `load` を送っていない (呼び出しは `unload` だけ) ようで、`load` は事実上使われていない。
10. **鍵の長さ・`401` の本体。** 約束は鍵の最小の長さを決めていない (Turbo の節は 16 字以上)。PR は 16 字以上にした。
11. **進み具合の粒度。** 1 枚だけのジョブは終わるまで `progress: null`。約束は「分からなければ `null`」なので許されるが、画面は何も出せない (ComfyUI の WebSocket を使えば出せるが、標準ライブラリの範囲ではしていない)。
12. **GPU のグループと ComfyUI。** ComfyUI は VRAM を自分で抱えたままにするので、同じ GPU の他のサービスとグループを分け合うときは `unload` の完了 (メモリが戻る) が効く。PR は `/free` のあとメモリが戻るのを最大 15 秒待つが、実際の戻り方は未確認。

## AI-Router 側に必要な変更の提案

(コードも docs も、この調査では変えていない。)

- **docs/ai-service-protocols.md**
  - 「`image-gen`」に、エンジンが受けない値を `400 invalid_request` で断ったときの `message` が、利用者にどう届くか (今は `502`) を書く。または次の提案に合わせて直す。
  - 誤りの表に「`done` でないジョブの出力を取る」「範囲外の `index`」の code (`404 not_found`) を足す。
  - `status` の背後が落ちているときの答え (`500 failed`) を、「前に立つ層」の約束として書く。
  - `vram_bytes` に「別プロセスのエンジンの前に立つ層は、そのエンジンの申告の量を使ってよい (推定でよい)」を足す。
  - 「エンジンを替えるとき」に、**ComfyUI のような既存のエンジンの前に立つ薄い層**の作り方の節 (標準ライブラリだけでよい・`PreviewImage`・`/interrupt`・`/free`) を、`yue2-turbo` の節のように足す価値がある (任意)。
- **コード (`router/src/image_api.rs`・`engine_info.rs`・`calls.rs`)**
  - エンジンの `400 invalid_request` の `message` (500 字までに切って URL・パスを除いたもの) を、`502 upstream_error` でなく `400` (または `422`) と `message` で利用者に返す。`negative_prompt`・`steps` を断るエンジンの理由が分かるようにする。
  - `GET /v1/engines` の `image-gen` に、エンジンが受ける `steps` の一覧・`negative_prompt` の可否・最小の辺 (任意) を足す。エンジンの `GET /api/ai/image` のような能力の問い合わせ (`music-gen` の `GET /api/ai/music` と同じ作り) を足すのが筋。
  - 行の設定の `max_image_side`・`max_images` の説明に、「エンジン自身の上限 (`QWEN_MAX_SIDE`) 以下にする」ことを書く (越えると要求がエンジンで `400` になり、利用者には `502` で見える)。
