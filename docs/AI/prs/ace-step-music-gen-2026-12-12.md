# ACE-Step 1.5 を music-gen の行としてつなぐ (2026-12-12)

sskrc/ai-router#26。調査は ace-step-music-gen-2026-12-12.md (research)、方針は同名の plan。

## 決めたこと (issue と違う点)

- **サービス名・family は足さない。ACE-Step は `music-gen` の行。** issue は「`music-gen` の行は YuE2 と同時に 2 つ持てない」として `ace-step` という別の名前を推していた。しかし行の表は同じサービスの行をいくつでも持てる。
  また、RAG-System のチャットは `engine_answers("music-gen")` (サービス名) で曲のツールを出す。そのため別の名前にすると、ACE-Step だけの構成でチャットから曲が作れなくなる。
- **文書は `docs/backends/ace-step.md` でなく、`music-gen.md` の節「ACE-Step 1.5 をつなぐ」にした。** 管理画面の文書は `docs/backends/<サービス名>.md` を 1 つのサービスとして扱い、試験もそれを守っている。`sskrc/YuE2-V100` も `music-gen.md` の中で書いている。
- **`duration` の下限は、約束に `min_seconds` を足して扱う** (省くと 5)。切り上げはしない。

## 変えたこと

- `contract/src/music.rs`
  - `MusicCapabilities` に `min_seconds` を足した (serde の既定は 5)。`checked()` は 5〜`max_seconds` の外を捨てる。
  - `takes_seconds(seconds, row_limit)` を足した。
  - `joined()` を足した。同じ family の行の能力の和で、最長は最大・最短は最小・真偽はどれかが真・`plans` は和・`length` が違えば `capped`。
  - 定数 `MUSIC_MIN_SECONDS` を足した。
- `router/src/job_api.rs`
  - `music_ask` の `invalid_duration` は、エンジンの `min_seconds` を見る。
  - `need_of` は、曲とカバーで `Need::Song(SongNeed)` を作る。`SongNeed` は `duration`・歌詞なし・`plan`・楽譜または `only_score`・`candidates` > 1・カバーを持つ。
- `router/src/engine_info.rs`
  - `SongNeed::met_by` を足した。行を名指さない依頼は、その依頼ができる行へ回る。できる行が無ければ今までどおり全部の行から選び、行のエンジンの 400 の code で断る。
  - `/v1/engines` の `music` は、同じ family の行の能力を `joined` で合わせる。前は「一番長く作れる行」の能力だった。
- `router/src/benchmark/measure.rs`: 曲のベンチマークの秒 (10) を、エンジンの `min_seconds` より短くしない (ACE-Step は 10 なので今も通るが、行の `max_duration` が 10 未満のときのため)。モデルの確かめ (`model_checks`) は曲を作らない。
- `core/src/ai_service_client/heavy.rs`: 送る前の範囲の検査を `MUSIC_MIN_SECONDS` で書いた。
- `core/src/ai_service_client/mock.rs`
  - `ace_step_music()` を足した。issue の答えに `min_seconds: 10` を加えたもの。
  - `Behavior::no_progress` を足した。走っている間は `progress: null`。
  - 曲のジョブは `min_seconds`〜`max_seconds` の外の `duration` を `400 invalid_request` で断る。
- 試験
  - `an_engine_of_seconds_and_no_scores_makes_a_sound_alone`: ACE-Step の行 1 つで、楽譜の欄・カバー・下限の 400 がエンジンに届かないこと、`lyrics: null` で音 1 つだけになること、進みの数を作らないこと。
  - `songs_go_to_the_music_row_that_makes_them`: YuE2 と ACE-Step の行が並ぶとき、依頼がそれぞれできる行へ回ること、`/v1/engines` が和を言うこと。
  - `contract` の `min_seconds` と `joined` の試験。
- 文書
  - `docs/backends/music-gen.md`: `min_seconds`、行が並ぶとき、ACE-Step の節 (違い 1〜6、層に求めること、行の例)。
  - `docs/ai-service-protocols.md`・`docs/ai-router.md`・`docs/api/reference.md`: `min_seconds` と、能力の和。

## 確かめたこと

- `cargo test --workspace`: すべて通った。
- `cargo clippy --workspace --all-targets`: 警告なし。
- `scripts/check-doc-links.py`: 切れたリンクは 0。
- 実機 (ACE-Step 1.5 と V100) での通しは、ここではできない (この機械に `ACE-Step-local` が無い)。ace-step-music-gen-remaining-2026-12-12.md に分けた。

## 動いているものに入れた

- 2026-12-12 17:05 (JST)、コミット caedb90 を `ai-router-dev` に入れた。ビルドしたのは `ai_router`・`ai_router_image` (release、利用者 `ai-dev-build`) で、ツールチェーンの stamp は一致していた。
- `systemctl restart ai-router` をした。`active` で、`/healthz` (port 8700) は `{"status":"ok","version":"0.11.1"}`。再起動のあとの `journalctl -u ai-router` に error・panic は無い。
- 2026-12-12 17:08 (JST)、ベンチマークの直し (コミット b5cff48) を同じ手順で入れ直した。`active`、`/healthz` は ok、journal に error・panic は無い。
- dev の表に ACE-Step の行は足していない (ACE-Step の機械が無い)。

## RAG-System への影響

- `Family` は増やしていないので、wire の読みは壊れない。`min_seconds` は serde の既定つきで、古いクライアントは知らない欄として読み飛ばす。
- RAG-System のチャットの `check_duration` は、下限を `MUSIC_MIN_SECONDS` (5) で決め打ちしている。新しい crate を取ったら、`capabilities.min_seconds` を読むとよい (RAG-System の側の仕事)。
  読まなくても、AI-Router が `invalid_duration` で断る。
