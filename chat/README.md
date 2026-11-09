> **凍結 (2026-11-09、D1)**: チャットの正は別のリポジトリ [`sskrc/ai-chat`](https://github.com/sskrc/ai-chat) です。この `chat/` は分けた時点の写しで、A1 で消すまで触りません (直すのは ai-chat。記録は `docs/AI/prs/chat-product-split-d1-2026-11-09.md`)。
# chat/

チャット (エージェントのループ・組み込みツール・MCP・画面の部品・サーバー用の SDK) の木です。**別のリポジトリ `sskrc/ai-chat` の根に当たります。** いまは AI-Router の中にあり、D1 でリポジトリを分けるときに `git filter-repo` でここを根にして移します。方針と段は [docs/AI/plan/open/chat-product-split-2026-11-07.md](../docs/AI/plan/open/chat-product-split-2026-11-07.md) (§6 に木の形・分ける手順)、この木を作った段 (C0) の記録は [docs/AI/prs/chat-product-split-c0-2026-11-07.md](../docs/AI/prs/chat-product-split-c0-2026-11-07.md) です。

## 木

```
chat/
  apps/
    backend-rs/              Cargo の workspace (自分の Cargo.lock)
      base/                  ai-chat-base: 基盤 (HTTP のクライアントと上限つきの読み取り・外への proxy・子の走らせ方・変換の子の封じ込め・ffmpeg の入力の守り・ログ。AI-Router の写し、B1)
      harness/               ai-harness: ループ・確認待ち・ask_user・サブエージェント・run_code・http_request・MCP
      host-contract/         ai-host-contract: 呼び手が読み書くもの (道具・出来事・失敗)
      sandbox-broker/        ai-chat-sandbox-broker (バイナリ ai_chat_sandbox_broker): run_code の入れ物を gVisor で動かす仲立ち (K2)。チャットサーバーは docker の socket に触れず、これに頼む
      server/                ai-chat-server (バイナリ ai_chat): チャットサーバー。ターン API・チャットのトークン・管理の CLI
    chat-types/              ts-rs の型 (パッケージ名 @sskrc/chat-types。ターンの出来事・呼び手のツール・組み込みツールの表・チャットが呼び手から読む答え・ジョブの行。Rust の試験が書く)
    chat-ui/                 画面の部品 (<ai-chat>。パッケージ名 @sskrc/chat-ui)
    chat-sdk-ts/             サーバー用の TypeScript の SDK (パッケージ名 @sskrc/chat-sdk。チャットサーバーを呼ぶ)
    example-minimal-chat/    組み込みの最小の例 (@sskrc/example-minimal-chat。確かめはチャットサーバーの実行ファイルと台本の AI-Router で)
    e2e-kit/                 台本の Chrome の道具 (apps/e2e-kit の写し。chat-ui と最小の例の確認が読む)
  deploy/
    code-sandbox/            run_code の像 (Dockerfile・uv のプロジェクト)
    sandbox-broker/          仲立ちのユニット (socket と service) と設定 (sandbox-broker.toml)。インストーラ (I1) がそのまま置く
    yt-dlp/                  yt-dlp の版 (uv のプロジェクト)
  package.json・pnpm-workspace.yaml・pnpm-lock.yaml   pnpm の workspace (apps/*)
```

これから増えるもの (`client/`・`chat-admin/`・`setup/`) は、方針の段 (P3・I1 ほか) で置きます。機械の上の名前 (環境変数・利用者・置き場・入れ物・uv のプロジェクト) は、どれもチャットのもの (`AI_CHAT_*`・`ai-chat-*`) です (G5、[docs/AI/prs/chat-product-split-g5-2026-11-08.md](../docs/AI/prs/chat-product-split-g5-2026-11-08.md))。

## チャットサーバー (`ai-chat-server`、バイナリ `ai_chat`)

アプリにチャットを組み込むためのサーバーです (方針の §1)。アプリはターン API を呼び、ターンごとに自分のツールを渡します。チャットサーバーはハーネスのループを動かし、アプリのツールの呼び出しを、アプリが開いた流れ (SSE) に `host_tool_call` として出します。アプリは結果を `POST /v1/turns/{id}/host-results` で返します。会話は保存しません。ターンが足したもの (`transcript_append`) をアプリが持ち、次のターンの `messages` で返します。

C1 で AI-Router のターン API (`apps/backend-rs/router/src/turns`) から写しました。AI-Router の側は A1 まで残ります。URL・要求・応答・出来事の名前は AI-Router のものと同じで、チャットの欄 (接続・短いトークン・`/v1/capabilities` の形・誤りのコード) はチャットのものです。アプリのサーバーは SDK (`@sskrc/chat-sdk`、[chat-sdk-ts/README.md](apps/chat-sdk-ts/README.md)) の `ChatClient`・`ChatBackend` で呼びます (P2)。SDK の `CHAT_ERROR_STATUS` は、このサーバーが答える誤りのコードと状態を全部持ちます (SDK の試験 `errors.test.ts` が、このサーバーのソースと両向きに突き合わせる)。

### API

| URL | 中身 |
| --- | --- |
| `GET /healthz` | トークンなしで答える (`{"status": "ok", "version": …}`) |
| `POST /v1/turns` | ターンを動かし、出来事を SSE で流す (`x-turn-id`) |
| `GET /v1/turns/{id}/stream?after=` | つなぎ直す。`after` の番号より後の出来事と、これから来るもの。終わったターンは 10 分残る |
| `POST /v1/turns/{id}/host-results` | アプリのツールの結果 (`call_id`・`outcome`) |
| `POST /v1/turns/{id}/decisions` | 確認待ちのカード・`ask_user` への答え。続きのターンを流す |
| `POST /v1/turns/{id}/stop` | 走っているターンを止める |
| `GET /v1/capabilities` | そのトークンのターンが今できること (下の「できること」)。モデルの一覧はこの `rows` で、`/v1/models` はありません |
| `POST /v1/session-tokens` | 利用者 1 人の短いトークンを作る (下の「短いトークン」)。アプリのトークンだけ |
| `DELETE /v1/session-tokens/{id}`・`DELETE /v1/session-tokens?end_user=<名前>` | 短いトークンを 1 つ・その利用者の全部を取り消す。アプリのトークンだけ |
| `POST /v1/files` | チャットのファイルを置く (multipart の `file`)。答えの `id` を、ターンの `input.files` とアプリのツールの結果の `files` に書く |
| `GET /v1/files`・`GET /v1/files/{id}` | 持ち主のファイルの一覧 (新しい順、200 件まで。それより多ければ `has_more: true`)・1 つ |
| `GET /v1/files/{id}/content` | 中身。`Range: bytes=…` (1 つ) なら `206` |
| `DELETE /v1/files/{id}` | 消す |

`/healthz` のほかは、`Authorization: Bearer <チャットのトークン>` (アプリのトークン `aic_…` か、短いトークン `aics_…`) が要ります。AI-Router のトークンでは通りません。トークンは `Authorization` の見出しだけから読みます (URL の問い合わせ・cookie は読まない)。

ターンの `tools` (アプリのツール、`HostToolSpec`) のうち、ファイルの本文を引数に書く道具は `"drafts": true` と言います。モデルが引数を書いている間、画面に `tool_draft` (どのファイルか・何行か。本文は出さない) が流れ (AI-Router の行は呼び出しを答えの終わりにまとめて書くので、そのときに 1 度)、Anthropic の形の API にはその道具の引数を流すよう頼みます (`eager_input_streaming`)。チャットはアプリの道具の名前を 1 つも知らないので、言わない道具は下書きを出しません (L2b)。

### 短いトークン (C5)

アプリのサーバーが、利用者の画面に渡すためのトークンを作ります。画面は、それでチャットサーバーを直に呼べます (アプリのトークンは、アプリのサーバーの外に出ません)。AI-Router の短いトークン (`router/src/session_tokens.rs`) を写して、チャットのものにしました。

```bash
curl -s -X POST $CHAT/v1/session-tokens -H "Authorization: Bearer $APP_TOKEN" -H 'content-type: application/json' \
  -d '{"end_user": "alice", "ttl_seconds": 1800, "narrow": {"tools": {"providers": {"builtin:agent": true}}, "files_bytes": 1048576, "cors_origins": ["https://app.example.com"]}}'
# {"token": "aics_1.…", "id": "…", "end_user": "alice", "expires_at": 1793506425, "ttl_seconds": 1800}
```

- **作れるもの。** アプリのトークン (管理者が作ったもの) だけが作り、取り消せます。短いトークンは短いトークンを作れず、取り消せません (`403 session_token_not_allowed`)。
- `end_user` (必須): 利用者の名 (ターンの `end_user` と同じ決まり: 前後の空白を除いて 1〜256 文字・制御文字なし)。`ttl_seconds`: 1〜86,400 (既定 3,600)。
- `narrow`: アプリのトークンより狭いところ。書かない欄はトークンのまま (`skip_confirmation` だけは、書かなければ `false`)。トークンより広いものを書くと `400 narrowing_widens` で、作りません。

  | 欄 | 狭め方 |
  | --- | --- |
  | `connections`・`mcp_servers`・`cors_origins` | トークンの一覧の一部 (`[]` で無し)。トークンの順で、同じものは 1 つ |
  | `tools` | トークンの `tools` と同じ形 (`ToolGrant`: `providers` の on/off と `tools` のツールごとの off)。書いていない組み込みの提供元は off。両方が持つものだけが残る (組み込みツールの 4 段の 3、`ToolAccess::narrow`) |
  | `skip_confirmation` | `true` と書けるのは、トークンが `true` のときだけ |
  | `files_bytes` | その利用者が置ける量。トークンが 1 人の利用者に許す量 (`files_bytes_per_user`) 以下。トークン全部の量 (`files_bytes`) は変わらず、ほかの利用者と分け合う |
  | `files_ttl_seconds` | トークンの値以下 (1 以上) |
  | `concurrency_per_user` | その利用者のターンが同時にいくつまで走るか。トークンが 1 人に許す数以下 (1 以上) |

  トークンのターンの数と 1 分の数 (`concurrency`・`rate_per_minute`) は狭めません。短いトークンのターンは、トークンのターンとして数え (利用者が何人でも、トークンの数を分け合う)、その利用者のターンとしても数えます (`concurrency_per_user`)。
- **利用者に決まる。** 短いトークンの要求は、その利用者のものです。ファイルの道の `X-AI-End-User`・ターンの `end_user` は、書かないか同じ利用者なら通り、別の利用者を書くと `403 end_user_mismatch` で断ります (画面から別の利用者を名乗れない。読み替えて黙って通すと、アプリの誤りが見えないため)。ターン・カード・ファイルは `<トークン>/<利用者>` の持ち主のもので、ターンの流れ・止める・`host-results` は、同じ利用者の短いトークンだけが使えます (ほかの利用者の短いトークンからも、アプリのトークンからも `404 turn_not_found`)。AI-Router には、その利用者の名を送ります (`metadata.user_id`)。
- **形と署名。** `aics_1.<主張>.<印>`。主張 (短いトークンの id・元のトークンの id・利用者・終わる時刻・鍵の世代・狭め方) を JSON にして URL に使える base64 にし、`aics_1.<主張>` の全体に HMAC-SHA256 の印を付けます。どの部分も印の外にありません。方式は 1 つに決まっていて、トークンの中に方式を書く欄はありません (取り違えようがない)。印の比べ方は定数時間です。4,096 文字まで。
- **鍵。** `chat.db` (0600) の秘密 `short_token_key` (32 バイトの乱数。初めて要るときに作り、2 つのプロセスが同時に作っても 1 つ) から、この用途のためだけに HKDF-SHA256 で作った鍵で印を付けます。秘密そのものも、結び付けた AI-Router のトークンも、印の鍵にはなりません。鍵はログ・`Debug`・誤りの文に出ません。
- **生きていること。** 作ると `chat.db` の `session_tokens` に行を 1 つ置き、要求のたびに、印・期限・鍵の世代・行があること・元のトークンが取り消されていないことを確かめ、**そのときの**元のトークンの方針を狭め直します (トークンが後から狭められて、短いトークンの狭め方がそれより広くなったら断る)。どれかが違えば、無いトークンと同じ `401 invalid_token`。確かめるのはトークンの層の 1 か所だけです (番人 `a_short_token_is_checked_in_the_token_layer_alone`)。
- **取り消し。** 1 つ (`DELETE /v1/session-tokens/{id}`、id は作ったときの答えの `id`)、利用者の全部 (`DELETE /v1/session-tokens?end_user=<名前>`。名前は見出し `X-AI-End-User` と同じ読み方で、`encodeURIComponent` で書く。`+` は空白でなく `+`。SDK の `SessionTokens.revoke(user)`・`revokeOne(id)`)、元のトークンの取り消し (`ai_chat token revoke`。そのトークンの短いトークンが全部)、鍵の入れ替え (`ai_chat token rotate-session-key`。全部)。どれも次の要求から断り、その短いトークンで走っているターンも次の歩みの前に止まります。期限の後に取り消しても同じです。期限が来ただけの短いトークンは断りますが、それで始めたターンは、取り消されない限り止めません (始めたときは生きていた)。そのために、短いトークンの行は期限の後も 24 時間 (`KEPT_AFTER_END_MS`) 残し、掃除はそれから消します (期限の 24 時間後には、それで始めたターンも止まる)。答えの `revoked` は消した行の数で、期限の後の行も数えます。鍵を入れ替えた後の猶予はありません (鍵が漏れたとき・全部の画面を一度に終わらせたいときのためのものなので)。
- **数。** 同じ利用者の、期限の来ていない短いトークンは、トークンの `session_tokens_per_user` (既定 32) まで。超えると `429 too_many_session_tokens` (`Retry-After: 30`) で、古いものを消して作ることはしません (作り直し続ける画面が、同じ利用者のほかの画面を終わらせないため)。数えるのは、作るのと同じトランザクションの中で、`chat.db` の行のうち期限の来ていないものです (同時に頼まれても超えず、起動し直しても数え直さない。期限の後に残している行は数えない)。トークンが 1 分に作れる短いトークンは、トークンの `rate_per_minute` までです (ターンとは別に数える。超えると `429 rate_limited`)。
- **画面から直に。** 別のオリジンのページは、短いトークンの `cors_origins` (書かなければ元のトークンのもの) に挙げたオリジンからだけ呼べます。ページが送れる見出しは `authorization`・`content-type`・`last-event-id`・`idempotency-key` で、`X-AI-End-User` は送れません (短いトークンは自分の利用者のもの)。ページが読める答えの見出しは `x-turn-id`・`retry-after`・`content-disposition`・`content-range` (ファイルの一部を読むとき) です。

| コード | 状態 | いつ |
| --- | --- | --- |
| `invalid_session_token_request` | 400 | 要求の形 (知らない欄・型の違う値・負の数・`builtin:files` など提供元でない名前・`files_ttl_seconds: 0`・長すぎるトークンになる) |
| `invalid_end_user` | 400 | 利用者の名が名でない |
| `invalid_ttl` | 400 | `ttl_seconds` が 0 か 86,400 より大きい |
| `narrowing_widens` | 400 | 狭め方がトークンより広い |
| `session_token_not_allowed` | 403 | 短いトークンで、作る・取り消す |
| `end_user_mismatch` | 403 | 短いトークンの要求が、別の利用者を名指した |
| `session_token_not_found` | 404 | 取り消す id が、無い・ほかのトークンのもの |
| `too_many_session_tokens` | 429 | 同じ利用者の短いトークンが `session_tokens_per_user` ある |
| `rate_limited` | 429 | トークンがこの 1 分に `rate_per_minute` の短いトークンを作った |

### できること (`GET /v1/capabilities`、C6)

アプリのサーバーと画面 (chat-ui の「できること」) が、そのトークンのターンが今できることを知る口です。形は AI-Router の `GET /v1/capabilities` に倣い (`token`・`rows`・`services`・`tools` の `providers`・`off`・`names`・`mcp_servers`)、チャットの欄だけを持ちます。型は `ai-host-contract` の `capabilities` (TypeScript は `@sskrc/chat-types/capabilities`)。アプリのトークンでも短いトークンでも呼べます。アプリのトークンは `X-AI-End-User` で利用者を名指せます (その利用者の置き場の量で道具を数える)。

```json
{"server": {"name": "ai-chat", "version": "0.2.0"},
 "token": {"id": "3f2a…", "name": "app", "rate_per_minute": 600, "concurrency": 4, "concurrency_per_user": 2,
           "files_bytes": 104857600, "files_bytes_per_user": 104857600, "files_ttl_seconds": 3600,
           "max_file_bytes": 536870912, "session_tokens_per_user": 32, "skip_confirmation": false},
 "router": {"state": "up", "checked_at": 1794200000000},
 "connections": [{"name": "router", "kind": "ai_router", "state": "up", "checked_at": 1794200000000},
                 {"name": "cloud", "kind": "anthropic", "state": "up", "checked_at": 1794200003000}],
 "rows": [{"id": "router/gemma", "name": "gemma", "connection": "router", "label": "Gemma", "kind": "row", "state": "up",
           "external": false, "context_length": 8192, "images": true, "thinking": "toggle", "tools": true},
          {"id": "cloud/claude", "name": "claude", "connection": "cloud", "label": "Claude", "kind": "row", "state": "up",
           "external": true, "context_length": 200000, "thinking": "always"}],
 "services": [{"kind": "whisper", "state": "up"}, {"kind": "image-gen", "state": "down"}, {"kind": "search", "state": "up"}],
 "tools": {"providers": {"builtin:agent": true, "builtin:code": false, "builtin:generate": true, "builtin:media": true, "builtin:web": true},
           "off": [], "names": ["web_search", "todo_write", "ask_user", "task", "tool_search", "media_transcript", "ffmpeg_convert"]},
 "mcp_servers": []}
```

短いトークンには `short` (`end_user`・`expires_at`: 画面が自分の期限を知るため) が付き、`token` は狭めた後の値で、元のトークンの `id`・`name`・`session_tokens_per_user` は付きません。署名の中身も出しません。

- **`tools`。** 組み込みツールの 4 段 (下) のうち、機械・アプリ・利用者の 3 つで狭めた後の組です (ターンの `builtin` は要求ごとなので外)。`providers` は組み込みの提供元とトークンが挙げた MCP のサーバー (`mcp:<サーバー>`) の on/off、`off` はトークン (と短いトークン) が名前で切ったツール、`names` はいまターンに出るツールです: 機械のスイッチ・巡回が聞いた AI-Router のサービス・持ち主の量まで、ターンと同じ部品で決めます (`offered_tools`・`ChatMedia::offered`)。MCP のツールは、そのサーバーの最後の一覧の名前です (古ければ一覧を後ろで取り直し、答えは待たない)。`tool_search` は、後で読み込むツールがあるときだけ出ます。
- **`rows`。** トークンの `connections` の順に、その接続のモデルです。行の値 `id` は「接続/名前」、ターンの `model` に書くのは `name` です (同じ名前が 2 つの接続にあれば、先の接続のもの)。AI-Router の行と束は巡回が聞いた AI-Router の答え (R5 の窓・画像・思考と深さ・ツール・死活)、外部 API のモデルは設定の値と、巡回で尋ねた API のサーバーの答え (`llm-wire` の規則 `LlmClient::abilities`) です。`label` は運用者が付けた名前、無ければ `name` で、上流のモデルの名前は出しません。
- **`services`。** トークンの道具が呼ぶ AI-Router のサービスだけを、巡回が聞いた AI-Router の答えで言います (`up`・`down`・`unknown`・`unavailable`)。道具が出るのは `up` だけです。
- **`router`・`connections` の `state`。** `up` (最近答えた)・`down` (外部 API が答えない)・`unknown` (巡回がまだ聞いていない・`stale_seconds` の間聞けていない)・`refused` (鍵を断られた)・`unavailable` (AI-Router のトークンを結び付けていない・この機械に無い)。AI-Router をどの道でも使わないトークンには `router` が付きません。
- **出さないもの。** AI-Router と外部 API の URL・鍵・結び付けた AI-Router のトークン (とその指紋)・上流のモデルの名前・ほかのトークンの設定。

#### 巡回 (`liveness`)

ターンの初め・`/v1/capabilities`・道具の出し分けは、巡回が最後に聞いたものを読むだけで、AI-Router にも外部 API にも聞きません (C1〜C5 は、ターンの初めに毎回 AI-Router の `GET /v1/capabilities` を読み、AI-Router が黙ると始めが遅れた)。AI-Router に `capabilities` を聞くのは巡回の 1 か所だけです (番人 `ai_routers_capabilities_are_asked_by_the_round_alone`)。

- **AI-Router。** `[router] poll_seconds` (既定 15、1〜3600) ごとに、生きているチャットのトークンに結び付けた AI-Router のトークンのうち、そのトークンのターンが AI-Router を使いうるもの (AI-Router の接続を持つ・AI-Router のサービスを呼ぶ道具を持つ・Web 検索が AI-Router を通る) で、**要求が一度でも読んだもの**だけを、そのトークンで `GET /v1/capabilities` に聞きます。使われていない結び付けと、外部 API だけのトークンの結び付けは聞きません。聞いた答えは AI-Router のトークン (の SHA-256) ごとに持ち、同じ AI-Router のトークンを結び付けたチャットのトークンどうしだけが同じ答えを読みます。結び付けを変える・トークンを取り消すと、次の巡回から対象が変わります。
- **鮮度。** 聞いた答えは `[router] stale_seconds` (既定 45。`poll_seconds` より長く、86,400 以下) の間信じ、その間に 1 度も聞けなければ「分からない」に戻します。**まだ聞いていない・分からない間は、AI-Router のモデルも道具も出しません** (ターンは `503 router_unavailable`)。AI-Router 自身が `unknown` と言うサービス (AI-Router がまだ調べていない) も出しません (C3 は出していた)。AI-Router を使わない構成 (外部 API だけ・`searxng_url` を書いた機械の `web_search`) は巡回の結果を読みません。
- **起こす・待つ。** 巡回がまだ聞いていない結び付けを要求が読むと (起動の後・作ったばかりのトークン・結び付け直した後の最初)、巡回を起こし、1 秒ほどで聞きます。**ターンは、その答えを 2 秒まで待ちます** (ターンの席を取る前に待ち、要求が切れれば待つのもやめる)。来なければ `503 router_unavailable` (`Retry-After: 1`)。`/v1/capabilities` は待たずに「分からない」と答えます。一度でも聞いて答えなかった結び付け (AI-Router が落ちている) は待たず、`Retry-After: 5` です。`router_unavailable` で始まらなかったターンは、トークンの 1 分の数 (`rate_per_minute`) に数えません。
- **断られた結び付け。** AI-Router は、断ったトークンが送り元のアドレスごとに 1 分に 30 を超えると、残りの 1 分はそのアドレス (チャットサーバー、つまり全部のアプリ) に答えません。そこで巡回が AI-Router に断られる数は、**どの 1 分でも 5 まで**にします (そのうち 2 は、前に聞けた結び付けのために残し、まだ聞けていない・前に断られた結び付けは残りの 3 の中でだけ聞く)。断られた結び付けは巡回から外し (ターンは `424 router_token_refused`)、待ち (60 秒から、断られるたびに倍、1 時間まで) の後に**要求が読んだときだけ**聞き直します。結び付け直すと別の結び付けとして聞きます。
- **1 回の巡回の長さ。** 結び付けは、前に聞いてから長いものから順に聞き (一度も聞いていないものが先)、1 回の巡回で 256 まで (残りは次の巡回が先に聞く)。一度に聞くのは、断られる数の残りと 8 の小さい方までです。1 つの問いは 5 秒 (と鮮度の 4 分の 1 の小さい方) で諦め、鮮度の半分を超えて終わる問いは始めずに次の巡回に回します。
- **外部 API。** 生きているトークンが挙げた外部 API の接続に、**AI-Router の巡回とは別の巡回で** (`poll_seconds` ごと)、その鍵でモデルの一覧の道 (`GET /models`) を尋ね、答えたら各モデルの能力を一度に尋ねます (ターンと同じ catalog。1 分は写しを使う)。1 つの接続は 8 秒で切り上げます。結果は `/v1/capabilities` の `connections`・`rows` だけで (鮮度は AI-Router と同じ長さで別に持つ)、ターンは止めません (呼んでみる)。遅い外部 API が AI-Router の答えを古くすることはありません。
- **止まり方とログ。** サーバーが止まると巡回も止まります。ログに出すのは状態とコードと数だけで、トークン・鍵・指紋・アドレスは出しません。断られた結び付け・聞けていたのに答えなくなった結び付けはその都度、起動から一度も答えない結び付けがあれば (1 分続いたとき) その数を、変わったときだけ出します。

### チャットのファイル (C4)

添付の写し・道具が作ったファイル・アプリのツールが会話に渡したファイルを、期限つきで置きます (方針の §4)。モデルは `chat:<id>` で名指し、`run_code` などの道具に渡せます。会話の正本は持たないので、残したいファイルはアプリが自分の置き場に写します。形と返し方は AI-Router の `/v1/files` と同じです (SDK はどちらも同じに読む)。

- **持ち主。** トークンと、要求が名指した利用者です。ファイルの道は見出し `X-AI-End-User` (名前を UTF-8 で percent-encode したもの。`encodeURIComponent`。`%` の無い ASCII の名前はそのまま)、ターンは本文の `end_user` で名指します。名前の決まりはターンと同じです (前後の空白を除いて 1〜256 文字・制御文字なし)。読めない名前は `400 invalid_end_user`。別のトークン・別の利用者・名指さない要求 (アプリ自身) のファイルは、見る・読む・消すのどれでも、無い id と同じ答え (`404 file_not_found`) です。短いトークンは自分の利用者のもので、別の利用者を名指すと `403 end_user_mismatch` です (上の「短いトークン」)。画面から直に呼ぶページは見出しを送れません (CORS で許していない)。
- **容量と期限。** トークンの方針の `files_bytes` が、**トークンの利用者全部を合わせた量**です (利用者を名指し替えても増えない)。1 人の利用者は `files_bytes_per_user` まで (書かなければ `files_bytes`。短いトークンは、その利用者の分を `narrow.files_bytes` でさらに狭められる)。量と数 (`[files] files_per_token`) は、ファイルを記録するのと同じトランザクションで数えるので、同時に置いても超えません。置き場全体の量は、中身の写しの表 (`blobs`) と合計の行 (`files_held`) を同じトランザクションで足し引きして持ちます (書くたびに全部を数え直さない。起動のときに数え直す)。期限は `files_ttl_seconds` (置いたときから)。期限の切れたファイルは誰も読めず、`[files] sweep_seconds` ごとに消します。置き場全体 (`total_mb`) を超えると、置こうとした持ち主自身の古いファイルから消し、ほかの持ち主のものは消しません。
- **送られている途中。** アップロードは、本文を読む前にトークンの席 (`uploads_per_token`) を取ります。multipart の読み手には本文を 64 KiB ずつ渡し、アップロードが読んだ量より 1 MiB 以上先には渡しません (読み手は、パートの見出しの終わりや境界が見つかるまで受けたものを持つので、終わらない見出しで本文の上限まで溜めないため)。パートを読んでいる間は読むまで待ち、見出しを探している間に超えたら `400 invalid_multipart` で終えます。`file` 以外のパートも読んで捨てます。1 つのトークンの送られている途中のものは、合わせてそのトークンの `files_bytes` まで、全部で `spool_mb` までです (超えると `429 uploads_busy`)。`upload_idle_seconds` (既定 60) の間なにも来ないアップロードは `408 upload_idle` で終え、席と量を返します。
- **同じ中身。** 1 人の持ち主の同じ中身は 1 つだけ置き、量も 1 回だけ数えます。持ち主が違えば、同じ中身でも別に置きます (量・置き場の上限・時間から、ほかの持ち主が同じ中身を持っているかを知られないため)。
- **種類と名前。** 種類は中身の先頭で決めます (画像・音・動画・PDF・文字・そのほか)。送られた `Content-Type` は信じず、名前の拡張子は文字のときにどの文字 (`text/csv` など) かを決めるだけです (HTML や SVG は `text/plain`)。名前は表示のためだけで、最後の部分・制御文字と向きを変える文字を除く・200 文字までにします。中身は持ち主と中身のハッシュの名前で置き、名前を道にしません。
- **返し方。** 中身はいつもダウンロード (`Content-Disposition: attachment`、名前は `filename*` で UTF-8) で、`X-Content-Type-Options: nosniff` と `Content-Security-Policy: sandbox` を付けます (開いても何も動かない)。
- **id。** `file_` と 128 ビットの乱数。道具が作ったファイルは、道具が付けた id (UUID など) のままです。
- **上限で断るコード。** `files_not_allowed` (403、`files_bytes` が 0)・`files_full` (507)・`file_too_large` (413、`max_file_mb`。送ると言った長さは信じず、超えた所で切る)・`uploads_busy` (429、`uploads_per_token`・`spool_mb`)。
- **ターンの `input.files`。** 持ち主のファイルの id (`chat:<id>` でもよい)。ほかの持ち主のものは、何も始める前に `404 file_not_found`。ユーザーのメッセージに `chat:<id>` で並べます。画像は、モデルが画像を読めて `[harness] direct_image_input` が真のとき、画像を作り直す子 (`ImageCopies`、SC-25) が作った写しだけをメッセージに付けます。送られたバイトのままは見せません。この子はインストーラが入れるまで無い (I1) ので、今は見せず、モデルには道具で `chat:<id>` を読むよう伝えます。
- **道具が作ったファイル。** バイトが来たときに持ち主のファイルとして置くので、`turn_end.presented_files` や検索のサムネイルが指す id は、ターンが終わっても期限まで読めます。ターンの終わりの `files` の出来事が、作ったファイル (`files`) と、置けなかったファイルの名前 (`not_kept`) を言います。道具は、このターンが作っていない持ち主のファイルを上書きできません。
- **アプリのツールが渡すファイル (G11)。** アプリのツールは、結果 (`HostToolOutcome::Done`) の `files` に、ターンの持ち主のファイルの id を書けます。アプリは、利用者がそのファイルを持ってよいかを確かめてから、ターンの利用者で置きます (SDK の `context.files.upload`)。チャットサーバーは、持ち主のファイルであることだけを確かめます。モデルには `1. "名前" (型, 大きさ bytes) chat:<id>` の行 (名前は JSON の文字列) で伝え、画面には道具の結果の `generated` で渡します。持ち主のものでない id は渡さず、その数をモデルに伝えます。ファイルを渡した結果は、道具が `reads` でなくても「読んだ」と数えます (名前は第三者が付けたものでありうるので、続く Web 検索などは確認を求める)。承認したカードの `Execute` が渡したファイルは、モデルには伝えますが、画面の `generated` には出ません (`operation_done` は状態だけ)。
- **ファイルの置き場の印。** `[files] dir` には `.ai-chat-files` の印のファイルを置きます。中身があって印の無いディレクトリ (運用者の既存のディレクトリを書き間違えたもの) は、何も変えずに起動を断ります。
- **`X-AI-End-User` の綴り。** AI-Router の互換 API の見出しは ASCII の名前をそのまま読み、チャットサーバーのファイルの道は percent-encode を解いて読みます (`a%41` はチャットサーバーでは `aA`、AI-Router では `a%41`)。SDK はいつも `encodeURIComponent` で送ります。
- **アプリが画面に返すとき。** アプリの道 (chat-ui の `attachmentUrl`) で中身を返すときは、上の返し方 (`attachment`・`nosniff`・`sandbox`) のまま返します。本文と型だけを写すと、道具が作った HTML や SVG がアプリのオリジンで動きます。SDK の `ChatBackend.fileContent` の答え (`fileResponse`) と `proxyFile` (Node の `http`) は、型・長さ・範囲を写し、`attachment` (名前は残す)・`nosniff`・`sandbox`・`Cache-Control: private, no-store` を、来たものによらず付けます (間の proxy が落としたり緩めたりしても)。

### つなぎ先 (接続、C2)

モデルは「接続」を通して呼びます (方針の §2・§3)。接続は設定の `[[connections]]` に並べ、チャットのトークンは方針の `connections` に書いた接続だけを使えます。**書いていないトークンは、どのモデルも呼べません** (作ったばかりのトークンは `403 connection_not_allowed`)。

| 種類 (`kind`) | つなぎ先 | モデル | 読み取りの確認 (`confirm_reads`) の既定 |
| --- | --- | --- | --- |
| `ai_router` | `[router]` の AI-Router。互換 API の Anthropic の形 (`POST /v1/messages`) に拡張の見出しを足して呼ぶ。鍵はチャットのトークンに結び付けた AI-Router のトークン | 結び付けたトークンが使える LLM の行と束 (巡回が `GET /v1/capabilities` で聞いたもの。窓・画像・思考と深さ・ツール・死活・公開 API か) | 確認する (AI-Router は呼び出しを別の機械の行にも回す) |
| `openai`・`anthropic` | 外部の API。チャットサーバーが自分で呼ぶ (`llm-wire` の `LlmClient`)。鍵は設定が名指すファイル | 設定の `[[connections.models]]` | 確認しない (運用者が送ると決めた先) |

- ターンの `model` は、トークンの `connections` に書いた順に接続を探し、最初に見つかった接続の行で動きます。ターンの行 (サブエージェントが選べる行も) は、その接続の行だけです。探す途中で接続が失敗しても (AI-Router が答えない・AI-Router のトークンを結び付けていない・断られた)、次の接続を探します。どこにもモデルが無いときに限り、失敗した接続のコードで断ります (`model_not_found` より詳しい)。
- AI-Router の接続は 1 つだけ書けます (`[router]` も結び付ける AI-Router のトークンも 1 つなので、2 つ目は同じ行と同じ席の別名になる)。
- 行は「接続 + 名前」で区別します (`router/gemma`)。確認待ちのカード・承認の覚え・委任のカードは、この形で行を名指すので、AI-Router の行 `gemma` と外部 API のモデル `gemma` を取り違えません。ターンの `model`・`task` の `model_id`・出来事の `row` は名前だけです。
- 外部の API の接続は、利用者のデータが運用者のネットワークの外に出ます。トークンの `connections` に書かない限り使えません。外部の API の鍵は AI-Router に送らず、AI-Router のトークンも外部の API に送りません。
- `confirm_reads` は接続ごとに書けます。緩めるのは運用者の判断です。

AI-Router への要求に足すもの (取り決めは AI-Router の `docs/ai-router.md` の「拡張の見出し」):

| 足すもの | 中身 |
| --- | --- |
| 本文の `metadata.user_id` | ターンの `end_user`。AI-Router は、トークンの中で利用者の間で順に回し、束の前の行を利用者ごとに覚える。見出し `X-AI-End-User` は ASCII だけなので使わない (チャットの利用者の名はどの文字でもよい。決まりは同じ: 前後の空白を除いて 1〜256 文字・制御文字なし) |
| `X-AI-Priority` | ターンの `priority` (`interactive`・`user_job`) |
| `X-AI-Wait-Events: 1` | 行の枠を待つ間の知らせ (`ai_router_wait`) を、ターンの `status` (`slot_wait` の `ahead`、枠を得たら `inference`) にする |
| `X-AI-Prefer-Row` | 前のステップに答えた行 (`X-AI-Row`)。同じ行に続きを頼む。思考の署名は、答えた行に結び付けて返す |
| (送らない) `max_tokens` | AI-Router は行の上限として読む。チャットのステップには上限が無いので、行の既定のまま |

- 読んだ量: AI-Router は `message_start` に 0 を入れ、読んだ量を `message_delta` の `input_tokens` で言います (行のサーバーが終わりに数えるため)。チャットは `message_delta` の値を窓の量 (`context`・`turn_end.context_usage`) にし、ステップの前は見積もりを出します。
- 待つ時間: AI-Router から 900 秒何も届かなければ、そのステップを諦めます (行のモデルを GPU に載せる待ち 600 秒とその読み込みが、AI-Router が黙る最も長い間)。待ちの知らせや流れの断片が届くたびに数え直すので、長い待ちや長い答えは切りません。

- ターンの行: `turn_started.row` は、ターンが動く行として分かっているもの (束なら束の名前、確認待ちのカードの続きならカードの行)、`turn_end.row` は最後に答えた行 (`X-AI-Row`) です。
- 確認待ちのカードは、結果を渡してよい行を名指します (SE-33): 行はその行、運用者のネットワークの中だけの束は束 (どの行が答えても外に出ない)、公開 API の行を含みうる束は答えた行。続きのターンは名指した行で動きます (結び付けたトークンがその行を名前で呼べるなら、名前で呼んで固定する)。固定できないときは、結果を渡さず、もう一度頼むようモデルに伝えます。公開 API の行を含みうる束で、答えた行が分からない (AI-Router が `X-AI-Row` を言わなかった) ときは、カードはどの行も名指さず、結果はどこにも渡りません。公開 API の行を含みうる束では、トークンが行を名前で呼べるなら、最初に答えた行にターンを固定します。
- **公開 API の行を含みうる束で、ターンを固定できない (トークンが答えた行を名前で呼べない) ときは、確認の要る読み取りが使えません。** 次のステップが束の別の行に回りうるので、利用者が行ごとに許した「常に許可」は効かせません。カードを出しても、押した後の続きのターンは答えた行に移れず、結果を渡せません (もう一度頼むよう伝えるだけで、同じカードを繰り返す)。そこで、組み込みの読み取り (`run_code` の入力も) とアプリの読むツール (`reads: true`) は、カードにせずに道具の誤り (運用者ができることを書いた文) で断り、モデルがそれを利用者に伝えます。運用者の手段は 2 つです: 束の行を AI-Router のトークンの `models` に挙げる (答えた行にターンを固定できるようになり、読み取りのカードと「常に許可」が効く)・接続の `confirm_reads` を切る (読み取りを確認しない。運用者の判断)。全部を許す (`approval_mode: full`) は運用者とアプリのどの行にも向けた判断なので、そのまま読みます。固定したターンのサブエージェントは、固定した行と運用者のネットワークの中の行にだけ委任でき、束には委任できません。
- アプリの読むツール (`reads: true`) の「常に許可」の鍵は、結果を見る行を含みます (`host_read:<行>:<アプリ>:<鍵>`。子のカードは親と子の行を `+` でつなぐ)。組み込みの読み取り (`read_tool:<行>:<ツール>`) と同じく、ある行に許した読み取りは、ほかの行 (別の接続の行) ではもう一度聞きます。読まないツールの鍵はアプリの操作そのもので、行によらない (`host:<アプリ>:<鍵>`) ままです。chat-ui は `host_read:` の鍵を、許した会話とモデルの間だけ送ります。
- 同時数: チャットのトークンの `concurrency` (既定 4) を超えるターンは、始めに `429 too_many_running` で断ります。AI-Router は結び付けたトークンの呼び出しを同時に `concurrency` (受けたクラスの分) までしか受けないので、チャットサーバーはその数の席を AI-Router のトークンごとに持ち、呼び出しは席を待ってから送ります (待つ間はターンの `status` が `slot_wait`。ターンを止めると待ちもやめ、AI-Router には何も送らない)。これで、このチャットサーバーの呼び出しが AI-Router の数を超えて途中で断られることは無くなります。ただし、同じ AI-Router のトークンをほかの所 (別のチャットサーバー・AI-Router を直に呼ぶアプリ) でも使うと、AI-Router の数はそちらと分けるので、途中で `429` になりえます。

ターンを始める前に断るコード:

| コード | 状態 | いつ | 待てば直るか |
| --- | --- | --- | --- |
| `connection_not_allowed` | 403 | トークンの方針が接続を 1 つも書いていない | 直らない (運用者が `connections` を書く) |
| `connection_not_configured` | 500 | トークンが書いた接続が、この機械の設定に無い (CLI は設定に無い接続を書いた方針を断るので、トークンを作った後に設定から接続を外したとき) | 直らない (運用者が設定か方針を直す) |
| `router_token_missing` | 403 | AI-Router の接続を探すのに、チャットのトークンに AI-Router のトークンを結び付けていない | 直らない (`token set-router-token`) |
| `router_token_refused` | 424 | 巡回で AI-Router が結び付けたトークンを断った。待ち (60 秒から倍々で 1 時間まで) の後に要求が読むまで聞き直さず、その間は同じコードで断る (上の「巡回」の「断られた結び付け」)。結び付け直すと、新しい結び付けとして聞く | 直らない (結び付け直す) |
| `router_unavailable` | 503 (`Retry-After: 1`・`5`) | 巡回がまだ聞いていない結び付けで、2 秒待っても答えが来なかった (1。巡回を起こした) か、AI-Router が答えない・`[router] stale_seconds` の間答えていない (5)。トークンの 1 分の数には数えない | 直る |
| `model_not_found`・`model_down` | 404・503 | トークンの接続のどこにもモデルが無い・落ちている。どこにも無く、探す途中で失敗した接続があれば、`model_not_found` でなくその接続のコード (上の 3 つ) | `model_down` だけ直る |
| `too_many_running` | 429 (`Retry-After: 1`) | トークンのターンが `concurrency` だけ走っている | 直る |
| `busy` | 429 (`Retry-After: 5`) | `[turns] max_running` のターンが走っている | 直る |

ターンの途中の失敗 (`error` の `turn_failed`) は、AI-Router が断ったコード (`HTTP 503 rows_busy` など。流れの途中の `event: error` も同じ) を言い、AI-Router の `message` とアドレスは言いません。

### 設定 (`/etc/ai-chat/ai-chat.toml`)

設定はこのファイルとデータベース (`chat.db`) だけで、サーバー自身のコードは環境変数を読みません。環境変数から読むのは、設定を読む前に決まるログの 2 つだけです (基盤 `ai-chat-base` の `logging`): `AI_CHAT_LOG` (絞り。`EnvFilter` の書き方で、無ければ `info`) と `AI_CHAT_LOG_FORMAT` (`json` なら JSON、ほかは人の読む形)。`RUST_LOG` も、HTTP の proxy の変数 (`HTTP_PROXY`・`HTTPS_PROXY`・`ALL_PROXY`・`NO_PROXY`) も読みません。全部の鍵と既定値は `apps/backend-rs/server/src/config.rs` の冒頭にあります。

変換の子 (ffmpeg・yt-dlp) と stdio の MCP の子の利用者と置き場は、チャットのものです (`ai-chat-base` の `setup_constants`。AI-Router と同じ機械に入れても重ならない): 変換の子は利用者 `ai-chat-convert` を土台に、作業場所ごとの uid (3,100,000〜3,104,095) で `/var/lib/ai-chat-convert` の下に、MCP の子は利用者 `ai-chat-mcp` (家 `/var/lib/ai-chat-mcp`) で動きます。どれもチャットのインストーラ (I1) が作ります。変換の子の uid は AI-Router の loopback の規則の外なので、インストーラが同じ規則 (`meta skuid 3100000-3104095 oifname != "lo" drop`) を書くまでは、yt-dlp の道具 (`[turns] yt_dlp`) を切っておくか、運用者が規則を手で足します。変換の利用者の無い機械では、root でも ffmpeg と yt-dlp の道具は出ません。

`run_code` の入れ物は、チャットサーバーでなく、サンドボックスの仲立ち (`ai-chat-sandbox-broker`、ユニット `ai-chat-sandbox-broker.socket`・`.service`、K2、[docs/AI/prs/chat-product-split-k2-2026-11-08.md](../docs/AI/prs/chat-product-split-k2-2026-11-08.md)) が動かします。docker の socket に触れることは root と同じ力を持つことなので、チャットサーバーには渡しません。チャットサーバーは仲立ちの socket (`[harness.sandbox] broker`、既定 `/run/ai-chat-sandbox-broker.sock`) に「このコードを、この入力で、この上限で」と頼むだけです。仲立ちは root で動き、docker の socket を持つので、破られれば root と同じです。守りは、要求の型が小さいこと (コード・入力・8 つの上限だけ) と、`docker run` の引数が全部仲立ちの決めたものであることです。仲立ちは頼んだ利用者を確かめ (socket はグループ `ai-chat-sandbox-clients` の 0660、加えて `SO_PEERCRED` で `/etc/ai-chat/sandbox-broker.toml` の `clients`)、像 `ai-chat-code-sandbox:1` を gVisor (docker のランタイム `runsc`、docker が `--oci-seccomp` を渡すもの) で、決まった制限 (ネットワーク無し・読み取り専用の根・`nobody`・権限無し・docker の seccomp・メモリ・CPU・タスクの数・`/tmp` と作業場所の大きさ) で動かします。書ける場所は、作業場所と `/tmp` のほかに docker の `/dev/shm` (64 MiB) があります。要求は像も旗も場所も名指せず、上限は仲立ちの `[max]` を超えると断られます (どの欄かを言う)。同時に動く入れ物の数も仲立ちの `concurrent` で絞ります。仲立ちが無い機械、docker か gVisor か像が無い機械、docker が runsc に `--oci-seccomp` を渡さない機械では、`run_code` は出ません (チャットサーバーが 30 秒ごとに仲立ちに聞く。仲立ちも、その機械では実行を断る)。docker を直に呼ぶ道は無く、番人 `only_the_sandbox_broker_reaches_docker` が見張ります。入れ物は、ラベル `ai-chat.run-code=1` と名前 `ai-chat-code-<run_id>` を持ち、作業場所は仲立ちの `runs_dir` (既定 `/run/ai-chat-sandbox`) の `ai-chat-code-<run_id>` です。仲立ちは、起動のときと `sweep_seconds` (既定 300 秒) ごとに、走っていない実行の入れ物と作業場所を消します (このラベルと接頭辞だけを見る)。チャットサーバーが落ちると、仲立ちは繋がりが切れた実行の入れ物をその場で止めます。仲立ちが落ちたときの受け皿は、次に仲立ちが起きたときの掃除です (`Restart=on-failure` の 5 秒・チャットサーバーの 30 秒ごとの問いでソケットから起きる・機械の起動)。入れ物の中の `timeout` (実行の時間の上限と 15 秒) は、ただ回り続けるだけのコードを終わらせますが、悪意のあるコードには効きません (gVisor では中から PID 1 の `timeout` を SIGSTOP で止められる)。stdio の MCP の子に隠す場所を渡す変数は `AI_CHAT_MCP_HIDE` で、チャットサーバー自身は読みません (子のシェルが読んで消します)。

```toml
[server]
listen   = "127.0.0.1:8710"    # 必須
data_dir = "/var/lib/ai-chat"  # 既定。chat.db (トークン・確認待ちのカード) を置く
hide_paths = []                # 変換の子と MCP の子から、ほかに隠す場所

[router]                       # 接続 ai_router が呼ぶ AI-Router
url = "http://127.0.0.1:8700"
poll_seconds = 15              # 巡回が、結び付けた AI-Router のトークンが使えるものを聞く間隔 (既定。1〜3600)
stale_seconds = 45             # 聞いたものを信じる間 (既定。poll_seconds より長く、86400 以下)。過ぎると「分からない」

[[connections]]                # 接続の表。トークンは方針の connections に書いたものだけを使う
name = "router"
kind = "ai_router"             # 1 つだけ"
# confirm_reads = true         # 既定: 読み取りはクリックを待つ

[[connections]]
name = "cloud"
kind = "anthropic"             # か "openai" (OpenAI 互換)
url = "https://api.anthropic.com"
api_key_file = "/etc/ai-chat/keys/cloud"   # 起動のときに読む。下の「外部 API の鍵のファイル」
[[connections.models]]
id = "claude"                  # ターンの model に書く名前
model = "claude-sonnet-4-5"    # API の名前
context_length = 200000        # 任意: 窓・画像・思考と深さ (API のサーバーが言わないとき)

[turns]                        # code_sandbox・http_request・host_call_seconds・card_ttl_seconds・max_running ほか
yt_dlp = false                 # yt_dlp_* (下の「サーバー自身の道具」)
# yt_dlp_program = "/opt/ai-chat/yt-dlp/bin/yt-dlp"   # 既定: yt-dlp、次に python3 -m yt_dlp
media_runs = 2                 # ffmpeg と yt-dlp を同時に動かす数 (この機械で)
media_runs_per_token = 1       # 1 つのトークン (利用者全部) で
[harness]                      # searxng_url (書くと web_search はこの SearXNG を直に呼ぶ)・mcp_servers・sandbox・trace ほか

[files]                        # チャットのファイル (どれも任意。下は既定)
dir = "/var/lib/ai-chat/files" # 既定は data_dir の files
total_mb = 10240               # 置き場全体
max_file_mb = 512              # 1 つのファイル
files_per_token = 10000        # 1 つのトークンのファイルの数 (利用者全部で)
uploads_per_token = 4          # 1 つのトークンが同時に送れる数
# spool_mb = 2048              # 送られている途中のもの全部 (既定は max_file_mb の 4 つ分)
upload_idle_seconds = 60       # なにも来ないアップロードを終えるまで
sweep_seconds = 60             # 期限の切れたものを消す間隔
```

外部 API の鍵のファイル (`api_key_file`) は、起動のときに次を満たさなければ起動を断ります: 通常のファイル (ディレクトリ・FIFO・デバイスは断る)・**持ち主以外が読めるファイルは断る** (グループもほかの人も読み書きできない、`chmod 600`)・持ち主がサーバーの実行利用者か root・64 KiB 以下 (読む前に見る)・中身は印字できる ASCII の鍵 1 つ。シンボリックリンクはたどり、たどった先のファイルを確かめます (開いた 1 つのファイルを確かめて読むので、確かめた後に差し替えられない)。

### トークンと方針

チャットのトークン (`aic_…`) は、`chat.db` にハッシュだけを残します。方針は JSON で、方針の §3 のうちチャットの欄だけを持ちます。AI-Router の欄 (`models`・`services`・`external_providers`・クラス、クラスごとの同時数) を書くと断られます。それは結び付けた AI-Router のトークンの方針です。

| 欄 | 既定 | 中身 |
| --- | --- | --- |
| `connections` | 無い | 使ってよい接続 (`[[connections]] name`)。ターンの `model` はこの順に探す。書いていないトークンはモデルを呼べない。外部の API の接続は、ここに書かない限り使えない。設定に無い接続を書いた方針は、CLI (`token create`・`set-policy`) が断る |
| `concurrency` | 4 | 同時に走るターンの数 (続きのターンも)。超えると始めに `429 too_many_running`。AI-Router への呼び出しの数ではない: 1 つのターンもサブエージェントで同時に何本も呼び、同じ AI-Router のトークンを結び付けたほかのチャットのトークンとも席を分ける。席が足りなければ呼び出しは席を待つ (上の「同時数」) |
| `concurrency_per_user` | 2 (`concurrency` が小さければその数) | そのうち 1 人の利用者のターン (短いトークンのターンと、アプリのトークンが `end_user` を名指すターン) が同時に走る数。`concurrency` 以下 (超える方針と 0 は断る)。超えると、その利用者だけが始めに `429 too_many_running`。利用者を名指さないターン (アプリ自身) は `concurrency` だけで数える。1 人の画面がトークンの席を全部取らないため |
| `tools` | 何も無い | `providers` (`builtin:web`・`builtin:media`・`builtin:generate`・`builtin:code`・`builtin:agent`・`mcp:<サーバー>`) の on/off と、`tools` のツールごとの off。書いていない組み込みの提供元は off なので、作ったばかりのトークンは組み込みツールを使えない。ほかの名前 (`builtin:files` など) を書いた方針は断る |
| `mcp_servers` | 無い | 使ってよい `[harness.mcp_servers]` のサーバー (`tools.providers` で `mcp:<サーバー>` を `false` にすると外れる) |
| `skip_confirmation` | `false` | `approval_mode: full` と `always_allow` を許すか (RS-2) |
| `rate_per_minute` | 600 | 1 分に始められるターンの数 (短いトークンのターンも数える)。1 分に作れる短いトークンの数も同じ数 (ターンとは別に数える) |
| `cors_origins` | 無い | 画面から直に呼んでよいオリジン (短いトークンは、これかその一部) |
| `session_tokens_per_user` | 32 | 1 人の利用者が持てる、期限の来ていない短いトークンの数 (上の「短いトークン」) |
| `files_bytes`・`files_ttl_seconds` | 0・3600 | チャットのファイル (上の「チャットのファイル」)。量はトークンの利用者全部を合わせたもの。0 は置かない (アップロードは `403 files_not_allowed`、道具の作ったファイルは `not_kept`) |
| `files_bytes_per_user` | `files_bytes` | 名指した 1 人の利用者が置ける量。`files_bytes` 以下 (超える方針は断る)。トークン自身 (利用者を名指さない要求) は `files_bytes` |
| `admin` | `false` | 管理の API と画面 (P3) |

#### 組み込みツールの 4 段

組み込みツールは 4 段で絞ります (方針の §3)。下の段は、上の段が許した中でだけ狭めます。広げることはできません。型と関数は `ai-host-contract` の `tool_policy` にあります (AI-Router の `ai-contract` の `tool_policy` は読みません。番人 `the_chat_reads_the_tool_policy_of_its_own_contract`)。

| 段 | 置き場 | 中身 |
| --- | --- | --- |
| 1. 機械 | 設定と AI-Router | `[turns] code_sandbox` (`run_code`。サンドボックスの仲立ちが、走らせられると最後に言ったときだけ)・`http_request`・`yt_dlp` (`yt_dlp_*`)・`[harness] web_search` (`web_search` のスイッチ。切ればどの道も無い) と `searxng_url`・`[harness.mcp_servers]` と各サーバーの `allowTools`・`denyTools`。AI-Router のサービスを呼ぶ道具 (下の「サーバー自身の道具」と、AI-Router を通す `web_search`) は、結び付けた AI-Router のトークンがそのサービスを使えて、AI-Router が `up` と言うときだけ出す。巡回が聞いた `GET /v1/capabilities` で決める (`Reachability::router_service`。まだ聞いていない・AI-Router がまだ調べていないものは出さない) |
| 2. アプリ | チャットのトークンの `tools`・`mcp_servers` | 上の表 |
| 3. 利用者 | 短いトークンの `narrow.tools`・`narrow.mcp_servers` | トークンと同じ形。両方が持つものだけが残る。トークンが持たないものを on にした要求は、短いトークンを作らずに断る (`400 narrowing_widens`。`ToolAccess::narrow`) |
| 4. ターン | 要求の `builtin` | 提供元 (`builtin:web`・`mcp:<サーバー>`) かツールの名前の一覧。書かなければ上の段の全部、空の一覧は何も無し。ツールの名前だけを書くと、その提供元のほかのツールは出ない。MCP のツールの名前 (`mcp__<サーバー>__<ツール>`) は、機械の MCP の層の名前の表で、どのサーバーのツールかを読む (名前の中のサーバーの部分は設定の名前を安全な形にしたもので、2 つのサーバーが同じ形になりうるため。表に無く、どのサーバーとも決まらない名前は出さない)。知らない名前 (提供元の形でない・表に無いツール・`builtin:files` など・この機械のどのサーバーにも無い MCP のツール) は、ターンを始める前に `400 invalid_builtin` で断る |

- アプリのツール (ターンの `tools`) は 4 段の外です。アプリが渡すかどうかで決まります。
- `tool_search` は、出した道具の定義を読み込むだけの道具なので、方針では外れません (後で読み込む道具が無ければ出ません)。

結び付ける AI-Router のトークンは秘密です。`chat.db` にそのまま置き (送るため)、一覧にもログにも出しません。

データの置き場は 0700、`chat.db` (と `-wal`・`-shm`) は 0600、チャットのファイルの置き場 (`[files] dir`) とその中のディレクトリは 0700 で中のファイルは 0600 です。起動のとき (と CLI がデータベースを開くとき) に合わせ直します。広い mode で作られていれば狭め、ほかの利用者の持ち物なら起動を断ります。ファイルの置き場は、起動のときに、途中で止まったアップロードの一時ファイル・行の無い中身・中身の無い行を消します。変換の子と MCP の子からは、データの置き場とファイルの置き場を隠します。期限の切れた確認待ちのカードは、1 分ごとに `chat.db` から消します。

### サーバー自身の道具 (メディア・生成・yt-dlp、C3)

チャットサーバーが自分で動かす組み込みツールです (方針の §3 の提供元の表)。モデルと GPU の仕事は AI-Router のもので、道具は AI-Router の公開の API (`ai-router-client`) を、チャットのトークンに結び付けた AI-Router のトークンで呼びます。変換とフレームはこの機械の ffmpeg、`yt_dlp_*` はこの機械の yt-dlp です。どれも定義を省いた道具で、`tool_search` で読み込まれます。

| 道具 | 提供元 | 出す条件 (機械の段) | 中身 |
| --- | --- | --- | --- |
| `media_transcript` | `builtin:media` | AI-Router の `whisper`・AI-Router の仮置きの量 | 文字起こし (時刻つき)。`POST /v1/audio/transcriptions` |
| `view_image` | `builtin:media` | 画像を作り直す子 (I1 まで無い) | 画像の写しをモデルに見せる (SC-25) |
| `video_frames` | `builtin:media` | ffmpeg を封じ込めて動かせること (下) | 動画の時刻 (最大 6) のフレームを JPEG のファイルにし、モデルにも見せる |
| `ffmpeg_convert` | `builtin:media` | 同上 | 音声・動画・画像の形式の変換 |
| `image_upscale` | `builtin:media` | AI-Router の `upscale`・仮置きの量 | 高解像度化 (`POST /v1/jobs` の `upscale`) |
| `separate_audio` | `builtin:media` | AI-Router の `separation`・仮置きの量 | 音源の分離 (`separation`) |
| `generate_image` | `builtin:generate` | AI-Router の `image-gen` | 画像の生成 (`POST /v1/images/generations`。画像は答えの中で返り、AI-Router の仮置きを使わない) |
| `generate_music` | `builtin:generate` | AI-Router の `music` の `music-gen` の行・仮置きの量 | 曲 (と楽譜) の生成 (`music`、`engine: music-gen`) |
| `generate_music_turbo` | `builtin:generate` | AI-Router の `music` の `yue2-turbo` の行・仮置きの量 | YuE2-Turbo の曲 (2 本も)。`engine: yue2-turbo` |
| `cover_music` | `builtin:generate` | AI-Router の `music` の `yue2-turbo` の行・仮置きの量 | カバー (`cover`) |
| `yt_dlp_info`・`yt_dlp_search` | `builtin:web` | `[turns] yt_dlp`・yt-dlp を封じ込めて動かせること | 動画のページを調べる・動画サイトを検索する。会話が何かを読んだ後は確認のカード (結果は外のデータで、カードの行にだけ渡る) |
| `yt_dlp_download`・`yt_dlp_download_search` | `builtin:web` | 同上 | 動画か音声をダウンロードしてファイルにする (URL で・検索の最初の 1 本で)。いつも確認のカード |

- **出す条件。** 上の機械の段に加え、ファイルを作る道具は持ち主の量 (`files_bytes`) が 0 なら出しません。「仮置きの量」は、結び付けた AI-Router のトークンの `files_bytes` が 0 でないこと (入力と出力が AI-Router の仮置きを通るため)。そのうえでトークン・短いトークン・要求の `builtin` が絞ります (4 段)。出すときと呼ぶとき (クリックしたカードを動かすときも) に同じことを確かめるので、AI-Router のサービスが落ちている間にクリックしたカードは動かず、もう一度押せます。アプリのツールは、サーバー自身の道具の名前を、出しているかどうかによらず使えません (`400 host_tool_name_taken`)。
- **ファイル。** 道具の入力は会話のファイル `chat:<id>` で、ターンの持ち主のものだけを見つけます (別のトークン・別の利用者のものは「見つかりません」で、AI-Router には何も送らない)。AI-Router を呼ぶ直前に AI-Router の仮置き (`POST /v1/files`) にディスクから流して上げ、結果は持ち主のファイルとして置き場に取り込み、AI-Router の分 (上げたファイル・ジョブとその出力) を消します。ターンを止めたとき (確認のカードから動いている道具も、止めると落とす) も消します。消し損ねたものは、AI-Router のトークンの期限で消えます。作ったファイルはモデルに `chat:<id>` で伝え、道具の行の `generated` で画面に出し、ターンの `files` で言います。会話のファイルを入力にした道具 (変換・高解像度化・分離・カバー) の呼び出しは「読んだ」と数えます (続く Web 検索は確認を求める、SC-51)。
- **上限。** 道具が作るファイルは、書いている間から持ち主の量と 1 つのファイルの上限 (`[files] max_file_mb`) までです。ffmpeg には `-fs` で伝え、超えて書けば止めます。AI-Router から取る出力は、届くそばから数えて超えたら断ります。ffmpeg と yt-dlp は `media_runs`・`media_runs_per_token` の数まで同時に動かし、ffmpeg は 30 分、yt-dlp は 1 時間 (調べる・検索するは 2 分) で止めます。ジョブは 1 時間まで待ちます。AI-Router を呼ぶ道具は、ターンのモデルの呼び出しと同じ AI-Router のトークンの席を取ります (ジョブは終わるまで。AI-Router は走っているジョブもトークンの同時数に数える)。
- **ffmpeg と yt-dlp の子。** どちらも変換の子として、自分の利用者・空の環境・自分の作業場所で動きます。ffmpeg はネットワークを持たず、入力と出力は記述子で受けます。入力は変換の子の入力の守り (`Converter::ffmpeg_input`: ほかのファイルやアドレスを開く demuxer (concat・HLS ほか) を使わず、`fd` の protocol だけ) を通すので、ほかのファイルを名指すファイルは、名指したものを読みません。サーバーが ffmpeg を名指すのは `run_ffmpeg` の 1 か所だけです (番人 `ffmpeg_starts_in_one_place_through_the_input_guard`)。**この封じ込め (専用の利用者・空のネットワークの名前空間・データの置き場が見えない) が効くのは、チャットサーバーが root で動くときだけです** (root でなければ、子はサーバー自身の利用者のまま動き、`chat.db` も見える)。そこで、root でないチャットサーバーは ffmpeg と yt-dlp の道具 (`video_frames`・`ffmpeg_convert`・`yt_dlp_*`) を出しません。yt-dlp は、公開アドレスの 80/443 だけを通す中継 (egress proxy) を通してだけ外へ出ます。URL は先に公開の http/https かを確かめ、モデルの URL と検索語は `--` の後の 1 つの引数で渡し (オプションにならず、シェルも読まない)、ダウンロードは yt-dlp が自分で HTTP(S) か HLS で取る形式だけにします。
- **伝えること。** モデルには AI-Router のコードだけを伝えます (`AI-Router でできませんでした (files_full)`)。コードとして受けるのは、小文字・数字・`_` の 64 文字までのものだけで、ほかは状態 (`http_429`) かチャットの言葉 (`job_failed`) にします (壊れた AI-Router がアドレスや文を入れても渡さない)。ジョブの `warnings` の文は渡さず、件数だけを伝えます。AI-Router の `message`・アドレス・ファイルの名前と中身・URL・検索語は、ログにも出しません。
- **AI-Router が言うこと。** 結び付けた AI-Router のトークンが使えるものは、巡回が聞いたものを、そのターンが AI-Router を使いうるとき (モデルが AI-Router の接続にありうる・AI-Router のサービスを呼ぶ道具が出うる・Web 検索が AI-Router を通る) だけ読みます (上の「巡回」)。ターンは AI-Router に聞きません。外部 API のターンで、AI-Router の道具を 1 つも出せないトークンは、巡回が聞いていなくても止まりません。

#### Web 検索 (`web_search`)

運用者のスイッチ `[harness] web_search` (既定 `true`) を切れば、どの道の Web 検索も出さず、呼ばれても動きません。入っていれば、`[harness] searxng_url` を書いた機械は、いつもその SearXNG を直に呼びます (AI-Router を使わない構成)。書いていなければ、結び付けた AI-Router のトークンが `search` を使えて答えるとき、AI-Router の `POST /v1/search` を通します (ページと SafeSearch の欄は無く、SearXNG の既定)。どちらでも、結果の画像のサムネイルはチャットサーバーが egress proxy (公開アドレスだけ) を通して取ります (AI-Router は結果の URL に取りに行かない)。

モデルに渡す要約は、どちらの道でも同じ読み方で作ります (C7)。SearXNG の答え (`answers`) は文 (固定の版ではオブジェクトの `answer`、古い版では文字列) と出どころの URL を 3 つまで (240 字)、情報の箱 (`infoboxes`) は題 (固定の版では `infobox`) と本文とページを 3 つまで (題 120 字・本文 220 字)、ほかの検索の語の候補 (`suggestions`) は文字列を 5 つまで (160 字) です。数と長さは AI-Router の `/v1/search` と同じです。外のサイトの文なので、タグを除き、制御文字を空白にします。URL は `http`・`https` の絶対 URL (2,048 字まで、空白と制御文字なし) だけを渡し、そうでない結果は渡しません。AI-Router を通すときは、`ai-router-client` の `search_answer` で答え・情報の箱・候補も受けます。訂正 (`corrections`) と答えなかったエンジンは、AI-Router が返さないので、機械の SearXNG を直に呼ぶときだけ要約に出ます。

### 管理の CLI

```bash
ai_chat --config /etc/ai-chat/ai-chat.toml token create --name app --policy policy.json --router-token router-token.txt
                                                     # 標準出力にトークンだけを 1 回出す
ai_chat token set-policy <id|名前> --policy policy.json
ai_chat token set-router-token <id|名前> router-token.txt   # 結び付ける AI-Router のトークンを替える
ai_chat token list                                   # 状態・結び付けの有無・接続・ターンの数 (全部/1 人)・ファイルの量 (全部/1 人)・on の提供元
ai_chat token revoke <id|名前>                        # 次の要求から断る (短いトークンも全部)。走っているターンも止まる
ai_chat token rotate-session-key                     # 短いトークンの鍵を新しくする。前の短いトークンは全部、次の要求から断る
ai_chat serve
```

ファイルの代わりに `-` で標準入力から読めます (1 つのコマンドで 1 つまで)。AI-Router のトークンは、`ps` に出ないよう、引数でなくファイルで渡します。トークンは id (16 進 12 桁) でも名前でも指せます。16 進 12 桁の名前は付けられないので、2 つを取り違えることはありません。

## AI-Router の木から読んでよいもの

`chat/` が AI-Router の木から読むのは、次の 4 つだけです (D1 のあとは AI-Router の Release の資産になります)。

| 読むもの | いまの読み方 |
| --- | --- |
| `ai-contract`・`ai-router-client`・`llm-wire` | Cargo の path 依存 (`../../../../apps/backend-rs/…`) |
| `@sskrc/ui-kit` | `chat/package.json` の `pnpm.overrides` が、AI-Router の `vendor/ui-kit/` の tarball を `file:../vendor/…` で名指す |

一時の例外は、外れる段の名前つきで番人の試験に並べてあります。

- Rust: `chat/apps/backend-rs/harness/src/guards.rs` の `the_chat_reads_only_the_crates_it_is_allowed_of_ai_router` (workspace の全部のクレートを読む。B1 から一時の例外は無い。型の書き出し先は `chat/apps/chat-types` で、AI-Router の木には書かない)。`ai-contract` の `tool_policy` は名指さない (組み込みツールの方針はチャットの `ai-host-contract` の `tool_policy`、同じファイルの `the_chat_reads_the_tool_policy_of_its_own_contract`)。`ai-router-core` はどの部品も名指さず、順番待ちの部品 (`arbiter`・`llm_slots`・`row_choice`・`gpu_group`・`ai_backends`・`llm_bundles`・`ai_service_client`) と表の行 (`config`) は基盤 `ai-chat-base` を通しても名指さない (同じファイルの `the_chat_names_none_of_ai_routers_queue`。workspace の全部のクレートのソースを Rust の字句で読むので、`use` のまとめ・別名 (ほかのファイルで付けたものも)・マクロの中も見つけ、文字列とコメントは見ない)。基盤は AI-Router のクレートにもチャットのクレートにも頼らず、環境変数はログの 2 つだけを読む (`base/src/guards.rs`)。AI-Router から写した基盤のうち、ずれて困るもの (`http`・`egress_proxy`・`scratch`・`converter*`) は、AI-Router と同じ本文の試験を、ffmpeg の入力の守り (`DEMUXERS`・`LEFT_OUT`・`fd_input_args`) と変換の子の seccomp の表は宣言そのものを、指紋で固定している (同じファイルの `the_tests_shared_with_ai_routers_copies_keep_their_bodies`・`the_declarations_shared_with_ai_routers_copies_keep_their_text`。AI-Router の [repo-split-2026-11-02.md](../docs/AI/prs/repo-split-2026-11-02.md) の「ずれの恐れがある写し」)。チャットサーバーは AI-Router の `router` のクレートに頼らない (`server/src/guards.rs` の `the_server_is_not_ai_routers`)。
- 画面: `chat/apps/chat-ui/src/__tests__/chatWorkspaceBoundary.test.ts` (AI-Router の型 `@sskrc/ai-router-types` は読まない。SDK の短いトークンの型は C5 から `@sskrc/chat-types/sessionTokens`。`chat/` の外へ出る相対 import は無い)。

## 組む・試す

README.md の「組む・試す」に同じコマンドがあります。

```bash
cd chat/apps/backend-rs
cargo test --workspace --locked --all-features
cargo clippy --workspace --all-targets --all-features --no-deps --locked -- -D warnings

cd chat && corepack pnpm install --frozen-lockfile     # 先に AI-Router の vendor/ui-kit/ に tarball を置く
```

`run_code` の入れ物を起こす試験 (ハーネスの `code_sandbox_tests.rs`、仲立ちの掃除の試験) は、root・docker・runsc (`--oci-seccomp` つき)・像が揃った機械でだけ動き、ほかでは `skipped: <理由>` で戻ります。試験は自分の仲立ちを同じプロセスに立て、その入れ物と作業場所は試験の名前 (ラベル `ai-chat-test.run-code=1`・接頭辞 `ai-chat-test-code-`) を持つので、動いている仲立ちのある機械の root で流しても、互いの入れ物を消しません (掃除の試験は、チャットの名前の入れ物が残ることも見る)。

AI-Router のサーバー (`apps/backend-rs/router`) の `turns` は、A1 まで、C2 の前のハーネスと host-contract の凍った写し (`apps/backend-rs/router/turns-frozen/`) を読みます。`chat/` のクレートは AI-Router の workspace に読まれません。`ai-host-contract` は、AI-Router の Release に `v0.3.0` から入りません (`v0.2.0` までは crate の tarball に入っていた)。チャットのリポジトリ (`sskrc/ai-chat`) の Release が配ります。
