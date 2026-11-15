# 短いトークンをチャットサーバーに作った (段 C5、2026-11-08)

★ の段。読むだけの子のレビューの指摘 (下の「レビューで直したこと」) を直してからコミットした。レビューは、偽造を試して全部断られること・変異 12 個のうち 9 個が落ちること・試験 3 回で揺れないことを確かめ、署名・鍵・狭め方・利用者の束縛に穴は無い (AI-Router と同じ水準か、それより固い) とした。コミットを止める指摘は 1 つ (期限の後の取り消し)。親の判断で承認: 見出しの利用者の食い違いを断る・作る頻度を `rate_per_minute` で縛る・期限が来ただけのターンを止めない・SDK の型の切り替えを C5 で行う・利用者ごとの同時数を今足す。

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §1 (表の「短いトークン (`session_tokens`) → チャットサーバー」)・§3 (トークンと方針・4 段の 3 `narrow`)・§4 と C5 の行 (C1・C2a・C2b・C4 の注記)。セキュリティの元は [ai-router-security-review-2026-11-01.md](../research/done/ai-router-security-review-2026-11-01.md) の RS-9 と、その直し [ai-router-security-fixes-2026-11-01.md](ai-router-security-fixes-2026-11-01.md) の RS-9。先に済んだ段は [chat-product-split-c1-2026-11-07.md](chat-product-split-c1-2026-11-07.md) (`owner_of`・`turn_owner`・`501 not_yet`)・[chat-product-split-c2a-2026-11-08.md](chat-product-split-c2a-2026-11-08.md) (ターンの数はトークンの id で数える)・[chat-product-split-c2b-2026-11-08.md](chat-product-split-c2b-2026-11-08.md) (`ToolAccess::narrow`・`Widens`・`ToolGrant`・番人の字句の読み方)・[chat-product-split-c3-2026-11-08.md](chat-product-split-c3-2026-11-08.md)・[chat-product-split-c4-2026-11-08.md](chat-product-split-c4-2026-11-08.md) (`Holder::of`・`files_bytes_per_user`・multipart と spool の縛り・CORS の `content-range`)。写した元は AI-Router の `apps/backend-rs/router/src/session_tokens.rs`・`db.rs` の秘密・`api.rs` の `authenticate` (読むだけ。`apps/` のコードは変えていない。`docs/ai-router.md` は 1 行、下の「AI-Router の文書」)。

## AI-Router の短いトークンとの対応

| | AI-Router (`router/src/session_tokens.rs`) | チャットサーバー (`server/src/session_tokens.rs`) |
| --- | --- | --- |
| 形 | `airs_<主張>.<印>` | `aics_1.<主張>.<印>`。版 `1` を印の中に入れた (`aics_1.<主張>` の全体に印) |
| 印 | HMAC-SHA256、鍵は `router.db` の `session_key` そのもの | HMAC-SHA256、鍵は `chat.db` の秘密 `short_token_key` から HKDF-SHA256 で作ったこの用途だけの鍵 |
| 比べ方 | `ct_eq` (文字列) | `Mac::verify_slice` (32 バイト、定数時間)。印は base64 の厳しい読み方で 1 つの綴りだけ |
| 保存 | しない。止める道は元のトークンの取り消しと鍵の入れ替えだけ | 作ると `chat.db` の `session_tokens` に行 (id・元のトークン・利用者・時刻)。行が無ければ断る。1 つ・利用者ごとに取り消せる。行は期限の後も 24 時間残す |
| 利用者ごとの数 | メモリ (起動し直すと数え直す) | 期限の来ていない行を、作るのと同じトランザクションで数える |
| 鍵の世代 | `session_key_generation` の行 | `secrets.generation` の列。入れ替えると行も全部消す |
| 狭め方 | `models`・`services`・`external_providers`・`max_class`・`concurrency`・`tools` (提供元の一覧)・`mcp_servers`・`files_bytes`・`files_ttl_seconds`・`rate_per_minute`・`cors_origins`・`skip_confirmation` | チャットの方針の欄: `connections`・`tools` (`ToolGrant`)・`mcp_servers`・`skip_confirmation`・`files_bytes`・`files_ttl_seconds`・`cors_origins`・`concurrency_per_user` |
| `skip_confirmation` | 書かなければ元のトークンのまま | 書かなければ `false` |
| 見出しの利用者 | 短いトークンの利用者が勝つ (読み替える) | 同じなら通し、違えば `403 end_user_mismatch` |
| 利用者ごとの同時数 | 無い (トークンの数を分け合う) | 方針の `concurrency_per_user` (既定 2) |
| 作る頻度 | 縛りなし | トークンの `rate_per_minute` (ターンとは別の 1 分) |

## 形・署名・鍵

- **形。** `aics_1.<主張>.<印>`。主張は `{"i": 短いトークンの id (128 ビットの乱数の 16 進), "t": 元のトークンの id, "u": 利用者, "e": 終わる時刻 (秒), "g": 鍵の世代, "n": 狭め方}` の JSON を URL に使える base64 (詰め物なし) にしたもの。印は `aics_1.<主張>` の全体の HMAC-SHA256 (32 バイト、base64 で 43 文字)。印の外にあるのは印だけで、期限・利用者・版・狭め方を書き換えると印が合わない (狭め方 `n` は行に無く、守るのは印だけ。試験は主張の全部の文字と全部の欄を 1 つずつ変えて断られることを見る)。4,096 文字まで (`MAX_CHARS`)。`aic_` (アプリのトークン) とは接頭辞で分かれる (`aics_` の 4 文字目は `s`、アプリのトークンは `_`)。
- **方式と版。** 方式は HMAC-SHA256 に決まっていて、トークンに方式を書く欄が無い (JWT の `alg` のような取り違えの道が無い)。版は接頭辞の後の `1` で、それ以外の版のトークンは読まない。
- **HMAC にした理由 (AEAD でなく)。** AI-Router と同じ。守りたいのは主張の改ざんで、主張は持ち主 (利用者の画面) に隠すものではない (自分の利用者の名・狭め方・期限、元のトークンの id は秘密でない識別子)。AEAD (ChaCha20-Poly1305) は nonce の扱いが増え、隠すことが要らない所に要らない仕組みを足す。
- **主張の読み方。** `deny_unknown_fields` で全部の欄が要る。印の合ったトークンでも、欄の多い・少ない主張は読まない。
- **鍵。** `chat.db` の新しい表 `secrets` (`name`・`generation`・`value`) の行 `short_token_key` に 32 バイトの乱数 (`OsRng`)。初めて要るとき (最初の短いトークンを作るとき) に `INSERT OR IGNORE` で作って読み直すので、サーバーと CLI が同時に作っても 1 つ。検証は鍵を作らない (鍵が無ければどのトークンも断る)。印を付ける鍵は `HKDF-SHA256(salt = "ai-chat secrets", ikm = 秘密, info = "ai-chat short token signing, form 1")`。秘密そのもの・結び付けた AI-Router のトークン・ほかの用途の秘密は、印の鍵にならない。HKDF は `hmac` で書き、RFC 5869 の試験 1 で確かめた。`SigningKey` の `Debug` は `SigningKey(..)`。`chat.db` は前から 0600。
- **鍵の入れ替え。** `ai_chat token rotate-session-key`。新しい乱数と次の世代を 1 つのトランザクションで書き、`session_tokens` の行を全部消す。前の短いトークンは全部、次の要求から断られ、それで走っているターンも止まる。**猶予は無い**: 入れ替えは鍵が漏れたとき・全部の画面を一度に終わらせたいときのためで、猶予は漏れた鍵を生かしておくことになる。管理の API はチャットにまだ無い (P3)。

## `chat.db` の形が変わった

表 `secrets` と `session_tokens` を足した (`schema.sql`)。移すコードは書いていないので、前の `chat.db` は `SchemaMismatch` で開かない。dev では `chat.db` (と `-wal`・`-shm`) を消して作り直す (トークンも作り直す)。

## API

| 道 | 誰が | 中身 |
| --- | --- | --- |
| `POST /v1/session-tokens` | アプリのトークンだけ | `{"end_user", "ttl_seconds"?, "narrow"?}` → `{"token", "id", "end_user", "expires_at", "ttl_seconds"}` |
| `DELETE /v1/session-tokens/{id}` | アプリのトークンだけ | その短いトークンを取り消す。`{"revoked": 1}`。無い・ほかのトークンのものは `404 session_token_not_found` |
| `DELETE /v1/session-tokens?end_user=<名前>` | アプリのトークンだけ | その利用者の短いトークンを全部取り消す (利用者のログアウト・締め出し)。`{"revoked": n}` (消した行の数。期限の後に残している行も数える) |

- 短いトークンでは 3 つとも `403 session_token_not_allowed` (短いトークンから短いトークンを作れない。数・期限・狭め方の連鎖を作らない)。
- `ttl_seconds`: 1〜86,400 (既定 3,600)。`end_user` は `tokens::end_user_name` (256 文字・trim・制御文字なし) を通す。
- `?end_user=` の名は、見出し `X-AI-End-User` と同じ 1 つの読み方 (`tokens::end_user_encoded`: percent-encode を解くだけで、`+` は空白でなく `+`)。フォームの読み方 (`+` が空白) をしないので、見出しで名乗った利用者を、その名で取り消せる。
- 断るコード: `invalid_session_token_request` (400: 形・知らない欄・型の違い・負の数・`builtin:files` のような提供元でない名前・`files_ttl_seconds: 0`・`concurrency_per_user: 0`・長すぎるトークン・取り消しの問い合わせの形)・`invalid_end_user` (400)・`invalid_ttl` (400)・`narrowing_widens` (400)・`session_token_not_allowed` (403)・`end_user_mismatch` (403)・`session_token_not_found` (404)・`too_many_session_tokens` (429、`Retry-After: 30`)・`rate_limited` (429)。断られた短いトークンは、何が違っても (期限・取り消し・偽の印・形) 同じ `401 invalid_token` (試験)。
- 本文は 64 KiB まで。TypeScript の型は `chat/apps/chat-types/src/sessionTokens.generated.ts` (`@sskrc/chat-types/sessionTokens`: `Narrowing`・`SessionTokenRequest`・`SessionTokenResponse`・`SessionTokensRevoked`)。書くのは `session_tokens/tests.rs` の `the_frontend_types_of_the_short_tokens_are_generated`。

## 受け入れ (トークンの層の 1 か所)

`api::authenticate` が、`aics_` で始まる見出しを `session_tokens::verify` に、ほかを `tokens::authenticate` に渡す。`verify` は `pub(crate)` で、名指すのはここだけ (番人)。見出しの上限を、短いトークンのために 256 から 4,096 にした (アプリのトークンは `tokens::authenticate` が 256 を超えるものを断る)。

`verify` が見るもの (どれかが違えば、無いトークンと同じ `401 invalid_token`。アドレスごとの断りの数 (RS-13) にも数える):

1. 4,096 文字以下・`aics_1.` で始まる・主張が base64url の文字だけ・印が 32 バイトに読める。
2. 鍵があり、印が合う (定数時間)。ここまでデータベースは鍵の 1 行だけを読む。
3. 主張が読め、鍵の世代が今の世代。
4. 期限の前。
5. `session_tokens` に行があり、元のトークン・利用者・期限が主張と同じ。
6. 元のトークンが生きている (`tokens::live_by_id`)。
7. **今の**元のトークンの方針を、主張の狭め方で狭め直せる (`narrow`。トークンが後から狭められて、主張の方が広くなったら断る)。

答えは `TokenRecord` (元のトークンの id・名前・結び付け、狭めた方針、`short: Some(ShortToken { id, end_user, expires_at })`)。データベースの主キーの読み 3 つ (鍵・行・元のトークン) で、アプリのトークンの `authenticate` (全部の行を読む) より軽い。キャッシュは置いていない (取り消しが次の要求から効く)。

## 狭め方 (`narrow`) と 4 段

`session_tokens::narrow(親の方針, 狭め方) -> Result<Policy, Widens>` の 1 か所で、作るときと要求のたびに使う。

| 欄 | 狭め方 | 広げる要求 |
| --- | --- | --- |
| `connections` | 元の一覧の一部。元の順で、同じものは 1 つ (どの接続でモデルを探すかの順は運用者のもの) | 元に無い名前 |
| `tools` | `ToolGrant` (トークンの `tools` と同じ形)。C2b の `ToolAccess::narrow` をそのまま呼ぶ (4 段の 3) | 元が持たない提供元・サーバー・元が off にしたツールを on |
| `mcp_servers` | 同上 (元の一覧の一部。`ToolAccess::narrow` が元の順で、同じものは 1 つにする) | 元に無いサーバー |
| `skip_confirmation` | 書かなければ `false` | `true` を、元が `false` のとき |
| `files_bytes` | その利用者が置ける量 (狭めた方針の `files_bytes_per_user` になる。`Holder::of` の `room`)。トークン全部の量 (`token_room`) は元のまま | 元が 1 人に許す量 (`files_bytes_per_user`、無ければ `files_bytes`) より多い |
| `files_ttl_seconds` | 元以下 (1 以上) | 元より長い |
| `cors_origins` | 元の一覧の一部 (元の順で、同じものは 1 つ) | 元に無いオリジン (大文字小文字まで同じでないと通らない。固い側なので記録だけ) |
| `concurrency_per_user` | その利用者のターンの同時数 (1 以上) | 元が 1 人に許す数 (`Policy::user_concurrency`) より多い |

- 広げる要求は `400 narrowing_widens` で、作らない (狭めたとも読まない)。要求のたびの狭め直しで広げる形になったら、そのトークンは断る。
- `admin` はいつも `false`。トークンの `rate_per_minute`・`concurrency`・`session_tokens_per_user` は狭めない (下の「数え方」)。AI-Router の欄 (`models`・`services` ほか) と `rate_per_minute`・`concurrency` を書いた狭め方は、知らない欄として `invalid_session_token_request`。
- **`narrow.tools` の形 (C2b の問い)。** `ToolGrant` で良いとした。AI-Router の提供元の一覧 (`["builtin:web"]`) はツールごとに切れず、MCP の提供元も書けない。トークンの `tools` と同じ形なので、検める関数 (`ToolGrant::problems("narrow.tools")`) も狭める関数 (`ToolAccess::narrow`) も 1 つで済む。提供元の一覧の形は読まない (移行の読み方は書かない)。
- **`files_bytes` と `files_bytes_per_user` (C4 の問い)。** 実際の量は 2 つの小さい方になる。1 人に許す量より大きい狭め方は、黙って小さい方にせず `narrowing_widens` にした (アプリが頼んだ量と、利用者が使える量が食い違わないため)。
- ターンの `builtin` (4 段の 4) は、狭めた方針の `access()` を切る (`turns::settings::tool_policy` は前のまま方針の `access()` を受け、短いトークンでは方針がもう狭めてある)。

## 利用者の束縛

- **1 か所の関数。** `TokenRecord::end_user_for(名指し) -> Result<Option<&str>, NotItsUser>`: アプリのトークンは名指した利用者 (か自分)、短いトークンは自分の利用者だけ。`tokens::owner_of` (`own_end_user`)・`turns::run::turn_owner`・`files::Holder::of`・ターンの初めの `end_user` (AI-Router へ送る `metadata.user_id`・`LiveTurn::end_user`) が、これを通る。
- **見出しと本文の利用者 (親の承認: 食い違えば断る)。** ファイルの道の `X-AI-End-User`・ターンの本文の `end_user` は、書かないか同じ利用者なら通し、別の利用者なら `403 end_user_mismatch` で、何も始めない (AI-Router にも聞かない)。黙って読み替える (AI-Router の形) のでなく断るのは、画面やアプリの誤り (別の利用者の名を送っている) を見えるようにするため。比べるのは名の決まりで整えた後 (`%E3%81%95…` と `さくら` は同じ)。
- **持ち主の隔たり。** 短いトークンのターンの持ち主 (`LiveTurn::holder`) は `<トークン>/<利用者>`。流れ・止める・`host-results` は、同じ利用者の短いトークンだけが使える (ほかの利用者の短いトークン・アプリのトークンからは `404 turn_not_found`。AI-Router と同じ)。カードは前から `turn_owner` の持ち主なので、同じ利用者の短いトークンが答えられる。ファイルは `<トークン>/<利用者>` の持ち主のもの。
- **数えるのは元のトークン (C1・C2a の注記)。** `LiveTurn` に `token` (元のトークンの id) と `end_user` を足し、`Turns::admit` はトークンの数を `token` で、利用者の数を `(token, end_user)` で数える (前は `holder` で数えていたので、持ち主に利用者が入ると利用者ごとの数になっていた)。1 分の数 (`Limits::admit`) は前から元のトークンの id。
- **走っているターン (レビューの指摘 1)。** 短いトークンで始めたターンは、歩みと道具の前に `session_tokens::still_holds` を見る: 元のトークンが生きていて、短いトークンの行がある。取り消し (1 つ・利用者・元のトークン・鍵の入れ替え) は行を消すので、期限の前でも後でも、次の歩みの前に止まる。**期限が来ただけでは止めない** (始めたときは生きていた)。そのために、行は期限の後も `KEPT_AFTER_END_MS` (24 時間) 残し、1 分ごとの掃除はそれから消す (期限の 24 時間後には、それで始めたターンも止まる。ターンは 40 歩までで、アプリのツールを 1 回 10 分まで待つので、短いトークンの期限をまたぐのは普通に起きる)。前の下書きは「期限の後は行を見ない」形で、期限の来た行は作るときと掃除で消していたので、取り消しと掃除を見分けられず、期限の後はどの取り消しでもターンが止まらなかった。

## 数え方

- **利用者ごとの短いトークンの数 (`session_tokens_per_user`、既定 32)。** 作る `IMMEDIATE` のトランザクションの中で、その利用者の**期限の来ていない**行だけを数え、上限なら `429 too_many_session_tokens` (`Retry-After: 30`)。期限の後に残している行は数えない (消さない)。**古いものを消して作ることはしない** (AI-Router と同じ。作り直し続ける画面が、同じ利用者のほかの画面を黙って終わらせないため。SDK は期限の前まで同じトークンを使い回す)。試験: 2 つの接続から 16 本同時に頼んで 3 本 (上限 3)・期限の来た行が残っていても上限に数えない。
- **作る頻度。** トークンが 1 分に作れる短いトークンは `rate_per_minute` まで (`Limits::admit_short_token`。ターンとは別の 1 分)。利用者の名を変え続けて行を積む道を、トークンの率で抑える (行は期限と 24 時間の後に消えるので、`rate_per_minute × 1,440 × 2` まで)。
- **トークンのターンの率と同時数。** 短いトークンのターンは、元のトークンの `rate_per_minute` と `concurrency` に数える (試験: 2 人の短いトークンとアプリが 1 つの `concurrency` を分け合う・1 分の数も)。
- **利用者ごとの同時数 (親の判断: 今足す)。** 方針に `concurrency_per_user` (書かなければ 2、`concurrency` が小さければその数。`Policy::user_concurrency`)。`validate` は 0 と `concurrency` を超える値を断る。`Turns::admit` が `(トークン, 利用者)` でも数え、超えるとその利用者だけが始めに `429 too_many_running` (トークンの数と同じコード。呼び手のすることは同じ: 待つ)。数えるのは、短いトークンのターンと、アプリのトークンで `end_user` を名指すターン。利用者を名指さないターン (アプリ自身) はトークンの数だけ。短いトークンの `narrow.concurrency_per_user` で、さらに狭められる。CLI の `token create` は「its turns: N at once, M of them for one end user.」、`token list` は `TURNS (ALL/USER)` の列。トークンの `concurrency` の既定は 4 なので、1 人の画面が席を全部取ると、同じアプリのほかの利用者が断られていた。
- **利用者ごとの 1 分の数は足していない。** 要るかどうか: 1 人の利用者が、トークンの 1 分の数 (`rate_per_minute`、既定 600) を使い切れる。RS-9 の「回数をアプリの全利用者で分け合う」はチャットでもそのまま。1 分はすぐ戻り、害はアプリの中の公平さで、ほかのアプリには及ばない。同時数を利用者ごとにしたので、1 人が長いターンで席を占めることは無くなった。足すなら `concurrency_per_user` と同じく方針の欄 (`rate_per_minute_per_user`) にし、`Limits::admit` を `(トークン, 利用者)` でも数える。V1 で決める。

## ファイルの道・ターンの道 (C4 の注記)

- 短いトークンは `/v1/turns`・ターンの流れ・`host-results`・`decisions`・`stop`・`/v1/files…` を使える (持ち主は自分の利用者)。`/v1/capabilities`・`/v1/models` は C6 まで `501 not_yet` (短いトークンでも同じ)。管理の道はまだ無い (P3)。`session-tokens` は上のとおり断る。
- C4 の multipart と spool の縛りは、元のトークンの席と量で効く (`Files::begin` が `holder.token` = 元のトークンの id で数える)。試験: 短いトークンの止まったアップロードが元のトークンの席 (`uploads_per_token = 1`) を持ち、アプリのアップロードが `uploads_busy`・1 秒で `408 upload_idle`・終わらない見出しの 16 MiB の本文でサーバーが受けたのは 3 MiB 未満。
- トークンを URL から読む道は無い (`?token=`・`?access_token=`・cookie は 401。試験)。

## CORS

- 短いトークンのオリジンは `cors_origins` (書かなければ元のトークンのもの、`narrow.cors_origins` でその一部)。本物の要求は狭めた一覧で照らし、挙げていなければ `403 origin_not_allowed`。事前確認は、どれかの生きたトークンが挙げているオリジンなら答える (前のまま。狭めた一覧は元の一覧の一部なので、事前確認が広い分は本物の要求で断る)。
- `EXPOSED` に `content-range` を足した (画面がファイルの一部を `Range` で読むとき、`206` の `Content-Range` を読めるように。C4 の問い)。
- ページが送れる見出しに `X-AI-End-User` は足さない (短いトークンは自分の利用者のもの)。試験: その見出しを求める事前確認は 403。
- 認証の失敗の足止め (`limits`、RS-13) は、短いトークンの断りも数える。

## RS-9 の残り

AI-Router の RS-9 の直し ([ai-router-security-fixes-2026-11-01.md](ai-router-security-fixes-2026-11-01.md)) は、短いトークンを保存しない設計を保ったまま、鍵の世代 (全部を止める) と利用者ごとの数 (メモリ) を足し、「1 つだけを失効させる」は元のトークンの取り消しで代えた。調査 ([ai-router-security-review-2026-11-01.md](../research/done/ai-router-security-review-2026-11-01.md) の RS-9) の 3 つの事実のうち、チャットでは:

| 事実 | チャットでどうしたか |
| --- | --- |
| 1 つずつの失効が無い | 作るたびに行を置き、1 つ (`DELETE /v1/session-tokens/{id}`)・利用者ごと (`?end_user=`) に取り消せる。次の要求から断り、その短いトークンのターンも、期限の前でも後でも止まる |
| 鍵の入れ替えが無い | `ai_chat token rotate-session-key` (世代と鍵と行を 1 つのトランザクションで)。猶予なし |
| 回数と同時数をアプリの全利用者で分け合う | 同時数は `concurrency_per_user` で利用者ごとに縛る。1 分の数は足していない (上の「数え方」。V1 に送る)。短いトークンの数は行で正確に数える (起動し直しても数え直さない) |

調査の残り [ai-router-security-review-remaining-2026-11-02.md](../research/open/ai-router-security-review-remaining-2026-11-02.md) には RS-9 の行は無い (AI-Router の方は ✅ にしてあった)。

## SDK (`chat/apps/chat-sdk-ts`)

短いトークンの型を、AI-Router の `@sskrc/ai-router-types/turn` から、チャットの `@sskrc/chat-types/sessionTokens` に替えた (親の承認)。

- `sessionTokens.ts`・`client.ts`・`chat.ts`・`index.ts` の import。`index.ts` は `SessionTokenRequest`・`SessionTokenResponse` も出す。
- `CHAT_NARROWING` を `{ tools: {}, mcp_servers: [], skip_confirmation: false }` (チャットの形。`services: ['llm']` は AI-Router の欄で、チャットには無い)。
- 試験の模擬 (`testing/fakeRouter.ts`) の短いトークンを `aics_` にし、答えに `id`。試験の狭め方を `connections`・`tools` に。
- SDK の `@sskrc/ai-router-types` の依存・`chat/package.json` の `overrides` の `link:../apps/ai-types`・番人 (`chatWorkspaceBoundary.test.ts`) の一時の例外を消した (どのパッケージも読まなくなった)。`chat/pnpm-lock.yaml` からその 4 行が消えた。
- 例 (`example-minimal-chat/src/narrowing.ts`) の `rate_per_minute` を外した (チャットでは狭めない)。
- README (先頭の型の文・`CHAT_NARROWING`・`skip_confirmation` の既定)。

**C5 以降、SDK の既定と例は、P2 まで AI-Router に対して使えない。** SDK はまだ AI-Router を向いている (つなぎ先を替えるのは P2)。AI-Router の `Narrowing` は `tools` が提供元の一覧 (`Vec<String>`) で知らない欄を断るので、チャットの形の狭め方 (`tools: {}`・`connections`) は `400 invalid_session_token_request` になる。`ChatBackend` は狭めた短いトークンを作れなければターンを失敗にするので、既定 (`CHAT_NARROWING`) のままのアプリと例のサーバーのターンは全部失敗し、例の `check/check.mjs` は 2 つ目の確かめで落ちる (`narrow: 'inherit'` だけが通る)。

P2 に残したもの: SDK をチャットサーバーに向けること (名前 `AiRouterClient`・`air_` の文も)、新しいコード (`end_user_mismatch`・`session_token_not_found`・`invalid_ttl` ほか) の `errors.ts`、取り消しの補助 (`SessionTokens.revoke(user)` が `DELETE …?end_user=` を呼び、覚えも捨てる)、401 のときに覚えを捨てて作り直すこと、例の `check/check.mjs` (`airs_`・`rate_per_minute`・capabilities の確かめ)。

## 番人

- `server/src/guards.rs` の `a_short_token_is_checked_in_the_token_layer_alone`: ソースを Rust の字句で読む (`ai_harness::source_tokens::uses_of`)。`verify` を名指すのは `api.rs` の `authenticate` の中の 1 か所だけ、`read_claims` は `session_tokens.rs` の `verify` の中の 1 か所だけ (呼び出し・`use`・別名・メソッドの呼び出し・関数の中の関数のどれでも、名指した所の関数を数える。`session_tokens.rs` の中も読む)。鍵の部品 (`signing_key`・`SigningKey`・`hkdf`・`Hmac`・`hmac`・`Mac256`) を名指すのは `session_tokens.rs` だけ (`rotate_key` は CLI も)、秘密の表 (`short_token_key`・`secrets`) の文字列も `session_tokens.rs` だけ。試験の項目と試験のファイル (`#[cfg(test)] mod x;` のファイルとその下、`ai_harness::source_tokens::test_only_files`) は読まない。
- `the_short_tokens_guard_finds_what_it_looks_for` (新): すり抜けの見本 (行をまたぐ `use` のまとめ・呼び出しの前の空白・`{self as st}` の別名・`session_tokens.rs` の中継の関数・ほかのファイルで鍵の部品や秘密の表を名指す・認証の層の外での呼び出し) がどれも見つかり、正しい形 (コメント・文字列・試験の中の名) は見つからないこと。
- **字句の読み方はハーネスと 1 か所 (レビューの指摘 2)。** ハーネスの番人の `word`・`is_punct`・`ident_at`・`alias_pairs`・`followed` を、`harness/src/source_tokens.rs` (`#[cfg(any(test, feature = "test-support"))]`、`proc-macro2` は feature `test-support` の任意の依存。ハーネス自身の試験は前からの dev 依存) に移し、`uses_of` (語の名指された所と、その関数) と `test_only_files` を足した。ハーネスの `guards.rs` はそれを読む。`source_tokens.rs` の試験 2 つ (`a_use_is_found_however_it_is_written`・`the_test_modules_files_are_found`)。`Cargo.lock` は変わらない。
- 前の番人 (AI-Router でない・環境変数を読まない・アプリの名前を言わない・`println!` は CLI だけ・ffmpeg の入口・ハーネスの 4 つ) はそのまま通る。依存は `hmac` (lock に前からある版) と試験だけの `tracing-subscriber` (同じ)。

## AI-Router の文書 (レビューの指摘 10)

`docs/ai-router.md` の短いトークンの表の `skip_confirmation` が「短いトークンは、書かなければ `false`」と言っていた (38581f7 の残り)。コード (`router/src/session_tokens.rs` の `narrow`、eda40dd で「書かなければ元のまま」) と同じ文書の後ろの説明 (「2. 短いトークンで利用者ごとに分ける」) に合わせて「書かなければ元のトークンのまま。`false` にだけ狭められる」にし、チャットサーバーの短いトークンは書かなければ `false` であることを 1 文足した。AI-Router のコードは変えていない (RAG-System の「すべて許可」が壊れる。A1 で消える)。

## レビューで直したこと

| 指摘 | 直したこと | 試験 |
| --- | --- | --- |
| 1 (必須。期限の後は、取り消してもターンが止まらない) | 行を期限の後も `KEPT_AFTER_END_MS` (24 時間) 残す (`issue` は消さず、`sweep` はそれから)。数えるのは `expires_at > now` の行だけ。`still_holds` は「元のトークンが生きている かつ 行がある」だけ。期限が来ただけのターンは止めない (行は残る) | `a_short_token_holds_its_turn_until_it_is_revoked` (期限の後に id・利用者・鍵の入れ替えで取り消すと偽、取り消さなければ真、24 時間の後の掃除で偽、元のトークン)・`one_user_holds_no_more_short_tokens_than_the_policy_says` (期限の来た行は残り、上限に数えない)・ターンの `a_short_token_revoked_after_its_end_ends_its_turn` (期限 1 秒の短いトークンのターンが、期限の後も取り消さなければ最後まで、利用者で取り消せば `stopped`) |
| 2 (番人のすり抜け) | 上の「番人」 | 番人の見本・`source_tokens` の試験 |
| 3 (印が全体に付いていることを試験が見ていない) | レビューの試験を取り込んだ | `a_claim_changed_under_its_old_tag_is_refused` (狭め方を `{}` にして元の印・主張の全部の欄を 1 つずつ変えて元の印・主張の全部の文字を 1 つずつ変える) |
| 4 (`?end_user=` の `+` が空白になる) | `tokens::end_user_encoded` (percent-encode を解くだけ) を見出しと問い合わせの 1 つの読み方にした。`file_api` の写しを消した | `a_revocations_name_is_read_as_a_headers` (`a+b@example.com` を `?end_user=a+b@example.com` で取り消せる・`a b@…` は別の利用者・`%20` で書けばそちら) |
| 5 (例は「短いトークンの所」より前で落ちる) | 上の「SDK」と方針の P2 の行を書き直した | |
| 6 (S3 の `skip_confirmation`) | 方針の S3 の行に書いた | |
| 7 (文書の漏れ) | 上の「`chat.db` の形が変わった」。SDK の README の先頭 | |
| 8 (a) (`mcp_servers` の狭め方が頼んだ順・重複のまま) | `ToolAccess::narrow` が元の順で、同じものを 1 つにする (`cors_origins`・`connections` と同じ) | host-contract の `a_short_token_keeps_what_both_have`・`a_narrowing_keeps_what_both_have` |
| 8 (b) (V1 の注記 (ii) が不正確) | 「`chat.db` を読めるだけの者は、行の要る短いトークンを新しく作れないが、今ある短いトークンの狭め方 `n` を元のトークンの範囲まで広げて印を付け直せる。`chat.db` には結び付けた AI-Router のトークンが平文で入っている」に直した | |
| 8 (c) (`cors_origins` の大文字小文字) | 記録だけ (方針の V1 の行) | |
| 9 (利用者ごとの同時数) | 上の「数え方」 | `turns::keeping_tests::no_more_of_an_end_users_turns_run_than_its_policy_says`・ターンの `an_end_user_runs_no_more_turns_than_the_policy_lets_one`・方針と CLI と狭め方の試験 |
| 10 (AI-Router の `skip_confirmation` の文書) | 上の「AI-Router の文書」 | |

レビューの試験 `review_every_refusal_is_the_same_answer` も取り込んだ (`every_refusal_of_a_short_token_is_the_same_answer`)。

## 試験

| クレート | 前 (C3 の後) | レビューの前 | 後 |
| --- | --- | --- | --- |
| `ai-chat-server` | 163 | 187 | 194 |
| `ai-harness` | 215 (ignore 2) | 215 (ignore 2) | 217 (ignore 2) |
| `ai-host-contract` (`--all-features`) | 15 | 15 | 15 |

サーバーに足した 31:

- `session_tokens/tests.rs` 22: 狭め方 (残すもの・順と重複・利用者の同時数・欄ごとの `Widens`・狭め方でないもの)・HKDF (RFC 5869)・鍵 (同時に作っても 1 つ・印の鍵は秘密そのものでない・`Debug`)・**偽造** (主張・印の 1 文字・印の切り詰めと継ぎ足し・別の版・大文字・別のサーバーの鍵・秘密そのものを鍵に・0 の鍵・欄の多い/少ない主張・別の利用者・後の期限・行の無い主張・長すぎる、の 29 通り)・**元の印の下で変えた主張** (狭め方を外す・全部の欄・全部の文字)・立っているもの (期限・行・元のトークンが狭められた・1 つの取り消し・鍵の入れ替え・古い世代・元のトークンの取り消し)・走っているターンを保つか (`still_holds`、期限の前と後)・利用者ごとの数 (同時に 16 本で 3 本・ほかの利用者・期限の来た行は数えない・掃除は 24 時間の後)・HTTP: 作って利用者として使う・短いトークンは作れず取り消せない・要求の形のコード (22 通り)・数と 1 分・取り消し (1 つ・利用者・問い合わせの形・元のトークン・鍵)・取り消しの名の読み方 (`+`)・断りは全部同じ答え・狭めた量・アップロードの縛り・CORS・URL から読まない・ログ・型の書き出し。
- `turns/tests/short.rs` 6: ターンは利用者のもの・狭めた道具だけが出る・ターンの数と 1 分は元のトークンで数える・取り消すと走っているターンが止まる・利用者ごとの同時数・期限の後に取り消しても止まる (取り消さなければ最後まで)。
- `guards.rs` 2 (番人と、その見本)。`turns/mod.rs` 1 (`no_more_of_an_end_users_turns_run_than_its_policy_says`)。
- 前の試験を直したもの: `api.rs` の `the_places_of_the_later_steps_say_not_yet` (短いトークンの道を外した)・`turns/mod.rs` の `no_more_of_a_tokens_turns_run_than_its_policy_says` (短いトークンのターンを元のトークンで数える場面)・`files/tests.rs` (`Holder::of` が `Result`)・`cli.rs` (`rotate-session-key`・ターンの数の表示)・`policy.rs` (`concurrency_per_user`)。

ハーネスに足した 2 (`source_tokens.rs`)。host-contract は前の試験に 1 つ確かめを足した。

**変異** (1 つずつ入れて、関わる試験を流し、戻した。どれも試験が落ちる)。レビューの前の 16 個:

| 変異 | 落ちた試験 |
| --- | --- |
| 印を見ない | `a_short_token_is_one_this_server_signed_and_nothing_else` |
| 期限を見ない | `what_a_short_token_stands_on_is_looked_at_each_time` |
| 元のトークンの取り消しを見ない | 同上 |
| 見出し・本文の利用者を優先 | `a_short_token_is_made_and_acts_as_its_user`・`turns::tests::short::a_short_tokens_turn_is_its_users` |
| 作るときの `Widens` を無視 | `a_request_for_a_short_token_is_held_to_its_form` |
| 要求のときの `Widens` を無視 (元の方針を使う) | `what_a_short_token_stands_on_is_looked_at_each_time` |
| 鍵を秘密そのものに (派生しない) | `a_short_token_is_one_this_server_signed_and_nothing_else`・`the_key_is_made_once_and_signs_as_itself_alone` |
| 行を見ない | 偽造・立っているもの・取り消しの 3 つ |
| 世代を見ない | `what_a_short_token_stands_on_is_looked_at_each_time` |
| ターンを持ち主で数える | `turns::keeping_tests::no_more_of_a_tokens_turns_run_than_its_policy_says`・`a_short_tokens_turns_are_counted_among_its_tokens` |
| 短いトークンが作れる | `a_short_token_makes_and_revokes_no_short_token` |
| 利用者ごとの数を見ない | `one_user_holds_no_more_short_tokens_than_the_policy_says`・`short_tokens_are_held_to_their_count_and_their_minute` |
| `file_api.rs` で `verify` を呼ぶ | 番人 |
| 取り消した短いトークンのターンを止めない | `a_short_token_holds_its_turn_until_it_is_revoked`・`a_revoked_short_token_ends_its_turn` |
| `skip_confirmation` を引き継ぐ | `a_narrowing_keeps_what_both_have`・`a_short_token_offers_only_what_it_kept` |
| `cors_origins` を狭めない | `a_narrowing_keeps_what_both_have`・`a_short_tokens_page_is_held_to_its_origins` |

レビューの後の 12 個:

| 変異 | 落ちた試験 |
| --- | --- |
| 期限の後は行を見ない (前の形) | `a_short_token_holds_its_turn_until_it_is_revoked`・`a_short_token_revoked_after_its_end_ends_its_turn` |
| 期限の来た行も数える | `one_user_holds_no_more_short_tokens_than_the_policy_says` |
| 期限の時刻に掃除する (24 時間残さない) | `a_short_token_holds_its_turn_until_it_is_revoked`・`one_user_holds_no_more_short_tokens_than_the_policy_says` |
| `file_api.rs` に行をまたぐ `use … {\n verify,\n}` | 番人 |
| `session_tokens.rs` の中継の関数 (`looks_good`) を `file_api.rs` から呼ぶ | 番人 |
| `verify (db, …)` (空白) | 番人 |
| `{self as st}` と `st::verify` | 番人 |
| 印を `aics_1.<主張>` の先頭 20 文字にだけ付ける | `a_claim_changed_under_its_old_tag_is_refused` |
| 問い合わせの `+` を空白にする | `a_revocations_name_is_read_as_a_headers` |
| 利用者ごとの同時数を数えない | `no_more_of_an_end_users_turns_run_than_its_policy_says`・`an_end_user_runs_no_more_turns_than_the_policy_lets_one` |
| `narrow.concurrency_per_user` の `Widens` を無視 | `a_narrowing_that_widens_is_refused_by_its_field`・`an_end_user_runs_no_more_turns_than_the_policy_lets_one` |
| `mcp_servers` を頼んだ順のまま | `a_narrowing_keeps_what_both_have` |

## 確かめたこと

重いコマンドは、どれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0` で包み、流す前に空きのメモリ (15 GB 以上) を見た。作業ツリーで流した (ほかの子の `chat/apps/chat-ui` の書きかけがある木)。

- `cd chat/apps/backend-rs && cargo test --workspace --locked --all-features --no-fail-fast` を 3 回: 3 回とも server 194・harness 217 (ignore 2)・host-contract 15、失敗 0、揺れなし (レビューの前も 3 回: server 187・harness 215・host-contract 15)。
- `cargo clippy --workspace --all-targets --no-deps --locked --all-features -- -D warnings`: 警告 0。
- `Cargo.lock` の差分は 2 行 (サーバーの依存に `hmac`、試験の依存に `tracing-subscriber`。どちらも lock に前からある版)。ハーネスの `proc-macro2` は任意の依存になったが、lock は変わらない。
- 型: `AI_ROUTER_WRITE_GENERATED=1 cargo test --locked --all-features -p ai-host-contract -p ai-chat-server -- the_frontend` で、新しい `chat/apps/chat-types/src/sessionTokens.generated.ts` を書いた (ほかの生成物は変わらない)。`chat-types` の `exports` に `./sessionTokens`。
- `cargo build -p ai-chat-server --release --locked` の実行ファイルを、手元の模擬の AI-Router (Python の stdlib。capabilities と `/v1/messages` を AI-Router の形で答え、届いた `metadata.user_id` を記録する) につないで確かめた:
  - レビューの前: `token create` → `POST /v1/session-tokens` (`さくら`、`narrow.files_bytes: 100`) は `aics_1.…` (263 文字)・`id`・`expires_at`。短いトークンで作ると `403 session_token_not_allowed`、広げると `400 narrowing_widens`。短いトークンのターン (`end_user` なし) は `turn_end` まで流れ、模擬に届いた `metadata.user_id` は `さくら`。`end_user: "bob"` は `403 end_user_mismatch` で、模擬には何も届かない。短いトークンで 5 バイトを上げ、200 バイトは `files_full`。アプリのトークンは `X-AI-End-User: %E3%81%95%E3%81%8F%E3%82%89` で読めて、名指さないと 404。CORS の見出しに `content-range`。`DELETE /v1/session-tokens/{id}` の後は 401。`bob` の 3 本目は `too_many_session_tokens`。`token rotate-session-key` (世代 2) の後、前の短いトークンは 401・新しいものは 200。`token revoke app` の後は 401。ログに `aics_` も利用者の名も出ない。`chat.db` は 0600。
  - レビューの後 (`concurrency_per_user: 1`、模擬の歩みは 2 秒で、1 歩目は `todo_write`): `token create` は「its turns: 4 at once, 1 of them for one end user.」、`token list` の `TURNS (ALL/USER)` は `4/1`。期限 1 秒の `a+b@example.com` の短いトークンでターンを始め、走っている間に同じ利用者の 2 つ目のターンと、アプリのトークンが同じ利用者を名指すターンは `429 too_many_running`。期限の後 (2.5 秒) に `DELETE /v1/session-tokens?end_user=a+b@example.com` は `{"revoked":1}` で、そのターンは `turn_end` が `stopped`。取り消さない `bob` のターンは最後まで流れた。ログに `aics_` は出ない。
- `cd chat && corepack pnpm install --frozen-lockfile`、chat-types の `tsc`、SDK の ESLint・`tsc`・vitest (74)・`build`、最小の例の ESLint・`tsc`、chat-ui の `chatWorkspaceBoundary.test.ts` (4)。レビューの前に chat-ui の全部 (ESLint・`tsc`・vitest 317・`build`・`build:bundle`) も流した。レビューの後に chat-ui の全部は流していない (ほかの子 (G9) が chat-ui を書いている最中で、この段の変更は番人の試験の 1 ファイルだけ)。chat-ui と最小の例の `check:example` は流していない (上の「SDK」)。
- `cd apps/backend-rs && cargo check --workspace --locked --all-targets`: 通過 (`apps/` のコードは変えていない)。
- `python3 -P scripts/check-doc-links.py` (切れたリンク 0)・`python3 -P scripts/check-code-doc-refs.py` (通過。`git ls-files` を読むので、まだ追跡していない `session_tokens.rs` が名指す文書 (`chat-product-split-2026-11-07.md`) は手で確かめた)・`python3 -m unittest discover -s scripts/tests`。

## C6・C7・P2・S3・V1・I1 に送ること (方針の各行にも書いた)

- **C6**: `/v1/capabilities` は、短いトークンでは狭めた方針 (`TokenRecord.policy`) の `tools` を返せばよい (`access()` がもう狭めてある)。答えに短いトークンの `end_user` と `expires_at` (`TokenRecord.short`) を入れるかを決める。`/v1/models` も短いトークンで使える (`connections` は狭めてある)。
- **C7**: 短いトークンのターンの試験は `turns/tests/short.rs` (重ねない)。
- **P2**: 上の「SDK」の残り。
- **S3**: RAG-System は狭め方なしで短いトークンを作り (`router_turn.rs` の `narrow: None`)、管理者が許せば `approval_mode: "full"` を送る。チャットサーバーの短いトークンは書かなければ `skip_confirmation: false` なので、そのままでは `403 approval_mode_not_allowed`。`narrow.skip_confirmation: true` を書くか、サーバー側がアプリのトークンで `end_user` を名指すかを S3 で決める。
- **V1**: 利用者ごとの 1 分の数を足すか。印の鍵の元の秘密は `chat.db` にある (読めるだけの者は今ある短いトークンの狭め方を広げられる)。期限の来た短いトークンで始めたターンは、取り消さない限り 24 時間まで止めない。`narrow.cors_origins` は大文字小文字まで同じでないと通らない (固い側)。
- **I1**: インストーラが足すものは無い (鍵は初めて要るときに `chat.db` に作る)。`chat.db` を写す運用では、`secrets` の行も秘密として扱う。
