# ウェブ検索の SearXNG に bing と yahoo を足した (2026-12-01)

利用者の指示 (12-01): 「両方修正して最新版にしておいて」。RAG-System のチャットの web_search が `unavailable` で落ちていた件
([web-search-engines-blocked-2026-12-01.md](../research/open/web-search-engines-blocked-2026-12-01.md) (research)、
[web-search-engines-blocked-2026-12-01.md](../plan/done/web-search-engines-blocked-2026-12-01.md) (plan) の E2)。
チャットの側の直しは RAG-System の `web-search-unavailable-2026-12-01.md` (prs)。

## 変えたもの

- `setup/container/93-searxng.sh`: SearXNG の `settings.yml` に `engines:` を足し、既定で無効の `bing`・`yahoo` を有効にする
  (`disabled: false`。SearXNG は `use_default_settings: true` のとき、同じ名前のエンジンの定義に重ねる)。理由はコメントに書いた。
- `core/src/setup_script.rs` の `searxng_runs_confined_for_the_router_alone`: 書き出した `settings.yml` に 2 つがあることを見る。
- `docs/setup.md` の「SearXNG の設定」。

## 試験

- `cargo test -p ai-router-core --lib setup_script`: 23 件通った。`python3 -m unittest discover -s scripts/tests`: 34 件通った。
- `scripts/check-shell.sh` は、この機械にも `ai-router-dev` にも shellcheck が無く流せていない。`bash -n` は通った。

## ai-router-dev に入れたこと

- `ai-router-dev.toml` が無く、インストーラ (`./ai-router-setup.sh --dev`・`apply-config`) は流せない。そこで、新しいインストーラの束
  (`setup/bundle-container.sh`) を `--phase render` でコンテナの中の作業場所に書き出し、`settings.yml` だけを、今の `secret_key` を残して置き換えた
  (前のものは `/root/searxng-settings.yml.bak-2026-12-01`)。`apply_config` がこのファイルにすることと同じに、`ai-searxng` を再起動した。
- 書き出しと今のファイルを比べると、ほかにも古いものがあった (AI サービスのユニットの守りの行、ループバックの番の規則など。
  書き出しの利用者番号は仮の値なので、そこは違って当たり前)。今回の変更と関係なく、触っていない。`./ai-router-setup.sh --dev` を流せば揃う。
- 再起動のあと `ai-searxng` は active、`/config` の `general` に `bing`・`yahoo` がある。11-30 に落ちた `双葉湊音 紡乃世詞音` が 14 件
  (エンジンは bing・yahoo)。brave・google cse (429)・duckduckgo (CAPTCHA)・wikidata (拒否) は、このときも止められたまま。
- AI-Router 本体 (`ai_router`) はコードを変えていないので、ビルドも再起動もしていない。
