# `GET /admin/docs`: 文書を AI-Router のバイナリに埋め込んで返す (2026-11-16)

方針 [admin-redesign-benchmark-multimodel-2026-11-16.md](../plan/open/admin-redesign-benchmark-multimodel-2026-11-16.md) の判断 J8・段 R3 の API。文書の元は [api-docs-2026-11-16.md](api-docs-2026-11-16.md) と [backend-specs-docs-2026-11-16.md](backend-specs-docs-2026-11-16.md)。画面 (U4) は別の担当。

## 変えたもの

| ファイル | 中身 |
| --- | --- |
| `apps/backend-rs/router/src/admin_docs.rs` (新) | 埋め込みの表 (`SOURCES`)・ページの組み立て・`show`・試験 7 件 |
| `router/src/admin.rs` | `.route("/admin/docs", get(admin_docs::show))` を管理の層の中に 1 行。冒頭の表と「管理トークンだけが入る」試験の一覧に足した |
| `router/src/lib.rs` | `pub mod admin_docs;` |
| `apps/ai-router-admin/src/api/{routes,client,types}.ts` | `adminRoutes.docs`・`ROUTE_PATTERNS`・`AdminApi.docs(signal?)`・型 `DocPage`・`DocsAnswer`・`DOC_GROUPS`。`.tsx` と locales は触っていない |
| `src/api/contract.test.ts` | 経路の表に `docs`。グループ名と順が Rust の `GROUP_ORDER` と同じこと |
| `docs/api/admin-api.md` | §6.4 を「計画」から実装済みの形に (表・`links`・大きさ) |

## 埋め込みの仕組み: `include_str!` だけ。`build.rs` は要らない

配布の経路を読んで確かめた。

- **ルーターは全体の作業ツリーからだけ作られる。** `setup/container/60-builds.sh` は `/opt/ai-router/apps/backend-rs` で `cargo build --release --locked`。`/opt/ai-router` は `setup/host/50-payload.sh` が `git ls-files` の全ファイルを tar にして送ったもの (`docs/` を除く記述はない)。CI (`.github/workflows/ci.yml`) もチェックアウトから `cargo build -p ai-router`。ビルドの場所から `docs/` は `../../../../docs/` で届く。同じやり方を `ai-contract` (`deploy/ai-services.json`)・`ai-router-core` (`setup/constants.json`・`scripts/setup/gpu_probe.py`) がすでにしている。
- **crate の tarball (`scripts/pack-crates.sh`) に `ai-router` (router) は入らない** (`contract`・`router/client`・`llm-wire` だけ)。なので tarball の外にある `docs/` を要求しない。`scripts/pack-packages.sh` の型の tarball も無関係。
- 作業ツリーに `docs/` が無いビルドはコンパイルが落ちる (黙って空の文書を出すより良い)。`docs/` の新しいファイルを `SOURCES` に足すのを忘れると、`a_file_of_the_docs_is_not_left_out` が落ちる。
- 注意: `docs/api/`・`docs/backends/` はいま未追跡 (新しいファイル)。コードと同じコミットに入れること (インストーラは追跡されたファイルしか送らない)。

## 応答

`{ pages: [{ id, title, group, service?, markdown, links }] }` (`links` は契約への追加。次の節)。25 ページ。

| group | ページ | 並び |
| --- | --- | --- |
| `guide` | `connect-apps`・`setup`・`guide-README` (`docs/backends/README.md`) | この順。group の並びで最初 |
| `router-api` | `router-api-README`・`quickstart-for-agents`・`reference`・`admin-api`・`glossary` | 指定の順 |
| `backend-spec` | `docs/backends/<種類>.md` 16 個。`service` = stem | `deploy/ai-services.json` の順 (`ollama`〜`embedding`)、そのあとに表の行でない `search` |

- id: stem。重複した `README` (api と backends) だけ group を前置 (`router-api-README`・`guide-README`)。**どちらの `README` も素の `README` では返らない**ので、画面は id をべた書きせず `group`・`service` で引くこと。
- title: コードのブロックの外の最初の `# ` 見出し。バッククォートは外す (例 `AI-Router 管理 API (/admin/*)`)。
- `markdown` は書き換えない。
- **大きさ: Markdown 合計 587,653 バイト、答えの JSON 610,131 バイト (約 596 KiB)** (試験が測る。`cargo test -p ai-router --lib admin_docs -- --nocapture`)。本体は初回に 1 度だけ作り、以後は同じバイト列を返す。
- `Cache-Control: no-store`: トークンの層が認証した答えすべてに付ける (`api.rs`)。そこを避けてこのルートだけ `ETag`・`304` にはしていない (層の約束を崩す割に、画面は 1 回しか読まない)。画面は開いている間、答えを自分で持つこと (`AdminApi.docs` の注に書いた)。認証なしは 401・管理でないトークンは 403 `admin_required`・GET 以外は 405。

## 相対リンクの方針: `links` の表を付ける (`markdown` は変えない)

画面は `../backends/openai.md#...` のような相対リンクを辿れない。変換しない案 (画面が自分で解く) は、画面側に「ページの元の場所」の知識を持たせる必要があり、サーバーの `SOURCES` と二重になる。そこで各 page に `links` を付けた。

- キー = **そのページに書かれたとおりの相対パス** (`#断片` なし。例 `../backends/openai.md`・`README.md`)。値 = 着く page の `id`。答えの中に無いファイル (`../ai-router.md`・`../../deploy/ai-services.json`・`docs/AI/` の文書) はキーに入らない。コードのブロックと `` `…` `` の中は読まない。`https:` などは入らない。
- キーは**そのページの中だけ**で意味を持つ (`README.md` は api のページでは `router-api-README`、backends のページでは `guide-README`)。サーバーがページの場所から解いてあるので、画面は解かない。
- 画面 (U4) の使い方: `[…](target)` を描くとき、`target` を最初の `#` で `path`・`fragment` に切る。`path` が空なら同じページの節 (`#fragment`)。`links[path]` があればその page を開き、`fragment` があればその見出し (GitHub の綴り。`scripts/check-doc-links.py` の `slug` と同じ) へ行く。無ければ、リンクにせず文字として見せる (または元のリポジトリの文書名を添える)。

## 試験 (`admin_docs.rs`)

| 試験 | 守るもの |
| --- | --- |
| `every_page_is_there_with_its_fields` | 25 ページ全部・id が一意・title が空でない・`service` は spec だけ・group の順・guide と router-api の id の順 |
| `each_service_has_a_backend_spec_in_the_order_of_the_table` | `deploy/ai-services.json` の**全 service** に `backend-spec` がある (種類が増えて文書と `SOURCES` が無ければ落ちる)・表の順・最後が `search` |
| `a_file_of_the_docs_is_not_left_out` | `docs/api/`・`docs/backends/` のファイルが `SOURCES` と同じ集合 (service に当たらない `.md` が増えたら、また `.md` でないファイルが入ったら落ちる)・埋め込みが実ファイルと一致・各 spec は service か表の外の種類・場所と group の対応 |
| `the_links_map_a_relative_path_to_a_page` | api と backends の両方向、同じ stem の `README` の取り違えが無い、値は実在の id、キーは本文に書かれている |
| `links_are_read_outside_code_and_resolved_from_the_page` | コード・外部・`#` だけのリンクの除外、`..` の畳み、コードの中の `# ` を title にしない |
| `only_an_admin_token_reads_the_docs` | 401・403・`no-store`・405 |
| `the_answer_is_one_body_of_the_documents` | 大きさ |

`admin.rs` の `only_an_admin_token_gets_in` の一覧にも `GET /admin/docs` を足した。

## 検証

- `cargo test --workspace --no-fail-fast`: 全部通った (router 470・core 377 ほか)。`cargo clippy --workspace --all-targets -- -D warnings`: 通った。
- `pnpm -C apps/ai-router-admin exec vitest run src/api`: 9 件通った。`tsc --noEmit` は通った。
- `scripts/check-doc-links.py`: 152 ファイル・リンク切れなし。`scripts/check-code-doc-refs.py`: 残る 3 件は R4 のコードのコメントが指す `backend-contract-followup-2026-11-16.md` (R4 の記録がまだ無い)。この変更に関わる落ちはない。

## 見られなかったこと

- 動いているサーバーに管理トークンで当てた実測 (試験は `Env` の中のルーターで、実バイナリは起動していない)。
- 画面の実装 (U4) は別の担当。`links` の使い方は上の形で、実際に辿れるかは U4 で確かめる。
