# 新しいバックエンドの管理画面・型・セットアップ (段 P0b)

方針は [new-backends-2026-11-15.md](../plan/done/new-backends-2026-11-15.md) の §4 の P0b と §7 (最小の UI)、前の段は [new-backends-p0a-2026-11-15.md](new-backends-p0a-2026-11-15.md)。2026-11-15。進捗表の ✅ はここでは付けない (親が付ける)。細かい見た目は利用者があとで指示するので、作り込んでいない。

## 変えたもの

- **`apps/ai-types/src/aiSettings.generated.ts`**: 手で直さず、**Rust の型から出し直した**。この repo には生成の試験が無い (`the_frontend_types_are_generated_from_the_settings` は 11-02 の分離で消えた) ので、分離前の試験の本体 (ts-rs の `decl` を `AiEndpoint`・`AiAssignments`・`ModelBundle`・`Family`・`RowField`・`Purpose`・`ServiceTraits` ほかの順に並べ、`AI_ENDPOINT_SERVICES`・`AI_SERVICE_TRAITS` を足す) を**使い捨ての試験**として写し、`AI_ROUTER_WRITE_GENERATED=1` で書いたあと試験ごと消した (コミットに入っていない)。差は意図した分だけ: `Family` の 3 つ・`RowField::router_mode`・`AiEndpoint.router_mode`・`AI_ENDPOINT_SERVICES` の 3 つ・`AI_SERVICE_TRAITS` の 3 行 (欄は P0a の表のとおり) と `openai` の `router_mode`・コメントの更新 (`max_duration`・`can_unload`・`images`)。
  - 指示にあった `Invalid` の `needs_private_address` は、この生成物に `Invalid` が**入っていない**ので、型の側には何もない。管理画面は検査の理由を英語の `detail` で受けるので、下の「理由の表示」で扱った。
- **管理画面**
  - `api/types.ts`・`locales.test.ts`: 方針の `SERVICE_KINDS` に `video-gen`・`mesh-gen` (Rust の `ServiceKind` と突き合わせる契約の試験が見ている)。訳 `admin.policy.services.kinds.*` (ja/en)。
  - サービスの一覧 (`SERVICE_KINDS` of `kinds.ts`) は `AI_SERVICE_TRAITS` そのものなので、再生成で 3 サービスが出る。アイコン (`serviceIcons.ts`、`Family` の全部を要求する表): `tts-wrapper`=Volume2・`triposr`=Box・`hyperflow`=Clapperboard。訳 `rowEditor.services.{tts-wrapper,triposr,hyperflow}` (ja/en)。
  - 行の編集: `router_mode` は `OperationFields` に (「はい」「いいえ」の選び。「はい」は `true`、「いいえ」は欄を消す = 未設定。`openai` の行だけ)。`license_note` は既存の `LimitFields` が表の欄で出す。`max_duration` は `hyperflow` の行だけ既定 6 秒の placeholder と専用の説明 (音楽は 120 秒のまま)。
  - 鍵: どの行にも鍵の欄 (`type=password`・保存済みは `api_key: ""` で「設定済み (空欄のままなら変更しない)」・空にすると欄を落とす) が既にあった。3 系統には X-API-Key の説明 (`apiKey.hintXApiKey`) と、URL の欄の「ループバックか私的なアドレスだけ」(`url.hintPrivate`) を足した。系統は `Family` で見分ける (サービス名では見ない)。
  - 理由の表示: `components/errorText.ts` に `reasonsOf` (`REASON_CODES` = `needs_private_address`)。表の保存が断られると、ルーターの英語の `detail` (`{"field":"ai_endpoints.2.url","code":"needs_private_address"}`) から、知っている理由の文 (`admin.reasons.needs_private_address`、ja/en、どの欄か入り) を `ErrorNote` に出し、`detail` はその下に残す。
- **セットアップの方針**: `setup/lib/ai-services.sh` の `ai_router_app_policy`・`router/src/setup_files.rs` の試験の一覧・`router/src/testing.rs` の `WIDE_FILES` に `video-gen`・`mesh-gen`。`docs/ai-router.md` の方針の表の 1 行。**3 サービスの `runtime`・`unit`・`install`・`port` も既定の行も足していない。**
- **P0a の試験を直した**: `WIDE_FILES` が新しい 2 種類を持つようになったので、P0a の `new_backends_tests.rs` が「新しい種類を持たない古いトークン」に使っていた `WIDE_FILES` は古いトークンでなくなった。その 2 か所を `without_the_new_kinds()` (`WIDE_FILES` からその 2 つを除いた方針。持っていないと落ちる) にし、`wide()` は `WIDE_FILES` そのものにした (形は変えていない。ほかの段が `wide()` を使ってよい)。

## 検証

- 管理画面: `typecheck`・`lint`・`vitest` (12 ファイル 61 件、足したのは `BackendRowCard` の 2 件・`errorText.test.ts` の 2 件・訳の欠けの番人の追加項目)・`build`・`ai-types` の `typecheck` が通る。訳の番人 (`locales.test.ts`: ja と en の鍵がそろう・空の文がない・コードが名指す鍵がある・値から作る鍵がある) を通した。`check-doc-links.py`・`check-code-doc-refs.py`・`python3 -I -m unittest discover -s scripts/tests` (23 件) も通る。
- `cargo test --workspace --locked --no-fail-fast`: 839 件すべて通った (P0a と同数)。L1 (8451a77) の上に載せ替えたあとは 847 件が通る。ただし、共有の target で一度だけ doctest が失敗した (出し直すと通る。古い rlib の疑い)。L1 が `can_unload` のコメントを変えたので `aiSettings.generated.ts` を出し直した (別コミット)。途中、上の `WIDE_FILES` の件で P0a の試験 2 件が落ち、直した。

## 見られなかったこと

- 実画面 (ブラウザ) での表示。`renderToStaticMarkup` の試験と build まで。見た目は利用者があとで見る。
- `scripts/check-shell.sh`: この機械に `shellcheck` が無く走らなかった (シェルは 1 行の文字列の変更だけ。`bash -n` は通る)。

## 次の段への注意

- `rowEditor.limits.maxDurationVideo` の「空なら 6 秒」は `DEFAULT_MAX_VIDEO_SECONDS` の写し (`LimitFields.tsx` の `VIDEO_MAX_DURATION`)。既定を変えるなら両方を。
- 生成の試験が無いので、`ServiceTraits`・`AiEndpoint` を変えるたびに `aiSettings.generated.ts` は手で出し直しになる (使い捨ての試験を作ればよい)。恒久の試験にするかは親の判断 (コミットしていない)。
