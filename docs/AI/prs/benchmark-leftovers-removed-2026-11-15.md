# ベンチマークの残骸を消した

利用者の指示 (2026-11-15): 「ベンチマークは要らない」。RAG-System の AI のベンチマークは 2026-11-01 の C5 (RAG-System のコミット `64c70780`) で消えていて、AI-Router には測る機能が無く、使い手の無い印だけが残っていた。それを消した。互換のコードは書いていない (誰にも配布していない)。

## 消したもの

- `ai_backends.rs`: `RowField::Benchmark`・`ServiceTraits::benchmark_by_default`・`benchmark_by_default(row)`・`benchmarks(row)`・各系統の欄の一覧の `Benchmark` (欄の無かった系統は空の一覧になる)・冒頭の「ベンチマークが既定を尋ねる」の注釈・該当の試験 (`a_row_is_measured_by_its_switch_...`) と、他の試験の `benchmark` の断言。
- `config.rs`: `AiEndpoint::benchmark` (設定・DB・API の入出力)・`LlmModel::benchmark`・欄を落とす行。試験の「壊れた行」の例は `benchmark: "yes"` の型違いだったので `max_parallel: "yes"` に替えた。
- `llm-wire/src/llm.rs`: `LlmClient::measure`・`Measurement`・`FirstPiece`・`stream_rate` と、その試験 2 つ (`every_family_gives_a_speed_when_measured`・`a_stream_with_too_little_in_it_has_no_speed`)。呼び手が試験のほかに無い、ベンチマークの実行の核だった。
- `apps/ai-types/src/aiSettings.generated.ts`: 手で直した (`benchmark?`・`benchmark_by_default`・`RowField` の `"benchmark"`・`AI_SERVICE_TRAITS` の各行)。この写しを作る試験 (`the_frontend_types_are_generated_from_the_settings`) は 8b60ad9 の分割で消えていて、`AI_ROUTER_WRITE_GENERATED=1` で作り直す道が今は無い (同じ試験名を指す先頭のコメントは古いまま)。
- 管理画面: `endpointRows.ts` の `'benchmark'`、`endpointsDraft.ts` の `ROUTER_KINDS` (欄から `benchmark` を外すだけの写しだったので、`EndpointsScreen.tsx` は `SERVICE_KINDS` を直接使う)。
- `docs/ai-features.md`: 行の欄の表の `benchmark` の行・`max_duration` の行の「`tts-wrapper` は `benchmark`」・思考の段落の「ベンチマーク」・節「起動時ベンチマーク」。
- コメントだけ: `contract/src/thinking.rs`・`ai_service_client/{mod,music}.rs`・`whisper_cpp.rs`・`backend_runtime.rs`・ai-worker の `main.py`・`ocr_worker.py`・`tests/test_device_status_api.py` の「ベンチマーク」の言及。

## 残したもの

- ai-worker の `ensure_loaded` (状態の問い合わせでモデルを読み込ませる口) とその試験・Rust の `probe_with(ensure_loaded, ...)`: 実行の部品で、ベンチマーク専用ではない (バッチの開始前にも使う)。注釈だけ直した。
- `ThinkingAsk::Least`: 題名づけなど「考えさせない」呼び出しの一般の仕組み。使い手はベンチマークだけではないので残した (今は試験だけが呼ぶ。要らなくなったら別に消す)。
- `core/src/http.rs` の `startup_benchmarks.rs` の語 2 か所: SE-60 の検査が昔あったファイル名を例に挙げた史実で、機能の印ではない。
- `docs/AI/` の過去の記録 (plan・research・prs) の言及: 当時の事実なので書き換えない。

## dev の設定への影響

- 本物の dev の設定 `~/Desktop/ai-router/ai-router-dev.toml` (git の外) に `benchmark` は無い (読むだけで確かめた)。
- `AiEndpoint` は `deny_unknown_fields` を付けていないので、設定や DB の行に古い `benchmark` が残っていても読み飛ばされ、起動は止まらない (次に保存すると欄は消える)。dev の DB の行は見られなかった。「消すこと」は無い。

## 検証

- `cargo test --workspace --locked --no-fail-fast`: 全部通る (core 427・ほか)。clippy `-D warnings --all-features --all-targets`: 警告なし。
- admin の `typecheck`・`lint`・`vitest` (62 件)・`build`、`ai-types` の `typecheck`: 通る。
- `python3 -I -m unittest discover -s scripts/tests` (23 件)・`check-doc-links.py` (98 files, 0 broken)・`check-code-doc-refs.py`: 通る。

## 見られなかったこと

- ai-worker の試験: この環境に fastapi が無く流せなかった (変えたのはコメントだけ。`py_compile` は通る)。
- dev の DB の行に `benchmark` が残っているか。
