# チャットサーバーのクレート `ai-chat-server` (バイナリ `ai_chat`) を作った (段 C1、2026-11-07)

読むだけの子のレビュー (試験 5 回で揺れなし・写しの忠実さ・認証・依存は問題なし) の指摘を直してからコミットした。直したのは、読み取りの確認 (SR-25)・断られた結び付けの覚え・`max_running` の検査の場所・番人が読まない所・期限切れのカード・置き場の権限・足りない試験・`router_token_refused` の状態コード・細かい点 4 つ。直さずに C2 の条件として残したものは、下の「C1 で残した C2 の条件」と方針の §2 に書いた。

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §1 (アプリ固有のツール)・§2 (チャットサーバーが AI-Router を呼ぶ形)・§3 (トークンと方針)・§4 (データの持ち主)・§5 (設定) と C1。元の調査は [harness-placement-2026-11-07.md](../research/done/harness-placement-2026-11-07.md)。先に済んだ段は [chat-product-split-c0-2026-11-07.md](chat-product-split-c0-2026-11-07.md) (`chat/` の木と番人)・[chat-product-split-l1-2026-11-07.md](chat-product-split-l1-2026-11-07.md) (`llm-wire`)・[chat-product-split-r-2026-11-07.md](chat-product-split-r-2026-11-07.md) (互換 API の拡張)。写した元のターン API の記録は [ai-router-turn-api-2026-11-01.md](ai-router-turn-api-2026-11-01.md)。

`chat/apps/backend-rs/server` に、チャットサーバーのクレートを置いた。AI-Router のターン API (`apps/backend-rs/router/src/turns`) を写し、チャットのトークンと `chat.db` で動く形に直した。AI-Router の `turns` は A1 まで残すので、触っていない。URL・要求・応答・出来事の名前・誤りのコードは AI-Router と同じにした (C1 で足したコードは下の表)。

## 構成

| モジュール | 中身 |
| --- | --- |
| `cli` | `ai_chat [--config <file>] serve`・`token create|set-policy|set-router-token|list|revoke` |
| `config` | `/etc/ai-chat/ai-chat.toml`: `[server]` (`listen`・`data_dir`・`hide_paths`)・`[router]` (`url`)・`[turns]`・`[harness]` (`sandbox`・`trace`・`mcp_servers`)。知らない鍵は断る |
| `db`・`schema.sql` | `<data_dir>/chat.db`。表は `tokens` と `cards`。形の違うファイルは開かない (`SchemaMismatch`)。開くときに置き場と中のファイルを自分の利用者だけのものに合わせる (`hold_private`) |
| `policy` | チャットのトークンの方針 (§3 のチャットの欄) |
| `tokens` | トークン (`aic_…`。ハッシュだけを残す)・結び付ける AI-Router のトークン (`RouterToken`)・利用者の名の決まり (`end_user_name`)・持ち主の鍵 (`holder_of`) |
| `limits` | 1 分のターンの数 (`rate_per_minute`)・トークンを断られ続けるアドレスの足止め (RS-13) |
| `cors` | `cors_origins` (AI-Router の `cors.rs` の写し) |
| `api` | `/healthz`・トークンの層・ターン API の道・後の段の道 (`501 not_yet`)・`ApiError` (AI-Router と同じ形の誤り) |
| `server` | `serve`: `chat.db`・変換の子と MCP の子からデータの置き場を隠す・ターンの置き場の用意・1 分ごとの掃除 (終わったターン・期限切れのカード)・SIGTERM |
| `turns::{api, events, live, remote, request, settings, transcript, users, wire}` | AI-Router の `turns` の同じ名前のものを写した |
| `turns::own` | アプリに代わって貸すもの (`ChatOwn`。自分の道具は C3 まで無い)・`NoStorage`・`NoPictures` |
| `turns::ports` | `RunSettings`・`ChatReach`・`DbPending` (`cards` の表)・`sweep_cards`・`TurnFiles` (ターンの間だけの置き場) |
| `turns::upstream` | ターンのモデルをどこで呼ぶか (C2 まで: 結び付けた AI-Router のトークンで AI-Router を呼ぶ)・断られた結び付けの覚え |
| `turns::run` | ターンの始め (断るものは流れを開く前に断る) と、ループを動かす裏の仕事 |
| `guards`・`testing` | 番人と試験の道具 |

依存: `ai-harness`・`ai-contract`・`ai-router-client`・`llm-wire`・`ai-router-core` (一時の例外。C2・B1 で外れる)・`libc` (`geteuid`)。`ai-router` (ルーター) には頼らない。

## 何を写し、何を直したか

| AI-Router の `router/src/turns` | チャットサーバー | 直したこと |
| --- | --- | --- |
| `api.rs` | `turns/api.rs` | 持ち主は `tokens::owner_of` (チャットのトークン)。ts-rs の導出は外した (下の「型の書き出し」) |
| `live.rs`・`remote.rs`・`transcript.rs`・`users.rs`・`events.rs` | 同じ名前 | 注釈の「ルーター」をチャットサーバーに。`events.rs` のアプリを名指す注釈を言い換えた |
| `wire.rs` | `turns/wire.rs` | `FileObject` を自分の型として持つ (形は AI-Router の `/v1/files` のもの。C4 の置き場が作る)。`LeaseClass` は `ai-contract` から。TypeScript を書き出す試験は持たない |
| `request.rs` | `turns/request.rs` | `parse_class` を自分で持つ。利用者の名は `tokens::end_user_name`。読めない要求のログは、serde の文 (読んだ値を引用することがある) でなく、誤りの種類と位置だけ |
| `settings.rs` | `turns/settings.rs` | `TurnPolicy` (4 段の 2〜4) はそのまま。AI-Router の表をトークンで切る `rows_for` は持たない (AI-Router が切る)。`turn_settings` は、`upstream` が作った行を受ける |
| `ports.rs` | `turns/ports.rs` | `RouterPending` → `DbPending` (`chat.db` の `cards`)。`RouterReach` → `ChatReach`。`TurnFiles` は AI-Router の置き場を持たないので、ターンの間だけの置き場にした (下) |
| `own.rs` | `turns/own.rs` | `RouterOwn` → `ChatOwn` (自分の道具は C3)。`RouterPictures` → `NoPictures` (画像を読む子は I1)。`user_agent` は `ai-chat/1` |
| `run.rs` | `turns/run.rs` | トークンの `services`・クラスの上限・同時数・AI-Router の表の行選び・死活は AI-Router のもの。チャットは、確認の省略 (RS-2)・`batch` を断る・`rate_per_minute`・`[router]` と結び付けのあり・`input.files` (C4) を見て、モデルを `upstream` に聞き、最後に `max_running` を数えながらターンを登録する (`Turns::admit`)。走っている間にトークンが取り消されたら、次の歩みか道具の前で止まる (`tokens::is_live`) |
| `mod.rs` | `turns/mod.rs` | `Turns::new(clients, &Config, hidden)`。`RETAIN` (10 分)・`KEEP_ENDED` (1,000) はそのまま。`insert` は `admit` (数えると登録を 1 つの鍵の下で)。`offered_tool_names` は C6 |
| `media.rs`・`ytdlp.rs` | 写していない | C3 |
| `tests.rs` (1,076 行) | `turns/tests.rs` (代表の 19 件) | 残りは C7 |

AI-Router の `tokens.rs`・`policy.rs`・`limits.rs`・`cors.rs`・`db.rs`・`error.rs`・`cli.rs`・`config.rs` (`[turns]`・`[harness]`) の形に倣って、チャットのものを作った。AI-Router の型は直に読んでいない。

## 判断

- **モデルは、結び付けた AI-Router のトークンで AI-Router に頼む (C2 まで)。** ハーネスの LLM の道 (`chat_once`・`llm_slots`) は今のままでよい (C2 が替える) ので、ハーネスに渡す行の表を、ターンごとに 1 行作る (`turns::upstream`)。行は AI-Router の互換 API の OpenAI の形 (`<router>/v1`)・モデルは要求の名前のまま・鍵は結び付けた AI-Router のトークン。ハーネスの手元の枠と GPU のグループ (`ai-router-core` の) が何も待たせないよう、モデルごとに自分のグループ (`ai-router/<名前>`) にし、枠は行の上限 (64) にした。温度は送らない (AI-Router の行のものを使う)。親が承認した。
- **モデルがあるかは、ターンの初めに AI-Router に聞く。** 結び付けたトークンで `GET /v1/capabilities` を読み (`ai-router-client`)、LLM の行の id か束の名前で探す。AI-Router のターン API と同じコードで、流れを開く前に断る: 無ければ `404 model_not_found`・落ちていれば `503 model_down`。capabilities が言う窓・画像・思考を行に写す。
- **読み取りは、AI-Router がどこにあってもクリックを待つ (`confirm_reads`、SR-25)。** レビューの指摘 1。行の既定の決まり (`row_reach` が別のノードなら確認) のままだと、AI-Router を同じ機械に置くと確認が黙って外れる。だが呼び出しがどの行に回るかは AI-Router が決め、別のノードや公開 API の行もあり得る。そこで C2 までは、AI-Router を使うこと自体を「別の所へ出す」と見なし、行の `confirm_reads` を `Some(true)` にした。C2 が接続ごとに決める。
- **断られた結び付けは、チャットのトークンごとに 60 秒覚える (`REFUSED_BINDING_REMEMBERED`)。** レビューの指摘 3。AI-Router は、断ったトークンの数を送り元のアドレスごとに数え、1 分に 30 回を超えるとそのアドレスを足止めする (RS-13)。チャットサーバーのアドレスは全部のアプリで 1 つなので、AI-Router のトークンを取り消された 1 つのアプリのターンが続くと、ほかのアプリまで止まる。覚えは「チャットのトークンの id → 断られたトークンの SHA-256 と時刻」で、その間は AI-Router に送らずに同じコードで断る。トークンそのものは覚えない。`token set-router-token` は別のプロセス (CLI) なので、覚えを消す合図は送れない。代わりに、結び付けの指紋が変わったら覚えを捨てて、すぐに試す。60 秒は AI-Router の足止めの窓 (1 分) と同じ長さで、1 つのチャットのトークンが 1 分に送る断られる要求は高々 1 つになる。
- **`router_token_refused` は 424、`router_not_configured` は 500。** レビューの指摘 12。SDK の `errors.ts` (`AiRouterError.temporary`) は 0・429・502・503 を「後でまた試せる」と読み、`ai-router-client` の `is_temporary` は 429・502・503・504 を読む。どちらも運用者が直すまで続く誤りなので、そのどれにもしない。AI-Router に断られたのは、依存先が結び付けを受けなかったという意味で `424 Failed Dependency` にした。`[router]` が無いのは機械の設定の欠けで、依存先の答えでも要求の誤りでもないので `500` にした (前は 503 で、SDK が繰り返し試していた)。`router_token_missing` は「このトークンはまだターンを動かせない」で、AI-Router のターン API の `service_not_allowed` と同じく `403` のまま。`router_unavailable` (AI-Router が答えない) だけが本当に一時的なので `503` と `Retry-After: 5` のまま。
- **`max_running` は、数えることと登録を 1 つの鍵の下で行う (`Turns::admit`)。** レビューの指摘 4。前は、ターンの初めに数え、AI-Router に聞く `await` のあとで登録していたので、同時に来た要求が全部数えを通って上限を超えて始まった。
- **チャットのトークンは AI-Router のトークンと別のもの。** 接頭辞は `aic_`。`Authorization: Bearer` だけを読む (AI-Router の `x-api-key` は Anthropic の SDK のためのもの)。方針は §3 のチャットの欄だけで、AI-Router の欄を書くと断る。`connections` は C2 が足す (`policy.rs` の冒頭の注釈に置き場を書いた)。
- **トークンの id と名前を取り違えない。** レビューの指摘 14。CLI はトークンを id でも名前でも指す。id の形 (16 進 12 桁) の名前は付けられないようにし、引数がその形なら id、それ以外は名前で探す。
- **結び付ける AI-Router のトークンは、そのまま `chat.db` に置く。** 送るために要る。変換の子と MCP の子からはデータの置き場を隠す (`converter_sandbox::hide_data_dir_from_converters`)。`Debug` は `RouterToken(..)`、一覧は `bound` か `-` だけを出す。CLI は引数でなくファイル (か標準入力) で受ける (`ps` に出さない)。サーバーは起動の最初に `/proc` から読まれないようにする (`forbid_inspection`)。
- **置き場の権限は、開くときに合わせる。** レビューの指摘 10。データの置き場は 0700、`chat.db` と `-wal`・`-shm` は 0600、`turn-files/` とターンの置き場は 0700 で中のファイルは 0600。広い mode で見つけたら狭め、ほかの利用者の持ち物なら変えずに起動を断る (`db::hold_private`)。前は作るときだけ mode を付けていたので、手で作った 0755 の置き場はそのままだった。
- **期限切れのカードは 1 分ごとに消す (`ports::sweep_cards`)。** レビューの指摘 9。前は新しいカードを置くときにだけ消していたので、カードの中身 (プレビュー) が期限のあとも `chat.db` に残った。
- **`[router]` は省ける。** C2 の接続の表では、AI-Router を使わない構成もある。C1 では、無ければどのターンも `500 router_not_configured` で、起動のログで言う。
- **後の段の道は `501 not_yet` で置いた。** `/v1/capabilities`・`/v1/models` (C6)・`/v1/session-tokens` (C5)・`/v1/files…` (C4)。トークンの層の後ろに置いたので、トークンなしでは 401 のまま (道を探れない)。
- **ターンの道具が作ったファイルは、ターンの間だけ置く。** `<data_dir>/turn-files/<ターン>` に書き、同じターンの道具が `chat:<id>` で読める。量はトークンの `files_bytes` まで (既定 0 は置かない)。ターンが終わると消し、名前を `files` の出来事の `not_kept` で知らせる。トークンのために残すのは C4 の置き場。起動のとき前の残りを消す。容量の検査と書き込みの間に鍵は無く、同じターンの道具が並んで書くと `files_bytes` を少し超えうる (指摘 14 の (d))。C4 が置き場を作り直すので、ここでは記録だけにした。
- **CLI の語は AI-Router に合わせて `token`、設定のファイルも `ai-chat.toml`** (タスクの文は `tokens`・`ai_chat.toml` だった)。親が承認した。
- **CORS は AI-Router の写し。** AI-Router の「自分のオリジン」の例外 (管理画面を自分で出すため) は持たない。チャットサーバーが画面を出すのは P3。
- **型の書き出し (ts-rs) は持たない。** AI-Router の `turns::wire` の試験が `apps/ai-types/src/turn.generated.ts` を書くので、2 つが同じファイルを書くことになる。チャットの型を `chat/apps/chat-types` に書くのは P1。それまでは、出来事の JSON を試験で押さえる (`the_events_are_the_json_the_callers_read`・`a_tools_end_has_every_field_of_the_loops_result`・各ターンの出来事を `TurnEvent`/`LoopEvent` として読む `reads_as_the_wire`)。
- **環境変数: サーバー自身のコードは読まない。** レビューの指摘 13。設定はファイルとデータベースだけ。ただし、ループの基盤として読む `ai-router-core` の部品が読む変数は残る (`logging::init` の `RUST_LOG`・`FS_LOG_FORMAT`、変換の子の `FS_CONVERTER_*`、Ollama の窓の `AI_OLLAMA_NUM_CTX_*` ほか)。B1 で基盤を写し、G5 で `AI_CHAT_*` の名前にする。サンドボックスの像の既定の名前は、G5 の名前 `ai-chat-code-sandbox:1` にした。

## C1 で足したコード

| コード | 状態 | いつ |
| --- | --- | --- |
| `router_not_configured` | 500 | 設定に `[router]` が無い |
| `router_token_missing` | 403 | チャットのトークンに AI-Router のトークンを結び付けていない |
| `router_token_refused` | 424 | AI-Router が結び付けたトークンを断った (60 秒は聞かずに断る) |
| `router_unavailable` | 503・`Retry-After: 5` | AI-Router が答えない |
| `not_yet` | 501 | 後の段の道 (C4・C5・C6)、ターンの `input.files` (C4) |

## C1 で残した C2 の条件

レビューで見つかり、直さずに C2 に渡すもの。方針の §2 の最後にも同じものを書いた。

- **束の行が替わったら確認を求め直す (指摘 2、SE-33)。** 束の名前が行の id になっているので、ハーネスの `card_row_id` と `runs_on_named_row` が常に通る。AI-Router が続きの呼び出しを束の別の行 (公開 API の行も含み得る) に回しても、承認した読み取りの結果がそこへ渡る。C2 で `X-AI-Row`・`X-AI-Prefer-Row` を使い、行が替わったら確認を求め直すか、行を固定して塞ぐ。
- **トークンごとの同時数 (指摘 6)。** AI-Router の `turns` は、ターンの間ずっとトークンとクラスごとの `Permit` を持ち、多すぎれば始めに `429 too_many_running` で断れた。C1 にはそれが無い。結び付けた AI-Router のトークンの `concurrency` は互換 API の呼び出しごとに効くので、同じアプリの 5 つ目のターンが途中で 429 で失敗し、1 つのアプリが `max_running` を全部取れる。C2 で、チャットのトークンの欄として同時数を持つ。
- **クラスと答えた行 (指摘 7)。** `turn_started.class` は要求の `priority` か `interactive` のままで、AI-Router へは送っていない (実際に効くのは結び付けたトークンの `default_class`)。`turn_started.row`・`turn_end.row` は、答えた行でなく要求の名前である (SDK の `row_id` と、RAG-System の `FsHost` が保存する)。C2 で `X-AI-Row` から答えた行を埋め、`X-AI-Priority` を送る。
- **互換 API の拡張と形 (レビューの「C2 に残すもの」)。**
  - `X-AI-End-User` (または `user`・`metadata.user_id`) を送る。チャットの `end_user_name` は ASCII でない名前も受けるが、R1 の見出しは ASCII だけである。本文の `metadata.user_id` で送るか、決まりを揃える。長さ 256・trim・制御文字なしは R1 と同じ。
  - `X-AI-Wait-Events` を使う。今はハーネスの `status` が AI-Router の順番待ちを映さない。
  - Anthropic の形にして、思考の署名を運ぶ。OpenAI の形の要求では、AI-Router が `thinking_blocks` を読まない。
  - `confirm_reads` を接続ごとに持つ (上の暫定を替える)。
  - `/props` への GET をやめる。ハーネスが OpenAI の形の行の窓を確かめるもので、AI-Router は 404 で答える。接続に替わると消える。
  - サブエージェント (`task`) が出るようにする。今は行が 1 つなので出ない。R5 と `/v1/models` から選ぶ。
  - つながらないときの誤りの文から URL を外す。`llm-wire` の誤りの文 (`llm.rs` の `openai-compatible chat request failed for {model}: {error}`) は reqwest の誤りの URL を含むので、AI-Router の URL がアプリに届く。`llm-wire` の側の直しと合わせる。
- **ファイルの名残 (指摘 8、C4・P2 の条件)。** ツールが作ったファイルはターンの終わりに消え、`settle` が `not_kept` で知らせる。だが SDK は `event.files` しか読まず、`not_kept` を捨てる (`chat-sdk-ts/src/chat.ts`)。`turn_end.presented_files` と検索結果のサムネイルは、消えた `chat:<id>` を指したままになる。C4 (置き場) と P2 (SDK) の行に注記した。

## 後の段に残した口

| 段 | 口 |
| --- | --- |
| C2 | `turns::upstream` (行を作る所・`confirm_reads` の暫定)。`Turns::slots`・`choice` (ハーネスの手元の枠)。方針の `connections` の置き場 (`policy.rs` の冒頭の注釈)。上の「C1 で残した C2 の条件」 |
| C3 | `ChatOwn::tools`・`specs` (今は `None`・空)。`TurnPolicy::own` |
| C4 | `/v1/files…` の `501 not_yet`。`input.files` の `501 not_yet`。`TurnFiles::settle` (残さず `not_kept`)。`FileObject` の型。`files_bytes`・`files_ttl_seconds` |
| C5 | `/v1/session-tokens` の `501 not_yet`。`tokens::owner_of`・`run::turn_owner` (短いトークンの利用者を足す所)。`session_tokens_per_user` |
| C6 | `/v1/capabilities`・`/v1/models` の `501 not_yet`。`ChatReach` (死活) |
| C7 | `turns/tests.rs` (AI-Router の 1,076 行の残り) |
| B1・G5 | core の部品が読む環境変数 (上の「環境変数」) |
| P1 | ターン API の TypeScript の型 |
| P3 | `admin` (管理の API と画面) |
| I1 | 画像を読む子 (`NoPictures`)・ユニット・利用者 |

## 番人

- `server/src/guards.rs` (新しい):
  - `the_server_is_not_ai_routers`: マニフェストの依存 (名前を替えた `package = ` も) に `ai-router` が無いこと、ソースが `ai_router::` を言わないこと。
  - `the_server_reads_no_environment_variable`: 本番の行に `env::var`・`env::vars`・`var_os` が無いこと。
  - `the_server_says_nothing_of_the_app_that_calls_it`: RN7 の番人 (`router/src/guards.rs`) と同じ語 (`RAG-System`・`rag-system`・`rag-`・`RAG_`・`rag_core`) を、マニフェスト・ソース・`schema.sql` の注釈・文字列・試験まで読む。例外は無い。
  - `the_server_prints_only_in_its_command_line`: `println!`・`eprintln!` は `cli.rs` だけ。
  - `the_guards_skip_only_the_test_items` (レビューの指摘 5): 前の `code_lines` は最初の `#[cfg(test)]` から後を全部捨てていたので、`turns/mod.rs` の 36〜141 行と `db.rs` の 48〜164 行 (本番のコード) が読まれていなかった。今は `#[cfg(test)]` の付いた項目だけを飛ばす。`mod tests;` は `;` まで、本体のある項目は括弧が閉じるまでで、文字列・文字・コメントの中の括弧は数えない。小さな見本 (途中の `#[cfg(test)]`・文字列と文字とコメントの括弧・生文字列) で、何を読み何を飛ばすかを見る。どのソースからも行が読まれること、読んだ本番の行が 2,000 を超えることも見る。`sources()` は 21 ファイル以上を読まなければ落ちる。
- `harness/src/guards.rs` の `the_chat_reads_only_the_crates_it_is_allowed_of_ai_router`: 要るメンバーに `server` を足した (外れたら落ちる)。`ai-router-core` の例外の理由に、サーバーがループに渡すもの (行・`Clients`・変換の子の覆い) を書いた。外れる段は C2・B1 のまま。`ai-router-client` は恒久の項目で、サーバーが初めて使う。ルーター (`apps/backend-rs/router`) は ALLOWED に無いので、path で読めば落ちる。

## 試験の件数

| クレート | 前 (C0) | レビューの前 | 後 |
| --- | --- | --- | --- |
| `ai-chat-server` | — | 68 | 78 |
| `ai-harness` | 187 | 187 | 187 (番人の中身が増えた。1 件の ignore は前から) |
| `ai-host-contract` (`--all-features`) | 4 | 4 | 4 |
| 計 | 191 | 259 | 269 |

`ai-chat-server` の 78 件:

- ターンの経路 19: 答える・アプリの規則・アプリのツール・カードの承認と続き・`ask_user` の答えと続き・カードの持ち主と期限・止める (AI-Router への接続が閉じることも)・つなぎ直し・答えの来ない呼び出し・待たれていない答え・断るコード・確認の省略・方針が出す道具・組み込みツール・1 分の数。足したのは、同じ機械の AI-Router でも読み取りがクリックを待つ・断られた結び付けを送らずにほかのアプリは進む・同時に来たターンが `max_running` を超えて始まらない・2 つのアプリが互いの鍵を使わない (capabilities・モデル・`/props` のどの道でも)。
- `turns` の部品 23: `live`・`events`・`wire`・`settings`・`transcript`・`users`・`mod` (`admit` を含む)・`upstream` (断られた結び付けの覚え・60 秒・別のトークン・結び付け直し)・`ports` (ターンの置き場の権限・期限切れのカードの掃除)・`request`。
- そのほか: トークン 7・方針 4・設定 4・CLI 5・データベース 4 (置き場の権限を含む)・トークンの層と `/healthz` と `not_yet` 4・CORS 1・制限 2・番人 5。

## 確かめたこと

- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features` を 3 回流した。3 回とも 269 件通過 (server 78・harness 187・host-contract 4) で、揺れは無い。
- `cargo clippy --workspace --all-targets --no-deps --locked --all-features -- -D warnings`: 警告 0。
- `cargo build -p ai-chat-server --release --locked` は通過。実行ファイルで次を見た。
  - CLI: `--help`。`token create` は標準出力にトークンだけを出し、`--router-token` はファイルと標準入力で受ける。16 進 12 桁の名前は断る。`token set-router-token`・`token list` (秘密を出さない)・`token revoke` も動いた。
  - 権限: 0755 で作った置き場と 0644 の `chat.db` は、CLI が開くと 0700・0600 になった。`serve` は `turn-files/` を 0700 で作った。
  - ターン: 手元の模擬の AI-Router (Python の stdlib。capabilities と互換 API を返す) につないで `serve` した。`/healthz` は 200 で、`POST /v1/turns` は `turn_started`・`content`・`turn_end` を流した。
  - 断られた結び付け: AI-Router が断るトークンに結び付け直すと、ターンは 3 回とも 424 だった。模擬の AI-Router に届いたのは 1 回だけだった。正しいトークンに結び付け直すと、すぐ 200 になった。
- `Cargo.lock` に足したのは `rusqlite`・`toml`・`ai-router-client` とその依存の 16 行。どれも AI-Router の `apps/backend-rs/Cargo.lock` と同じ版である (`cargo metadata --offline` で足し、2 つの lock を突き合わせた)。`libc` は前から lock にある。
- `cd apps/backend-rs && cargo check --workspace --locked`: 通過 (AI-Router の `turns` は、変えていないハーネスを path で読む)。
- `python3 -P scripts/check-doc-links.py`・`check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests`: 通過。コードの参照の検査は `git ls-files` を読むので、まだ追跡していない `server/` には、同じ検査を手元の写しで流した。

## 残したこと・気づいたこと

- 上の「C1 で残した C2 の条件」(方針の §2 にも書いた)。
- **ハーネスの手元の順番待ち (`llm_slots`・`gpu_group`) は、意味が無いまま動く。** 待たせないように行を作った (上の判断) が、`ai_router_core::arbiter` が始まるので、起動のログに `media pool` の行が出る。C2 で外れる。
- **1 回のターンの初めに capabilities を 1 回読む。** C6 で死活の巡回と一緒に持つ形にできる。
- **`scripts/check-shell.sh` は流していない。** このホストに shellcheck が無い。シェルは変えていない。
