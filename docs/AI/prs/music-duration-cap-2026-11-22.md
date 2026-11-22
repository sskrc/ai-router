# 曲の長さの決まり方に `capped` を足した (2026-11-22)

RAG-System のチャットの `generate_music` が `duration` を付けると、dev の YuE2-V100 (`length: lyrics`) では
`400 duration_not_accepted` で必ず断られていた。利用者が選んだ直し方は「エンジンの上限秒」: 作った後に切るのでなく、
ノードが `max_duration` に達したところで止める。方針と段の表は RAG-System の `music-duration-cap-2026-11-22.md` (plan と research)。
エンジンの側は `sskrc/YuE2-V100` の `dcfac3e4`。

## 変えたもの

- `ai-contract` (`contract/src/music.rs`): `MusicLength::Capped` (`"capped"`) = 歌詞と楽譜で長さが決まり、要求の `duration` (秒) を受けたらそこで止める。
  `duration` は任意 (無ければエンジンの最長)。歌詞が短ければ早く終わる。`MusicLength::takes_seconds()` (`duration`・`capped`)。
  `lyrics` は残す (YuE2-Turbo は API に長さの欄が無い)。`lyrics` の意味を変えると Turbo の答えが嘘になるので、値を足した。
- `music_ask` (`router/src/job_api.rs`): `capped` の `duration` は `duration` と同じ範囲 (5〜`min(max_seconds, 行の上限)`、外れは `invalid_duration`)、無くてもよい。
- 計測 (`router/src/benchmark/measure.rs`): `capped` のエンジンにも 10 秒を頼む (`takes_seconds`)。
- 模擬のエンジン (`core/src/ai_service_client/mock.rs`): `capped` は `duration` の有無を問わない。
- 試験: `a_capped_engine_takes_the_longest_seconds_or_none` (範囲の外は 400 でエンジンへ行かない・30 秒はそのまま渡る・無しは `null`)。
- 文書: `docs/ai-service-protocols.md`・`docs/backends/music-gen.md` (約束・例の模擬・断りの表・管理画面の欄)・`docs/ai-router.md` (ジョブの表)。

## 確かめたこと

- `cargo test -j2 --locked -p ai-router -p ai-router-core -p ai-contract -p ai-router-client`: 全部通る (ai-router 488 件)。

## 順番 (破壊的)

- 古い `ai-router-client` (v0.7.0 まで) は `GET /v1/engines` の `"capped"` を読めない。取り込む側 (RAG-System) を先に新しい版へ替え、
  その後に AI-Router と YuE2-V100 を入れ替える。
