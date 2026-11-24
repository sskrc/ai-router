# 管理画面の作り直し・ベンチマーク・複数モデル・Strata・API 文書の方針

> **2026-11-24: 閉じた。** 残っていた D と M は、確かめられた分を書き、残りは**行わない** (実機の確認を待つ予定は無い。利用者の判断で、今の状態を正とする)。段 M の「未着手」は事実と食い違っていた (4 本の PR は 2026-11-16 にマージ済み)。調べた事実は open-docs-review-2026-11-24.md、閉じた記録は open-docs-close-out-2026-11-24.md。

2026-11-16。調査は次の 3 つ (事実)。

- [admin-ui-audit-2026-11-15.md](../../research/done/admin-ui-audit-2026-11-15.md)
- [benchmark-criteria-2026-11-15.md](../../research/done/benchmark-criteria-2026-11-15.md)
- [multi-model-rows-and-strata-2026-11-15.md](../../research/done/multi-model-rows-and-strata-2026-11-15.md)

自作バックエンド 4 つ (tts-wrapper・HyperFlow・QwenImage2.1・YuE2) を AI-Router の約束に合わせる PR は別の記録 (`*-contract-gap-2026-11-15.md`) に書く。

## 判断 (ここで決めたこと。覆るのは判断なので、この文書で直す)

| # | 判断 | 理由 |
| --- | --- | --- |
| J1 | **「1 行 = 1 モデル」の内部表現は変えない。** 画面で「サーバー」(種類+URL+鍵が同じ行の集まり) を主語にし、サーバーからモデル一覧を取って、チェックを入れたモデルの数だけ行を作る・外したら行を消す | 行の id・枠・束・方針・`/v1/models` が全部行 id 前提 (調査 §1・§7)。内部を変えると呼び手 (ai-chat・RAG-System) の契約が壊れる。利用者からは「1 つのバックエンドで複数モデル」になる |
| J2 | モデル一覧の取得は管理 API に 1 本足す (`POST /admin/models/discover`)。OpenAI 互換 `GET /models`・Anthropic `GET /v1/models` (ページ送り)・Ollama `GET /api/tags` | 今は id を読む関数が無い (調査 §2) |
| J3 | **Strata 専用の type は作らない。** `openai` 行を拡張する: ①アンロード (`router_mode`・済) を画面から使えるようにし、判定 (`/props` の `role:"router"`) を discover が返す ②思考の深さを送る欄を足す (llama.cpp が実際に読む `reasoning_budget`・`chat_template_kwargs`・`reasoning_effort`) ③router mode ではモデルごとに `/props?model=` を読む | 調査 §6: コードの事実から専用 type の必要は出ない。Anthropic 互換にしても llama.cpp は `adaptive`/`disabled` を無視し、今のコードのままでは効きは変わらない。**実機 (Strata) で効くかは未確認**なので、実機の確認は ✅ の条件にしない (「見られなかったこと」に書く) |
| J4 | ベンチマークは**行 (= モデル) ごと**に測る。旧の考え方を踏襲 (1 回捨てる・モデルを先に読み込み時計の外・測定後に降ろす・課金される公開 API は既定でオフ)。旧にあった 4 段の目安 (A〜D) を種類ごとに持つ。旧が対象外の種類 (tts-wrapper・video-gen・mesh-gen・image-gen・music-gen) も測る | 調査 §1〜4。旧に合否のしきい値は無く、段は画面だけの目安だった |
| J5 | ベンチマークは **GPU の順番待ち (アービター) を通す**。外向けの入口と同じ規則 (スロット・`use_model`) で、優先度は最も低い (`batch` 相当)。同時に走るのは 1 本 | 旧は通さず、実ジョブとぶつかった。直に呼ぶと通らない (調査 4.4) |
| J6 | 結果は `router.db` に行ごとの最新を保存 (署名 = 種類・URL・model が同じなら再測定しない。手動の再測定は常に可) | 旧は 7 日の有効期限。AI-Router は起動時に自動では測らない (GPU を取るため。手動と、行を足したときの「測る?」の提案だけ) |
| J7 | 管理画面は**全面的に作り直す**。ダッシュボードを最初の画面にする。種類は**目的 (用途) の分類**で見せる (文章・画像・音・動画と 3D・検索ほか)。アイコンは種類ごとに用途が一目でわかるものにする (重複させない)。~~内部用語 (窓・束・グループ・度合い・仮置き・約束・順番待ち) は、利用者の言葉に言い換える~~ (言い換えは 2026-11-22 に覆した。素直な技術用語に戻す。[admin-tree-2026-11-22.md](../done/admin-tree-2026-11-22.md) の T7) | 監査 §5 |
| J8 | AI-Router 自身が出す API の文書と、各バックエンド種類が**背後の API に求める仕様**の文書を、管理画面から読めるようにする。各節にコピーボタン (Markdown 全文・コードの例の単位)。AI エージェントが読んでも実装できる粒度 | 要望 |
| J9 | API・文書の「窓 (`/v1/windows`・`X-AI-Window`)」は変えない (呼び手との契約)。画面の言葉だけ変え、文書に「画面では『○○』と呼ぶ」の対応表を置く | 監査 §5.2 |

## 取り決め (UI と Rust の継ぎ目。担当が別々に進めるため先に固定する)

すべて管理トークン (`/admin/*`)。エラーは既存の形。

- `POST /admin/models/discover` — body `{ service: "openai"|"anthropic"|"ollama", url: string, api_key?: string, row_id?: string }` (`row_id` があれば保存済みの鍵を使う)。200 `{ models: [{ id: string, loaded?: boolean|null }], router_mode?: boolean|null, note?: string }`。
- `POST /admin/endpoints/unload` — body `{ row_id: string }`。200 `{ released: boolean, detail?: string }`。
- `POST /admin/benchmarks` — body `{ row_ids?: string[] }` (省略 = 測れる全部)。202 `{ run_id: string }`。走行中なら 409 `benchmark_running`。
- `GET /admin/benchmarks` — 200 `{ running: boolean, progress?: { run_id, total, done, current_row_id? }, results: BenchResult[] }`。
- `BenchResult` = `{ row_id, service, model?: string, kind, status: "ok"|"failed"|"skipped", summary: string, metrics: [{ key, value: number, unit }], grade?: "A"|"B"|"C"|"D", took_ms: number, measured_at: number (unix 秒), error?: { code, message } }`。
- `GET /admin/docs` — 200 `{ pages: [{ id, title, group: "router-api"|"backend-spec"|"guide", service?: string, markdown: string }] }`。

## 段と進捗

1 件直して検証が通るごとに ✅ を付ける (先書きしない)。

| 段 | 中身 | 担当 | 状態 |
| --- | --- | --- | --- |
| P0 | 調査 3 本 | — | ✅ |
| B1 | tts-wrapper の PR ([#1](https://github.com/sskrc/tts-wrapper/pull/1)。試験 51 件。実エンジンは未確認) | 担当済 | ✅ |
| B2 | HyperFlow の PR ([#1](https://github.com/sskrc/HyperFlow-H3-Flash-V100/pull/1)。試験 41 件+本物の Rust client で 7 件。実機は未確認) | 担当済 | ✅ |
| B3 | QwenImage2.1 の PR ([#1](https://github.com/sskrc/QwenImage2.1-V100/pull/1)。API を新規に追加。試験 41 件+本物の Rust client。実機は未確認) | 担当済 | ✅ |
| B4 | YuE2 の PR ([#1](https://github.com/sskrc/YuE2-V100/pull/1)。`music-gen` の約束。試験 43 件。実機は未確認) | 担当済 | ✅ |
| R4 | 4 つの PR で出た AI-Router 側の追従 (下の一覧) | Rust 担当 (R2 の後) | ✅ ([prs](../../prs/backend-contract-followup-2026-11-16.md)) |
| R1 | discover・unload の管理 API、`openai` 行の思考の欄・router mode のモデルごとの `/props` (llm-wire・core・router) | Rust 担当 1 | ✅ ([prs](../../prs/admin-models-discover-unload-2026-11-16.md)) |
| R2 | ベンチマーク (core/router。種類ごとの測り方・保存・API) | Rust 担当 2 (R1 の後) | ✅ ([prs](../../prs/benchmarks-2026-11-16.md)。置き場は router) |
| R3 | `/admin/docs` と文書の整備 (AI-Router の API・各バックエンドの要求仕様) | 文書担当 | ✅ ([prs](../../prs/admin-docs-route-2026-11-16.md)) |
| U1 | 管理画面の骨格・ダッシュボード・用語・アイコン・種類の分類 | UI 担当 | ✅ ([prs](../../prs/admin-redesign-u1-2026-11-16.md)) |
| U2 | サーバー + モデル選択 (チェックマーク)・アンロード・思考の欄 | UI 担当 (R1 の API に沿う) | ✅ ([prs](../../prs/admin-redesign-u2-2026-11-16.md)。実機のモデルサーバーは未接続) |
| U3 | ベンチマークの画面 | UI 担当 (R2 の API に沿う) | ✅ ([prs](../../prs/admin-redesign-u3-2026-11-16.md)。e2e の新ステップは省いた) |
| U4 | 文書の画面 (コピーボタン) | UI 担当 (R3 の API に沿う) | ✅ ([prs](../../prs/admin-redesign-u4-2026-11-16.md)) |
| V | 結合: `cargo test --workspace` (router 477・core 385・llm-wire 108、失敗 0)・UI の lint/typecheck/test (167 件)/build・文書のリンクとコードからの参照の確認 | 親 | ✅ (コード側) |
| D | dev への配備 ✅ ([prs](../../prs/dev-deploy-admin-redesign-2026-11-16.md))。モデル取得は Strata で実機の確認済み。**残り: 画面の目視・アンロードの実行・ベンチマークの実行・Strata の思考の深さ** (利用者が画面で) | 利用者と親 | 一部 ✅。**残りは閉じた (2026-11-24)**: ベンチマークの実行は dev の journal で見た (11-17・11-18 の `a row was measured … status=Ok`。music-gen の行を含む)。画面はその後 2 回作り直し (11-20 の admin-ui-usability・11-22 の admin-tree)、確かめたことはそちらの記録が持つ。アンロードの実行・Strata の思考の深さは未確認のまま (行わない) |
| M | 4 つの自作バックエンドの PR のマージと実機の確認 | 利用者 | **閉じた (2026-11-24)**: 4 本の PR は 2026-11-16 にマージ済み (`gh pr view` で確かめた。この表は直されていなかった)。YuE2-V100 は dev の music-gen の行 (V100) で動き、ベンチマークが通った (実ジョブの OOM はエンジン側: music-gen-oom-2026-11-19.md)。ほか 3 つの実推論は未確認のまま (行わない) |

## 見られなかったこと (実機が要るもの。✅ の条件にしない)

- Strata で思考の深さが実際に効くか・アンロードが通るか。
- 自作バックエンド 4 つの実推論 (この PC に GPU のモデルが無い)。

## R4: 自作バックエンドの調査から出た AI-Router 側の変更 (調査メモ 4 本から。コードと文書)

- エンジンの 4xx (`upstream_failed`) が `502 upstream_error` に潰れ、利用者に理由が届かない (`router/src/calls.rs`)。image-gen の範囲外の値など。
- ジョブの `code: out_of_memory` を読んで `Failure::Code("out_of_memory")` に写す (hyperflow)。キュー満杯の `429`+`Retry-After` を待つ。取得後に `DELETE /api/jobs/<id>` を呼ぶ (任意)。
- `heavy.rs` の `fetch_output_into`: `Content-Type` のパラメータ (`;` 以降) を両側で切り落として比べる (music-gen)。
- tts-wrapper: `error.message`・`error.code == "unknown_voice"` を優先、`starting` を `state` に写す。模擬サーバーに起動中・`error` 付きの本体を足す。
- `GET /v1/engines` の `image-gen` が `max_side`・`max_count` しか答えない (受ける `steps`・`negative`・最小の辺を事前に知れない)。
- 文書 (`ai-service-protocols.md`): tts-wrapper の `running` の意味・誤り本体の `detail`/`error`・WAV の形、hyperflow の「欄の名前は書かれていない」の置き換え・`running`/`queue`・`cancelled`・`429`、image-gen の `done` でない出力の取得と範囲外の `index` の code (`404`)・`vram_bytes`・行の `max_image_side` はエンジン以下、music-gen の `400 invalid_score`・背後が落ちているときの HTTP・`load` は省いてよい・YuE2-V100 を例に。
- router は `image-gen` の行に `load` を送っていないようだ (要確認)。
