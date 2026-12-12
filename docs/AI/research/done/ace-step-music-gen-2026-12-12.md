# ACE-Step 1.5 を music-gen の行としてつなぐときに何が起きるか (2026-12-12)

> 2026-12-12: ここから出た AI-Router の修正は全部入った (ace-step-music-gen-2026-12-12.md の prs)。7・8 節のエンジンの層と実機のことは、[ace-step-music-gen-remaining-2026-12-12.md](../../plan/open/ace-step-music-gen-remaining-2026-12-12.md) で確かめる。

元: sskrc/ai-router#26 (「ACE-Step 用のバックエンド (music-gen) を追加する」)。
直し方は [ace-step-music-gen-2026-12-12.md](../../plan/done/ace-step-music-gen-2026-12-12.md) (plan)。

ACE-Step 1.5 の前に立つ薄い API (運用者の機械の `ACE-Step-local/webui/ai_api.py`。このリポジトリには無い) は、
`music-gen` の約束 (`/api/ai/{status,music,load,unload,generate,jobs/*}`) で話し、`GET /api/ai/music` に次を答える。

```json
{ "length": "duration", "max_seconds": 240, "score": null, "plans": [], "instrumental": true, "audio_input": false }
```

## 1. 行は今のままで置ける (issue の前提は成り立たない)

- issue は「`music-gen` の行を ACE-Step に向けると YuE2 と同時に 2 つの行を持てない」と書くが、行の表は同じサービスの行をいくつでも持てる。
  `normalize_ai_endpoints` (`core/src/config.rs`) に重複を除く処理は無い。行の id は `derive_row_id(service, url, model)` で、URL が違えば別の id になる。
  管理画面の保存 (`router/src/admin.rs`) にも、サービスを 1 行に限る検査は無い。
- 何を話すかは family で決まり、サービス名では決まらない (`ai-services.json` の `$comment`、`ServiceKind::of_service`・`MusicEngine::for_row` は family を読む)。
  そのため、ACE-Step の API は今の `music-gen` の行として、そのまま話せる。

## 2. 別のサービス名 (`ace-step`) にすると RAG-System のチャットから見えなくなる

- RAG-System のチャットの曲のツール (`media.rs` の `MUSIC`・`TRANSCRIBE`) は、`Needs::Router { engine: Some("music-gen") }` で出すかどうかを決める。
  これは `Capabilities::engine_answers("music-gen")` (`router/client/src/capabilities.rs`) で、**サービス名**が `music-gen` の行を探す。
- したがって `{"name": "ace-step", "family": "music-gen"}` を足して ACE-Step だけを `ace-step` の行に置くと、RAG-System のチャットは曲のツールを出さない。
  RAG-System が取っている `ai-contract` も `ace-step` を知らない (`ServiceKind::of_service` が `None` を返す)。
- 新しい `Family` を足す道は、さらに悪い。`Family` は `/v1/engines` の `music.engines[].family` に乗る wire の enum である。
  古いクライアントは知らない変種を読めない。

## 3. 行の選び方は曲の長さの上限しか見ない

- 呼び手が行を名指さないとき、`pick_among` (`router/src/calls.rs`) は `Need` で「できる行」に絞ってから選ぶ。
- 曲の `Need` は `Need::Song { seconds }` だけである (`job_api.rs` の `need_of`)。`duration` があるときに作られ、見るのは `seconds <= min(max_seconds, 行の上限)` だけ (`engine_info.rs` の `Register::takes`)。
- そのため、YuE2 (楽譜あり。`capped` か `lyrics`) と ACE-Step (楽譜なし。`duration`) の `music-gen` の行が並ぶと、次のことが起きうる。
  どれも、もう一方の行ならできる依頼である。
  - `plan`・`score`・`only_score` つきの依頼が ACE-Step に当たり、`plan_not_supported`・`score_not_supported`・`only_score_not_supported` で断られる。
  - `duration` の無い依頼が ACE-Step (`length: "duration"`) に当たり、`duration_required` で断られる。
  - `duration` つきの依頼が `length: "lyrics"` の行に当たり、`duration_not_accepted` で断られる。
  - `lyrics: null` の依頼が `instrumental: false` の行に当たり、`lyrics_required` で断られる。
  - `engine: "music-gen"` のカバーは、行の選び方に何も渡さない (`need_of` が `Kind::Cover` に `None`)。そのため `audio_input: false` の ACE-Step に当たり、`audio_input_not_supported` で断られる。
- 行が 1 つ (ACE-Step だけ) のときは、上の断りは正しい答えである。楽譜の道は `music_ask` が 400 で止めるので、エンジンには届かない。

## 4. `/v1/engines` は family ごとに 1 つのエンジンの能力だけを言う

- `engine_info.rs` は `music-gen` の行がいくつあっても、「最も長く作れる行」の `capabilities` を 1 つだけ出す。
- YuE2 と ACE-Step が並ぶと、どちらか一方の能力しか呼び手に見えない。上限が同じなら、先に読んだ方になる。
  - ACE-Step の能力だけが見えると、`score: null`・`length: "duration"` になる。RAG-System の `check_duration` は `duration` を必ず要るとし、楽譜の道具 (`transcribes`) を隠す。
  - YuE2 の能力だけが見えると、楽譜を出す。ただし `length` も YuE2 のものになる。

## 5. 曲の長さの下限は 5 秒で決め打ち

- 約束 (`docs/backends/music-gen.md`) は `duration` を 5〜`max_seconds` とし、`GET /api/ai/music` には下限を言う欄が無い。
- `music_ask` は `seconds < 5` だけを `invalid_duration` にする。ACE-Step は `audio_duration` の範囲から 10 秒未満を `400 invalid_request` で断る。
  そのため、5〜9 秒の依頼はエンジンまで届き、エンジンの 400 になる。
- RAG-System の `check_duration` も下限を `MUSIC_MIN_SECONDS` (5) で決め打ちしている。

## 6. `score: null` の呼び手

- AI-Router のジョブの API: `music_ask` は、楽譜を扱わないエンジンへの `plan`・`score`・`only_score` を、エンジンに送る前に 400 で断る。
  YuE2 の歌の旋律を楽器へ移す処理 (`music_score::instrumental`) は、呼び手が `score` を渡したときだけ動く。楽譜を扱わないエンジンでは、その前に `score_not_supported` で止まる。
  `job_runner` の `songs_of` は、`score` の出力が無ければ音だけを返す。
- 管理画面: 曲の能力を出す画面は無い (`MusicCapabilities` は ai-types に書き出されない)。行の欄は family で決まる (`MaxDuration`・`LicenseNote`)。
- チャットのツールは RAG-System にある。`MusicEngine` の `capabilities.score` が `None` のときは楽譜の道具を出さない試験がある (`media.rs` の `unscored`)。

## 7. GPU の扱い

- `music-gen` の family は「下ろせる」(`can_unload`) ので、ほかのモデルと同じ規則で扱われる。
  使うときに順番を取り、同じグループの別のモデルの要求とアイドルで `POST /api/ai/unload` を送り、大きさは `status` の `vram_bytes` で読む。
- ACE-Step の層は、`unload` で ACE-Step のサーバーをプロセスグループごと止める。層は生きているので、`status` は答えられる。
  ただし、約束の「背後が落ちているときは status を 500」に従って、下ろしたあとに 500 を返すと、行は Down と見られる。
  Down の行は、ほかに行があればそちらへ回され、無ければ `model_down` になる。
  層の実装はここからは見えないので、確かめられない。
- 層は、止まった状態からの `generate` で ACE-Step を起こす。起こして読み込むのに 120 秒 (`generate` の待ち) を超えると、AI-Router はジョブを失敗とみなす。

## 8. ここで確かめられないこと

- 実機 (ACE-Step 1.5 と V100) での通しは、ここではできない。この機械に `ACE-Step-local` は無く、NVML も使えない (driver/library version mismatch)。
