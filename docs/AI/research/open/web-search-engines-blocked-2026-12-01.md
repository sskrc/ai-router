# ウェブ検索が unavailable を返す: SearXNG の検索エンジンが向こうに止められている (2026-12-01)

利用者の指摘 (RAG-System のチャット): 「web_search をスペース区切りで検索するとエラーになる」。
何が起きているかの調査。直し方は [web-search-engines-blocked-2026-12-01.md](../../plan/done/web-search-engines-blocked-2026-12-01.md) (方針。E2 を入れた) と、残りの [web-search-engines-blocked-remaining-2026-12-01.md](../../plan/open/web-search-engines-blocked-remaining-2026-12-01.md) (鍵の要る API)。
チャットの側 (再試行・言い方) は RAG-System の `web-search-unavailable-2026-12-01.md` にある。

## 1. 結論

**スペースは原因ではない。** SearXNG の検索エンジンが、向こうのサイトから「多すぎる」「CAPTCHA」「拒否」で止められ、
結果が 0 件になる。そのとき AI-Router は `unavailable` (503) を返す (`router/src/search.rs` の `Search::run`)。
スペースの有無で差が出るように見えるのは、1 語の検索は Wikipedia の項目名と一致して infobox が付き、
「何か見つかった」扱いになって `unavailable` を免れるからである (3 節)。

## 2. 失敗した呼び出しと AI-Router のログ

RAG-System の dev (`rag-system-dev`) の `ai_chat_messages.tool_trace` で、11-30 の web_search の失敗は 7 件、
どれも `web search failed: AI-Router answered unavailable`。

| 問い合わせ | 結果 |
| --- | --- |
| `千葉工業大学 ネットワークコンテンツ研究会` | 10 件 (成功) |
| `千葉工業大学 ネットワークコンテンツ研究会 公式サイト ネッコ研` | unavailable |
| `ネッコ研 千葉工業大学 サークル 公式サイト` | unavailable |
| `双葉湊音 紡乃世詞音` (3 回)・`紡乃世詞音` | unavailable |
| `双葉湊音 紡乃世詞音 関係` | unavailable |
| `双葉湊音` | 成功 (結果 0 件・Wikipedia の infobox だけ) |

同じ日の前の時間には `Qwen QSA new architecture`・`RS-system reach-world MinecraftServer RSドライブ RSアプリ` など
スペースを含む検索が成功している。1 語の `紡乃世詞音` は失敗している。

`ai-router-dev` の `journalctl` には、同じ時刻 (11-30 23:53〜23:59 JST) に 7 回、
`SearXNG found nothing for a search and some of its engines did not answer engines=4` がある。
失敗は全部この分岐で、SearXNG に届かない・`/healthz` が落ちている、の道ではない。

## 3. 「何も見つからず、エンジンが答えなかった」の分岐

`Search::run` (`router/src/search.rs`) は、1 頁目の `results` が空で、`unresponsive_engines` が 1 つ以上あり、
`answers` と `infoboxes` も空のとき `Unavailable` を返す。`unavailable()` は 503・`retry_after(5)`。
infobox があれば結果 0 件でも成功 (空の一覧) になる。

`general` で有効なエンジン (`/config` の答え): `wikipedia`・`currency`・`wikidata`・`duckduckgo`・`google cse`・
`lingva`・`dictzone`・`mymemory translated`・`brave`。ふつうの検索の結果を返すのは `duckduckgo`・`google cse`・`brave` の 3 つで、
`wikipedia` と `wikidata` は infobox だけ。設定は `use_default_settings: true` で、エンジンの選び方は SearXNG の既定のまま
(`/etc/ai-router/searxng/config/settings.yml`)。

12-01 に SearXNG (`127.0.0.1:8790`) へ直接問い合わせた答え:

| 問い合わせ | results | infobox | 答えなかったエンジン |
| --- | --- | --- | --- |
| `双葉湊音` | 10 | 0 | brave・google cse (Suspended: too many requests)・wikidata (Suspended: access denied) |
| `双葉湊音 紡乃世詞音` | 0 | 0 | 上の 3 つ + duckduckgo (CAPTCHA) |
| `ネッコ研 千葉工業大学 サークル 公式サイト` | 0 | 0 | 同上 |

その数分前の 1 回目では、`双葉湊音 紡乃世詞音` が 10 件、`双葉湊音` が 0 件で、どちらが落ちるかは入れ替わった。
結果を返せるのは実質 duckduckgo 1 つで、それが CAPTCHA を返すかどうかで決まる。

## 4. エンジンが止められている理由

SearXNG の `/stats/errors` (直近の割合):

| エンジン | 例外 | 割合 |
| --- | --- | --- |
| wikidata | `SearxEngineAccessDeniedException` | 100% |
| duckduckgo | `SearxEngineCaptchaException` | 50% / 30% / 5% (3 か所) |
| duckduckgo images | `SearxEngineAccessDeniedException` | 45% |
| brave | `SearxEngineTooManyRequestsException` | 30% |
| google cse | `SearxEngineTooManyRequestsException` | 5% |

どれも向こうのサイトがこの機械の IP からの問い合わせを止めたもの (429・CAPTCHA・403)。SearXNG の既定の
`suspended_times` は、429 で 180 秒、CAPTCHA で 3600 秒、403 で 180 秒そのエンジンを使わない。
brave と google cse は止めが明けるたびにまた 429 を受け、ほぼずっと止まっている。

SearXNG のコンテナはログを捨てている (`compose.yml` の `logging: driver: none`)。いつから止められたかは分からない。

## 5. 1 回の web_search で SearXNG に行く問い合わせの数

- AI-Router の検索は、件数が埋まるまで最大 `PAGES_MAX` = 3 頁読む (`router/src/search.rs`)。
- RAG-System のチャットの web_search は、`general` の検索のあと、画像が 12 件に満たなければ `images` の検索をもう 1 回 AI-Router に頼む
  (RAG-System の `chat/harness/src/searxng.rs` の `run_web_search`)。
- だから 1 回の web_search で SearXNG に 2〜6 回、それぞれが全エンジンへ広がる。
- チャットのモデルは失敗 (`retryable: true`) を受けて、0.3〜1 秒あとに同じ・似た検索を繰り返していた
  (`双葉湊音 紡乃世詞音` を 3 回)。AI-Router の `Retry-After: 5` はチャットまで届いていない (RAG-System の側の文書)。

## 6. 調べ方の注意

`:8790` への問い合わせもエンジンの止めを進める。調べるときは問い合わせを最小にする。
