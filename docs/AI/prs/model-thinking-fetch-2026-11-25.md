# モデルの Thinking をサーバーから取得するボタン (2026-11-25)

**同じ日に置き換えた。** サーバーの申告を読むだけで、本当に効くか・送り方が合っているかは分からない、という利用者の指摘で、`POST /admin/models/facts` と「サーバーに問い合わせる」を消し、モデルを実際に呼んで確かめて DB に保存する形にした: [model-checks-2026-11-25.md](model-checks-2026-11-25.md)。

頼まれたこと: 「モデルの Thinking も、OpenAI 互換の API でモデルの一覧を取得するのと同じように、取得ボタンが欲しい」。

## 前の状態

- モデルのペインの Thinking の欄は、行が空にしていると「自動 (サーバーの値: …)」を出す。その値は死活の巡回が**保存した行**を 1 分ごとに聞いたもの (`row_facts`、`GET /admin/endpoints` の `status[].server`。model-facts-from-backend-2026-11-22.md)。
- だから、保存前の行・URL やモデル名を変えた行は、保存して次の巡回が来るまで「まだ応答なし」のままだった。押して聞く道は無かった (モデル一覧の取得 `POST /admin/models/discover` は一覧が言う窓と画像だけで、思考は聞かない)。

## 変えたこと

| 何 | どこ |
| --- | --- |
| `POST /admin/models/facts` `{service, url, model, api_key?, row_id?}` → `{context_length, images, thinking, tools, listed}`。巡回と同じ尋ね方 (`LlmClient::facts_without_pull`。pull も読み込みもしない) で聞き、行がその欄を空にしたときの読み方 (`abilities_of`) で返す。`status[].server` と同じ形 | `apps/backend-rs/router/src/admin.rs` (`model_facts`) |
| 鍵の決まり (書いた鍵、なければ種類と URL が同じときだけ保存済みの行の鍵) を discover と共用にした | `admin.rs` (`AskKey`) |
| 画面: Thinking の欄の下に「サーバーに問い合わせる」 (「サーバーから取得」は値の出どころの印の文言なので、ボタンは別の名前にした)。答えはそのペインの「サーバーの値」(Thinking・窓・画像・道具) に使い、表には書かない。サーバー・鍵・モデル名が変わったら答えは消える | `apps/ai-router-admin/src/screens/endpoints/editor/LlmFields.tsx` (`FetchLine`)、`screens/models/panes/ModelPane.tsx`、`ModelsScreen.tsx`、`serverModel.ts` (`factsRequestFor`)、`useDiscover.ts` (`useAsk` に一般化)、`api/`、`locales/` |
| 文書 | `docs/api/admin-api.md` (§6.1.1)、`docs/ai-router.md` |

## 決めたこと

- **押したときの控えは使い捨て。** 呼び出しと巡回が共有する `ModelCatalog` は答えも「答えなし」も 1 分控える。直した直後に押して 1 分前の「答えなし」が返らないように、押すたびに新しい catalog で聞く (打ちかけの URL の答えを呼び出しの控えに残さないためでもある)。
- **一覧も同時に聞く。** OpenAI 互換の思考は llama-server の `/props` からしか分からず、`read_facts` は `/props` が無くても失敗にしない。それだけだと「届かない・鍵が違う」と「何も言わない (vLLM・公開の API)」が区別できないので、一覧 (`list_models`) の失敗を discover と同じ code で返す。一覧にそのモデルがあるかを `listed` で返す (Ollama のタグなしは `:latest` と同じとみなす)。一覧に無くても、サーバーが言った値は返す (単体の llama-server の `/props` はモデル名を問わず答える・長い一覧は切れる)。画面は値と並べて「一覧に無い」と注意だけ出す。
- **表には書かない。** 行の欄を空にしておけば、実行時もサーバーの値を使う (model-facts-from-backend-2026-11-22.md の「管理者が書いた値が勝つ。空ならサーバー」のまま)。ボタンは「自動」が何になるかを今見せるだけ。違う値にしたいときは、今までどおり選ぶ。
- **深さ (Effort) は取得しない。** どのサーバーも、選べる深さを言わない。深さは種類 (と送り方) で決まる今の表のまま。

## 分かっている限り

- OpenAI 互換で思考を言うのは llama-server だけ。vLLM・公開の API では「サーバーは Thinking について答えませんでした」と出し、手で選ぶ。
- llama.cpp のルーターモードでは、読み込まれていないモデルのテンプレートは読めない (`autoload=false` で聞くので、押しても読み込まない)。読み込まれていれば答える。

## 確かめたこと

- `cargo test --workspace`: 新しい試験 2 本 (`a_model_s_facts_are_asked_on_a_press`: テンプレートで toggle/none、`/props` の無いサーバーは `null` で 200、一覧に無いモデルは `listed: false`、届かないサーバーは `discover_unreachable`、入力の誤り。`a_model_s_facts_are_asked_with_a_discovery_s_key`: 保存済みの鍵・書いた鍵・ほかの URL には送らない・答えとログに鍵が出ない) と、管理トークンだけが呼べる道の一覧に足したもの。
- 管理画面: `pnpm run lint`・`typecheck`・`vitest` (ボタンの有効/無効、答え・無言・一覧に無い・失敗の表示、`factsRequestFor`、道の表)。
- 実際に押した (使い捨ての台本、コミットしていない): 本物の `ai_router` (debug) と、模擬の llama-server (`/props` のテンプレートが `enable_thinking` を取る) と `/props` の無い OpenAI 互換サーバーを起こし、headless Chrome でモデルのペインのボタンを押した。llama-server では、保存していないモデル名に書き換えたあとでも「サーバーの答え: 切り替え可」と窓 16384 が出て、一覧に無い注意も並んだ。モデル名を戻すと前の答えは消えた。`/props` の無いサーバーでは「答えませんでした」が出た。`e2e/checks.mjs` は作り直し前の画面の台本なので (README)、ここには足していない。

## 後の修正 (同じ日)

- 一覧に無いモデルでもサーバーの値は返す、という作りに、文書と画面を合わせた (前は文書が「全部 null」と書き、画面は値を隠していた)。試験に「単体の llama-server は一覧に無い名前でも答える」を足した。
