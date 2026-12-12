# ACE-Step を専用の種類 `ace-step` にした (2026-12-12)

方針は ace-step-service-2026-12-12.md (plan)。sskrc/ai-router#26・sskrc/RAG-System-2#40。
同じ日の ace-step-music-gen-2026-12-12.md (prs) では「`music-gen` の行として置き、名前は足さない」としたが、利用者の指示で専用の種類にした。
そこで入れた `min_seconds`・行を能力で選ぶ・能力の和は、そのまま使う。

## 変えたこと

- `deploy/ai-services.json`: `{"name": "ace-step", "family": "music-gen"}` を `music-gen` のすぐ後に足した。
  - 話す約束は同じなので、family は増やしていない。`Family` (wire) は変わらない。
  - family で決まる扱いはそのまま `music-gen` と同じ: 行の欄 (`max_duration`・`license_note`)・下ろせる・`MusicEngine::Protocol`・`ServiceKind::Music`。
- `router/src/job_api.rs`・`calls.rs`: `POST /v1/jobs` の `engine` を、family でなく**種類の名前**として読む (`ai_services::get`)。
  - `Wanted::service` で、行をその種類に絞る。`engine: "music-gen"` は `music-gen` の行だけ、`engine: "ace-step"` は ACE-Step の行だけ。
  - family の名前は、その family の最初の種類の名前なので、`yue2-turbo`・`triposr`・`trellis2` の意味は変わらない。
  - 知らない名前は今までどおり `invalid_engine`。
- `router/client/src/jobs.rs`: `JobRequest::service` を足した。`engine` として、`JobRequest::engine` (family) より先に送る。
- `router/src/engine_info.rs`・`router/client/src/engines.rs`: `/v1/engines` の `music.engines` を**種類ごとに 1 つ**にした。
  - `MusicEngine::service` を足した (serde の既定は空)。
  - 並びは表の順 (`music-gen`・`ace-step`・`yue2-turbo`)。そのため古いクライアントの `of(Family::MusicGen)` は `music-gen` の種類を読む。
  - `MusicEngines::of_service` を足した。
- `router/src/benchmark.rs`・管理画面の `grades.ts`: 重い種類に `ace-step` を入れた。
- 管理画面
  - `catalog.ts`: 種類 `ace-step`、音楽の下、アイコン `Music4`。
  - 言葉 (ja「音楽生成 (ACE-Step)」・en)。
  - `apps/ai-types/src/aiSettings.generated.ts` (手で保つ写し): `AI_ENDPOINT_SERVICES` と `AI_SERVICE_TRAITS` に `ace-step`。
- 文書
  - `docs/backends/ace-step.md` を足した。`music-gen.md` の ACE-Step の節を移し、別の種類にした理由・確かめ方を足した。`admin_docs.rs` にも入れた。
  - `music-gen.md`・`backends/README.md`・`ai-service-protocols.md`・`ai-router.md`・`api/reference.md` (`engine` は種類の名前・`music.engines` は種類ごと)。
- 試験
  - `songs_go_to_the_music_row_that_makes_them` を `ace-step` の行にした。`/v1/engines` が種類ごとに出ること・`of`/`of_service`・名指した種類にだけ回ること・名指した種類ができないものは他へ回さず断ることを見る。
  - クライアントの `engine` の書き方。

## 呼び手 (RAG-System) への影響

- `engine: "music-gen"` は `ace-step` の行を含まなくなった。今の RAG-System のチャット (`generate_music`・`engine: Some(Family::MusicGen)`・`engine_answers("music-gen")`) は、YuE2 の行だけで作る。
  - ACE-Step で作るには、新しいクライアントで `JobRequest::service = Some("ace-step")`・`engine_answers("ace-step")`・`MusicEngines::of_service("ace-step")` を使う (sskrc/RAG-System-2#40 を書き直した)。
- `MusicEngine` を欄を全部書いて作るところには `service` を足す (RAG-System の `media.rs` の試験)。`JobRequest` を欄を全部書いて作るところには `service` を足す。

## 確かめたこと

- `cargo test --workspace`: すべて通った。`cargo clippy --workspace --all-targets`: 警告なし。
- 管理画面: `tsc --noEmit` と `vitest run` (193 件) が通った。eslint (触った所) も通った。
- `python3 -m unittest discover -s scripts/tests`: 34 件通った。
- `scripts/check-doc-links.py`: 切れたリンクは 0。
- 通らなかったもの・流せなかったもの:
  - `scripts/check-shell.sh` は、この機械に `shellcheck` が無いので流せなかった。シェルの台本は変えていない。
  - `apps/ai-worker` の試験は `fastapi` が無くて 7 件が読み込めなかった。変える前の木でも同じ。

## 動いているものに入れた

- 管理画面: 2026-12-12 17:36 (JST)、`60-builds.sh` の `build_admin_ui` の dev の道と同じ手順で入れた。
  - ビルド用の利用者 `ai-dev-build` の写し (`web-src`) で `pnpm install --frozen-lockfile` と `pnpm build` をし、`ai-router-admin/current` を新しい `site.*` に向けた。
  - 写しからは、git の外の `apps/ai-router-admin-beta` を除いた。
  - 出した束に `ace-step` が入っていることを見た。
- Rust: 2026-12-12 17:37 (JST)、コミット 28b2d5f の `ai_router`・`ai_router_image` を `ai-dev-build` で作り直し、`systemctl restart ai-router` をした。
  - `active`。`/healthz` は `{"status":"ok","version":"0.12.0"}`、`/ui/` は 200。journal に error・panic は無い。
- 版の数字は 0.12.0 のまま。Release (v0.13.0) は、まだ切っていない。
- sskrc/RAG-System-2#40 を、種類 `ace-step` を前提に書き直した。
