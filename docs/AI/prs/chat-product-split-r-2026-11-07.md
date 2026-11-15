# 互換 API の拡張 3 つと、行選びの欄 (段 R1〜R4、2026-11-07)

読むだけの子のレビュー (公式の SDK の実物の確認・試験 15 回で揺れなし) の指摘を直してからコミットした。直したのは、前の行の覚え (トークンごとの上限と、答えたあとに覚える)・利用者の名の決まりを 1 つに・本文の欄を断らない・`X-AI-Prefer-Row` の説明・束の `external` の計算を 1 か所に。

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の §2 と R1〜R4。元の調査は [harness-placement-2026-11-07.md](../research/done/harness-placement-2026-11-07.md) の §2・§3 (互換 API の呼び手が得られないもの 3 つ)。互換 API の元の記録は [ai-router-compat-api-2026-11-01.md](ai-router-compat-api-2026-11-01.md)、思考の署名は [anthropic-thinking-signature-tool-search-2026-10-28.md](anthropic-thinking-signature-tool-search-2026-10-28.md)。利用者向けの取り決めは [docs/ai-router.md](../../ai-router.md) の「拡張の見出し」。

チャットサーバーが AI-Router の互換 API の最初の呼び手になる (C2) ための段。ハーネスが今プロセスの中で使っている `slot_user`・`choose_member`・`slot_wait` に当たるものを、見出しで外から使えるようにした。見出しの無い要求は、今までどおりに扱う。

## 何を変えたか

| 段 | 変えたこと | ファイル |
| --- | --- | --- |
| R1 | 行の枠の順番を 2 段にした。待っている**当事者** (party) の間で順に回し、当事者の中では**利用者**の間で順に回す (`llm_slots::Caller`)。互換 API は、トークンを当事者、`X-AI-End-User` (と OpenAI の `user`・Anthropic の `metadata.user_id`) を利用者にする | `core/src/llm_slots.rs`・`router/src/completion.rs`・`router/src/chat_request.rs`・`openai_wire.rs`・`anthropic_wire.rs` |
| R1 | 利用者の名の決まりを 1 つにした (`tokens::end_user_name`・`tokens::MAX_END_USER_CHARS`)。互換 API の見出しと本文の欄・ターン API の `end_user`・短いトークンの `end_user` が全部これを通る。「短いトークンの利用者が要求の名乗りより先」も 1 つ (`TokenRecord::end_user_for`) にし、持ち主の鍵の形も 1 つ (`files::holder_of`) にした | `router/src/tokens.rs`・`files.rs`・`turns/request.rs`・`turns/run.rs`・`session_tokens.rs` |
| R1 | 束の前の行の覚えを、トークンと束ごとから、トークンの利用者と束ごとにした。覚えはトークンごとに上限 1,024 件の LRU で、行が答えたあとにだけ足す (ターン API も同じ覚えを使うので合わせた。窓はトークンのもの) | `completion.rs`・`turns/run.rs`・`window_api.rs` |
| R2 | `X-AI-Prefer-Row`: 束の要求を、その行が落ちておらず枠が空いていればその行へ (`choose_member` の「前の行」に渡す)。思考は「その行が作ったもの」として扱い、別の行が受けたら外す。行を名前で呼んだ要求に別の行を書くと、思考だけが外れる。応答の `X-AI-Row` は前からある | `completion.rs` の `pick`・`preferred_row` |
| R3 | `X-AI-Wait-Events: 1` のストリームの要求は、枠を 2 秒待つと `ai_router_wait` (`ahead`・`done`) を知らされる。OpenAI の形は SSE のコメント行、Anthropic の形は名前の付いた出来事。そのために、ストリームの要求は枠とモデルを応答の前でなく裏の仕事の中で待つようにした (知らせない要求は、最初の部品が来るまで状態を決めないので、今までどおり HTTP の 503・502) | `completion.rs` の `serve`・`Piece`・`Serving::take_slot`/`take_model`、`chat_request.rs` の `StreamWriter::wait`・`wait_data` |
| R4 | `/v1/models` の項目と `capabilities` の `bundles` に `external` を足した (束は、使える行のどれかが公開 API か。計算は `models::reaches_out` の 1 か所)。ほかの欄は確かめただけ (下の「R4 で確かめたこと」)。行のサーバーの答えを出すことは R5 に分けた | `router/src/models.rs`・`router/src/capabilities.rs`・`router/client/src/capabilities.rs` |
| 文書 | 互換 API の節に「拡張の見出し」(見出しの名前・値・既定・失敗の形)・誤りの表・`/v1/models` と `capabilities` の欄・束の選び方・短いトークンの `end_user` の決まり | `docs/ai-router.md` |
| 方針 | §2 に決めたことと列の席の話、§9 の R1〜R4 に ✅、R5 の行、C2 の「先に要る」を R1〜R5 に | `docs/AI/plan/open/chat-product-split-2026-11-07.md` |

## 取り決め

| 見出し | 値と上限 | 既定 | 使えない値 |
| --- | --- | --- | --- |
| `X-AI-End-User` | 前後の空白を除いて 1〜256 文字、制御文字なし、`/` は使える。見出しは ASCII だけ (本文の欄は Unicode) | 無し (トークンそのもの) | 見出しは `400 invalid_end_user`。本文の欄 (`user`・`metadata.user_id`) の使えない値は、断らずに名乗り無しとして読む |
| `X-AI-Prefer-Row` | 行の id。空でなく、文字として読めること | 無し (覚えた前の行) | `400 invalid_prefer_row`。束にない・トークンが使えない・表に無い行は**断らない**。覚えた前の行も見ずに束が選び (最初の要求と同じ)、思考は必ず外れる。どの場合も同じ道なので、行があるかは分からない |
| `X-AI-Wait-Events` | `1` か `0` | `0` | `400 invalid_wait_events` |

- 待ちの知らせの中身: `{"type": "ai_router_wait", "ahead": <先に枠を得る呼び出しの数>, "done": false}`。知らせたときだけ、枠を得たところで `{"ahead": 0, "done": true}`。どれも返事の最初の中身より前。2 秒は `llm_slots::NOTICE_AFTER` (ハーネスの `slot_wait` と同じ)。そのあとは 0.5 秒ごとに見て、件数が変わったら知らせる。
- 失敗の形: 知らせを 1 つでも出したら、状態 200 とヘッダはもう送ってある。そのあとの `rows_busy`・`model_busy`・`upstream_error` は、その形の誤りの出来事 (OpenAI は `data: {"error": …}` と `[DONE]`、Anthropic は `event: error`)。
- 名も行の名前も、ログ・応答・誤りに出さない。利用者の名は、行のサーバーにも送らない。

## 判断

- **公平さは core の `llm_slots` に 2 段で入れた。** 互換 API の要求は、今もハーネスの呼び出し (`uid:N`) と同じ枠の列に並ぶ。列を 2 つにするとそれぞれが枠を数えてしまうので、1 つの列の順番を 2 段にした。ただの名前は「利用者 1 人の当事者」なので、ハーネス (`uid:N`)・埋め込み・`calls.rs` の呼び出しは何も変えずに今の順番のまま (既存の `users_take_turns` などがそのまま通る)。
- **名乗りを信じるのは、トークンの取り分の中だけ。** 当事者の順番が先なので、利用者を何人名乗っても、ほかのトークンの順番は変わらない (試験 `naming_users_divides_a_tokens_share_and_takes_nothing_from_another`)。名は権限を変えない。
- **短いトークンの利用者は、そのトークンのもの。** 画面に渡る短いトークンで、ほかの利用者を名乗ってその人の順番を使えないようにした。ターン API が短いトークンの `end_user` を読まないのと同じ扱いで、規則は `TokenRecord::end_user_for` の 1 か所 (互換 API の `end_user_of`・ターン API の `turn_owner` と前の行の覚えが使う)。見出しの名の形が悪いときは、短いトークンでも 400 にする (形の検査は、だれのトークンかに関わらず同じ)。
- **名の決まりは 1 つ、上限は 256 文字。** 前は互換 API (256・trim・`/` 可)・ターン API (128・trim しない)・短いトークン (128・trim・`/` 不可) で値が違った。`tokens::end_user_name` 1 つにした: 前後の空白を除き、1〜256 文字、制御文字なし。256 は Anthropic の `metadata.user_id` の上限で、エージェントの CLI には 128 文字を超える `user_id` (利用者・アカウント・セッションの id をつないだもの) を送るものがある。ターン API と短いトークンも 256 になった。ターン API の名も trim した形で持つ (前後の空白だけ違う 2 つの名は同じ利用者)。
- **`/` は全部で許す。** 名を `/` で区切る所は、持ち主の鍵 `token/end_user` (`files::holder_of`。仮置きのファイル・ターンの持ち主・確認待ちのカード) だけである。トークンの id は 12 桁の 16 進 (`tokens::new_id`) で `/` を含まないので、鍵の最初の `/` が必ず id の終わりになり、`T/a/b` はトークン `T` の利用者 `a/b` としか読めない。鍵は丸ごと比べるだけで、分けることも、道 (ファイルの置き場) にすることも無い (ファイルの中身は SHA-256 の名で置く)。だから区切りが曖昧にならない。前に短いトークンが `/` を断っていたのは、この確かめが無かったため。
- **本文の欄は断らない。** OpenAI の `user`・Anthropic の `metadata.user_id` は、標準のクライアントが自分の決まりで埋める欄で、前は読んでいなかった。使えない値 (空・257 文字以上・文字列でない・制御文字) で 400 にすると、今まで通っていた要求が落ちる (方針 §10)。だから名乗り無しとして読み飛ばす。見出し `X-AI-End-User` は拡張そのものなので、厳しく 400 にする。
- **`X-AI-Prefer-Row` は「前に答えた行」として読む。** 思考を残すかは「受けた行 = 名指した行」で決める。名指した行が束に無い・使えない・表に無いときは、覚えた前の行も見ずに束が選び、思考は必ず外れる。行がある場合と使えない場合が同じ道を通るので、それが表にあるかどうかで答えが変わらない (行の有無を探る手がかりにならない。試験 `a_row_the_token_may_not_use_is_not_named_back`)。形の悪い値 (空・ASCII でない) だけは 400 にした。値を表と照らさずに決まるので、何も漏らさない。
- **`X-AI-Row` は束しか許されないトークンにも中の行の id を見せる** (前からそう)。`X-AI-Prefer-Row` に書くために要る。見せるのは、そのトークンが束を通して使える行だけ (公開 API の行は `external_providers` が無ければ選ばれない)。運用者には「行の id に見せたくない名前を付けない」と文書に書いた。
- **OpenAI の形はコメント行にした。** OpenAI のストリームは名前の無い `data:` だけで、公式の SDK は名前の付いた出来事も chunk として呼び手に渡す作りである。Python の SDK で手で確かめると、`chunk.object` の無い壊れた chunk を返した。コメント行は SSE の決まりでどの読み手も読み飛ばす。Anthropic の形は、API が出来事の種類を足すことを予告していて、SDK も知らない名前を読み飛ばすので、名前の付いた出来事にした (チャットサーバーは Anthropic の形で呼ぶので、`llm-wire` の Anthropic の読み手が名前で拾える)。中身の JSON は両方で同じ。
- **待ちの終わり (`done`) も知らせる。** ハーネスは枠を得ると状態を `inference` に戻す (`chat_once`)。返事の最初の出来事を待つと、モデルの読み込みと前置きの処理の間も「前に 0 件」と出続ける。チャットサーバーがハーネスと同じ表示を作れるように、終わりを 1 つ足した。方針の `ahead` だけの形からの足しである。
- **知らせを出さない要求の状態の決まりは変えない。** ストリームの要求の枠とモデルの待ちを裏の仕事に移したが、最初の部品 (待ちの知らせ・返事・断り) が来るまで応答を作らないので、知らせない要求は今までどおり HTTP の 503 になる。呼び手が待っている間に切れたら、仕事は `sender.closed()` で止まり、列と同時実行の数を返す (試験 `a_caller_that_goes_away_while_it_waits_leaves_the_queue`)。
- **前の行の覚えは利用者ごと。** 1 つのトークンで多くの利用者の会話を中継すると、トークンごとの覚えは人ごとに入れ替わり、思考を外してばかりになる。チャットサーバーは `X-AI-Prefer-Row` を書くが、書かない呼び手のために、覚えも利用者ごとにした。
- **覚えの上限はトークンごとに 1,024 件、消すのはそのトークンの古いものだけ。** 前は全体で 4,096 件に達すると全部を消していた。鍵の利用者は呼び手が名乗るので、1 つのトークンが名乗り続けると、ほかのトークンの覚えまで消せた。今は、トークン → 小さな LRU (`completion::Recent`) で、超えたらそのトークンの中で一番長く使われていない会話を消す (読んだら使ったことにする)。1,024 は、1 つのアプリの、同時に話している数百人 × 少しの束を収める数である。それより多くを中継する呼び手は `X-AI-Prefer-Row` を書くので覚えが要らない。名を毎回替えるトークンでも、1 トークンあたり多くて 1 MiB ほどにとどまる (名は 256 文字まで)。トークンの数は管理者が作る表の数で、短いトークンは元のトークンの id を使うので、外側の表は大きくならない。
- **覚えるのは行が答えたあと。** 前は行を選んだところで覚えていたので、モデルを呼ばずに終わる要求 (400・429・503) も鍵を足し、前の行を書き換えていた。今は、ストリームでない要求は返事を得たあと、ストリームは返事を終えたあと (呼び手が止めたものも、行は答えている) に覚える。行が失敗したら覚えない。思考を作った行が覚えに残るので、次の要求で思考が正しく戻る。ターン API は、行が落ちているかを確かめたあとに覚える。

## R4 で確かめたこと

ハーネスの子の行選び (`harness/src/subagent.rs` の `pick_subagent_row`・`delegable_rows`、`llm_calls.rs` の `resolve_image_model`) が行について読むものを、`/v1/models` と `capabilities` と並べた。

| ハーネスが読むもの | `/v1/models` | `capabilities` | 今回 |
| --- | --- | --- | --- |
| 行の id・名前 | `id`・`display_name` | `rows[].id`・`label` | そのまま |
| 死活 (`liveness.answers`) | `state` | `rows[].state`・`bundles[].state`・`up` | そのまま |
| 画像 | `images` | 同じ | そのまま (表の値。束は最小) |
| 思考と深さ | `thinking`・`thinking_levels` | 同じ | そのまま |
| 窓 | `context_length` | 同じ | そのまま (表の値だけ。下の「残したこと」) |
| 公開 API か (SR-45) | 無かった | `rows[].external` だけ。束には無かった | **`external` を両方に足した** |
| 同じ公開 API か (`same_origin`) | 無い | 無い | 足していない (下) |
| GPU のグループ (別グループを先に) | 出さない | 出さない (URL・グループ・鍵は出さない決まり) | 足していない。子に束を渡せば、AI-Router の `choose_member` が枠の空いた・仕事の少ない行を選ぶので、呼び手がグループを知らなくてよい |
| `confirm_reads` | 無い | 無い | 足していない。行のサーバーの性質でなく、チャットの確認の方針なので、チャットサーバーの接続の設定に置くもの (C2) |
| ツールを呼べるか | 無い | 無い | 足していない (下) |

`external` を束に足したのは、子を束に渡すと、束の中の公開 API の行が受けうるからである。中身はトークンの方針で絞った後の行で決める (公開 API の行がトークンに許されていなければ `false`)。`ai-router-client` の `BundleInfo` に欄を足した。`capabilities` の型は TypeScript に書き出していないので、生成した型 (`*.generated.ts`) は変わらない。`ai-contract` の型も変えていない。`docs/ai-service-protocols.md` は AI サービス (エンジン) の取り決めで、互換 API の欄を書いていないので、変えていない。

## 確かめたこと

- `cargo test --workspace --locked`: 全部通過 (core 374・router 341・harness 186 ほか)。`cargo test -p ai-router --lib extensions` は 5 回続けて 15 件通過。`cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。`scripts/check-pack-crates.sh`: 通過。`check-doc-links.py`・`check-code-doc-refs.py`: 通過。RN7 の番人 (`router/src/guards.rs`) は変えずに通った。
- 新しい試験 (`core/src/llm_slots.rs` 1 件・`router/src/completion/tests/extensions.rs` 15 件・`models.rs`・`capabilities.rs`・`session_tokens/tests.rs` の追記):
  - R1: `parties_take_turns_and_their_users_take_turns_within_them` (core)。`the_end_users_of_a_token_take_turns`: 枠 1 の行に、同じトークンの alice が 3 件、bob が 2 件 (`user` と `metadata.user_id` で) を並べると `a1, b1, a2, b2, a3`。`naming_users_divides_a_tokens_share_and_takes_nothing_from_another`: 3 人を名乗るトークンと名乗らないトークンで `x1, y1, x2, y2, x3`。`an_end_user_is_named_within_limits` (見出しの使えない名は 400、本文の欄の使えない値と `team/alice` は通る)・`the_bodys_fields_name_an_end_user_or_none`・`the_end_user_is_the_headers_the_bodys_or_the_short_tokens_own`。短いトークンの `what_is_asked_for_is_checked` (257 文字と制御文字は断り、` team/alice ` は `team/alice` として通る)。
  - R2: `a_bundle_takes_the_row_a_caller_names_while_it_can` (名指しの行・枠が埋まる・落ちる・行を名前で呼ぶ・形の悪い値)・`a_row_the_token_may_not_use_is_not_named_back`・`each_end_users_row_is_remembered_apart`・`a_request_refused_before_the_call_is_not_remembered` (行の系統が取れない欄の 400 では前の行が替わらない)・`a_tokens_memory_of_rows_is_its_own_and_forgets_the_oldest` (トークン B が 5,120 人を名乗っても A の覚えは残り、B は自分の古いものから忘れる。A の中では一番長く使われていないものが消え、読んだものは残る)。
  - R3: `a_wait_is_told_in_the_stream_only_to_a_caller_that_asks` (両方の形。頼まなければ出ない・待たなければ出ない・SDK の読み方で見た返事が知らせの有無で同じ・`X-AI-Row` が付く)・`a_waiting_request_is_told_how_many_are_ahead` (`(1, false), (0, false), (0, true)`)・`a_told_wait_that_ends_unserved_is_an_event`・`a_caller_that_goes_away_while_it_waits_leaves_the_queue`。
  - 見出しの無い要求: `a_request_without_the_headers_is_served_as_before` (両方の形・ストリームありなし。利用者の名が行のサーバーに行かない)。既存の `every_family_in_reaches_every_family_out` ほか 29 件もそのまま通る。
- 公式の SDK: 手元の使い捨ての venv に `openai` 2.48.0・`anthropic` 0.125.0 を入れ、知らせを含むストリームを返す模擬のサーバーから読んだ。どちらも知らせを読み飛ばし、返事を `hello` と読んだ (Anthropic は `messages.stream` と `create(stream=True)` の両方)。OpenAI の形に名前の付いた出来事を置くと、SDK が壊れた chunk を渡して落ちることも確かめた。道具はリポジトリに入れていない。

## 残したこと

- **行のサーバーの答えは出ていない (R5 に分けた)。** ハーネスは、画像・思考・窓・ツールの呼び出しを、行のサーバーの答え (`ModelFacts`・`LlmClient::window`・`image_capability`) を先に、表の値をあとに使うが、`/v1/models`・`/v1/capabilities` は表の値だけを返す。ツールを呼べるかは、表にもサーバーへの問い合わせにも無い。死活の巡回で答えを 1 か所に持ち、2 つの道がそれを読む形を、方針の R5 にした。管理画面は変えない。
- **同じ公開 API かは出ていない。** SR-45 の「親と同じ公開 API の行にだけ子を渡す」は、今の欄では「親と同じ行 (か束)」に狭めるしかない。URL は出さない決まりなので、出すなら秘密の鍵で作った不透明な印になる。サブエージェントを別の公開 API のモデルに任せたくなったら足す (方針 §2)。
- **ターン API の経路の当事者は uid のまま。** ハーネスの呼び出し (`slot_user(uid)`。ターンの利用者ごとの uid) は、それぞれが当事者 1 つとして並び、トークンの取り分にはまとまらない。ターン API の経路は C2・A1 で消えるので、変えていない。
- **列の上限は行ごと** (方針 §2 に書いた)。`MAX_WAITING_PER_ROW` (32) はトークンごとでなく行ごとの上限で、R1 の公平さは列の中の順番にだけ効き、列に入れるかには効かない。同時数を高くしたチャットサーバーのトークンが席を埋めると、ほかのトークンは `429 queue_full` になる。C2 で、チャットサーバーのトークンの同時数と合わせて見る。
- **ストリームの列の上限は少し越えうる。** ストリームの要求は、32 件の上限を見てから裏の仕事で列に入るまでに間があり、同時に来た要求が 32 件を超えて並べる。トークンの同時数の上限があるので、越える数には限りがある。
- 前から (直していない): 互換 API のチャットは、枠の順番に要求のクラスを渡していない (`LlmSlots::acquire` は `interactive` 固定)。窓の下の `batch` の要求も、枠の中では `interactive` と同じ順に並ぶ。埋め込みはクラスを渡している。
- 前から (直していない): `X-AI-Row` は `HeaderValue::from_str` に通らない行の id (ASCII でない文字) では、見出しを付けずに黙って落ちる。行の id の形に決まりが無い。
- 埋め込み (`/v1/embeddings`) は `X-AI-End-User` を読まない (方針の範囲はチャット)。OpenAI の新しい欄 `safety_identifier` も読まない。
