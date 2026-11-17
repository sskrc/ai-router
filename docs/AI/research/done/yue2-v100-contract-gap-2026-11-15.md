# YuE2-V100 (ComfyUI 上の YuE2) と AI-Router の約束の差 (2026-11-15)

対象: `sskrc/YuE2-V100` (調べた時点は `main` の `aa40ba9`)。AI-Router の約束は `docs/ai-service-protocols.md` の「ジョブ (separation・image-gen・music-gen)」「`music-gen`: 音楽の生成」「楽譜の方言 (`abc-yue2`)」「`yue2-turbo`: YuE2-Turbo の API」。実行できる約束は `core/src/ai_service_client/music.rs`・`yue2_turbo.rs`・`mock.rs`・`mock_turbo.rs`・`heavy.rs` と `contract/src/music.rs`。方針の側は [yue2-music-backends-2026-10-29.md](../../plan/done/yue2-music-backends-2026-10-29.md)、YuE2 の機能は [yue2-capabilities-2026-10-29.md](yue2-capabilities-2026-10-29.md)。

この文書は事実だけを書く。リポジトリ側の修正は Pull Request にした: <https://github.com/sskrc/YuE2-V100/pull/1> (ブランチ `ai-router-contract`、マージはしていない)。AI-Router のコードと docs は変えていない。

## 結論

- **このリポジトリは `music-gen` の約束で呼ぶのが正しい。`yue2-turbo` ではない。**
  - 中身は ComfyUI (`comfyanonymous/ComfyUI` の固定コミット `7a0b5ee…`) の YuE2 のノード (`YuE2GenerateABC`・`YuE2GenerateMusic`・`EmptyYuE2LatentAudio`・`SheetSage2AudioToABC`) を、`webui/app.py` (aiohttp、`0.0.0.0:7860`) がワークフローに組んで走らせるもの。**YuE2-Turbo (`NoizAI/YuE2-Turbo`) は使っていない**: `/internal/load`・`/v1/jobs`・`/v1/covers`・`Idempotency-Key`・`n: 2` のどれも無い。
  - 「YuE2 単体」の列 ([yue2-music-backends の表](../../plan/done/yue2-music-backends-2026-10-29.md)) と合う: 楽譜だけ先に作れる (`YuE2GenerateABC` だけのワークフロー)・楽譜に従って作れる (`abc` に文字列)・`plan` の 3 種 (`mode` が `full`/`melody`、`abc` が空なら `off`)・GPU を使うときだけ載せて下ろせる (`/free`)。
  - 合わないもの: 音からのカバーは SheetSage2 のノードがあるのに、`music-gen` の約束に通り道が無い (カバーは `yue2-turbo` の約束の機能)。この環境で出来るが、`music-gen` では呼べない (提案 6)。2 本作って選ぶ (`n: 2`) は無い。
  - 10-29 の研究・方針の「単体の層 (`:18500`、`yue2` 0.1.5)」は公式の `yue2-infer` の `pipe.plan()` を直に使う層を指していた。このリポジトリはそれとは別の実装 (ComfyUI 経由) で、同じ `music-gen` の約束で話せるようにした。
- 前の実装 (WebUI の API) には、約束の節のうち**ほぼ何も無かった**: `/api/ai/*` なし・認証なし・取り消しは ComfyUI の**全体**の中断 (`/interrupt`)・誤りは `{"error": "文字列"}`・ジョブは `JOBS` にずっと残る。約束に合わせて `webui/ai_api.py` を足した (別プロセス・別ポート `18500`、WebUI は変えていない)。

## 差分表

| 項目 | 約束 | 前の実装 | PR の後 | 要変更だったか |
| --- | --- | --- | --- | --- |
| 状態 | `GET /api/ai/status`、モデルを載せない、`loaded`・`busy`・`vram_bytes` | 無い | 追加。`busy` は ComfyUI のキュー (WebUI の仕事も) とこの API のジョブ。`loaded` は `/system_stats` の torch のテンソル量が 1 GiB 以上。`vram_bytes` は NVML (ComfyUI の PID) か torch の予約量 | はい |
| 読み込み | `POST /api/ai/load` | 無い | 0.04 秒・1 ステップの曲を作って温める (保存しない)。載っていれば何もしない | はい |
| 下ろす | `POST /api/ai/unload`、ジョブ中は `409 busy` | 無い | ComfyUI の `/free`。下りるまで最長 30 秒待つ。WebUI の仕事の最中も `409` | はい |
| about | `GET /api/ai/about` | 無い | `yue2-comfyui`・`CC-BY-NC-4.0`・クレジット 2 行 | はい |
| 能力 | `GET /api/ai/music` | 無い | `length: lyrics`・`max_seconds` (= `YUE2_MAX_DURATION` 既定 300)・`abc-yue2`・`full/melody/off`・`instrumental: false`。ComfyUI に聞かず固定で返す | はい |
| 認証 | `Authorization: Bearer`、違えば `401 unauthorized` | 無し (WebUI は LAN に無認証) | Bearer を全ルートで (ルートが無くても `401`)。鍵なしで `127.0.0.1` 以外には出さない (16 字以上) | はい |
| ジョブの開始 | `POST /api/ai/generate` → `202 {"job"}` | `POST /api/generate` → `{prompt_id}` | 約束の形。`tags` → `style`、`plan` → `mode`、`score` → `abc` | はい |
| 様子・進み具合 | `GET /api/ai/jobs/{id}`、`state`・`progress`・`stage` | `GET /api/status?id=` が `step`・`value`/`max` | ComfyUI の履歴・キューと WebSocket から。`stage` は `loading`・`planning`・`composing`・`synthesizing`・`decoding`。進み具合は段の重みで 0〜1、後ろへ戻さない | はい |
| 結果 | `GET …/outputs/{n}`、`Content-Length` 付き、`music` と `score` | `GET /api/audio` (ComfyUI の `/view` の中継)。MP3 が既定 | `music` (FLAC)、`score` (`text/vnd.abc; charset=utf-8`)。`YUE2_AI_API_FORMAT` で `mp3`・`opus` (`audio/ogg`) も | はい |
| 取り消し | `DELETE`、その場で GPU の仕事を止める、`204` | `POST /api/interrupt` = 全体の中断 (別の仕事も止まる) | ComfyUI の `/api/jobs/{id}/cancel` でそのジョブだけ止め、ComfyUI のキューから消えるまで待って `204` | はい |
| 誤りの形 | `{"error":{"code","message"}}` | `{"error": "文字列"}` | 約束の形。message からパス・URL・制御文字を落とす | はい |
| `lyrics` | 16,000 字まで、`null` は `instrumental` のエンジンだけ | 空なら実質インスト | `null`・空白だけは `400 invalid_request` | はい |
| `duration` | `length: lyrics` なら `null` | 秒 (上限 300) | `null` 以外は `400` | はい |
| `seed` | 0〜2^32-1 | -1 で乱数・2^63 まで | 範囲外は `400`、省けば API が決める | はい |
| `plan`・`score`・`only_score` | 組み合わせの表、`400 invalid_score` | `mode`・`abc_planning`・`abc_text` | `off` に `score`/`only_score` は `400`、`only_score` に `score` は `400`。`score` に従う (楽譜を書く段を飛ばす)。`only_score` は ABC の段だけ。`invalid_score` は入口の検査 (`K:` の行と `V: Vocal` が無い・NUL) だけ | はい |
| 楽譜の出力 | `plan` が `off` でなければ必ず付ける | サイドカー JSON (`*.yue2.json`) | `score` の出力 (モデルの ABC を直さず、渡された楽譜はそのまま) | はい |
| `warnings` | 上限で切れたら `truncated` | 無い | ノードの `seconds` が `max_seconds` に当たったら付ける | はい |
| 上限 | 本体・欄 | 本体 32 MiB | 本体 1 MiB (`413 too_large`)・欄の範囲 | はい |
| 保持 | 終わったジョブを 15 分以上 | `JOBS` に永久・音声も永久 | 3600 秒 (既定。900 以上) のあと音声ごと消す。起動時に前の音声を捨てる | はい |
| 同時 | 1 つ。次は待たせるか `409 busy` | ComfyUI のキュー | ComfyUI のキューで待たせ、終わっていないジョブが 4 を超えたら `409` | はい |
| ポート | 別の機械から呼べる | WebUI `0.0.0.0:7860` | `0.0.0.0:18500`。鍵が無ければ起動しない | はい |
| CORS | 約束に無い | 無し | 無し | いいえ |

## 約束の曖昧な点・欠け (勝手に決めたこと)

実装で決めた (AI-Router の docs を変えれば直せる) もの。

1. **エンジンの背後 (ComfyUI) が落ちているとき、何を返すか。** 誤りの表に `5xx` は `500 failed` しかなく、「背後が使えない」の code が無い。`status`・`generate`・`unload` は `500 failed` にした。AI-Router の liveness は HTTP の状態だけで見るので動くが、`503` (と `Retry-After`) を表に足すほうが意味に合う。
2. **`GET /api/ai/music` は、背後が落ちていても答えてよいか。** 約束は「死活の巡回が `status` に続けて聞く」とだけ言う。実装は ComfyUI に触れず固定で答える (`status` が `500` なら AI-Router はここまで来ない)。
3. **`400 invalid_score` が誤りの表に無い。** 本文 (`music-gen` の節) にあるだけ。表に `400 invalid_score`、`failed` のジョブの `error.code` に何が入りうるか (`invalid_score` を入れてよいか) も書くとよい。実装は、方言の検査を入口 (`K:`・`V: Vocal`) だけにして、ノードで落ちたものは `failed` にした (エンジンが方言を全部は検査できない: 提案 4)。
4. **`lyrics: ""` (空)・空白だけ**は約束に無い (`null` と範囲 16,000 字まで)。YuE2 の WebUI では空が実質インストだったため、約束どおり `instrumental: false` として `400` にした。
5. **知らない欄**を拒むか捨てるかが約束に無い。実装は `400 invalid_request` (「黙って変えない」の延長)。AI-Router が欄を足したら、古いエンジンは断る。
6. **`stage` の値**は「人が読む 80 字まで」とだけある。AI-Router の `job_runner` は自分の段に `composing`・`extracting`・`receiving` と**トークン**を使い、エンジンの `stage` をそのまま通す。実装は `loading`・`planning`・`composing`・`synthesizing`・`decoding` のトークンにした。画面が翻訳する対象かどうかが約束に無い。
7. **`vram_bytes` の定義** (「ドライバが見せる、モデルを動かすプロセスの量」) は、ComfyUI のようにサービスの外 (別プロセス) にモデルを持つ層には当てはめにくい。実装は NVML で ComfyUI の PID を読み、読めなければ torch の予約量 (CUDA コンテキストの分が入らず、少なめ) を返す。`loaded` の判定も約束に無く、実装は「テンソルが 1 GiB 以上」の目安 (実機で未確認)。
8. **`busy` の範囲**: 「要求かジョブを処理している間」とあるが、同じ GPU を別の呼び手 (このリポジトリの WebUI) が使うとき、それも `busy` に数えて `unload` を `409` にした。AI-Router から見て、他の呼び手の仕事は見えない。
9. **`length: lyrics` のエンジンの `max_seconds` と `truncated`**: 約束は「上限で切れたら `truncated`」とだけ言う。ComfyUI のノードは長い歌詞で最長を**自動で縮める**ことがあり (`max_duration` の説明)、そのとき切れたかが分からない。実装は「`seconds` が `max_seconds` に当たったとき」だけ付ける。
10. **`load` を AI-Router が呼ぶのか。** 本文は「前もって温める」とあるが、`job_runner` (`compose`) は `load` を呼ばずに `generate` する。`unload` だけが GPU を渡すときに呼ばれる。実装は `load` を実装したが、使われないなら約束は「`load` は省いてよい」と言ってよい。

## AI-Router 側のコードの気づき

- `core/src/ai_service_client/heavy.rs` の `fetch_output_into` (音声の取り出し) は、応答の `Content-Type` のパラメータを落とした本質部分を、ジョブの `outputs[].content_type` の**文字列全体**と比べる (`content_type.split(';').next().trim() != expected.content_type.trim()`)。エンジンが `outputs[].content_type` に `audio/flac; foo=bar` のようにパラメータを付けると、応答側を削っても食い違い、取り出しが誤りになる。`score` は `fetch_job_text` で、この比較をしないので影響しない。約束に「`outputs[].content_type` はパラメータを付けない (`score` の `text/vnd.abc; charset=utf-8` を除く)」と書くか、両側を本質部分にそろえる。このリポジトリの実装は音声にパラメータを付けない。
- 同じ `music-gen` の約束で、音から楽譜 (`abc-yue2`) を起こすだけの通り道があれば (SheetSage2)、`yue2-turbo` を使わず、単体の層でも「カバー」が出来る。AI-Router の `cover` ジョブは `yue2-turbo` の行だけ。

## AI-Router 側に必要な変更の提案

docs (`docs/ai-service-protocols.md`):

1. 誤りの表: `400 invalid_score` を足す。背後が使えないときの HTTP と code (例: `503 failed` に `Retry-After`) を決める。
2. `music-gen` の節: `lyrics` の空文字・知らない欄の扱い・`GET /api/ai/music` が背後を要するか・`stage` の語彙 (または自由な文字列で画面は翻訳しない) を 1 行ずつ書く。
3. 状態の節: `loaded`・`vram_bytes` は、モデルをサービス自身が持たない層 (別プロセスの推論サーバーの前に立つもの) ではどう決めるかを書く。`busy` が他の呼び手の仕事を含んでよいかも。
4. `invalid_score` の責任: エンジンは入口の検査だけでよい (呼び手の AI-Router が `core/src/music_score/` の解析器で送る前に確かめる前提) と書く。方針の文書にある解析器が入れば、エンジン側の方言の検査は要らなくなる。
5. 「このリポジトリが動かすもの」の表の `music-gen` の行に、手元の実装の例として `sskrc/YuE2-V100` (ComfyUI 上の YuE2、`:18500`、鍵は行の API キー) を足す。`yue2-music-backends` の「単体の層 (`:18500`、`yue2` 0.1.5)」が公式の `yue2-infer` を指すこと、ComfyUI 版もあることを書く。
6. (任意) `music-gen` に、音から楽譜を起こす通り道を能力 (例: `transcribe: true` と `POST /api/ai/transcribe`) として足す。`cover` ジョブが `yue2-turbo` に縛られなくなる。足さないなら、この環境の SheetSage2 は AI-Router からは使えない (WebUI だけ)。

コード:

7. `heavy.rs` の `fetch_output_into` の `Content-Type` の比較を、両側とも本質部分にそろえる (上の気づき)。

## 試験で確かめられたこと・できなかったこと

PR の `tests/test_ai_api.py` (43 件、Python 3.14・aiohttp 3.14.3、ComfyUI の口を話す模擬サーバーの前で動かす) で確かめた: 全ルートの認証・誤りの形・要求の検査 (22 の不正な組み合わせ)・ジョブの流れ (進み具合・取り消し・失敗・消えたジョブ・外からの中断)・`load`/`unload`・結果の `Content-Type`/`Content-Length`/FLAC の先頭・ComfyUI に送るワークフローの形 (YuE2 のノードの入力名は `comfy_extras/nodes_yue2.py` と突き合わせ)・設定の検査。`start.sh` は ComfyUI の代わりの小さなサーバーで、API が上がることまで確かめた。

**できなかった (GPU・モデル・ComfyUI が無い)**: 本物の ComfyUI・GPU での推論 (ワークフローが通るか・曲の質)・`load` の温めが通るか・`loaded` の目安 (1 GiB)・LM の途中の取り消し・`truncated` の判定。AI-Router の実コードからこの API を呼ぶ試験 (AI-Router のコードは変えない決まり) もしていない。

## 他に気づいたこと (約束の外)

- このリポジトリの WebUI は `0.0.0.0:7860` で認証が無く、同じ ComfyUI のキューに仕事を入れられる。LAN の誰でも GPU を使える。AI-Router 用の API (鍵あり) とは別の話で、PR では変えていない。
- WebUI の「中断」は ComfyUI 全体の中断で、AI-Router のジョブも `cancelled` にする。
