# AI-Router から RAG-System の名残を取る (2026-11-07)

元の調査: [rag-system-remnants-2026-11-07.md](../../research/open/rag-system-remnants-2026-11-07.md) の §2。
チャットの側の名残は、チャットを分ける方針 [chat-product-split-2026-11-07.md](chat-product-split-2026-11-07.md) の段 G が持つ。
実行するエージェントへのプロンプト (サブエージェントへの分け方を含む): [ai-chat-split-prompts-2026-11-07.md](ai-chat-split-prompts-2026-11-07.md)。

## 前提 (2026-11-07、利用者)

AI-Router は多くの呼び手が使う基盤であり、RAG-System はそのうちの 1 つに過ぎない。そこで、**AI-Router のコード・設定・インストーラ・文書は、特定のアプリを知らない**ことにする。RAG-System は、文書の中で「つなぐアプリの例」として出てよい。

移行の道は作らない (古い名前を読む互換・置き場の引っ越しの処理を書かない)。dev のコンテナは作り直す。利用者の方針 (2026-10-16) のとおりである。

## 1. 名前の決め方

| 今 | これから | 理由 |
| --- | --- | --- |
| クレート `rag-core` | `ai-router-core` | RAG-System にも別の中身の `rag-core` がある。同じ名前のクレートが 2 つ 1 つのビルドに入る形を、名前から無くす |
| 環境変数 `RAG_*` | `AI_ROUTER_*` | セットアップの値は既に `AI_ROUTER_*` (`AI_ROUTER_URL` など)。1 つの接頭辞にそろえる |
| `/opt/rag-system`・`/var/lib/rag-system`・`/etc/rag-system`・`/run/rag-system` | `/opt/ai-router`・`/var/lib/ai-router`・`/etc/ai-router`・`/run/ai-router` | 設定ファイル (`/etc/ai-router/ai-router.toml`) とビルドの場所 (`/opt/ai-router`) は、既にこの名前 |
| 利用者・グループ `rag-convert`・`rag-data`・`rag-ai`・`rag-native-*` ほか | `ai-router-` を付けた名前 | 同じ機械に RAG-System も入れると、今は同じ名前の利用者と置き場を 2 つのプロダクトが分け合う。RS-4 (子から隠す範囲) の前提も、名前が分かれれば単純になる |
| Python のプロジェクト `rag-ai-worker` | `ai-router-worker` | |
| 試験の旗 `RAG_WRITE_GENERATED`・`RAG_TEST_*` | `AI_ROUTER_WRITE_GENERATED`・`AI_ROUTER_TEST_*` | |

チャットに移るもの (`RAG_MCP_*`・`rag-mcp`・`rag-code-sandbox`・`rag-yt-dlp`・`CONTAINER_LABEL`) は、この方針では変えない。チャットの方針の段 G5 が、チャットの名前に替える。

## 2. インストーラが RAG-System を知らないようにする

- RAG-System 用のトークン `rag-system`・`rag-index` を既定で作るのをやめる (`setup/host/65-tokens.sh` の `RAG_SYSTEM_TOKEN_NAMES`・`ai-router-deploy.toml.example` の問い)。
- 代わりに、アプリのトークンを作る一般の手順を置く。名前は運用者が付け、方針は型 (`app`・`index` など、今の 2 つの方針を一般の名前にしたもの) から選ぶ。
- `setup/host/70-summary.sh` は「アプリをつなぐには」を出す。
- `docs/connect-rag-system.md` は、RAG-System のリポジトリへ移す。RAG-System のつなぎ方は、つなぐ側が持つ文書だからである。ここには「アプリをつなぐ」の一般の文書を置き、RAG-System はその例として名前だけ出す。

## 3. 使われていない写しを消す

調査 §2 の「外から読まれない部品」を 1 つずつ確かめ、AI-Router が使わないものを消す。RAG-System の本体を指すコード (`rag-backend`・`RAG_BACKEND_ENV`・`/etc/rag-system/backend.env`) も、同じ段で消すか、AI-Router のものに直す。

確かめ方: 消してから、`cargo build --workspace`・`cargo test --workspace`・clippy を通す。調査の一覧はまとめた import を拾っていないので、一覧だけを見て消さない。

## 4. 番人

AI-Router のコード・設定・インストーラが、アプリの名前を言わないことを試験で守る。ハーネスの `the_harness_says_nothing_of_the_app` (`harness/src/guards.rs:168`) と同じ形にする。

- 語: `RAG-System`・`rag-system`・`rag-`・`RAG_`・`rag_core`
- 範囲: `apps/backend-rs` (チャットに移る `harness`・`router/src/turns`・`chat/` は、チャットの方針の A1 まで外す)・`apps/ai-worker`・`setup`・`deploy`・`scripts`
- `docs/AI` は記録なので見ない

## 5. 画面のパッケージ

- **`ui-kit` の置き場 (U-1)。** `ui-kit` は AI-Router のプロダクトではない。RAG-System の画面 (213 ファイル)・chat-ui・チャットの管理画面・AI-Router の管理画面の 4 つが使う、部品の集まりである。AI-Router のリポジトリに置くと、RAG-System とチャットは、見た目を直すたびに GPU の基盤の Release を待つことになる。チャットのハーネスを AI-Router から出したのと同じ理由で、**独立のリポジトリ `sskrc/ui-kit` (非公開) に移す** (U-1)。手元は `~/Desktop/ui-kit`。
- **パッケージの scope (U-2)。** 今の `@rag-system` は、ui-kit・chat-ui・ai-types・SDK のすべてに付いている。どのプロダクトにも合わない。scope は **`@sskrc`** にそろえる (U-2)。3 つのリポジトリの持ち主の名前で、どのプロダクトにも偏らない。パッケージは npm に出さず Release の tarball で配るので、持ち主の名前で足りる。名前は `@sskrc/ui-kit`・`@sskrc/ai-router-types` (今の ai-types のうち AI-Router の分)・`@sskrc/chat-ui`・`@sskrc/chat-sdk`・`@sskrc/chat-types` になる。

## 6. 順番

チャットを分ける方針とは、同じファイルを触る。そこで、**名前の段 (RN1〜RN7) を、チャットの方針の C0 より前に済ませる**。理由は 3 つある。

1. チャットの分割では基盤を写す (チャットの方針の B1)。先に名前を変えておけば、写すものが最後の名前になる。
2. RAG-System の切り替え (scope の import・資産の表) が、チャットの切り替え (チャットの方針の S2) と一緒に 1 回で済む。そのため、`ui-kit` を移す段 (RN9) は、チャットの方針の D1 より前に済ませる。
3. 分割の作業と名前の変更が、同じファイルを同時に変えない。

チャットの方針の R1〜R4 (互換 API の拡張) は、名前の段と並べて進めてよい。L1 (`llm-wire` を切る) は RN2 の後にする。

## 7. 決めたこと (2026-11-07、推奨のとおり)

利用者が「推奨で良い」とした。リポジトリを作ることだけは、実行の直前に改めて確かめる。

| 番号 | 決めたこと | 実行の前に確かめること |
| --- | --- | --- |
| U-1 | `ui-kit` は独立のリポジトリ `sskrc/ui-kit` (非公開) に移す。手元は `~/Desktop/ui-kit` | リポジトリを作ることと push (RN9 の直前) |
| U-2 | パッケージの scope は `@sskrc` (チャットの方針の N-1 の名前 ai-chat と合わせて決めた) | なし |

## 8. 段と進捗

✅ は、検証が通ってから付ける。RAG-System の段 (RN12) は RAG-System のリポジトリで行い、記録はそちらの `prs/` に書く。

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| RN1 | インストーラが RAG-System を知らないようにする (§2)。`docs/connect-rag-system.md` を RAG-System へ移し、「アプリをつなぐ」の一般の文書を置く | | ✅ 2026-11-07。`cargo test --workspace --locked` 全部通過・`scripts/check-shell.sh` OK (shellcheck 0.11)・`unittest` 16 件 OK・`check-settings-example.py` OK・`check-doc-links.py` 0 broken・`check-code-doc-refs.py` OK。実機 (LXD での作成) は RN11。RAG-System 側へ移す元は [ai-router-rag-remnants-rn1-2026-11-07.md](../../prs/ai-router-rag-remnants-rn1-2026-11-07.md) |
| RN2 | クレート `rag-core` → `ai-router-core` | | ✅ 2026-11-07。`cargo test --workspace --locked` 全部通過・clippy (`-D warnings`) 警告 0・`check-pack-crates.sh` OK・`check-shell.sh` OK・`unittest` 16 件 OK・`check-doc-links.py` 0 broken・`check-code-doc-refs.py` OK。記録は [ai-router-rag-remnants-rn2-2026-11-07.md](../../prs/ai-router-rag-remnants-rn2-2026-11-07.md) |
| RN3 | 使われていない写しと、RAG-System の本体を指すコードを消す (§3) | RN2 | |
| RN4 | 環境変数 `RAG_*` → `AI_ROUTER_*` (試験だけの名前も。チャットに移るものは除く) | RN3 | |
| RN5 | 置き場のパスを `ai-router` の名前にする | RN3 | |
| RN6 | 利用者・グループ・Python のプロジェクトの名前。書き出した一覧 (`locks/*.txt`)・nftables の持ち主の表も | RN5 | |
| RN7 | 番人 (§4) | RN1・RN4〜RN6 | |
| RN8 | パッケージの scope を `@sskrc` に替える (`@sskrc/ui-kit`・`@sskrc/ai-router-types`。管理画面の import も) | | |
| RN9 | `ui-kit` を独立のリポジトリ `sskrc/ui-kit` へ移す (`filter-repo` で履歴ごと。作る前に利用者に確かめる)。v0.1.0 の Release を出し、AI-Router の管理画面はその Release から読む | RN8 | |
| RN10 | 文書: `README.md`・`docs/ai-router.md`・`setup.md`・`ai-features.md`・`ai-service-protocols.md` で、RAG-System を「つなぐアプリの例」にとどめる。`docs/AI_Chat.md` はチャットのリポジトリへ (チャットの方針の V2) | RN1〜RN9 | |
| RN11 | dev: `ai-router-dev` を作り直して確かめる (名前が変わるので、上書きでなく作り直す)。RAG-System の dev から `/v1/capabilities`・埋め込み・窓が通ること | RN4〜RN6 | |
| RN12 | RAG-System: `ui-kit`・`ai-types` の import を `@sskrc` の scope に替え、資産の表を合わせる (チャットの方針の S2 と一緒に) | RN8・RN9 | |
