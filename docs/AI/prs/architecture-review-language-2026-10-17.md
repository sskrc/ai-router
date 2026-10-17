# 言語の型を common に置き、サーバーの HTML の文言を表 1 つに、API の文言をコードにした (段 H11、2026-10-17)

方針: [architecture-review-2026-10-16.md](../plan/open/architecture-review-2026-10-16.md) の段 H11 (AR-35)。前の段: `architecture-review-clients-2026-10-17.md`。

バックエンドは画面と返答の言語を場所ごとに決めていた。チャットの言語の型 `ReplyLanguage` は ai_chat にあり、共有のページと公開ページは `is_ja` の三項、インデックスのキャプションは文字列の前方一致で ja・en を切り替えていた。公開ページのパスワードの画面は設定の既定の言語だけを見て、フォルダの一覧は英語に固定されていた。AI の要約の API は、要約が無いことを日本語の文 (「このファイルの要約はまだありません。」) で返し、フロントはその文字列で「要約なし」を見分けていた。索引が古いときの文は見分けの表に無く、要約として表示されていた。ユニットの種類と役割の名前も、API が日本語で返していた。

## 変えたこと

- `common::language::Language` (Ja・En): タグの解釈、`Accept-Language`、要求の言語の決め方 (`resolve`: 明示 → `Accept-Language` → インスタンスの既定 → 日本語、`of_request`)、HTML の `lang` と `og:locale`。
  - チャットはこれを使う。モデルへの指示の言い回し (返答の言語の指示、制約の説明、画像の説明の指示、雑談の指示) はチャットの `ChatPhrases` が持つ。
  - インデックスのワーカーの `RemoteFlags.default_language` はこの型になった。キャプションの指示、索引の本文の見出し (画像キャプション・OCR・動画フレーム) はこれで分ける。
- `api::page_text`: サーバーが自分で書くページの文言の表 1 つ (日本語・英語)。
  - 公開ページのパスワードの画面とフォルダの一覧、共有のページの説明 (OG の description、既定の題名) がここから取る。
  - これらのページの言語は、見る人の `Accept-Language` を先に見て、無ければインスタンスの既定にした。HTML の `lang` も付く。
- AI の要約の API (`/ai/summary`): 要約がどうなっているかを `summary_status` (`ready`・`none`・`stale`) で返す。要約が無いときの `summary` は空。`index_stale` と、ユニットの `unit_type_label`・`search_role_label` は消した。
- フロント: 要約の状態は `summary_status` で決める (文字列の見分けの表は消した)。`stale` はサイドバーの状態の 1 つになり、「索引の後に書き換えられた」と訳文で言う。索引の詳細のユニットの種類と役割は、コードを翻訳のカタログ (`sidebar.aiIndexUnitTypes`・`sidebar.aiIndexSearchRoles`) で名前にする。

### 番人の試験

- `the_api_writes_its_words_here_only` (api/page_text.rs): src/api の本番のコードで、日本語の文字列は `page_text.rs` と地名のデータ (`photos/places.rs` の都道府県) にしか書けない。
- `every_language_has_every_word`: 表のどの言語にも全部の語がある。

## 確かめたこと

- 全体の試験 (Rust 1521 件、フロント 1819 件)・clippy・tsc・eslint が通った。
- dev に入れて確かめた。
  - 索引のある写真の要約は `summary_status: ready`、ユニットにラベルの欄は無い。索引の無い新しいファイルは `none` で、`summary` は空。
  - パスワード付きで公開したフォルダを開くと、`Accept-Language: en` では `lang="en"`・「Password Required」、`ja` では `lang="ja"`・「パスワードが必要です」。公開は取り消した。
  - 共有のページ (バックエンドのポートで。dev の Caddy は /share を Vite へ送る) は、`en` で `lang="en"`・「Shared file: …」・`og:locale en_US`、`ja` で「共有ファイル: …」・`ja_JP`。共有とファイルは消した。
- サイドバーの表示 (要約の状態と、索引の詳細の名前) は実画面では見ていない (型と試験で確かめた)。
