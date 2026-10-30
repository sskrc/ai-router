# AI サービスの status・load・unload を、2 つの言語が同じ例で試験する (AR-105、2026-10-30)

方針 [architecture-review-leftovers-2026-10-30.md](../plan/open/architecture-review-leftovers-2026-10-30.md) の AR-105。調査は [architecture-review-remaining-2026-10-26.md](../research/open/architecture-review-remaining-2026-10-26.md) の同じ節。

## 決めたこと

`/api/ai/status`・`load`・`unload` は、ai-worker (Python、`apps/ai-worker/main.py`) と whisper サービス (Rust、`core/src/whisper_service`) の 2 つの実装がある。1 つにはしない。whisper を Rust で書いたのは、AI ノードが rag-core だけを組むため (architecture-review-workspace-2026-10-19.md)。変えたのは、約束が 1 つの例になり、両方の試験がそれを読むこと。

## 足したもの

- `docs/ai-service-lifecycle.json`: 3 つの場面。`docs/ai-service-protocols.md` の「状態・読み込み・下ろす」の節から指す。
  - `poll_does_not_load`: 死活の status は、モデルを載せない。
  - `unload_releases_the_model`: 載っているモデルを unload で下ろすと、status の `loaded` が false になる。下りていても unload は成功する。
  - `load_then_unload`: load は 200 で `status: ok`。後で unload すれば下りている。
  - どの status も、`loaded` は bool で必須、`busy` はあれば bool。
- Python: `test_device_status_api.py` の `test_each_family_keeps_the_lifecycle_the_shared_example_gives`。OCR・face・clip の 3 つの系統の本物の `create_app` に、例を流す。系統のランタイムの代役は、載っているかを持つ形にした (前は status を呼んだ回数から決めていた)。
- Rust: `whisper_service` の `it_keeps_the_lifecycle_the_shared_example_gives`。ルーターを `router()` に切り出し、本物のルーターに要求を流す。`core` の dev-dependencies に `tower` (`util`、`oneshot` 用。Cargo.lock には既にあった版) を足した。

## 確かめ方

- dev のコンテナの ai-worker の venv で `python -P -m unittest discover -s tests`: 134 件が通る (写しは流してから消した)。
- `cargo test -p rag-core --lib whisper_service`: 9 件が通る。`cargo clippy -p rag-core --all-targets -- -D warnings`: 指摘なし。

## 残ったこと

- tts・separation の系統は、状態のほかにジョブの約束があるので、この例には入れていない (`docs/ai-service-protocols.md` の別の節)。
- whisper の load は、モデルの設定が無い試験の環境では何も載せない。だから例は、load の後の `loaded` を決めていない。
