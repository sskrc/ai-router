# music-gen の約束と YuE2 の推奨のずれ (2026-12-14)

sskrc/ai-router#27 (YuE2 バックエンド `sskrc/YuE2-V100` の側から、YuE2・SheetSage2 の推奨に照らした検証)。方針は [music-gen-yue2-recommendations-2026-12-14.md](../../plan/done/music-gen-yue2-recommendations-2026-12-14.md)。

## 出どころ

- issue の本文 (出典として YuE の covers.md・YuE2-3B のモデルカード・ComfyUI の YuE2 のチュートリアルを挙げる)。
- YuE2-V100 のコミット `73ca960` (カバーの既定・コード記号の除去・サンプラー) と `7e441bb` (採譜の `format`) の差分。
- このリポジトリの `docs/ai-service-protocols.md` の「`music-gen`」、`contract/src/music.rs`・`router/src/job_api.rs`・`router/src/engine_info.rs`・`core/src/ai_service_client/{music,heavy,mock}.rs`。

## YuE2 の側の事実 (issue と差分から)

1. YuE2 が楽譜として読むのは ABC (`abc-yue2`) だけ。MIDI・JSON の入力の口は無い。SheetSage2 は MIDI・JSON も書けるが、YuE2 の入力にはならない。
2. カバーには `cot="melody"` が推奨 (伴奏に自由度を残す)。歌詞からの曲は `full` が推奨。
3. `cot="melody"` は、渡した ABC のコード記号を自動では外さない。YuE2-V100 は `plan: "melody"` の `score` からコード記号 (`"Am7"` など、本体の行の `"..."`) を取り除いてから使うようにした。
4. ComfyUI の blueprint の拡散は 32 ステップ + `dpm_2`。YuE2-V100 は 16 ステップ + `dpmpp_2m` (速さを優先)。`dpm_2` は 1 ステップで 2 回評価するので約 4 倍遅い。YuE2-V100 は環境変数 `YUE2_AI_API_SAMPLER`・`YUE2_AI_API_STEPS` で変えられるが、要求ごとには変えられない。16 ステップの音の差は聴いて比べていない。
5. YuE2-V100 は約束の外に `POST /api/ai/transcribe` (音声 → 楽譜、複数ファイル可) を持つ。`format` に `abc` (既定)・`json` (`application/json`、生のイベント)・`midi` (`audio/midi`、SMF format 1) を足した。`json`・`midi` の実モデルでの通しは未確認 (模擬の ComfyUI の試験だけ)。
6. YuE2-V100 は、参照音声付きの要求で `plan` を省いたときの既定を `full` から `melody` にした。

## AI-Router と約束の側の事実

1. **品質を言う欄が無い。** `POST /api/ai/generate` の欄は `tags`・`lyrics`・`duration`・`seed`・`plan`・`score`・`only_score` だけ。約束は「知らない欄は `400 invalid_request`」で、YuE2-V100 (`REQUEST_FIELDS`)・`mock.rs` もそうする。呼び手の `POST /v1/jobs` の `params` も `deny_unknown_fields` (`MusicParams`・`CoverParams`)。だから呼び手は、速さと質の釣り合いを選べない。
2. 画像 (`image-gen`) には、エンジンが受けるものを先に言い (`GET /api/ai/image` の `steps` など)、AI-Router がその範囲だけを送る形がすでにある。音楽の能力 (`GET /api/ai/music`) も同じ形で、`min_seconds` は省ける欄として足した前例 (`caedb90`)。
3. 能力の欄は、行の選び方 (`SongNeed::met_by`) と、種類ごとの能力の和 (`MusicCapabilities::joined`、`GET /v1/engines`) にも効く。欄を足すときは両方を直す。
4. **カバーの `plan` の既定は約束に無い。** 約束は「`plan` が `null` ならエンジンの既定」とだけ書き、カバーで何が既定かを言わない。`only_score` のカバー (採譜だけ) も同じ要求なので、YuE2-V100 の変更で「`plan` を省いた採譜」は旋律だけになった (和音が要る呼び手は `full` を送る必要がある)。
5. **`melody` と `score` の組の意味が約束に無い。** 約束は「`score` を渡すと、エンジンは楽譜を自分で書かずにこれに従う」で、`melody` のときにコード記号を使わないことは書いていない。「楽譜を直さない」と読める。
6. **楽譜の形は `abc-yue2` だけだが、MIDI・JSON を受けないとは書いていない。** `score` の欄は文字列で、AI-Router は長さだけを見る。
7. AI-Router の採譜は、カバー (`kind: "cover"`) の `only_score: true` で、ABC を返す。`/api/ai/transcribe` は使わない。音楽のジョブの出力は `music` と `score` (`text/vnd.abc` か `text/plain`) だけを読み、MIDI・JSON の出力を受ける形は無い。
8. YuE2-Turbo (`yue2-turbo`) の API には品質の欄が無い。ACE-Step 1.5 の層 (`ace-step`) にはステップ数などがあるが、層が言うかどうかは層の側の判断。
