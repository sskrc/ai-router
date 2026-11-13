# 知らない系統の種類を読み飛ばす (`ServiceKind`、2026-11-13)

元の事実は [ai-router-dev-rebuild-2026-11-09.md](ai-router-dev-rebuild-2026-11-09.md) の「RAG-System が `/v1/capabilities` の `search` を読めない」。`search` を足した段は [ai-router-web-search-w1-2026-11-07.md](ai-router-web-search-w1-2026-11-07.md)。利用者向けの取り決めは [docs/ai-router.md](../../ai-router.md) の「呼び手が守ること: 知らない種類は読み飛ばす」。

## 起きたこと

Release `v0.3.0` の `ai-contract` は `ServiceKind` に `search` を足した。RAG-System は `v0.2.0` の crate を読んでいて、その `ServiceKind` は知らない名前を断る (`unknown variant 'search'`)。`search` を方針に持つトークンの `/v1/capabilities` は、`services` に `search` の項目があるため、答えの全体を読めなくなった (RAG-System の画面で `ai-router` が `down` のまま)。

AI-Router が系統を足すたびに、古い呼び手が答えの全体を読めなくなるのは、「ほかのアプリに組み込める」目的に反する。

## 選んだ設計: 読む側の読み方で、知らない名前の項目を落とす

`ai_contract::ai_services::deserialize_known_kinds` を足し、`Capabilities` の `services` と `rows` (`ServiceInfo.kind`・`RowInfo.kind` を持つ 2 つの型の一覧) にだけ `#[serde(deserialize_with)]` で付けた。一覧を JSON の値として読み、`kind` が**文字列で、`ServiceKind` として読めない**項目だけを落とし、残りを型どおりに読む。`ServiceKind` の定義 (`ALL`・`as_str`・網羅の `match`) は変えていない。

### 比べた案

| 案 | 内容 | 採否と理由 |
| --- | --- | --- |
| A | `ServiceKind` に `#[serde(other)] Unknown` を足す | **採らない**。`serde(other)` は、知らない名前を何でも `Unknown` にする。読む側だけでなく、トークンの方針 (`Policy::services`)・短いトークンの要求 (`session_tokens`) も同じ型なので、綴りの間違い (`"serch"`) が黙って `Unknown` になって通る。止めるには、書く側 (方針の読み・短いトークン・管理の API) のそれぞれに「`Unknown` を断る」検査を足すことになり、1 つの型に「読む側の逃げ道」と「書く側の厳しさ」が同居する。`Offered` (`BTreeSet<ServiceKind>`)・`engine_info` の `match`・`capabilities::build` の `ALL`・`as_str` (`Unknown` の綴りを決める)・`Hash`/`Ord` にも `Unknown` の行き先を決める必要がある。読む側は `offered()` などで毎回 `Unknown` を除く。除き忘れが型では防げない |
| B | 読む側専用の型 (`ReadKind { Known(ServiceKind), Other(String) }`) を作り、`ServiceInfo.kind`・`RowInfo.kind` の型を変える | 採らない。書く側は厳しいままにできるが、呼び手が `service.kind` を `ServiceKind` として使っている所 (RAG-System・ai-chat) を壊す変更になり、全員が `Other` を毎回扱う。知らない系統の項目は呼び手に何の機能も無いので、持たせる意味が無い |
| C (採用) | 読むときに、知らない名前の項目を一覧から落とす | 呼び手の型は変わらない (`ServiceInfo.kind: ServiceKind`)。メモリの中に「知らない系統」が現れないので、`offers`・`offered`・`rows_of`・網羅の `match` は今のまま正しい。書く側 (`ServiceKind` の `Deserialize`) は厳しいまま。落とす処理は 1 か所 |

案 C の弱みは、`ServiceKind` を持つ型が増えたとき、その一覧に付け忘れること。`router/client/src/guards.rs` の `every_list_of_kinds_in_an_answer_skips_the_kinds_it_does_not_know` が、`pub kind: ServiceKind,` の数と `deserialize_known_kinds` の数が揃うことを見張る。

### 影響を調べたところ

- `BundleInfo` は系統を持たない (`name`・`label`・`state` ほか)。`ToolsInfo` も同じ。`RouterInfo`・`TokenInfo` も持たない。持つのは `ServiceInfo` と `RowInfo` だけ (`rg 'kind: ServiceKind'`)。
- `/v1/engines` の `Engines` は `Family` を使い、`ServiceKind` を読まない。
- `ServiceKind` は TypeScript に書き出していない (管理画面の `SERVICE_KINDS` は、方針を書くための手書きの一覧で、`contract.test.ts` が Rust の `ALL` と合わせる)。生成する型・OpenAPI は無いので変えていない。`ts_tests` は通る (古さの検査は変わらない)。
- `capabilities` の出し方 (`capabilities::build` は `ServiceKind::ALL` を回す) は変えていない。`Unknown` は無いので、書き出さない・出さないの問題が生じない。
- トークン: 方針の `services` に知らない名前を書くと、従来どおり `Policy::parse` が断る (`policy.rs` の試験 `Policy::parse(r#"{"services": ["llm", "weather"]}"#).is_err()`)。短いトークンの要求 (`session_tokens::services: Option<Vec<ServiceKind>>`) も同じ型で断る。この修正では、サーバー側の読みは 1 行も変えていない。

## 変えたもの

| 何 | どこ |
| --- | --- |
| `deserialize_known_kinds` (知らない名前の `kind` の項目だけを落とす。既知の系統の壊れた項目・文字列でない `kind` は誤りのまま) | `apps/backend-rs/contract/src/ai_services.rs` |
| `Capabilities.services`・`rows` に付けた | `apps/backend-rs/router/client/src/capabilities.rs` |
| 付け忘れの番人 | `apps/backend-rs/router/client/src/guards.rs` |
| 文書 | `docs/ai-router.md` (「呼び手が守ること: 知らない種類は読み飛ばす」、`capabilities` の `services` の行) |

## 試験と変異

足した試験:

- `ai_services::tests::a_list_of_kinds_keeps_the_known_ones_in_order` (知らない名前を落とし、順序を保つ)
- `ai_services::tests::a_kind_is_strict_where_it_is_written` (`ServiceKind` 自体は知らない名前を断る。既知の系統の壊れた項目・文字列でない `kind` は誤り)
- `capabilities::tests::a_kind_this_build_does_not_know_is_left_out_not_an_error` (将来の系統の `services` と `rows` の項目を含む答えを読め、`offered()`・`rows` はそれを除いたもの)
- `capabilities::tests::only_an_unknown_name_is_let_through` (壊れた項目・`kind` 無し・数の `kind`・配列の中の数は誤り)
- `capabilities::tests::every_listed_kind_survives_the_round_trip` (`ALL` の全部が往復で落ちない)
- `guards::every_list_of_kinds_in_an_answer_skips_the_kinds_it_does_not_know`

変異 (戻して `touch` した):

| 変異 | 落ちた試験 |
| --- | --- |
| `deserialize_known_kinds` の `filter` を外す | `a_list_of_kinds_keeps_the_known_ones_in_order` |
| `Capabilities.services` から `deserialize_with` を外す | `a_kind_this_build_does_not_know_is_left_out_not_an_error`・`only_an_unknown_name_is_let_through`・guards の番人 |
| `kind.is_string() &&` を外す (文字列でない `kind` も落とす) | `a_kind_is_strict_where_it_is_written` |

確かめのコマンド (結果は下の「確かめたこと」): `cargo test --workspace --locked --no-fail-fast`・clippy `-D warnings`・`scripts/check-pack-crates.sh`・`check-doc-links.py`・`check-code-doc-refs.py`・`unittest discover -s scripts/tests`。

## 限界 (正直に)

- **`v0.2.0` の呼び手は救えない**。その `ServiceKind` には読み飛ばす道が無く、直せない (Release は固定)。AI-Router の側から、呼び手の版が分からないので、答えを古い呼び手に合わせて削ることもできない (トークンごとに方針から `search` を外すのは運用者の判断で、この修正の外)。RAG-System は、`ai-contract` をこの修正を含む Release に上げる (S2) か、そのトークンの方針の `services` から `search` を外すと読める。
- この修正は**次の Release で配られる**。この記録の時点では、タグも Release も作っていない (別の許可)。`v0.3.0` には入っていない。
- 効くのは、この修正より後の呼び手が、**将来の**系統で壊れないことだけ。
- 読み飛ばすのは `Capabilities` の `services` と `rows` だけ。呼び手が `ServiceKind` を別の応答で読む (今は無い) ようになったら、同じ読み方を付ける (番人が `pub kind: ServiceKind,` の数で見張る)。

## 確かめたこと

- `cargo test --workspace --locked --no-fail-fast`: 全部 ok (失敗 0。ai-router 418・core 316・client 16・contract 15 ほか)。
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告なし。
- `scripts/check-pack-crates.sh`: OK。`check-doc-links.py`: 71 files, 0 broken links。`check-code-doc-refs.py`: OK。`python3 -m unittest discover -s scripts/tests`: 24 件 OK。
- 変異 3 つで試験が落ちること (上の表)。戻して `touch` した後に全体を流した。
