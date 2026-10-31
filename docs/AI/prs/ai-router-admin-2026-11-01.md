# AI-Router の管理画面 (段 F7、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の F7。設計は §5 (トークンと方針)・§6 (API の `/admin/...`)。前の段は [ai-router-arbiter-windows-2026-11-01.md](ai-router-arbiter-windows-2026-11-01.md) (R3、順番待ちの様子 `GET /admin/arbiter`) と [ai-router-services-api-2026-11-01.md](ai-router-services-api-2026-11-01.md) (R5)。API と作り方は [docs/ai-router.md](../../ai-router.md)。

## 何が起きていたか

AI-Router のトークン・エンドポイントの表・束は、管理の CLI (`token create`・`endpoints import`・`bundles set`) でしか変えられなかった。HTTP で管理できるのは、順番待ちの様子 (`GET /admin/arbiter`) だけだった。F7 の「管理画面」は、画面だけでなく、画面が呼ぶ管理の API から要る。方針の F7 の文は「AI-Router が静的なファイルとして配る道を足す」としか書いていなかったので、API もこの段で足した (オーケストレーターの判断。`router/` の新しいファイルで、CLI と同じ中の関数を使う)。

## 変えたもの

### AI-Router (`router/`)

| 何 | どこ |
| --- | --- |
| 管理の API: `GET`/`POST /admin/tokens`・`PUT /admin/tokens/{id}/policy`・`DELETE /admin/tokens/{id}`・`GET`/`PUT /admin/endpoints`・`GET`/`PUT /admin/bundles`。`admin` の方針を持つトークンだけが入れる (`admin_only`。`GET /admin/arbiter` も同じ `require_admin` を通す) | `admin.rs` (新規) |
| 画面のファイルを `admin_ui_dir` から `/ui/` で配る。トークン不要。方針は `script-src 'self'` ほか、`/` は `/ui/` へ移す。`..`・隠しファイル・外へ出るリンクは見つからない。拡張子の無い場所 (`/ui/tokens`) は `index.html` | `admin_ui.rs` (新規) |
| `tokens::set_policy` (方針の取り替え)・`tokens::revoke_id` (id だけで取り消す。名前が別のトークンの id と同じでも取り違えない。`revoke` はこれと同じ中身を共有) | `tokens.rs` |
| `bundles::lost_members` (表から消えた行を、まだ名指ししている束)。CLI の `endpoints import` の警告も、これを使うようにした (同じ検査が 2 か所になるため) | `bundles.rs`・`cli.rs` |
| `ApiError::detail` (管理の API だけが、方針・表・束が使えない理由を英語で足す) | `api.rs` |
| 設定 `admin_ui_dir` (任意・絶対パス) | `config.rs`・`server.rs` |

### 管理画面 (`apps/ai-router-admin/`、新規)

Vite + React + TypeScript。トークンの一覧・作成 (秘密は 1 度だけ見せる)・方針の編集・取り消し、エンドポイントの表 (行ごとの状態つき)、束、順番待ち (3 秒ごと)。日本語と英語、暗い・明るい、スマホの幅。管理トークンはそのタブの `sessionStorage` にだけ置く。`401` でサインアウトする。

- **RAG-System の画面の部品を借りる。** 「AI サービス エンドポイント」の行の編集 (`BackendRowCard`・`GroupOverview`・`SelectMenu`・行の編集の関数・表の訳・全体の CSS) は `apps/frontend-web/src` のものを、別名 `@rag-web` で読む。写さない。1 つのことは 1 か所にし、段 C5 で RAG-System から消すときに、部品の置き場を管理画面へ移す。
- 借りる側の `react` などは、管理画面の `node_modules` のものに揃える (`vite.config.ts` の `resolve.dedupe` と `tsconfig.app.json` の `paths`)。揃えないと、画面に React が 2 つ入る。
- 借りた部品に、挙動を変えない小さな足し物をした: ベンチマークの欄を出さない `benchmark={false}` (`BackendRowsHead`・`BackendRowCard`・`RowStatusCells`。既定は今までどおり)。AI-Router は起動時のベンチマークをしないため。環境変数に触れる 3 つの文 (`OPENAI_API_KEY` を鍵の代わりに使う、など。AI-Router は環境変数を読まない) は、管理画面の訳 (`admin.reusedText`) で取り替える。
- 借りた部品の訳は、RAG-System の訳ファイルから `settings.aiBackends`・`setup.fields.secretConfigured`・`common.close` だけを取る。
- `package.json` と `pnpm-lock.yaml` は管理画面のもの (workspace にはしていない。`frontend-web` の lockfile の場所を動かさないため)。入れるのは dev のコンテナの中。ホストの `node_modules` は、ユーザー 1000 で入れたので、ホストで `tsc`・`eslint`・`vitest`・`vite build` が動く。

## 判断

- **鍵は答えに出さない。** `GET /admin/endpoints` は、鍵のある行を `api_key: ""` で返す。`PUT` で、`""` のままの行は今の鍵を残し (同じ id・同じ URL のとき)、欄が無い行は鍵を消し、文字があれば新しい鍵にする。URL を変えた行は、`""` でも鍵を引き継がない: 鍵は、もらった URL にだけ送る決めだから (RAG-System の `or_configured` は URL を見ないが、あちらは認証済みの管理者の設定画面、こちらは鍵を一切出さない面で、引き継ぎ先の URL が変わると鍵が別のサーバーへ渡るため)。画面は、行の鍵の欄が「設定済み」のままか、文字が入ったか、入れて消したかで、この 3 つを分ける。部品に手を入れずに済んだ。
- **状態の `error` に、鍵の伏せ字が混ざる。** 実機で見つけた。OpenAI は、間違った鍵を `sk-DEMO-**********-123` のように伏せ字で答えに書く。鍵のある行では、サーバーの答えのうち `": "` より前 (`HTTP 401 Unauthorized`) だけを返す (`status_error`)。鍵の無い行は、そのまま返す。
- **自分のトークンは、この API では取り消せず、`admin` も外せない (`409 own_token`)。** 1 つしか管理トークンが無いときに、ボタン 1 つで締め出されるのを避ける。CLI からは今までどおり何でもできる。
- **名前でなく id で取り消す。** CLI は id か名前のどちらでも取り消す (人が打つため)。API は id だけにした。名前が別のトークンの id と同じとき、取り違えるため (`revoking_by_id_does_not_take_a_name_for_an_id`)。
- **理由は `error.detail` に英語の文で足す。** 「API の誤りは文でなくコード」の決めは変えない。`code` が判断に使う値で、画面が言葉にする。`detail` は、使えない方針・表・束を直す人が読む、検査の理由 (`Policy::validate` などの文) で、管理の API にだけある。
- **画面のファイルにトークンは要らない。** ファイルはプログラムで、ルーターの持ち物ではない。持ち物は `/admin/...` にあり、トークンの検査を通る。`admin_ui_dir` が無ければ `/ui/` は無く、`/` は今までどおり、トークンを求める。
- **画面の場所は URL の `#` (`#/endpoints`)。** ルーターは 1 つのページだけを配る。`/ui/tokens` のような場所も `index.html` を返すので、配り方は変えずに済むが、ブラウザの履歴の部品 (`history`) は使わない。
- **束の「入れる行」は表の順に試す。** `SelectMenu` の複数選択が、表の順で返すため。方針の「試す順」を画面で入れ替える道は、今は無い。
- **方針の「ツールを切る」は、名前を書いた行を切るだけにした。** `tools.tools` の `true` には効き目が無い (提供元が切っていれば切れたまま) ので、画面は `false` だけを持つ。`mcp:<server>` の提供元など、画面に出ない提供元は、編集しても消さずに戻す。
- **管理画面の訳の文は `admin.*` に置く。** RAG-System の訳ファイルには足さない (C5 で消えるのは、あちらの `settings.aiBackends` だけにしたい)。
- **CSP は `admin_ui.rs` の定数。** `deploy/content-security-policies.env` は RAG-System の Caddy とバックエンドの値の正本で、AI-Router は別のリポジトリへ分けるので、そこに入れない。値は、画面の試験 (`shared.test.ts`) が見る `index.html` の形 (インラインのスクリプトが無い) と合わせてある。

## 試験

- `cargo test -p ai-router`: 226 件が通る。新規 17 件:
  - `admin` 9 件: 管理でないトークンはどの道でも `403`・トークンの作成 (秘密は答え 1 つだけ・一覧にもハッシュにも無い・作ったものが使える)・方針の取り替えが次の要求で効く・取り消しが次の要求から効く・使えない方針は理由つきで断り何も作らない・名前が使われている・呼んでいるトークン自身は取り消せず `admin` も外せない (ほかの欄は変えられる)・表に鍵が出ない・表示のまま送ると鍵が残る・鍵を書けば替わり、欄を消せば消え、URL を変えた行へは移らない・使えない表は丸ごと断る・消えた行を束が名指ししていれば言う・束の取り込みと同じ検査・鍵を含む状態の `error` (`status_error`)。
  - `admin_ui` 5 件: トークン無しで配る・方針と `nosniff` ほか・`assets/` は変わらない印・場所はページ・無いファイルは 404・`..` と `%2e%2e` と `%5c` と隠しファイルと外へ出るリンクを通さない・`/admin/...` はトークンを求め続ける・ディレクトリが無ければ画面は無い・拡張子と種類。
  - `tokens` 2 件 (方針の取り替え・id だけで取り消す)・`bundles` 1 件 (`lost_members`)・`config` の既存の試験に `admin_ui_dir` を足した。
- `cargo clippy -p ai-router --all-targets -- -D warnings`: 0 件。
- 管理画面 (`apps/ai-router-admin`): `tsc -p tsconfig.app.json --noEmit` 0 件・`eslint .` 0 件・`vitest run` 27 件 (方針の形と読み戻し・束の下書き・順番待ちの書き方・訳が日英で同じ数で足りている・**ルーターの `.route` と `Policy` の欄と `ServiceKind` と `LeaseClass` を、画面の表がルーターのソースと突き合わせる**・`theme-init.js` が RAG-System の写しと同じ・インラインのスクリプトが無い)・`vite build` で `dist/` (JS 438 KB・gzip 138 KB)。
- 画面の台本 (`apps/ai-router-admin/e2e/checks.mjs`): 本物の `ai_router` を使い捨てのデータ置き場で起こし、`dist/` を本物のブラウザ (headless Chrome) で動かして 16 の場面を通す: 違うトークンと管理でないトークンを断る・サインイン (トークンは `sessionStorage` だけ)・トークンを作る (秘密は 1 度だけ、ページのどこにも残らず、作ったものが使える)・使えない方針は理由が出て何も作られない・方針を直すと次の要求で効く・取り消すと止まる・自分は取り消せない・表に鍵が出ない (ページにも答えにも)・鍵が、表示のまま保存で残り、書けば替わり、消せば消える (`router.db` を読んで確かめる)・行を足して保存・router が断る表は理由が出て入力が残る・束を作る (行の id と同じ名前は印が付く)・順番待ち・英語・暗い表示・スマホの幅 (4 画面とも横にはみ出さない)・サインアウト。全場面で、ページの例外とコンソールのエラーが無い (頼んだ `4xx` を除く)。暗い・明るい・英語・スマホの画像 (約 25 枚) を目で見た (終わったので消した)。
- RAG-System の画面への影響: 借りた部品に足した prop は既定が今までどおり。`tsc` 0 件・`vitest src/components/Config` 39 件。`e2e` の前後比較 (`settings-ai-backends`・`-rows`・`-sorted`・`-rows-mobile`・`settings-ai-usage` の 5 場面・暗い) は、差が 0。
- 実機: このホストで `ai_router serve` を起こし、curl で `GET /admin/endpoints` に鍵が出ないこと、`GET /admin/arbiter` が `gpu1` と予算を返すこと、`/ui/` と `/ui/assets/*.js` が配られることを確かめた。

## 残したこと・気づいたこと

- **dev には入れていない** (R7 まで入れない決め)。セットアップ (R7) が、`ai-router-admin` の `pnpm install` と `vite build` を行い、`admin_ui_dir` を設定ファイルに書く必要がある。AI ノードのゲートウェイ (Caddy) の後ろに置くときは、`/ui/` と `/admin/` を AI-Router へ通す規則も要る。最初の管理トークンを作る手順 (CLI で `"admin": true`) も、R7 の「最初のトークン」で行う。
- CI に、管理画面の `tsc`・`eslint`・`vitest` と `pnpm install --frozen-lockfile` の検査を足していない (CI は止まっている)。再開するとき、`frontend-web` の job に倣って足す。
- 束の行の並べ替え (試す順の入れ替え)・トークンの名前の変更・方針の複製は、画面にない。トークンの名前は、作るときに決めたきりで、変えるには作り直す (API も名前の変更を持たない)。
- 順番待ちの画面は、数秒ごとに読み直すだけ。窓や需要の変化を、通知で受けることはしていない。
- 表の `benchmark` の欄は、画面から外した (`ROUTER_KINDS`)。RAG-System から取り込んだ表に `benchmark` があると、画面で保存し直したときに消えない (行の中身は触らない) が、AI-Router は読まない。
- 段 C5 で行うこと: RAG-System から消すときに、`AiBackends/` の部品・`RowField`・`SelectMenu`・`useModalLayer`・`shortcuts/`・`theme/`・`global.css` など、管理画面が `@rag-web` で借りているものの置き場を決める (管理画面へ移すか、F6 の `apps/chat-ui` との共有のパッケージに切り出すか)。`vite.config.ts`・`tsconfig.app.json` の別名と `dedupe` は、そのとき外す。
- 範囲外で気づいたこと: `window_api.rs` の `arbiter` が、管理の確認を自前で持っていた (同じ文が 2 か所になるので `admin::require_admin` に寄せた。挙動は同じ)。ほかに直さなかった不具合は無い。

## コミットと dev

- コミット: 本文書と同じコミット (`feat(router): AI-Router の管理画面を足した …`)。
- dev への反映: なし (R7 まで)。
