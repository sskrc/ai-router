# ウェブ検索のエンジンが止められる: 直し方の候補 (2026-12-01)

調査は [web-search-engines-blocked-2026-12-01.md](../../research/open/web-search-engines-blocked-2026-12-01.md)。
チャットの側の段は RAG-System の `web-search-unavailable-2026-12-01.md` (plan)。

12-01 に利用者の指示 (「両方修正して最新版にしておいて」) で E2 を入れた。E3〜E5 は行わない (下の表)。
E1 は鍵が要るので利用者の手が要り、[web-search-engines-blocked-remaining-2026-12-01.md](../open/web-search-engines-blocked-remaining-2026-12-01.md) に分けた。
入れたものは [web-search-more-engines-2026-12-01.md](../../prs/web-search-more-engines-2026-12-01.md)。

## 原因

結果を返すエンジンが 3 つ (duckduckgo・google cse・brave) しか無く、どれも同じ IP からのスクレイピングで、
向こうに 429・CAPTCHA で止められる。3 つとも止まると結果は 0 件になり、AI-Router は `unavailable` を返す。

## 候補

| 段 | 何をするか | 効くところ | 代償 |
| --- | --- | --- | --- |
| E1 | 鍵の要る API のエンジンを使う (SearXNG の像に `braveapi` などがある)。鍵は設定で受け、インストーラが `settings.yml` に書く | 止められる元を断つ。元から直すのはこれ | 鍵の取得・費用・利用規約。鍵の無い機械では効かない |
| E2 | 結果を返すエンジンを増やす (像の既定で無効の `bing`・`qwant`・`yahoo`・`mojeek`・`startpage` など)。`setup/container/93-searxng.sh` が書く `settings.yml` に足す | 1 つ止まっても他が答える | どれもスクレイピングで、いずれ同じように止められうる。結果の質が混ざる |
| E3 | SearXNG のログを残す (`compose.yml` の `logging: driver: none` を journald へ) | いつ・どのエンジンが止められたかを後から見られる | ログの量。問い合わせの語がログに残る (残す範囲を決める) |
| E4 | 「エンジンが止められた」を `unavailable` と分けて言う (例: 新しいコード)。止められたエンジンの名前は返さない | 呼び手 (チャットのモデル) がすぐ繰り返さない | API の取り決めが変わる。`ai-router-client` と RAG-System を先に替える (CLAUDE.md の順) |
| E5 | 1 回の検索で読む頁を減らす (`PAGES_MAX` = 3) | 問い合わせの数が減る | 件数が埋まらないことが増える。主な原因ではない (1 頁目で 10 件返ることが多い) |

## 進捗

| 段 | 状態 |
| --- | --- |
| E1 | 分けた (`web-search-engines-blocked-remaining-2026-12-01.md`) |
| E2 | ✅ `bing`・`yahoo` を有効にした。12-01 にこの機械から試した候補のうち、結果を返したのはこの 2 つだけ (`qwant`・`google` の直読みは拒否、`yep` は HTTP エラー。`startpage`・`mojeek` は像の既定で CAPTCHA のため休止扱い) |
| E3 | 行わない。SearXNG はエンジンが失敗したときに検索の語を含む URL をログに書くので、ログを捨てるのは意図した設計 (`docs/setup.md` の「ログ」)。エンジンの失敗は `/stats/errors` で見られる |
| E4 | 行わない。止められたのか SearXNG が落ちたのかで、呼び手のすることは変わらない (すぐ繰り返さない)。チャットの側が `unavailable` をそう伝えるようにした (RAG-System の `web-search-unavailable-2026-12-01.md`) |
| E5 | 行わない。原因ではない (1 頁目で件数が埋まることが多く、空なら 1 頁で終わる) |
