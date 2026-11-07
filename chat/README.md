# chat/

チャット (エージェントのループ・組み込みツール・MCP・画面の部品・サーバー用の SDK) の木です。**別のリポジトリ `sskrc/ai-chat` の根に当たります。** いまは AI-Router の中にあり、D1 でリポジトリを分けるときに `git filter-repo` でここを根にして移します。方針と段は [docs/AI/plan/open/chat-product-split-2026-11-07.md](../docs/AI/plan/open/chat-product-split-2026-11-07.md) (§6 に木の形・分ける手順)、この木を作った段 (C0) の記録は [docs/AI/prs/chat-product-split-c0-2026-11-07.md](../docs/AI/prs/chat-product-split-c0-2026-11-07.md) です。

## 木

```
chat/
  apps/
    backend-rs/              Cargo の workspace (自分の Cargo.lock)
      harness/               ai-harness: ループ・確認待ち・ask_user・サブエージェント・run_code・http_request・MCP
      host-contract/         ai-host-contract: 呼び手が読み書くもの (道具・出来事・失敗)
      server/                ai-chat-server (バイナリ ai_chat): チャットサーバー。ターン API・チャットのトークン・管理の CLI
    chat-types/              ts-rs の型 (パッケージ名 @sskrc/chat-types。ターンの出来事・呼び手のツール・組み込みツールの表・チャットが呼び手から読む答え・ジョブの行。Rust の試験が書く)
    chat-ui/                 画面の部品 (<ai-chat>。パッケージ名 @sskrc/chat-ui)
    chat-sdk-ts/             サーバー用の TypeScript の SDK (パッケージ名 @rag-system/ai-router-sdk)
    example-minimal-chat/    組み込みの最小の例
    e2e-kit/                 台本の Chrome の道具 (apps/e2e-kit の写し。chat-ui と最小の例の確認が読む)
  deploy/
    code-sandbox/            run_code の像 (Dockerfile・uv のプロジェクト)
    yt-dlp/                  yt-dlp の版 (uv のプロジェクト)
  package.json・pnpm-workspace.yaml・pnpm-lock.yaml   pnpm の workspace (apps/*)
```

これから増えるもの (`client/`・`base/`・`chat-admin/`・`setup/`) は、方針の段 (B1・P3・I1 ほか) で置きます。名前 (`@rag-system/ai-router-sdk`・`@rag-system/example-minimal-chat`) は P2、G5 が替えます。

## チャットサーバー (`ai-chat-server`、バイナリ `ai_chat`)

アプリにチャットを組み込むためのサーバーです (方針の §1)。アプリはターン API を呼び、ターンごとに自分のツールを渡します。チャットサーバーはハーネスのループを動かし、アプリのツールの呼び出しを、アプリが開いた流れ (SSE) に `host_tool_call` として出します。アプリは結果を `POST /v1/turns/{id}/host-results` で返します。会話は保存しません。ターンが足したもの (`transcript_append`) をアプリが持ち、次のターンの `messages` で返します。

C1 で AI-Router のターン API (`apps/backend-rs/router/src/turns`) から写しました。AI-Router の側は A1 まで残ります。URL・要求・応答・出来事の名前・誤りのコードは AI-Router のものと同じなので、SDK と chat-ui は、つなぎ先を替えるだけで使えます (P2)。

### API

| URL | 中身 |
| --- | --- |
| `GET /healthz` | トークンなしで答える (`{"status": "ok", "version": …}`) |
| `POST /v1/turns` | ターンを動かし、出来事を SSE で流す (`x-turn-id`) |
| `GET /v1/turns/{id}/stream?after=` | つなぎ直す。`after` の番号より後の出来事と、これから来るもの。終わったターンは 10 分残る |
| `POST /v1/turns/{id}/host-results` | アプリのツールの結果 (`call_id`・`outcome`) |
| `POST /v1/turns/{id}/decisions` | 確認待ちのカード・`ask_user` への答え。続きのターンを流す |
| `POST /v1/turns/{id}/stop` | 走っているターンを止める |
| `GET /v1/capabilities`・`GET /v1/models` | まだ無い (C6)。`501 not_yet` |
| `POST /v1/session-tokens` | まだ無い (C5)。`501 not_yet` |
| `/v1/files`・`/v1/files/{id}`・`/v1/files/{id}/content` | まだ無い (C4)。`501 not_yet`。ターンの `input.files` も `501 not_yet` |

`/healthz` のほかは、`Authorization: Bearer <チャットのトークン>` が要ります。AI-Router のトークンでは通りません。

### 今のつなぎ先 (C2 まで)

- モデルは AI-Router に頼みます。どの AI-Router のトークンで頼むかは、チャットのトークンごとに運用者が結び付けます (方針の §2)。
- ターンの初めに、結び付けたトークンで AI-Router の `GET /v1/capabilities` を読み (`ai-router-client`)、頼まれたモデル (LLM の行の id か束の名前) があるか、動いているかを見ます。
- モデルは、AI-Router の互換 API の OpenAI の形 (`/v1/chat/completions`) で呼びます。窓・画像・思考は、AI-Router が capabilities で言う値を使います。
- アプリのツールのうち読むもの (`reads`) の結果は、AI-Router がどこにあっても、利用者のクリックを待ってからモデルに渡します (SR-25)。呼び出しがどの行に回るかは AI-Router が決め、別のノードや公開 API の行もあり得るためです。
- C2 で、接続の表・Anthropic の形・拡張の見出し (`X-AI-End-User`・`X-AI-Prefer-Row`・`X-AI-Wait-Events`) に替わります。読み取りの確認も接続ごとに決めます。

ターンを始める前に断るコード:

| コード | 状態 | いつ | 待てば直るか |
| --- | --- | --- | --- |
| `router_not_configured` | 500 | 設定に `[router]` が無い | 直らない (運用者が書く) |
| `router_token_missing` | 403 | チャットのトークンに AI-Router のトークンを結び付けていない | 直らない (`token set-router-token`) |
| `router_token_refused` | 424 | AI-Router が結び付けたトークンを断った。60 秒の間は AI-Router に送らずに同じコードで断る (AI-Router は、断ったトークンの数を送り元のアドレスごとに数えて足止めするので、1 つのアプリがほかのアプリを止めないため)。結び付け直すとすぐに試す | 直らない (結び付け直す) |
| `router_unavailable` | 503 (`Retry-After: 5`) | AI-Router が答えない | 直る |
| `model_not_found`・`model_down` | 404・503 | AI-Router のターン API と同じ | `model_down` だけ直る |
| `busy` | 429 (`Retry-After: 5`) | `[turns] max_running` のターンが走っている | 直る |

### 設定 (`/etc/ai-chat/ai-chat.toml`)

設定はこのファイルとデータベース (`chat.db`) だけで、サーバー自身のコードは環境変数を読みません。ただし、ループの基盤として読む `ai-router-core` の部品が読む変数は残っています (ログの `RUST_LOG`・`FS_LOG_FORMAT`、変換の子の `FS_CONVERTER_*`、Ollama の窓の `AI_OLLAMA_NUM_CTX_*` ほか)。B1 で基盤を写し、G5 で `AI_CHAT_*` の名前にします。全部の鍵と既定値は `apps/backend-rs/server/src/config.rs` の冒頭にあります。

```toml
[server]
listen   = "127.0.0.1:8710"    # 必須
data_dir = "/var/lib/ai-chat"  # 既定。chat.db (トークン・確認待ちのカード) を置く
hide_paths = []                # 変換の子と MCP の子から、ほかに隠す場所

[router]                       # 無ければ、どのターンも 500 router_not_configured
url = "http://127.0.0.1:8700"

[turns]                        # code_sandbox・http_request・host_call_seconds・card_ttl_seconds・max_running ほか
[harness]                      # searxng_url・mcp_servers・sandbox・trace ほか (AI-Router の [harness] と同じ形)
```

### トークンと方針

チャットのトークン (`aic_…`) は、`chat.db` にハッシュだけを残します。方針は JSON で、方針の §3 のうちチャットの欄だけを持ちます。AI-Router の欄 (`models`・`services`・`external_providers`・クラス・`concurrency`) を書くと断られます。それは結び付けた AI-Router のトークンの方針です。

| 欄 | 既定 | 中身 |
| --- | --- | --- |
| `tools` | 何も無い | `providers` (`builtin:web`・`mcp:<サーバー>` ほか) の on/off と、`tools` のツールごとの off。書いていない提供元は off なので、作ったばかりのトークンは組み込みツールを使えない |
| `mcp_servers` | 無い | 使ってよい `[harness.mcp_servers]` のサーバー |
| `skip_confirmation` | `false` | `approval_mode: full` と `always_allow` を許すか (RS-2) |
| `rate_per_minute` | 600 | 1 分に始められるターンの数 |
| `cors_origins` | 無い | 画面から直に呼んでよいオリジン |
| `session_tokens_per_user` | 32 | 短いトークン (C5) |
| `files_bytes`・`files_ttl_seconds` | 0・3600 | チャットのファイル (C4)。C1 では、ターンの道具が作ったファイルをターンの間だけ置ける量 |
| `admin` | `false` | 管理の API と画面 (P3) |

結び付ける AI-Router のトークンは秘密です。`chat.db` にそのまま置き (送るため)、一覧にもログにも出しません。

データの置き場は 0700、`chat.db` (と `-wal`・`-shm`) は 0600、ターンの道具が作るファイルの置き場 `turn-files/` は 0700 で中のファイルは 0600 です。起動のとき (と CLI がデータベースを開くとき) に合わせ直します。広い mode で作られていれば狭め、ほかの利用者の持ち物なら起動を断ります。期限の切れた確認待ちのカードは、1 分ごとに `chat.db` から消します。

### 管理の CLI

```bash
ai_chat --config /etc/ai-chat/ai-chat.toml token create --name app --policy policy.json --router-token router-token.txt
                                                     # 標準出力にトークンだけを 1 回出す
ai_chat token set-policy <id|名前> --policy policy.json
ai_chat token set-router-token <id|名前> router-token.txt   # 結び付ける AI-Router のトークンを替える
ai_chat token list                                   # 状態・結び付けの有無・on の提供元
ai_chat token revoke <id|名前>                        # 次の要求から断る。走っているターンも止まる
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

- Rust: `chat/apps/backend-rs/harness/src/guards.rs` の `the_chat_reads_only_the_crates_it_is_allowed_of_ai_router` (workspace の全部のクレートを読む。`ai-router-core` は C2・B1 で外れる。型の書き出し先は `chat/apps/chat-types` で、AI-Router の木には書かない)。チャットサーバーは AI-Router の `router` のクレートに頼らない (`server/src/guards.rs` の `the_server_is_not_ai_routers`)。
- 画面: `chat/apps/chat-ui/src/__tests__/chatWorkspaceBoundary.test.ts` (`@sskrc/ai-router-types` は SDK だけが短いトークンの型のために `link:../apps/ai-types` で読み、C5・P2 で外れる。`chat/` の外へ出る相対 import は無い)。

## 組む・試す

README.md の「組む・試す」に同じコマンドがあります。

```bash
cd chat/apps/backend-rs
cargo test --workspace --locked --all-features
cargo clippy --workspace --all-targets --all-features --no-deps --locked -- -D warnings

cd chat && corepack pnpm install --frozen-lockfile     # 先に AI-Router の vendor/ui-kit/ に tarball を置く
```

AI-Router のサーバー (`apps/backend-rs/router`) は、A1 まで `turns` がハーネスを path 依存で読みます。`ai-host-contract` は、AI-Router の Release の crate の tarball (`scripts/pack-crates.sh`) に、これまでと同じ場所で入ります。
