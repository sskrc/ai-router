# 埋め込みを常駐から外す E5 (文書と掃除)

方針は [embedding-not-resident-2026-11-15.md](../plan/done/embedding-not-resident-2026-11-15.md) の §7 の E5、前の段は
[E1・E2](embedding-not-resident-e1-e2-2026-11-15.md)・[E3a・E3b](embedding-not-resident-e3ab-2026-11-15.md)・
[E4](embedding-not-resident-e4-2026-11-15.md)。2026-11-15。管理画面と型 (E3c) と、E3 の子が持つ
`core/src/arbiter`・`router/src/{vram,embeddings,window_api,completion,server,config,liveness}.rs` には触っていない。

## 文書 (今の実装に合わせた。数値と名前はソースと突き合わせた)

| 文書 | 直したこと |
| --- | --- |
| `docs/ai-router.md` | 機能の一覧 (21 行) の「常駐」。設定の見本から `embedding_mb` を消し、「消えた・サイズは実測・設定に残ると起動しない」を 1 段落。埋め込みの行の欄 (鍵はホステッド API の行だけ・ローカルの別の `/v1/embeddings` サーバーは `down`・ポートは一覧の 1 つ)。死活 (`up` は「サービスが答える」)。`POST /v1/embeddings` の節: 行の説明・`max_parallel` (`--parallel 1`)・窓 (部屋が無ければ `204`・最初の要求で載る)・「常駐」の段落を **「モデルの載せ下ろし」** に書き直した (最初の要求で載せる・アイドル 600 秒 (30 秒ごと)・別のモデルが要るとき `unload`・大きさは `vram_bytes`・サービスが自分で下ろした行は巡回が外す・`model_wait` 600 秒・CPU は GPU と別の group)。順番待ちの節の「規則 5」の箇条と `vram_bytes` の読み手 (埋め込みを足した)。**新しい節「埋め込みを常駐から外したこと (呼び手への影響)」** (呼び方は変わらない・最初の 1 件が数秒遅れる・窓が `204`・`up` の意味・`ModelSnapshot.resident` が消えた・`embedding_mb`・鍵) |
| `docs/ai-features.md` | 「常駐 Web API サービス」「常駐の埋め込み」「`llama-embedding` の CLI で作り直す」を消した。一覧の説明の「既定の表にも載らない」(E4 以後は偽) を直し、`/api/ai/{status,load,unload,about}` を話すと書いた。`api_key` の欄に「ai-embedding の行は鍵を持たない」。**埋め込みの行の段落を新設** (欄・ローカルの別サーバーは使えない (利用者の決め 1)・鍵なし・CPU は別 group)。79 行の「埋め込みサーバーなど」の鍵 |
| `docs/ai-service-protocols.md` | 鍵を確かめないエンジンに埋め込みを足し、「状態・読み込み・下ろす」を埋め込みにも (`mode: embedding`・`unload` は進行中を待つ・`load` と最初の要求が子を起こす・`/health` を持たない)。例の JSON (`ai-service-lifecycle.json`) を確かめる試験に埋め込みのサービスを足した |
| `docs/connect-apps.md` | インデックスの節に、最初の 1 件の遅れと窓の `204` |
| `docs/setup.md` | 「秘密」の節: 鍵が無くなったのでセットアップは `.secrets.env`・コンテナの写しを読み書きしない・`embedding_mb` が消えた |
| `ai-router-deploy.toml.example` | 8〜9 行の「埋め込みサーバーの鍵は自動生成され…」を、今の姿 (鍵なし・秘密は SearXNG の `secret_key` だけ) に |
| `deploy/ai-services.json` | `$comment` に、`/api/ai/*` を話す・アイドル 600 秒・大きさは `vram_bytes`・`up` の意味・CPU の置き方 |
| `README.md` | 「v0.5.0 のあとの変更」の節 (Release 前) |

CPU の置き方 (方針 §4.4 が E5 に回した分): `AI_EMBEDDING_NATIVE_GPU_LAYERS=0` にし、行を GPU のモデルとは別の group に置く。同じ group に置くと大きさ不明で 1 つずつの扱いになり、検索のたびにチャットのモデルが追い出される。

## 掃除 (互換のコードは残さない)

1. **`native_binaries.rs`**: `NativeBinaryKind::LlamaEmbedding`・`resolve_llama_embedding_binary`・`resolve_llama_embedding_candidates`・`llama_embedding_server_url`・`LLAMA_CPP_EMBEDDING_SERVER_URL`・`EMBEDDING_BIN_ENV` (`AI_EMBEDDING_NATIVE_BIN`) を消した。使い手は `rg` で、`warm_resolution_cache` と試験だけ (サービスが探すのは `LlamaServer`)。`LlamaEmbedding` を `llama-embedding` の CLI として確かめていた試験 (候補の選び方・キャッシュ・ライブラリの探索の 6 件) は、**`LlamaServer` と `bin/llama-server` に載せ替えた** (期待値は同じ。`LLAMA_CPP_BIN` を通る探索の性質はそのまま確かめる)。
2. **launcher の旧称**: `backend_runtime.rs` の `LauncherSelection`・`write_launcher_selection`・`launcher_selection_from_state_dir`・`LAUNCHER_SELECTION_FILE` を `LlamaServerSelection`・`write_llama_server_selection`・`llama_server_selection_from_state_dir`・`LLAMA_SERVER_SELECTION_FILE` に (ファイル名 `llama-server.selection.json` は同じ)。書き手は `embedding_service/child.rs` だけ。
3. **設定の表の秘密の仕掛け**: 表に `!secret:N` の行が 1 つも無いことを確かめ、**仕掛けごと消した**: `setup/host/30-secrets.sh` (`resolve_setup_secrets`・`set_host_secret`・`read_container_secret_copy`)・`10-settings.sh` の `!secret` の枝と `settings_secret_names`・`role_secret_names`・`settings_secret_length`・`20-config.sh` のサイドカーの `source`・`50-payload.sh` の `SECRET_NAMES`・`80-commands.sh` の `render_secrets` と 2 つの呼び出し・コンテナの `write_setup_secrets_copy` とその呼び出し・`common.sh` の `rand_b64`・`shell_quote` (使い手が無くなった)。SearXNG の `secret_key` は別の道 (コンテナの中のインストーラ) で、触っていない。試験は「消えたものがセットアップのどこにも無い」を確かめる形にした (`setup_script.rs`)。
4. **`.secrets.env` を中身を見ずに `rm -f` する件**: (3) で、その関数ごと無くなったので**直す先が無い** (運用者が足した行を黙って消す道は無い)。代わりに、**以前のセットアップが残した `<設定名>.secrets.env` と `system/setup-secrets.env` はもう読まれず、消されもしない** (古い鍵が残る。害は無いが、要らなければ手で消す。`docs/setup.md` に書いた)。dev には触っていないので、E6 で dev に残るファイルを確かめる。変異試験は、この件のものは無い (対象のコードが無い)。
5. **`ExecStartPost` の `curl`** に `--max-time 2` を足した (受けて答えない相手で、60 回の繰り返しが止まらないのを防ぐ)。試験は `curl -fsS --max-time ` を確かめる。
6. **`ai-embedding` の一覧の `runtime` は `llama-server` のまま**: 名前を替えると `contract` の `Runtime` の列挙・試験・セットアップの 5 か所が動き、E3 の持ち分と衝突する (E4 の決めたこと 3 と同じ理由)。意味は `deploy/ai-services.json` の `$comment` と `docs/ai-features.md` に書いた (「動かすエンジンの名前で、サービス自身は `embedding_service`」)。

## 方針とのずれ

- 掃除の (3) を消したので、依頼の (4) (`rm -f` の直し) は不要になった。上の 4。
- `docs/ai-router.md` の `ModelSnapshot.resident` が消えたという文は、**E3c が `arbiter.generated.ts` を作り直す前は、まだ型に残っている**。E3c のあとに本当になる。

## 検証

下の「検証の結果」の節。

## 検証の結果 (写し `~/nb-E5`・`~/nb-E5-target`)

- `cargo test --workspace --locked --no-fail-fast`: ai-router 412・llm-wire 102・ai-contract 10・ai-router-client 11 ほか通る。ai-router-core は 420 通る・**1 件落ちる: `arbiter::tests::the_frontend_types_are_generated_from_the_snapshot`** (E3c が `arbiter.generated.ts` を作り直すまで、既知・期待どおり)。`native_binaries` の載せ替えた試験・`setup_script` の秘密の試験・`ExecStartPost` の試験は通った。
- `cargo clippy --workspace --locked --all-features --all-targets -- -D warnings`: 警告なし。
- `python3 -I -m unittest discover -s scripts/tests` 23 件 OK・`check-doc-links.py` 0 件の壊れ・`check-code-doc-refs.py` OK・`check-settings-example.py` OK。`bash -n` を `ai-router-setup.sh` と `setup/*/*.sh` に流して通った (`shellcheck` はこの機械に無い)。
- 変異試験: 依頼の (4) の対象のコードが無くなったので無し。

## 見られなかったこと

- 実機 (dev) で、残った古い `.secrets.env`・`system/setup-secrets.env`・`ai-router.toml` の `embedding_mb`・DB の埋め込みの行の `api_key` がどう見えるか (E6)。
- 文書の「数秒」(冷たい起動) は方針の見込みで、本物のユニットでの計測は E6。
