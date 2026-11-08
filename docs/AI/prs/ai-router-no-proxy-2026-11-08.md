# HTTP のクライアントが環境の proxy を読まないようにした (2026-11-08)

チャットの B1 のレビューの A ([chat-product-split-b1-2026-11-08.md](chat-product-split-b1-2026-11-08.md)) で、チャットの基盤の `chat/apps/backend-rs/base/src/http.rs` の `base_builder` に `.no_proxy()` が無く、reqwest が環境の proxy の変数を読むことが見つかった。写しの元の AI-Router の `apps/backend-rs/core/src/http.rs` にも同じ穴があった。この記録は AI-Router の側を塞いだもの。チャットの側は B1 が直した (下の「チャットの側との関係」)。

**結論**: `ai-router-core` の `http::base_builder` (`Clients` の 6 つのクライアントと `EgressClient` の元) と、Drive の blocking のクライアント `http::drive_client` に `.no_proxy()` を足した。`HTTP_PROXY` ほかを立てて起こしても、要求は尋ねた先へ直に行く。`EgressClient` は今までどおり自分の中継だけを通る。

## 何が起きていたか

- reqwest 0.12.28 の `ClientBuilder::build` は、`.proxy()` も `.no_proxy()` も呼ばれていなければ、環境の proxy を自分で足す (`auto_sys_proxy`。中身は hyper-util 0.1.20 の `Matcher::from_system`)。読むのは `ALL_PROXY`・`HTTP_PROXY`・`HTTPS_PROXY`・`NO_PROXY` (と小文字の同じ名前) で、クライアントを作るときに読む。ループバックを外す既定は無い。`REQUEST_METHOD` があると (CGI)、変数を読まない。
- `core/src/http.rs` の `base_builder` と `drive_client` は、どちらも `.no_proxy()` を呼んでいなかった。`Clients::new` の 6 つ (`ai`・`backend`・`support`・`office`・`external`・`identity`) は全部 `base_builder` から作る。`Clients::llm` が `llm-wire` に渡すのも、この `ai` と `external`。
- そのため、ルーターの過程が proxy の変数つきで起きると、`http://` の URL への要求 (AI のサービス・自分のバックエンド) は、要求の全部 (`GET http://<先>/… HTTP/1.1` と全部の見出し。行の鍵の `Authorization`、`backend` のクライアントの内部トークン) が、変数の名指す proxy へ平文で届いた。`https://` の要求は proxy を通る CONNECT になり、proxy に先の名前が見える。
- `EgressClient` (モデルが選んだ URL を取りに行く要求) は影響を受けていなかった。`.proxy(Proxy::all(<自分の中継>))` が `auto_sys_proxy` を切るため。直したあとも、`base_builder` の `.no_proxy()` (一覧を空にし、環境を読まない) の後に `.proxy()` が自分の中継を足すので、中継はそれ 1 つ。
- `llm-wire` と `ai-router-client` (`router/client`) は、クライアントを自分で作らない (どちらも番人の `guards.rs` が `Client::builder(`・`reqwest::Client::new(`・`ClientBuilder` を断る)。呼び手のクライアントを使うので、AI-Router の中では上の修正で塞がる。RAG-System が `ai-router-client` に渡すクライアントは RAG-System の `rag-core` のもの (下の「残したこと」)。
- ほかの本番のコードでクライアントを作る所は無い (`rg 'Client::builder|ClientBuilder|Client::new\(|blocking::Client' apps/backend-rs` の本番の行は `core/src/http.rs` の 2 つだけ。番人 `clients_are_made_here_and_the_token_header_is_named_here` も同じことを見る)。外のクレートが中で作るものは「残したこと」。

## 何を変えたか

| 何 | どこ |
| --- | --- |
| `base_builder` に `.no_proxy()`。注釈に理由 | `apps/backend-rs/core/src/http.rs` |
| `drive_client` (blocking) に `.no_proxy()` | 同じ |
| `EgressClient::start` に「`proxy` は `no_proxy` の後で、自分の中継だけになる」の注釈 | 同じ |
| 試験 3 つ (下) | 同じ (`mod tests`) |
| 利用者向けの文 (ルーターは環境の proxy を読まない・MCP の口は例外) | `docs/ai-router.md` の「設定ファイル」の箇条 |
| 写しの表の http の行の「`.no_proxy()` が無い」を直した | [repo-split-2026-11-02.md](repo-split-2026-11-02.md) |

指紋で固定している試験 (`a_capped_read_keeps_to_its_limit_and_says_so`・`a_body_is_read_only_up_to_its_limit`) の本体は変えていない。足しただけ。

## 再現の手順

`.no_proxy()` を外した `ai-router-core` で確かめた (いまのコードでは起きない)。

1. `base_builder` から `.no_proxy()` を消し、`cargo test -p ai-router-core --lib --no-run` で試験の実行ファイルを作る。
2. `127.0.0.1:18799` に、受けたものを書き出して 502 を返す待ち受けを立てる。
3. 試験の実行ファイルを `env -u NO_PROXY -u no_proxy HTTP_PROXY=http://127.0.0.1:18799 AI_ROUTER_TEST_PROXY_TARGET=http://127.0.0.1:9/ <実行ファイル> --exact http::tests::the_clients_in_an_environment_with_a_proxy` で動かす。
4. 待ち受けに `GET http://127.0.0.1:9/ HTTP/1.1` と見出しが届き、試験は 502 を受けて落ちる (尋ねた先 `127.0.0.1:9` には何も行かない)。`.no_proxy()` を戻すと、待ち受けには何も届かない。

## チャットの側との関係

- チャットの側 (`chat/apps/backend-rs/base/src/http.rs`) は B1 が直した (7cf7561)。`base_builder` に `.no_proxy()`、試験 `the_clients_read_no_proxy_from_the_environment` とその別のプロセスの半分 `the_clients_in_an_environment_with_a_proxy`、番人 `clients_are_made_and_replies_read_in_http_alone` が `.no_proxy()` を見る。
- AI-Router の側の試験は、同じ名前と同じ形 (試験の実行ファイルをもう一度、proxy の変数を立てた別のプロセスで動かす) にした。ただし、尋ねるクライアントの数が違う (チャットは 3 つと egress、AI-Router は `Clients` の 6 つと egress の 2 つと Drive) ので、本文は同じでなく、指紋で固定する写しにはしていない (写しの表の http の行に書いた)。
- `chat/` は触っていない。

## どう確かめたか

- 足した試験 3 つ (`core/src/http.rs`):
  - `the_clients_read_no_proxy_from_the_environment`: 尋ねる先と proxy の 2 つの待ち受けを立て、`HTTP_PROXY`・`HTTPS_PROXY`・`ALL_PROXY` (と小文字) を proxy の待ち受けに向け、`NO_PROXY`・`no_proxy`・`REQUEST_METHOD` を外した別のプロセスで、下の半分を動かす。変数は過程のもので、ほかの試験も並んでクライアントを作るので、この試験の過程の環境は変えない。半分が通り、尋ねる先に 8 回届き、proxy の待ち受けには 0 回。
  - `the_clients_in_an_environment_with_a_proxy` (別のプロセスの半分。`AI_ROUTER_TEST_PROXY_TARGET` が無いときは何もしない): `Clients` の 6 つのクライアントが尋ねる先から 200 を受ける。`EgressClient` は、ループバックとそのポートを通す方針で 200、公開の方針 (`Clients::egress`) で 403 (自分の中継を通り、中継が断る)。Drive の blocking のクライアントが 200。
  - `every_client_built_here_drops_the_environments_proxy`: `core/src/http.rs` の本番の行の `Client::builder()` は 2 つで、どれも次の行が `.no_proxy()`。ビルダーが増えたら落ちる (上の試験にも足すため)。
- 変異 (1 つずつ入れて落ちることを見て、新しい時刻で書き戻した):
  - M1 `base_builder` の `.no_proxy()` を消す → `the_clients_read_no_proxy_from_the_environment` (半分が proxy の 502 を受ける)・`every_client_built_here_drops_the_environments_proxy`。
  - M2 `drive_client` の `.no_proxy()` を消す → 同じ 2 つ (Drive のクライアントが 502 を受ける)。
  - M3 `EgressClient::start` の `.proxy(…)` の後に `.no_proxy()` を足す (自分の中継を失い、直に行く) → `the_clients_read_no_proxy_from_the_environment` (公開の方針で 403 でなく 200)。
- `cargo test --workspace --locked --no-fail-fast` (`apps/backend-rs`): 全部通る。core 310 (前 307)・router 415・client 12・llm-wire 99・harness 186 (ignore 1)・contract 13・host-contract 3・image 7 + 7。
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。
- `scripts/check-pack-crates.sh`・`python3 -P scripts/check-doc-links.py`・`python3 -P scripts/check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests`: 通る。

## 残したこと

- **MCP の HTTP の口 (同じ種類の穴、直していない)。** ターン API のハーネスが HTTP の MCP サーバーへつなぐ `rust-mcp-transport` 0.9.1 は、自分で `reqwest::Client::new()` を作る (`client_sse.rs` の `ClientSseTransport::new`、`client_streamable_http.rs` の `ClientStreamableTransport::new`・`terminate_session`、`utils/http_utils.rs`・`utils/sse_stream.rs`)。環境の proxy を読み、既定のリダイレクトの決まり (10 回まで辿る) で動く。MCP サーバーの `headers` (運用者が書いた資格) はその要求に乗る。使っているのは凍結の写し `router/turns-frozen/harness/src/mcp.rs` (直さない。A1 で消える) と、生きた側の `chat/apps/backend-rs/harness/src/mcp.rs` (ai-chat の段)。クレートがクライアントを受け取る口を持たないので、塞ぐにはクレートを替えるか、上流に口を足す。それまでは、ルーターとチャットサーバーのユニットに proxy の変数を置かない (`docs/ai-router.md` に書いた)。
- **RAG-System の `rag-core` (同じ穴、別のリポジトリ)。** `apps/backend-rs/core/src/http.rs` の `base_builder` と `drive_client` に `.no_proxy()` が無い (2026-11-08 の `main`)。RAG-System が `ai-router-client` で AI-Router を呼ぶクライアントもそこから作るので、AI-Router のトークンが環境の proxy へ届きうる。RAG-System の側で直す。
- **`drive_client` は AI-Router で使われていない。** `rag-core` の Google Drive のマウントの写しで、このリポジトリに呼ぶ所が無い。消すのはこの段の範囲の外なので、`.no_proxy()` だけを足した。
- **Python の `apps/ai-worker/fetch_models.py`** は `urllib.request.urlopen` で環境の proxy を読む。インストールのときに公開のモデルを `https://` で取り、大きさと SHA-256 を照らすもので、資格を持たない。同じ種類の穴ではないので、変えていない。
