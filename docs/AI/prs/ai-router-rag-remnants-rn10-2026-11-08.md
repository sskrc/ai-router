# RN10: 利用者向けの文書で、RAG-System を「つなぐアプリの例」にとどめた

方針: [ai-router-rag-remnants-2026-11-07.md](../plan/open/ai-router-rag-remnants-2026-11-07.md) の前提 (AI-Router の文書は特定のアプリを知らない。RAG-System は「つなぐアプリの例」として出てよい) と RN10。`docs/AI_Chat.md` と `docs/ai-router.md` のチャットの節は、チャットの方針の V2 でチャットのリポジトリへ移すので、RAG-System への言及と名前の直しのほかは触っていない。`docs/AI/` の過去の記録は書き換えていない。

変えたのは `README.md`・`docs/ai-router.md`・`docs/setup.md`・`docs/ai-features.md`・`docs/ai-service-protocols.md`・`docs/connect-apps.md` だけ。コード・`chat/`・`apps/` には触れていない。

## RAG-System の言及の置き場

| 場所 | 中身 |
| --- | --- |
| `docs/connect-apps.md` の「つなぐアプリの例」(新) | RAG-System が使う道を 1 か所にまとめた (型 `app` と `index` の 2 つのトークン・`GET /v1/capabilities`・窓の下のインデックス・ファイルのジョブとターン API)。「設定のキー・トークンの置き場は、つなぐ側の文書が正」と案内する |
| `README.md` の冒頭 | 歴史の 1 文 (もとは RAG-System の一部で、2026-11-02 に分けた) |
| `docs/ai-features.md` の冒頭 | 「呼ぶ側の文書が正」という案内 (名指しはせず、`connect-apps.md` へ) |

ほかの文書からは、RAG-System・`rag-system`・`RAG_*`・`rag_*` が消えた。残るのはチャットに移るもの (`rag-code-sandbox`・`rag-mcp`。チャットの方針の G5 が替える) と、チャットの側のパッケージ名 (`@rag-system/ai-router-sdk`・SDK の使い方の節。P2 が替える。いまの名前が実際にそうなので、事実のまま残した) だけである。

## 直した所

### 特定のアプリを前提にした文を一般の言い方に

- `docs/ai-router.md`: 冒頭 (「RAG-System から分ける計画です」は古かった。分けた後の説明に)・「いま動くもの」・`hide_paths` の例と説明 (**セットアップが書く、は事実と違った**: `write_ai_router_config` は書かず、`AI_ROUTER_EXTRA_TOML` に書く)・VRAM の余白・ハーネスの設定の節・`endpoints import`・`bundles set`・死活・埋め込み (呼び手がモデルを記録する話)・組み込みツール・仮置き (`rag-system` のトークン → 型 `app`)・高解像度化・`GET /v1/capabilities`・`GET /v1/engines`。
- `docs/ai-router.md` の「RAG-System からつなぐ」の節 (約 115 行) は、「アプリからつなぐ (ai-router-client)」にした。クライアントの表は変えず、RAG-System のコード (`RouterState`・`rag_stages`・`services::assignments`・画面・API の道・テーブルの名前) の説明は、AI-Router の側から言えること (何を何のクラスで頼むか・窓の流れ・埋め込みのモデルの記録・ジョブの分担・ターン API の呼び手の作り) だけにした。消した説明は RAG-System の `docs/ai-features.md` が持っている (「AI-Router への接続」「使える機能の表示」「窓の下のバッチ」ほか)。
- `docs/ai-features.md`: 冒頭に、前半 (インデックス・写真・設定の画面など) が呼ぶ側の実装の説明であることを書いた。`tasks:rag_*`・`rag_index_state`・`rag_units_v3`・`rag_unit_texts`・`system_kv` の名前・「RAG index に使う」のスイッチ (今は用途の割り当て)・`/api/fs/...` の道・`Liveness::answers`・`common::*` (今は `ai_router_core::*`) を、一般の言い方か今の名前に。
- `docs/ai-service-protocols.md`: 冒頭に「バックエンド」が誰かを書いた (AI-Router の `ai_service_client`。利用者のファイルを音声や画像に直す一部は呼び手)。「複数の RAG-System」を「複数のアプリ」に。
- `README.md`: `core/` の説明 (「`rag-core` の写し」)・「RAG-System から使われる形」→「呼び手のアプリが取るもの」・コンテナの対比。
- `docs/setup.md`: 冒頭・末尾の「RAG-System のインストーラとの関係」・「分ける前の RAG-System と同じ振る舞い」。

### 持ち越された古い記述

| 記述 | 直し | 確かめたもの |
| --- | --- | --- |
| `@rag-system/chat-ui` (`ai-router.md` の「いま動くもの」・「バンドルの使い方」) | `@sskrc/chat-ui` | `chat/apps/chat-ui/package.json` の `name` と `exports` |
| `ai-router.md` に、チャットの側の型 `chat/apps/chat-types/src/turn.generated.ts` (`@sskrc/chat-types/turn`) を足した | `apps/ai-types` の `turn.generated.ts` (`@sskrc/ai-router-types/turn`) の隣に。ターン API が A1 で消えたあとは、こちらだけ | [chat-product-split-p-2026-11-08.md](chat-product-split-p-2026-11-08.md) の置き場の表と、ファイルの冒頭の「Made from …」 |
| 「クラスと上限」の `rate_per_minute` は「チャットの要求だけ」 | 互換のチャット API・埋め込み・AI サービスの API (`Call::begin`)・ジョブの作成・`POST /v1/search`・窓を開く要求を数え、窓の更新と返却・ファイルの仮置きは数えない。「今の段で効く欄」の行も | `router/src/limits.rs` の `admit`・`check_rate`、その呼び出し元 (`completion.rs`・`embeddings.rs`・`calls.rs` (`Call::begin`・`begin_builtin`)・`search.rs`・`window_api.rs`)。W1 の記録の気づき |
| `ai-service-protocols.md` の「`X:` より前をバックエンドが落とす」 | AI-Router は楽譜を直さず、落とさない。注釈を書くのも呼び手 | RN3 の記録。`rg` で `router/src`・`core/src/ai_service_client` に `X:` を扱う所が無いこと (`job_api.rs` の長さの確かめだけ) |
| `ai-features.md` の「楽譜が方言として読めないとき `warnings` で知らせる」 | ジョブの `warnings` は `truncated` (曲が上限で切れた・分離が 20 分で切れた)・`partial_failed` (一部の曲だけ失敗) だけ。方言は呼び手が確かめる | `router/src/job_runner.rs` (`warnings.push`)・`ai-service-protocols.md` の「形の確かめ」 |
| `ai-features.md` の「楽譜を見る」の `/api/fs/music/score/render` と共有リンクの道 | 呼び手のアプリの機能として、一般の言い方に (AI-Router は読まず、長さだけを見る) | 同上 |
| `ai-features.md:192` の `rag-index` と、RAG-System の `architecture.md` への外のリンク | ループバックの絞りは [setup.md](../../setup.md) を指す。別の機械からはトークン ([ai-router.md](../../ai-router.md)) | `setup/container/90-loopback-guard.sh` (許す利用者の一覧は、設定で変わるので書かない) |
| `ai-router.md` の「Release の crate」の `llm-wire` の行と「拡張の見出し」 | `llm_wire::anthropic_compat::send_message` と `ai_router_client::extensions` (`Extensions`・`answered_row`・`Wait::of`・`class_name`・`class_of`・綴りの定数)・番人 `the_router_spells_no_extension_of_its_own` を足した | [chat-product-split-l2a-2026-11-08.md](chat-product-split-l2a-2026-11-08.md)・[l2c](chat-product-split-l2c-2026-11-08.md)・`router/client/src/extensions.rs` |
| `README.md` の crate の一覧・Release の tarball に `llm-wire` があるか | あった (表の行と、「同じ tarball に `llm-wire` も入る」の 1 文)。直していない | `scripts/pack-crates.sh` の `members` |
| `ai-router.md` の「組む・動かす」の「ハーネスは `chat/` を path 依存で読む」 | 読んでいるのは `router/turns-frozen/` の凍結の写しで、A1 で消える。生きた木は `chat/apps/backend-rs` | `router/Cargo.toml` (`ai-harness = { path = "turns-frozen/harness" }`)・`router/turns-frozen/README.md` |
| `ai-router.md` の `apps/ui-kit` | [sskrc/ui-kit](https://github.com/sskrc/ui-kit) の Release の tarball (`vendor/ui-kit/`)。「`@rag-web` の別名」の言及も消した | RN9 の記録。`rg 'apps/(chat-ui|ai-router-sdk-ts|example-minimal-chat|ui-kit)' README.md docs/*.md` は `chat/apps/…` のほか 0 件 |
| `setup.md` の `AI_CONTAINER_DATA_DIR` を「root の 0700」 | 中の `router`・`system`・`logs`・`tmp` が root の 0700。トップはホストのマウントがあれば root だけ (`claim_data_mount_root`)、マウントの無い dev では 0755 | `setup/container/20-tree-and-data.sh` (`prepare_data_dirs`)・`85-users-and-storage.sh` (`secure_data_work_dirs`・`secure_data_mount_top`)。RN11 の気づき |
| `ai-router.md` の `rag-system` のトークン (`token set-policy` を毎回使う・`files_bytes` の 10 GiB) | `AI_ROUTER_APP_TOKENS` のトークン・型 `app` | `setup/lib/ai-services.sh` の `ai_router_app_policy` (`files_bytes` は 10 GiB) |
| `ai-features.md` の「`RAG-System には、起動時のベンチマークも…ありません`」 | AI-Router は持たない | `rg -i benchmark router/src core/src` に、行の欄 `benchmark` と注釈のほか、ベンチマークを動かす所が無いこと |

## どう確かめたか

- `python3 -P scripts/check-doc-links.py`: 47 ファイル、壊れたリンク 0 (`#アプリからつなぐ-ai-router-client` ほかの見出しの移動を含む)
- `python3 -P scripts/check-code-doc-refs.py`: OK
- `python3 -m unittest discover -s scripts/tests`: 24 件 OK
- `cd apps/backend-rs && cargo test -p ai-router --lib -- guards`: 6 件通過 (`ai_router_says_nothing_of_the_app_that_calls_it` を含む。`docs/` は範囲外)。実行の前に `free -m` の available が 15.8 GB であることを見た
- `rg -n 'RAG-System|rag-system|RAG_|rag_|rag-' README.md docs/ai-router.md docs/setup.md docs/ai-features.md docs/ai-service-protocols.md docs/connect-apps.md` の残りは、上の 3 か所 (`connect-apps.md`・`README.md` の歴史の 1 文)・チャットのパッケージ名と `rag-code-sandbox`・`rag-mcp` だけ
- `grep -c $'﻿'` は 6 ファイルとも 0

## 残したこと

- **`docs/ai-features.md` の前半は、呼ぶ側 (RAG-System) の実装の説明の写しである。** 言い方は直したが、中身 (インデックスのパイプライン・写真 AI・字幕の翻訳・吹き替え・変換の詳細モード・`.ani`・シークバーの場面・設定の画面) は、AI-Router のコードの説明ではない。RAG-System の `docs/ai-features.md` が、分けたあとの形で持っている (インデックス・写真・ジョブ・チャットの節)。**持っていないのは、AI ではない 3 つ (変換の詳細モード・`.ani`・シークバーの場面)** で、RAG-System の文書に無い。前半をこの文書から外すか (RN12 のあと、親が決める)、それとも残すかは決めていない。この段は事実を消さずに、言い方と案内だけを直した。
- `@rag-system/ai-router-sdk`・`@rag-system/example-minimal-chat` の名前は、`chat/` の `package.json` がそのまま (チャットの方針の P2・G5 が替える)。文書もその名前のまま。替わったら `ai-router.md` の 3 か所と `README.md` を直す。
- `docs/AI_Chat.md` は、RAG-System の `ai_chat/…`・`FsHost` などを名指している。V2 で移すので、触っていない。`ai-features.md` の「AI チャット」の節の、チャットのツール・画面の説明も同じ (RAG-System への言及だけ直した)。
- `ai-service-protocols.md` の「バックエンド」は、一部がジョブを頼む呼び手のする仕事を指す (カバーの音・楽譜の歌の旋律の移し・画像の大きさを切るなど)。冒頭に断りを足したが、行ごとに AI-Router か呼び手かを書き分けてはいない。
- `docs/ai-router.md` の「ファイルのジョブ」の表は、呼び手のする仕事の列を、前の RAG-System の説明のまま「呼び手がすること」にした。呼び手が別の実装なら変わりうる。
