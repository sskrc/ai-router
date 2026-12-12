# ace-step: ACE-Step 1.5 の音楽の生成 (music-gen の約束)

[ACE-Step 1.5](https://github.com/ace-step/ACE-Step-1.5) (MIT) を、AI-Router の `ace-step` の行につなぐための仕様です。
種類 (kind) は `music`、用途は「音」、family は `music-gen` です。話す約束は [music-gen.md](music-gen.md) と同じなので、この文書は**その差分**だけを書きます (エンドポイント・ジョブの形・エラー・上限・タイムアウトは music-gen.md のとおり)。

ACE-Step 自身の REST (`/release_task`・`/query_result`・`/v1/audio`) では話しません。その前に立つ薄い層 (運用者の機械の `ACE-Step-local/webui/ai_api.py`。別プロセス・`:18500`・Bearer 認証。`sskrc/YuE2-V100` の `webui/ai_api.py` と同じ作り) が、`music-gen` の約束で話します。別の機械に自分で用意します。

## music-gen と別の種類にしている理由

- 呼び手が ACE-Step を名指せるようにするためです (ace-step-service-2026-12-12.md)。`POST /v1/jobs` の `engine: "ace-step"` は `ace-step` の行だけに、`engine: "music-gen"` は `music-gen` の行だけに作らせます。
- `GET /v1/engines` の `music.engines` は種類ごとに 1 つで、ACE-Step の項目は `"service": "ace-step"`、`"family": "music-gen"` です。
- `engine` も行も名指さない曲の依頼は、`music-gen`・`ace-step`・`yue2-turbo` の行のうち、その依頼ができる行へ回ります。
- AI-Router の中の扱い (状態の読み方・下ろす・GPU の順番・ジョブの流れ) は `music-gen` の行と同じです。

## GET /api/ai/music と music-gen との違い

層の `GET /api/ai/music` は次を答えます。`min_seconds: 10` は ACE-Step の `audio_duration` の下限で、**層はこれを答えてください** (答えないと AI-Router は 5〜9 秒の依頼もエンジンへ送り、エンジンの `400 invalid_request` で、呼び手のジョブは `engine_failed` で終わります)。

```json
{ "length": "duration", "max_seconds": 240, "min_seconds": 10, "score": null, "plans": [], "instrumental": true, "audio_input": false }
```

YuE2 のエンジン ([music-gen.md](music-gen.md)) との違いと、AI-Router の扱い:

1. **楽譜が無い** (`score: null`・`plans: []`)。出力は `music` だけです。`plan`・`score`・`only_score` の依頼は、AI-Router が `plan_not_supported`・`score_not_supported`・`only_score_not_supported` で断ります (エンジンには届きません)。歌の旋律を楽器へ移す処理は、楽譜を渡されたときだけなので動きません。`engine` を名指さない依頼で `music-gen` (YuE2) の行が並んでいれば、楽譜の依頼はそちらへ回ります。
2. **秒で作る** (`length: "duration"`)。`duration` は必須で、`min_seconds`〜`min(max_seconds, 行の max_duration)`。行の `max_duration` の既定は 120 なので、240 秒まで作らせるなら行で 240 にします。`duration` の無い依頼は `duration_required` (`engine` を名指さず、YuE2 の行があればそちらへ)。
3. **歌なしも作る** (`instrumental: true`)。`lyrics: null` を送り、層は `[Instrumental]` として ACE-Step に渡します。
4. **カバーは無い** (`audio_input: false`)。`engine: "ace-step"` のカバーは `audio_input_not_supported` です。
5. **進み具合は出ない** (`progress: null`、`done` で 1.0)。AI-Router は進みの数を作らず、呼び手には `state` と `stage` だけが流れます。
6. **取り消しと下ろす**: ACE-Step には取り消しも下ろす口も無いので、層は `DELETE` (走っているジョブ) と `POST /api/ai/unload` で ACE-Step のサーバーをプロセスグループごと止めます。次の `generate` で起こし直すので、そのジョブは最初の読み込みの分だけ遅くなります。

## 層に求めること

AI-Router の巡回と GPU の順番は、次を前提にします。

- 下ろして ACE-Step が止まっている間も、`GET /api/ai/status` は `200` で `{"loaded": false, "busy": false, "vram_bytes": null}` を返す。約束の「背後が落ちていれば 500」は、止めたのではなく落ちたときだけです。止めたあとに 500 を返すと、行は落ちていると見られ、依頼が回らなくなります。
- `vram_bytes` は、載っているとき ACE-Step のサーバーの PID と子孫を NVML で読んだ量。AI-Router はこれで GPU の予算を数え、同じグループの別のモデルの要求とアイドルで `unload` を送ります。
- 止まっている状態からの `POST /api/ai/generate` も 120 秒以内に `202` を返す。ACE-Step を起こして読み込むのは、`queued`・`running` のジョブの中で行います (起こすのを待ってから 202 を返すと、AI-Router はジョブを失敗とみなします)。

## 管理画面で足す

[README.md](README.md#管理画面で行を足す) の手順で、種類「音楽生成 (ACE-Step)」の行を足します。保存すると 15 秒以内の巡回で `up` になります。

| 欄 | 値 |
| --- | --- |
| 種類 (`service`) | `ace-step` (管理画面では「音楽生成 (ACE-Step)」) |
| URL | `http://<ACE-Step の機械>:18500` |
| API キー | 層の Bearer の鍵 |
| GPU グループ | ACE-Step の機械の名前 (YuE2 と同じ GPU なら同じグループ) |
| 最長の曲の秒 (`max_duration`) | 5〜600、既定 120。層の `max_seconds` (240) まで作らせるなら 240 |
| ライセンスの注記 | `ACE-Step 1.5 (MIT)` |

## 確かめ方

```sh
BASE=http://<ACE-Step の機械>:18500
curl -s -H "Authorization: Bearer $KEY" $BASE/api/ai/status   # 止まっていても 200・loaded: false
curl -s -H "Authorization: Bearer $KEY" $BASE/api/ai/music    # 上の答え (min_seconds: 10)
```

そのあと、AI-Router に `POST /v1/jobs` で `{"kind": "music", "engine": "ace-step", "params": {"tags": "lofi, piano", "duration": 30}}` を送り、`music-1.wav` が 1 つ返ることを見ます ([../ai-router.md](../ai-router.md#ジョブ))。

## 出どころ

- 約束と AI-Router の実装は [music-gen.md](music-gen.md#出どころ) のとおり。種類は `deploy/ai-services.json` の `ace-step`。
- 記録: ace-step-music-gen-2026-12-12.md・ace-step-service-2026-12-12.md (prs)、sskrc/ai-router#26。
