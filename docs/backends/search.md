# search: Web 検索 (SearXNG)

種類 `search` (**エンドポイント表の行ではない**。サービス名ではなく、トークンの方針の `services` に書く種類の名前)。用途の分類は「検索」(Web の検索)。**標準 API を求める**: SearXNG の `GET /search?format=json`。AI-Router は設定ファイルの `[search] searxng_url` に書いた 1 つの SearXNG に、呼び手の代わりに語を渡す。GPU を使わず、順番待ちを通らない。インストーラは既定で、コンテナの中に SearXNG を入れ、`http://127.0.0.1:8790` (`SEARXNG_PORT`) に向ける。運用者が自分の SearXNG を使うなら `AI_ROUTER_SEARXNG_URL` に書く ([../setup.md](../setup.md#web-検索-searxng))。

SearXNG そのものでなくても、次の「SearXNG の API」の形で答えるサーバーなら、`searxng_url` に向けて使える。

## 実装依頼のプロンプト

次の文面をそのまま AI エージェントに渡せる。

```text
あなたは、AI-Router の Web 検索の向こうに置く検索サーバーを用意する。SearXNG (https://docs.searxng.org/) を立てて設定するのが標準。SearXNG の API と同じ形で答える別のサーバーを作ってもよい。AI-Router は次の HTTP API を呼ぶ。この文面だけで用意できる。

[前提]
- AI-Router は設定ファイル (TOML) の `[search]` の `searxng_url = "http://127.0.0.1:8790"` でこのサーバーを知る。URL は http か https で、パスを持ってよい (例 "https://search.example.com/searx")、末尾の `/` は無視、`?` と `#` は不可。表の行ではないので、API キーの欄は無い。AI-Router は `Authorization` を付けない (SearXNG に鍵は要らない)。ループバックか私的アドレスで待ち受け、ファイアウォールで AI-Router の機械だけを通す。
- AI-Router は redirect (3xx) をたどらず、HTTP プロキシも使わない。接続の時間切れは 5 秒。要求には `User-Agent: ai-router/<版>` と `Accept: application/json` が付く。
- 検索の語は利用者のもので、AI-Router はログに残さない。このサーバーのログにも語を残さないようにする (SearXNG は検索エンジンが失敗したとき、語を含む URL をログに書くので、インストーラが入れる SearXNG はコンテナのログを捨てている)。

[SearXNG を立てるとき (settings.yml)]
  use_default_settings: true
  server:
    secret_key: "<ランダムな長い文字列>"
    limiter: false          # 呼び手は AI-Router だけ。limiter が有効だと、AI-Router の要求が bot として断られる (403 / 429)
  search:
    formats:
      - html
      - json                # これが無いと format=json は 403 で断られる

[エンドポイント]
1. GET /healthz -> 200 (本文は問わない。SearXNG は "OK")。AI-Router は 15 秒ごとに 2 秒の時間切れで呼び、2xx なら上がり、それ以外・接続の失敗は下がりと見る。
2. GET /search -> 200 JSON。クエリ (URL エンコード):
   - q: 検索の語 (必須。空白は 1 つにまとめた 512 字まで)
   - format: json (いつも付く)
   - pageno: 1 から 3 (AI-Router は 1 ページ目を読み、足りなければ 2、3 ページ目を読む)
   - categories: カンマ区切り (general・images・videos・news・map・music・it・science・files・social media)。呼び手が書いたときだけ付く
   - language: all・auto・ja・en-US の形。書いたときだけ付く
   - time_range: day・month・year。書いたときだけ付く
   応答 (SearXNG の JSON のうち、AI-Router が読む欄だけ):
     {"results": [{"title": "Rust", "url": "https://www.rust-lang.org/", "content": "説明の抜粋 (HTML を含んでよい)",
                   "engines": ["duckduckgo", "brave"], "engine": "duckduckgo", "publishedDate": "2026-10-01T00:00:00",
                   "img_src": "https://.../a.jpg", "thumbnail_src": "https://.../t.jpg"}],
      "answers": [{"answer": "4", "url": "https://..."}],
      "infoboxes": [{"infobox": "Rust", "content": "...", "id": "https://en.wikipedia.org/wiki/Rust", "urls": [{"url": "https://..."}]}],
      "suggestions": ["rust book"],
      "unresponsive_engines": [["bing", "timeout"]]}
   - results[].url が必須 (http か https の絶対 URL。`//host/path` は https として読む。2,048 字を超える・空白や制御文字を含む・ほかのスキームの結果は捨てる)。title (無ければ url を使う)・content (または snippet)・engines (配列。または engine の文字列)・publishedDate (または published_date)・img_src・thumbnail_src (または thumbnail) は省いてよい。文のタグは除かれ、&amp; などは読み戻され、制御文字は空白になる。title は 160 字、content は 360 字までに切られる。
   - answers: 文字列、または {"answer": "文", "url": "..."}。3 件・240 字まで。infoboxes: {"infobox": 題, "content": 本文, "id": ページの URL, "urls": [{"url": ...}]}。3 件・題 120 字・本文 220 字まで。suggestions: 文字列の配列。5 件・160 字まで。これらは 1 ページ目だけ読まれる。
   - unresponsive_engines は、1 ページ目の results が空のとき、配列の長さだけを見る (0 でなければ「エンジンが答えていない」で失敗にする)。
   - 読まない欄 (number_of_results・corrections・score など) は何があってもよい。応答は 4 MiB まで、JSON のオブジェクトであること。
   - format=json を許さない設定では 403。それ以外の 2xx でない応答・JSON でない本体・4 MiB を超える本体は失敗になる。

[時間切れ]
- 1 回の検索 (最大 3 ページ分の合計) を AI-Router は設定 `[search] timeout_seconds` (既定 20 秒、1〜120) の間だけ待つ。SearXNG の検索エンジンごとの時間切れは、この中に収まる値 (3 秒ほど) にする。
- /healthz は 2 秒。

[確かめ方]
  curl -s http://127.0.0.1:8790/healthz
  curl -s 'http://127.0.0.1:8790/search?q=rust&format=json&pageno=1&categories=general&language=ja&time_range=year'
results が配列で、各要素に url があること。format=json を外すと (許さない設定なら) 403 になること。
AI-Router 側では、`[search]` に URL を書いて再起動し、管理トークンでなく通常のトークンで `POST /v1/search {"query": "rust"}` が 200 を返すこと。
```

## 概要

呼び手の `POST /v1/search` (と Anthropic 互換 API のサーバー側の `web_search`) を受けると、AI-Router は語を検査し、SearXNG へ `GET /search?format=json` を、結果が `count` に足りるまで最大 3 ページ送る。結果を整えて (タグ・制御文字を除き、長さを切り、URL を検べる)、ドメインの指定 (`allowed_domains`・`blocked_domains`) を AI-Router の側で適用してから返す。AI-Router は結果の URL へは取りに行かない (ページもサムネイルも)。つなぐのはこの SearXNG だけ。

行ではないので、`GET /v1/engines` には載らない。`GET /v1/capabilities` の `services` の `search` が、`[search] searxng_url` があれば `rows: 1` で、`state` は死活の巡回の結果、無ければ `unavailable`。

## SearXNG の API

AI-Router が呼ぶのは次の 2 つだけ。

| 要求 | 応答 | 意味 |
| --- | --- | --- |
| `GET /healthz` | `200` (本文は問わない) | 死活 (15 秒ごと・2 秒) |
| `GET /search?q=…&format=json&pageno=…[&categories=…][&language=…][&time_range=…]` | `200 <SearXNG の JSON>` | 1 ページの検索 |

## 認証

行ではないので API キーが無く、AI-Router は **認証のヘッダを何も付けない** ([README.md](README.md#認証))。SearXNG はこの機械のループバック (`127.0.0.1:<SEARXNG_PORT>`) で待ち受け、その口へつなげるのは root (AI-Router) だけに、ループバックの番 (nftables) が絞る。運用者の SearXNG を使うときは、ネットワークの側 (ファイアウォール・私的アドレス) で守る。URL にユーザー名とパスワードを書く形は、コードのコメントが想定している (URL を表示しない処理がある) が、その送り方 (basic 認証になるか) は未確認。

## 状態と下ろす

状態の API は無い。死活は `GET /healthz` だけ (2xx で上がり、2xx 以外か接続の失敗で下がり。下がっている間、検索は SearXNG へ問い合わせずに `503 unavailable` を返す)。「下ろす」操作は無い (GPU を使わない)。

## 要求と応答

要求の例 (AI-Router が送る):

```text
GET /search?q=rust+async+runtime&format=json&pageno=1&categories=general&language=ja&time_range=year HTTP/1.1
User-Agent: ai-router/<版>
Accept: application/json
```

応答 (200) の例 (AI-Router が読む欄だけ):

```json
{
  "query": "rust async runtime",
  "number_of_results": 0,
  "results": [
    {
      "title": "<b>Tokio</b> - An asynchronous Rust runtime",
      "url": "https://tokio.rs/",
      "content": "Tokio is a runtime for writing reliable &amp; fast network applications",
      "engines": ["duckduckgo", "brave"],
      "engine": "duckduckgo",
      "publishedDate": "2026-10-01T00:00:00",
      "thumbnail_src": "https://tokio.rs/t.png"
    }
  ],
  "answers": [{ "answer": "42", "url": "https://example.com/calc" }],
  "infoboxes": [
    { "infobox": "Rust", "content": "A programming language.", "id": "https://en.wikipedia.org/wiki/Rust_(programming_language)", "urls": [{ "title": "Official", "url": "https://www.rust-lang.org/" }] }
  ],
  "suggestions": ["rust async book"],
  "unresponsive_engines": []
}
```

AI-Router が読む欄と、呼び手への応答への写し:

| SearXNG の欄 | 呼び手の `POST /v1/search` の応答 | 整え方 |
| --- | --- | --- |
| `results[].title` | `title` | タグを除く・160 字まで。無ければ URL |
| `results[].url` | `url` | http・https の絶対 URL だけ。2,048 字まで。無い結果は捨てる |
| `results[].content` (無ければ `snippet`) | `snippet` | タグを除く・360 字まで |
| `results[].engines[]` (無ければ `engine`) | `engine` | 各 40 字まで、`, ` でつなぐ |
| `results[].publishedDate` (無ければ `published_date`) | `published` | 40 字まで。空なら付けない |
| `results[].thumbnail_src` (無ければ `thumbnail`、なければ `img_src`) | `thumbnail_url` | URL の決まりは `url` と同じ |
| `results[].img_src` | `image_url` | 同じ。`data:` は捨てる |
| `answers[]` (文字列、または `{answer, url}`) | `answers[].text`・`url` | 3 件・240 字まで。`answer` が無い形 (天気・翻訳など) は捨てる |
| `infoboxes[]` (`infobox`・`content`・`id`・`urls[].url`) | `infoboxes[].title`・`content`・`url` | 3 件・題 120 字・本文 220 字まで。`url` は `id` が URL ならそれ、なければ `urls` の先頭 |
| `suggestions[]` | `suggestions` | 5 件・160 字まで |
| `unresponsive_engines[]` | (返さない) | 1 ページ目の `results` が空のときだけ、長さを見る |

呼び手の API (欄 `query`・`count`・`language`・`categories`・`time_range`・`allowed_domains`・`blocked_domains` と、エラーの `code`) は [../ai-router.md](../ai-router.md#web-検索-post-v1search) にある。対応は次のとおり。

| 呼び手の欄 | SearXNG へのクエリ |
| --- | --- |
| `query` | `q` (空白を 1 つにまとめた 512 字まで。**呼び手が書いたまま**で、タグ除去などはしない) |
| `categories` (配列) | `categories` (カンマでつなぐ。無ければ付けない) |
| `language` | `language` (`ja`・`en-US` のように大文字小文字を整える。無ければ付けない) |
| `time_range` | `time_range` (`day`・`month`・`year`。無ければ付けない) |
| `count` (1〜20、既定 10) | 付けない。結果が足りなければ `pageno` を 2、3 と増やして読む (最大 3 ページ。同じ URL は 1 回) |
| `allowed_domains`・`blocked_domains` | 付けない。AI-Router が結果の URL を見て絞る |

## ジョブの流れ

無い。1 回の問い合わせ (最大 3 ページ) で返す。

## エラー

AI-Router は SearXNG のエラーの本体を読まず、種類だけをログに書く (語と本体は残さない)。呼び手には、失敗が `503 unavailable` (`Retry-After: 5`)、SearXNG が設定されていない (`[search] searxng_url` が無い) ときは `503 not_configured` になる。共通の形は [README.md](README.md#エラーの形) にある。

| SearXNG の様子 | AI-Router のログの種類 | 呼び手へ |
| --- | --- | --- |
| 接続できない・時間切れ | 届かない (時間切れかどうか) | 1 ページ目なら `503 unavailable`。2 ページ目以降なら、それまでに見つけた分を返す |
| `403` | 状態 403 (「settings.yml の `search.formats` に `json` があるか」の注意が付く) | 同上 |
| そのほかの 2xx でない | 状態の番号 | 同上 |
| 2xx で、JSON でない・オブジェクトでない・4 MiB 超 | 読めない | 同上 |
| 1 ページ目の `results` が空で、`unresponsive_engines` が空でなく、`answers` も `infoboxes` も無い | (警告) | `503 unavailable` (エンジンが見ていないので「無い」とは言えない) |
| 2xx で `results` が空 (エンジンは全部答えた) | | `200 {"results": []}` |
| `/healthz` が下がり | | 問い合わせずに `503 unavailable` |

## 上限とタイムアウト

| 項目 | 値 |
| --- | --- |
| 1 回の検索の時間 | `[search] timeout_seconds` (既定 20 秒、1〜120)。最大 3 ページ分の合計で、残りの時間を各ページの時間切れにする |
| 読むページ数 | 最大 3 (`pageno` 1〜3) |
| 応答の JSON | 4 MiB まで |
| `/healthz` | 2 秒 (15 秒ごと) |
| 接続の時間切れ | 5 秒 |
| 語 | 512 字まで (AI-Router が検査) |
| 結果の数 | 呼び手の `count` (1〜20、既定 10) |

SearXNG の検索エンジンごとの時間切れ (SearXNG の `outgoing.request_timeout`。インストーラが入れる SearXNG は既定の 3 秒) は、`timeout_seconds` に収まる値にする。

## 最小の模擬サーバーと curl での確かめ

AI-Router が読む欄だけを返す標準ライブラリの模擬 (本物の SearXNG の代わり。結果は固定。`format=json` が無ければ 403)。

```python
# SearXNG の最小の模擬 (標準ライブラリだけ)。AI-Router が読む欄だけを返す。
# 実行: python3 search_mock.py   (127.0.0.1:8790)   AI-Router の設定: [search] searxng_url = "http://127.0.0.1:8790"
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse


class Handler(BaseHTTPRequestHandler):
    def send(self, status, content_type, data):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        url = urlparse(self.path)
        query = parse_qs(url.query)
        if url.path == "/healthz":
            self.send(200, "text/plain", b"OK")
        elif url.path == "/search":
            if query.get("format") != ["json"]:
                self.send(403, "text/plain", b"format not allowed")  # settings.yml の search.formats に json が無いと、本物はこう断る
                return
            page = int(query.get("pageno", ["1"])[0])
            body = {"query": query["q"][0], "number_of_results": 0, "results": [], "answers": [], "infoboxes": [], "suggestions": [], "unresponsive_engines": []}
            if page == 1:
                body["results"] = [
                    {"title": "Rust Programming Language", "url": "https://www.rust-lang.org/", "content": "A language empowering everyone",
                     "engines": ["duckduckgo", "brave"], "engine": "duckduckgo", "publishedDate": None},
                    {"title": "The Rust Book", "url": "https://doc.rust-lang.org/book/", "content": "Learn <b>Rust</b>", "engines": ["brave"], "engine": "brave"},
                ]
                body["suggestions"] = ["rust book"]
            self.send(200, "application/json", json.dumps(body).encode())
        else:
            self.send(404, "text/plain", b"not found")


ThreadingHTTPServer(("127.0.0.1", 8790), Handler).serve_forever()
```

別の端末で:

```bash
curl -s http://127.0.0.1:8790/healthz
curl -s 'http://127.0.0.1:8790/search?q=rust&format=json&pageno=1&categories=general&language=ja&time_range=year'
curl -s -o /dev/null -w '%{http_code}\n' 'http://127.0.0.1:8790/search?q=rust'    # 403 (format=json が無い)
```

本物の SearXNG なら、上の `settings.yml` を置いて起動し、同じ curl を流す。`results` が配列で空でなければよい (空のときは `unresponsive_engines` を見る)。AI-Router 側は、設定ファイルに書いて再起動する:

```toml
[search]
searxng_url = "http://127.0.0.1:8790"
timeout_seconds = 20
```

そのあと、通常のトークン (方針の `services` に `search` がある) で `curl -s -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' -d '{"query": "rust"}' $AI_ROUTER/v1/search` が 200 を返し、`GET /v1/capabilities` の `services` の `search` が `up` になることを確かめる。

## 管理画面で足す

表の行ではないので、管理画面のエンドポイントの表には足さない。設定ファイル (TOML) の `[search]` の `searxng_url` と `timeout_seconds` に書く (`apps/backend-rs/router/src/config.rs` の `SearchConfig`。キーはこの 2 つだけで、ほかのキーは設定の読み込みが断る)。インストーラの設定では、`INSTALL_SEARXNG` (既定は入れる)・`SEARXNG_PORT` (既定 8790)・`AI_ROUTER_SEARXNG_URL` (自分の SearXNG の URL。書くと Docker も SearXNG も入れない) が `ai-router.toml` を書き換える。トークンが使えるのは、方針の `services` に `search` があるときだけ。共通の手順の `README.md` の [管理画面で行を足す](README.md#管理画面で行を足す) は行のためのもので、この種類は当てはまらない。

## 出どころ

- `apps/backend-rs/router/src/search.rs`・`search/searxng.rs` (送るクエリ・読む欄・整え方・3 ページ・失敗の扱い)
- `apps/backend-rs/router/src/config.rs` (`SearchConfig`・URL の検査)
- `apps/backend-rs/router/src/liveness.rs` (`probe_search`。`/healthz`)
- `apps/backend-rs/core/src/http.rs` (`Clients::support`: 鍵なし・redirect なし・proxy なし)
- `setup/container/93-searxng.sh` (`settings.yml` の中身)
- `docs/ai-router.md` の「Web 検索 (POST /v1/search)」・`docs/setup.md` の「Web 検索 (SearXNG)」
