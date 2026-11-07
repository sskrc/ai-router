# チャットを AI-Router から別のプロダクトに分ける (2026-11-07)

元の調査: [harness-placement-2026-11-07.md](../../research/open/harness-placement-2026-11-07.md)。
前の方針: [ai-router-2026-11-01.md](../done/ai-router-2026-11-01.md)。この文書は、そのうち次を覆す。§1 の表 (AI-Router がハーネスを持つ)・§5 のトークンの方針の `tools` と `mcp_servers`・§7 (ターン API を AI-Router が出す)・段 F と D1 (チャットの部品と SDK を AI-Router が配る)。

## 決めたこと (2026-11-07、利用者)

今の AI-Router は 2 つのことを約束している。少ない GPU を複数の呼び手で公平に分ける基盤と、アプリにチャットを組み込む機能である。使い手・変わる速さ・信頼の境界が違うので、プロダクトを分ける。

| プロダクト | 約束 | 使い手 |
| --- | --- | --- |
| AI-Router | 互換 API で、少ない GPU を複数の呼び手に公平に分ける。エージェントは持たない | 運用者・互換のクライアントすべて |
| チャット (名前は N-1 で決める) | ハーネスのサーバー・chat-ui・SDK。アプリはツールと会話の保存だけを出す。AI-Router にも外部 API にもつなげる | アプリの開発者 |
| RAG-System | ファイル共有。チャットは、それを組み込んだアプリの 1 つ | 利用者 |

この文書では、チャットのサーバーを「チャットサーバー」と呼ぶ。

## 1. 出来上がりの形

```
アプリのブラウザ ─ chat-ui
   │
アプリのサーバー ─ ツール・会話の保存 (SDK か Rust のクライアント)
   │  ターン API・呼び手のツール (形は今のまま)
   ▼
チャットサーバー ─ ハーネス・組み込みツール・MCP・短いトークン・チャットのファイル
   │  互換 API (/v1/messages) と拡張 3 つ・ジョブ・ファイル・文字起こし
   ▼
AI-Router ─ 互換 API・窓・ジョブ・埋め込み・AI サービス・GPU の割り振り
```

RAG-System は 2 か所につなぐ。チャットはチャットサーバーへ、インデックス・検索・ジョブは AI-Router へ。URL とトークンは 2 組になる。

| 今 AI-Router にあるもの | 行き先 |
| --- | --- |
| `harness` (ループ・確認待ち・ask_user・サブエージェント・tool_search・todo・run_code・http_request・searxng・MCP) | チャットサーバー |
| `router/src/turns` (ターン API・呼び手のツールの中継・`transcript_append`・つなぎ直し) | チャットサーバー |
| `turns/media.rs` (メディアの道具) | チャットサーバー。AI-Router の HTTP API (`/v1/audio/transcriptions`・`/v1/jobs`・`/v1/files`) を呼ぶ形にする |
| `turns/ytdlp.rs` (yt-dlp) | チャットサーバー |
| 短いトークン (`session_tokens`) | チャットサーバー |
| トークンの方針の `tools`・`mcp_servers`・`skip_confirmation`・`session_tokens_per_user`・`cors_origins` | チャットサーバーのトークン |
| 設定の `[turns]`・`[harness]` | チャットサーバーの設定 |
| `/v1/capabilities` の `tools` | チャットサーバーの `/v1/capabilities` |
| `host-contract` (呼び手の取り決め)・`chat-ui`・`ai-router-sdk-ts`・`example-minimal-chat`・型の `turn`・`hostTools`・`chatTools` | チャットのプロダクト |

AI-Router に残るもの:

- 互換 API・窓・ジョブ・埋め込み・AI サービス
- 仮置き (ジョブと文字起こしの入出力)
- トークン (モデル・サービス・外部 API・クラス・同時数・回数・仮置きの容量)
- 管理画面 (arbiter・bundles・endpoints・tokens)・ai-worker・インストーラ

古い形を残す互換の層は作らない。順番で切り替える (RAG-System が S2 でチャットサーバーへ移ってから、A1 で AI-Router から消す)。

## 2. チャットサーバーが AI-Router を呼ぶ形

**公開の API だけを使う。** チャットのクレートは、`ai-router` のクレートにも、`rag-core` の順番待ちの部品 (`arbiter`・`llm_slots`・`row_choice`・`gpu_group`・`ai_service_client`・`ai_backends`) にも頼らない。番人の試験で守る (C2)。中の部品を直に使うと、公開の API に要るものが欠けていても気づかない (調査 §3)。チャットサーバーが互換 API の最初の呼び手になれば、欠けはすぐに見える。

**LLM は Anthropic Messages の形 (`POST /v1/messages`) で呼ぶ。** 思考の署名・ツールの呼び出し・画像を、落とさずに運べる形だからである。行の形への書き換えは AI-Router がする。

**つなぎ先は「接続」の表に持つ。** チャットサーバーは `LlmClient` (OpenAI 互換と Anthropic の口) をそのまま持つ。AI-Router も接続の 1 つで、Anthropic の形に下の拡張を足したもの。外部 API を直につなぐ接続も置ける。GPU を持たないアプリにもチャットを出すためである。

**互換 API に拡張を 3 つ足す (段 R)。**

| 拡張 | 中身 | 今ハーネスが中で使っているもの |
| --- | --- | --- |
| 利用者ごとの公平さ | 見出し `X-AI-End-User`。OpenAI の `user` と Anthropic の `metadata.user_id` も同じに読む。枠はトークンの間で順に回し、トークンの中では利用者の間で順に回す。トークンの取り分を分けるだけなので、名乗りを信じても、ほかのトークンには響かない | `slot_user(uid)` (`harness/src/llm_calls.rs:232`) |
| 行の指定 | 応答の見出し `X-AI-Row` (答えた行) と、要求の見出し `X-AI-Prefer-Row`。指定の行が空いていて生きていればその行、そうでなければ束の別の行。行が替わったら、AI-Router が前の思考を外す | `choose_member(…, previous)` (`llm_calls.rs:40`) |
| 待ちの知らせ | 要求に `X-AI-Wait-Events: 1` があるときだけ、流れの最初の中身の前に出来事 `ai_router_wait` (`ahead`) を出す。標準の SDK を壊さないよう、既定では出さない | `slot_wait` (`llm_calls.rs:241`) |

**サブエージェントに渡す行**は、`GET /v1/models` と `/v1/capabilities` (行の能力と死活) から選ぶ。足りない欄があれば R4 で足す。

**メディアの道具**は、今も HTTP API と同じ道を通っている (`turns/media.rs` の冒頭)。それを `ai-router-client` の呼び出しに替える。

**AI-Router のどのトークンで呼ぶか。** チャットのトークンごとに、運用者が AI-Router のトークンを 1 つ結び付ける。こうすると、AI-Router の方針 (使えるモデル・外部 API・クラス・同時数) がアプリごとに効く。利用者は `X-AI-End-User` で分かる。

## 3. トークンと方針

| 欄 | 置き場所 |
| --- | --- |
| `models`・`services`・`external_providers`・`default_class`・`max_class`・`concurrency` | AI-Router |
| `tools`・`mcp_servers`・`skip_confirmation`・`session_tokens_per_user`・`cors_origins` | チャットサーバー |
| `rate_per_minute`・`files_bytes`・`files_ttl_seconds`・`admin` | 両方 (それぞれ自分のもの) |
| 結び付ける AI-Router のトークン | チャットサーバー (秘密) |

- 短いトークンは、チャットサーバーが出す。今の AI-Router の短いトークンを使うのは、RAG-System のターンだけである (RAG-System の `apps/backend-rs/src/ai_chat/router_turn.rs:87`)。S2 のあとで AI-Router から消す (A1)。
- `cors_origins` を AI-Router から消すのは、AI-Router に直接つなぐ画面がほかに無いことを確かめてから (A1)。
- RS-2 (確認の省略を禁じる手段が無い) の直しの `skip_confirmation` も、チャットのトークンへ移る。

## 4. チャットのファイル

- 添付・ツールが作ったファイル・`chat:<id>` は、チャットサーバーの置き場が持つ。容量と期限は、チャットのトークン (と利用者) ごと。
- AI-Router の仮置きは、ジョブと文字起こしの入出力だけに使う。チャットサーバーは、道具を動かす直前にファイルを上げる。結果は自分の置き場に写し、AI-Router の分を消す。
- 置き場のコード (同じ中身を 1 つにまとめる・容量・期限) は、`router/src/files.rs` から共有のクレートに出し、両方が使う。
- RAG-System の `src/ai_chat/router_files.rs` (画像と録音を AI-Router に上げ、道具の結果を写し戻す) は、相手がチャットサーバーになる。

## 5. 設定・管理画面・インストーラ

- **設定:** チャットサーバーの TOML に、`[turns]`・`[harness]` (サンドボックス・trace)・MCP のサーバー・ファイル・接続の表を置く。
- **管理画面:** チャットサーバーの管理画面を作る (トークンと方針・MCP のサーバー)。`ui-kit` の上に、AI-Router の管理画面と同じ作りで建てる。AI-Router の管理画面のトークンの編集 (`screens/tokens/PolicyFields.tsx`・`policyForm.ts`) からは、移った欄を外す。
- **インストーラ:** チャットサーバーを単独で入れられるようにする。ユニットの封じ込めは初めから入れる (RS-6 の形)。run_code の子と MCP の子は、利用者を分ける。
  - [ai-router-security-fixes-remaining-2026-11-02.md](ai-router-security-fixes-remaining-2026-11-02.md) の RS-5 (MCP) (サーバーごとの uid とネットワーク) は、ここで行う。
  - [installer-remaining-2026-11-07.md](installer-remaining-2026-11-07.md) の I-5 (Docker の無い `run_code`) も、ここで決める。
- **置き方:** 本番では、少なくとも AI-Router と利用者とユニットを分ける。インターネットに開くなら、別のコンテナを勧める。任意のコードと外への HTTP を、GPU とモデルのある場所から離すためである。dev では `ai-router-dev` に別のユニットとして置き、ビルドを共有する。

## 6. リポジトリと配布

**リポジトリは分けない。** 2 つのプロダクトを、このリポジトリから別々に出す。

- 両方が同じ基盤を使う。`rag-core` の LLM の口・変換用のサンドボックス・外への HTTP のプロキシ (`egress_proxy`)・`process`・`scratch` である。分けると、RAG-System の写しに続いて 3 つ目の写しができる。
- 初めのうちは、互換 API の拡張とチャットサーバーが一緒に変わる。
- 境界は、Cargo の依存の向きと番人の試験・別のユニット・別のインストーラ・別のタグで守る。
- 分けるのは、チャットだけを外に出す理由 (公開など) ができたときにする。

**配布はタグを 2 系統にする** (例: `router-v0.3.0`・`chat-v0.1.0`)。Release の資産も分ける。

- AI-Router: `ai-contract`・`ai-router-client`・AI-Router の型
- チャット: `ai-host-contract`・チャットのクライアントのクレート (新しく作る)・`chat-ui`・SDK・チャットの型
- `ui-kit` は、RAG-System (213 ファイル)・chat-ui・両方の管理画面が使う。どちらの系統で出すかは I3 で決める。

**`ai-types` は持ち主で分ける。** `turn`・`hostTools`・`chatTools` はチャット、`arbiter`・`aiSettings` は AI-Router が持つ。`aiApi`・`userJobs` は `contract` が生成している。行き先は P1 で決める。

## 7. 決めてほしいこと

| 番号 | 内容 | いつまでに |
| --- | --- | --- |
| N-1 | チャットのプロダクトの名前。クレート・バイナリ・ユニット・パッケージ・タグに使う。今のパッケージの scope `@rag-system` を続けるかも含む | C1 の前 |
| N-2 | リポジトリの名前を `ai-router` のままにするか、2 つのプロダクトの入れ物として別の名前にするか (GitHub での名前の変更は、外に見える操作) | I3 の前 |

## 8. 段と進捗

✅ は、検証が通ってから付ける。RAG-System の段 (S1〜S4) は RAG-System のリポジトリで行い、記録はそちらの `prs/` に書く。

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| R1 | 互換 API: 利用者ごとの公平さ (`X-AI-End-User`・`user`・`metadata.user_id`) | | |
| R2 | 互換 API: 行の指定 (`X-AI-Row`・`X-AI-Prefer-Row`)。行が替わったら思考を外す | | |
| R3 | 互換 API: 待ちの知らせ (`X-AI-Wait-Events`) を、両方の形で | | |
| R4 | `/v1/models`・`/v1/capabilities` が、サブエージェントの行選びに要るもの (能力・死活) を返すか確かめ、足りなければ足す | | |
| C1 | チャットサーバーのクレートとバイナリ。`router/src/turns` のターン API・中継・`transcript_append`・つなぎ直しを移す。設定・トークンの表・管理の CLI・`/healthz` | N-1 | |
| C2 | ハーネスの LLM の呼び出しを、接続の表と互換 API に替える。順番待ちの部品への依存を外し、番人の試験を置く。`tool_policy` など、AI-Router が読まなくなる `rag-core` の部品をチャットの側へ移す | R1〜R4・C1 | |
| C3 | メディアの道具を `ai-router-client` の呼び出しに替える。yt-dlp を移す | C1 | |
| C4 | チャットのファイルの置き場。置き場のコードを共有のクレートに出す | C1 | |
| C5 | 短いトークンを移す (RS-9 の残りもここで見る) | C1 | |
| C6 | チャットサーバーの `/v1/capabilities` (出す道具・接続の先のモデル・上限・死活) | C2 | |
| C7 | 試験: `router/src/turns/tests.rs` (1,076 行) を移し、互換 API の模擬のサーバーで流す。ハーネスの試験はそのまま | C2〜C6 | |
| A1 | AI-Router から外す: `turns`・`ai-harness` への依存・`[turns]`・`[harness]`・方針の移った欄・capabilities の `tools`・短いトークン | C7・S2 | |
| A2 | AI-Router の管理画面のトークンの編集から、移った欄を外す | A1 | |
| A3 | AI-Router のユニットの封じ込めを締め直す (MCP・yt-dlp・run_code の子が居なくなった分) | A1 | |
| P1 | `ai-types` を持ち主で分ける。生成の試験を合わせる | C1 | |
| P2 | SDK をチャットサーバーに向け、名前を N-1 に合わせる。`example-minimal-chat`・chat-ui の文書も | C5・C6・N-1 | |
| P3 | チャットサーバーの管理画面 (トークンと方針・MCP のサーバー) | C5 | |
| I1 | チャットサーバーのインストーラ (ユニットの封じ込め・子の利用者・RS-5 (MCP)・I-5)・`apply-config` | C7 | |
| I2 | dev: `ai-router-dev` にチャットサーバーのユニットを置き、RAG-System の dev とつなぐ | I1 | |
| I3 | 配布を 2 系統にする (タグ・Release の資産・`ui-kit` の系統) | N-2・P1・P2 | |
| S1 | RAG-System: 設定 `chat_server_url`・`chat_server_token` (秘密)・インストーラ・セットアップの画面 | C1 | |
| S2 | RAG-System: `router_turn.rs`・`router_files.rs`・`router_cards.rs` をチャットサーバーへ向ける。`/ai/status` の道具は、チャットサーバーの capabilities から読む | C6・S1 | |
| S3 | RAG-System: Release の表 (`ai-router-assets.manifest.json`) を 2 系統にする。チャットのクレートとパッケージは、チャットの系統から取る | I3・S2 | |
| S4 | RAG-System の dev の実機: ファイルの道具・確認待ちのカード・ask_user・メディアの道具・つなぎ直し・止める | I2・S3 | |
| V1 | セキュリティの見直しを、両方のプロダクトで回し直す (セキュリティの残りの関門-4 はここで行う) | A3・I1 | |
| V2 | 文書: プロダクトごとの README。`docs/ai-router.md` を分ける | A1 | |

## 9. 確かめ方

- R: AI-Router の試験に加え、標準の SDK (OpenAI・Anthropic) で、拡張の見出しが無い要求が今までどおり通ること。
- C: ハーネスの試験 (`testing::drive` ほか) と、移したターンの試験を、互換 API の模擬のサーバーに向けて流す。番人の試験で、チャットのクレートが順番待ちの部品に頼らないことを見る。
- S4・I2: 実の LLM で、RAG-System のチャットを最後まで通す。枠が 1 の行に 2 人が同時に送り、順番が交互になること (R1 の実機)。
