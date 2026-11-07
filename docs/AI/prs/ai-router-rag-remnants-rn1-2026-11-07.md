# インストーラが RAG-System を知らないようにした (RN1、2026-11-07)

方針は [ai-router-rag-remnants-2026-11-07.md](../plan/open/ai-router-rag-remnants-2026-11-07.md) の RN1・§2。元の調査は [rag-system-remnants-2026-11-07.md](../research/open/rag-system-remnants-2026-11-07.md)。移行と後方互換のコードは書いていない (`AI_ROUTER_RAG_TOKENS` と `tokens --env`・`tokens rag-system` は無くなった)。

## 何を変えたか

| 何 | 変更 |
| --- | --- |
| `AI_ROUTER_RAG_TOKENS` (既定 true、`rag-system`・`rag-index` を作る) | 消して、`AI_ROUTER_APP_TOKENS` (既定は空) にした。`<名前>:<型>` をカンマで区切る。名前は運用者、型は `app`・`index` (方針は `ai_router_app_policy`・`ai_router_index_policy` のまま) |
| `setup/host/65-tokens.sh` | `RAG_SYSTEM_TOKEN_NAMES`・`rag_system_token_policy`・`ensure_rag_system_tokens`・`apply_rag_system_policy`・`read_rag_system_token` を、`app_token_pairs`・`app_token_policy`・`validate_app_tokens`・`ensure_app_tokens`・`apply_app_token_policies`・`read_app_token` に。`tokens` は名前の一覧と、名前を渡して 1 つ取り出すだけにした (`--env` は RAG-System のキー名を書いていたので消した) |
| `setup/host/20-config.sh`・`10-settings.sh`・`80-commands.sh`・`70-summary.sh`・`ai-router-setup.sh`・`ai-router-deploy.toml.example`・`setup/lib/ai-services.sh` | RAG-System の文を一般の言い方に。完了の表示は、トークンがあれば取り出し方、無ければ作り方を出す |
| `docs/connect-rag-system.md` | 消した。`docs/connect-apps.md` (一般のつなぎ方) を置いた |
| `README.md`・`docs/setup.md` | 設定の表・トークンの節・リンクを直した |

## T-RN12 が RAG-System へ移す元 (docs/connect-rag-system.md)

消した文書の全文は、このコミットの 1 つ前 (HEAD 882d60d) にある: `git show 882d60d:docs/connect-rag-system.md` (69 行)。RAG-System の「AI-Router のつなぎ方」の文書にするときの要点は次のとおり。

- RAG-System は AI の動作を一切せず、URL とトークンだけを持って呼ぶ。AI-Router は別のコンテナ・別の機械でよい
- つなぐ値は 3 つ: URL (AI-Router の `AI_ROUTER_PUBLIC_URL`)・呼び出し用のトークン・インデックス用のトークン (短い範囲)。今は `AI_ROUTER_APP_TOKENS = "rag-system:app,rag-index:index"` のように、AI-Router の側で名前と型を書く (旧文書の `rag-system`・`rag-index` はその例)。取り出しは `./ai-router-setup.sh tokens <名前>`。旧文書の `tokens --env` (3 行 `AI_ROUTER_URL`・`AI_ROUTER_TOKEN`・`AI_ROUTER_WORKER_TOKEN`) は無くなったので、RAG-System の側で 3 つのキーに書く手順に直す
- RAG-System の設定 (TOML) のキー: `AI_ROUTER_URL`・`AI_ROUTER_TOKEN`・`AI_ROUTER_WORKER_TOKEN`・`AI_ROUTER_ALLOW_PLAINTEXT` (別の機械の平文 http のときだけ。信頼できる LAN だけ)。キーの名前は RAG-System の文書が正
- 同じ機械に置くときは、ホストの `PUBLIC_BIND_ADDRESS:AI_ROUTER_PORT` を使う (コンテナの中の 127.0.0.1 ではない)。別の機械なら TLS を終端するプロキシを前に置く
- 確かめ: `curl <URL>/healthz` と、`Authorization: Bearer` 付きの `/v1/capabilities`。RAG-System はこれを読んで AI の機能を答えのとおりに出す。AI-Router が止まっている間は、AI の機能が出ず、ほかの機能は動き続ける
- RAG-System のトークンの範囲 (`app` 型 = チャットのサーバー用、`index` 型 = インデックスのワーカー用。確認を飛ばす `approval_mode: full` は RAG-System のチャットの設定 `ai_chat_full_access_enabled` が決める) と、無くしたときの作り直し

## どう確かめたか

- `cargo test --workspace --locked`、`scripts/check-shell.sh`、`python3 -m unittest discover -s scripts/tests`、`python3 -P scripts/check-doc-links.py`、`python3 -P scripts/check-code-doc-refs.py` (結果は進捗表の RN1 の行)
- シェルの関数の振る舞い (`validate_app_tokens` の良い例・悪い例、`app_token_pairs`) は、`bash -c` で `65-tokens.sh` を読んで確かめた。LXD を使う `ensure_app_tokens` の実機の確かめ (dev のコンテナでの作成・方針の当て直し) は RN11 で行う

## 残したこと

- RAG-System のリポジトリの側 (旧 `AI_ROUTER_RAG_TOKENS`・`tokens --env` を指す文書・設定) は T-RN12
- `docs/ai-router.md`・`docs/ai-features.md`・`docs/AI_Chat.md` の RAG-System の言及は RN10
