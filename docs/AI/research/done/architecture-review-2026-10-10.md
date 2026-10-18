# 設計の監査 (2026-10-10)

> **2026-10-19: 方針 [architecture-review-2026-10-16.md](../../plan/done/architecture-review-2026-10-16.md) の段が全部済んだので、この文書を done に移した。** 残った項目 (AR-8・AR-27・AR-28・AR-37・AR-39・AR-48・AR-55・AR-80・AR-81・AR-82・AR-84・AR-86・AR-89・AR-105・AR-107・AR-110・AR-116) は [architecture-review-remaining-2026-10-19.md](../open/architecture-review-remaining-2026-10-19.md) に分けた。

このシステムには「ここ 1 か所に寄せた」とコメントに書かれた部品が多い。
設定の表、OpenAI 互換のワイヤ層、可視性の抽出子、API のパスの組み立て、ファイル形式の表、ショートカットのディスパッチャ、Qdrant のクライアントなどがそうだ。
ところが読んでいくと、その多くに 2 か所目、3 か所目がある。
寄せた後から足された入口が、共通部品を通らずに同じ処理を書き直している。
写しが増えてもテストは落ちない。検査の多くは、接頭辞や名前が一致するかしか見ていないからだ。

この文書は、設計の観点だけで main の 0c1ea471 を読んだ記録である。
バグ探し (PA-n・SR-n・SC-n) とセキュリティ (SD-n) の監査はこれまでに何度も行っている。今回はその外側にある、次の 5 種類の問題を探した。

| 分類 | 意味 |
| --- | --- |
| 破綻 | 層の逆転、責務の混在、漏れた抽象、同じ不変条件を複数の場所が別々に守る |
| 一時しのぎ | 特例の if、直書き、恒久化した回避策、文字列の一致による判定 |
| 拡張性 | 種類を 1 つ足すのに N か所を直す必要があり、漏れても検出されない |
| 未使用 | 呼び手の無い関数・ルート・コンポーネント・設定・列 |
| 複数経路 | 同じ機能を別々に実装している、新旧 2 系統が並存している |

依頼に従って、**過去の決定はいったん外して評価した**。
コメントや docs/AI/ に「意図的にこうした」とあっても、それ自体が上の問題を生んでいれば指摘に含めた。
各指摘の「過去の決定」の欄には、その決定の所在と、外して評価した結果を書いた。
決定ごとの評価は「[過去の決定を外して見たもの](#過去の決定を外して見たもの)」の表にもまとめてある。

ID (`AR-n`) は振り直さない。直したら本文から消し、要約はコミットメッセージに残す (PA・SR・SC・SD と同じ規約)。
この文書は調査なので、直し方は書いていない。

## 調べ方

- 対象は main の 0c1ea471 で、追跡されているファイルだけ。`target/`・`node_modules/`・ベンダリング物は除いた。
- 9 つの領域に分け、9 本のエージェントが並列に読んだ: API 層、ストレージ・VFS・ストア、ワーカーとジョブ基盤、AI チャットと LLM、写真、バックエンドの共通基盤と横断、ファイルエクスプローラとビューア、フロントのその他と API 契約、セットアップ・AI ワーカー・モバイル。
- 未使用の判定には、import グラフ・ルート表・pub 項目の参照数をスクリプトで作った。そのうえで、動的 import・文字列でのルーティング・serde・テスト・src/bin・モバイル・ai-worker からの参照を手で確かめた。
- 候補は重複を含めて 181 件あった。根が同じものを 1 件にまとめて 119 件になった。
- 影響の大きい 8 件 (AR-1・AR-2・AR-18・AR-24 の地図・AR-46・AR-81・AR-83 の Settings・AR-115 の SidebarPreview) は、手でもコードを読んで確かめた。それ以外は、各エージェントがコードを読んで確かめた結果で、別のエージェントによる検証の段は設けていない。
- どれも静的に読んだだけで、dev やブラウザで動かしてはいない。

パスの書き方は次のとおり。

- バックエンドは `apps/backend-rs/src/` からの相対で書く (例: `api/files.rs:1942`)。
- フロントは `apps/frontend-web/src/` を `fe/` と略す。
- そのほかはリポジトリ直下からの相対で書く。

## 件数

件数は調べた時点 (2026-10-10) のもの。直した項目は本文から消している (方針は [architecture-review-2026-10-16.md](../../plan/done/architecture-review-2026-10-16.md))。

| 重さ | 件数 | 基準 |
| --- | --- | --- |
| 高 | 29 | 変更のたびに不整合や事故を生む。または、機能を足すことを実質的に妨げる |
| 中 | 69 | 片方だけ直す事故が起きうる、読み手を誤らせる、拡張に手間がかかる |
| 低 | 21 | 局所的。読み手の誤解や保守の手間にとどまる |

| 領域 | AR | 件数 | うち高 |
| --- | --- | --- | --- |
| 全体の構造 | 1〜9 | 9 | 4 |
| 書き込み・権限・ストレージ | 10〜23 | 14 | 3 |
| HTTP API と認証 | 24〜35 | 12 | 3 |
| 設定 | 36〜41 | 6 | 2 |
| ジョブ基盤とワーカー | 42〜52 | 11 | 5 |
| AI・LLM | 53〜66 | 14 | 4 |
| 写真 | 67〜79 | 13 | 4 |
| フロントエンド | 80〜95 | 16 | 4 |
| セットアップ・運用・他のアプリ | 96〜113 | 18 | 0 |
| 使われていないコード | 114〜119 | 6 | 0 |

## まず読むもの

1. **複数のバックエンドを並べる構成は成り立っていなかった (AR-1〜AR-3)。** 2026-10-17 に木を 1 つの DB とネイティブのストア 1 つにした。外部マウント (fs・Google Drive) は、同じ木の中身の出どころとして戻す (方針の段 S13・S14)。写真の救いの経路と外部キー (AR-2) と、プールのパスを直接読む約 40 か所 (AR-3) も 2026-10-17 に直した。木のストアに混ざっていた全体のデータ (AR-1) も、同じ日に `SystemStore` に分けた。
2. **「1 か所に寄せた」部品の多くに、その後から 2 か所目ができている。**
   - 書き込みの副作用 (AR-10) は 2026-10-17 に全部の入口が `fsops::FileOps` を通るようにした (FUSE の名前・書き込み・属性、WebDAV の PROPPATCH、ACL の変更を含む)
   - 権限の判定 (AR-15) は 2026-10-17 に `common::acl` の 1 つにした (Rust・SQL・Qdrant・可視性の索引はそこから作る)。残るのは認可の抽出子の移行 (AR-25)
   - 設定の既定値 (AR-37): 読み手ごとに既定値が違う
   - Ollama のネイティブ API (AR-54) は 2026-10-18 に `common::ollama` の 1 つにした (pull はバックエンドだけが行い、インデックスワーカーは頼んで待つ)
   - API のパス (AR-83): `paths.ts` の外に 157 件ある
   - ファイル形式の表 (AR-82): 表の外に 8 系統ある

   共通部品はできたが、移行が途中で止まり、写しを見つける検査も無い。
3. **API 層がサービス層を兼ねていた (AR-5)。** 2026-10-17 に直した。層は下から common・stores・storage・fsops・services・search・workers・ai_chat・vfs・api・bootstrap で、`lib.rs` の試験 `layering` が逆向きの参照を止める。共有の部品は `services::context::AppContext` にまとめた (prs `architecture-review-layering-2026-10-17.md` から `architecture-review-api-files-2026-10-17.md` まで)。起動の組み立ても同じ日に `app` の 1 か所にし、API と全部のワーカーを 1 つの表から監督する (AR-6、prs `architecture-review-supervisor-2026-10-17.md`)。
4. **同じ仕組みの 2 本目が多い。** 次のものが、それぞれ別の規則で 2 本以上ある。
   - GPU と重い処理の順番待ち (AR-42、3 系統。2026-10-17 に調停役 `common::arbiter` の 1 つにした。prs `architecture-review-arbiter-2026-10-17.md`)
   - ステージ主導バッチ (AR-43、RAG と写真。2026-10-17 に runner `workers::stage_batch` の 1 つにし、チャットの側は `InteractiveLease` の 1 つにした。prs `architecture-review-stage-batch-2026-10-17.md`)
   - ユーザーが待つジョブ (AR-50、変換と高解像度化。2026-10-18 に枠組み `services::user_jobs` の 1 つにし、API・チャット・フロントも 1 組にした。prs `architecture-review-user-jobs-2026-10-18.md`)
   - タスクキューのクライアント (AR-45、同じプロセス内と HTTP。2026-10-17 に、操作の型 1 組と `QueueClient` 1 つにし、写真のインデックスも同じものを呼ぶ。prs `architecture-review-task-protocol-2026-10-17.md`)
   - 未認証の共有 (AR-24、3 方式。2026-10-17 に、ファイル・写真・ダウンロードとも所有者と同じハンドラにした)
   - ファイル一覧の操作 (AR-84、FileExplorer と SharedView)
5. **拡張点が表になっていない。** 1 つ足すのに直す場所の数は次のとおり。どれも、漏れても検出されない。

   | 足すもの | 直す場所 | AR |
   | --- | --- | --- |
   | チャットのツール | 1 か所 (2026-10-18 に `ai_chat::tool_spec` の表の 1 行にした。prs `architecture-review-tool-spec-2026-10-18.md`) | AR-56 |
   | AI サービス | 4 言語の 18 か所前後 | AR-53 |
   | ビューア | 10 か所 | AR-82 |
   | 写真の絞り込み | 10 か所以上 | AR-68 |
6. **使われていないコードが大きい (AR-115・AR-116)。**
   - SidebarPreview (282 行): 最初のコミットから一度も描かれていない。38 ビューアの `compact` 分岐 184 か所もその前提で書かれている (SidebarPreview は 2026-10-14 に、`compact` の分岐は 2026-10-18 に消した。prs `viewer-compact-removal-2026-10-18.md`)
   - PeopleWorkspace.tsx の 867 行 (34%)
   - Dashboard の約 250 行 (2026-10-18 に消した。prs `frontend-dead-wiring-2026-10-18.md`)

   過去のスタイルの監査は、SidebarPreview が生きている前提で判断している。

## 実害として出ているもの

設計の重なりから、すでに挙動として表に出ているものがある。
本来はバグの監査の範囲だが、見つけたのでここに挙げる。
「手」は手でもコードを読んで確かめたもの、「静的」はエージェントがコードで確かめたもの、「推測」は経路の一部を推したものを表す。

2026-10-19 の時点で、ここに挙げたものは全部直っている (AR-105 の設定の件は 2026-10-17。prs `architecture-review-ai-node-settings-2026-10-17.md`)。

## 過去の決定を外して見たもの

| 決定 | 所在 | 外して評価すると | AR |
| --- | --- | --- | --- |
| ブラウザの `/api/fs/*` を内部 API に書き換え、ワーカー専用の判定はハンドラで行う | `api/util.rs:496-499`、`api/tasks.rs:16-22`、async-setup.sh:3906 | 層 (公開・利用者・管理者・ワーカー) がルーターに現れず、ハンドラの 1 行を忘れると全利用者に開く。書き換えの知識が 5 か所に散る | AR-26・AR-27 |
| 設定の追加は表に 1 行 | config-registry の方針 | env の名前については正しいが、UI で変えられる設定は 2 言語の 13 ファイルを通る (2026-10-17 に、UI で変える設定も `common/settings.rs` の表の 1 行になり、フロントの型はそこから作られる。prs `architecture-review-settings-2026-10-17.md`・`architecture-review-typed-settings-2026-10-17.md`) | AR-36 |
| 監視の追加は config.rs のレジストリだけで UI に反映 | `api/service_health.rs:1-8` | /system/services には当てはまる。/ai/status・ベンチマーク・ダッシュボードの手書きの監視は残っていて、AI サービスを足すには 6 か所以上を直す | AR-53・AR-60 |
| ファイルの副作用は FsEvent 駆動のワーカーで | fsevent-driven の方針 | 受け手の側の方針で、送る側を 1 か所に置く決まりが無かった (2026-10-17 に送る側は FileOps の 1 つにした)。受け手の骨組みは 7 回書かれている (同じ日に中継と取りこぼしの回収の走査を 1 つずつにした。prs `architecture-review-fs-subscriber-2026-10-17.md`) | AR-49 |
| OpenAI 互換のワイヤ層は `common/openai_compat.rs` の 1 か所 | `openai_compat.rs:4-6` | Ollama のネイティブ経路を残すと決めたのに、持ち主を作らなかった。そのため 7 か所に散り、挙動がずれている (2026-10-18 に `common::ollama` の 1 つにした。prs `architecture-review-ollama-2026-10-18.md`) | AR-54 |
| インデックスワーカーを別のプロセスに分ける (権限を分ける) | SR-38・SC-18 | 分けたこと自体は妥当。問題はプロトコルを手で写したことで、キュー側の改善 (claim_many・通知) が届かずポーリングで補っている (2026-10-17 に、プロトコルを型にし、claim はまとめて、待つのはサーバーにした。prs `architecture-review-task-protocol-2026-10-17.md`) | AR-45 |
| 子タスクを作れなければその場で処理する | `rag_index_worker/mod.rs:426` | その場の経路は第 2 のパイプラインで、子の経路の守り (スロット・試行回数) を持たない (2026-10-17 に、分類を `IndexPlan` の 1 つにし、仕上げの段はモデルを呼ばなくなった。prs `architecture-review-stage-results-2026-10-17.md`) | AR-44 |
| media_jobs の門を 1 つにまとめる (PA-203) | media-job-gate-shared-2026-09-30.md | 借りに来るのはインデックスワーカーだけ。whisper サービスと高解像度化は外にある (2026-10-17 に、門と GPU のグループを調停役の 1 つにし、高解像度化と NVENC も借り手にした。Whisper サービスは呼び手が切り出した音声を受ける。prs `architecture-review-arbiter-2026-10-17.md`) | AR-42 |
| グループ単位のスケジューリング (RAG だけが対象) | index-group-aware-scheduling-2026-09-21.md | 同じスロット表を写真のワーカーも使うのに、共通の土台が無い (2026-10-17 に、両方のワーカーが同じ runner を使うようにした。prs `architecture-review-stage-batch-2026-10-17.md`) | AR-43 |
| API のパスは `paths.ts` で組み立てる (ESLint) | `fe/lib/api/paths.ts:1-12` | ESLint が禁じるのは `/api/` の接頭辞だけ。名前付きの関数を通るのは 28 件で、外に 157 件ある (2026-10-18 に、経路の表 `lib/api/routes.ts` の行からだけ URL を作るようにし、自由なパスの関数を消した。応答の型は生成にした。prs `architecture-review-api-routes-2026-10-18.md`) | AR-83 |
| `fileExtensions.ts` が形式の唯一の出所 | `fe/utils/fileExtensions.ts:1-20` | 表の外に 8 系統の拡張子の一覧がある | AR-82 |
| 新しい形式を足す手順は 3 段 | preview-extension-conflicts の手順 | 実際の配線は 10 か所。手順が要ること自体が、表になっていないことの表れ | AR-82 |
| キーボードは単一のディスパッチャで | `fe/shortcuts/registry.ts:1-6` | エクスプローラ系にしか適用されていない。'photos'・'chat' のスコープは宣言だけで、定義は 0 行 (2026-10-18 に、ダイアログ・メニュー・プレイヤー・写真の受け手もスコープに載せ、外の keydown を ESLint で禁じた。prs `architecture-review-shortcuts-2026-10-18.md`) | AR-92 |
| SidebarPreview が渡す `compact` は配置の variant | style-responsive-single-mechanism-2026-09-19.md:256、style-system-audit-2026-09-18.md:201、remaining.md の「固定色のまま残すもの」 | SidebarPreview は一度も描かれていないので、前提が誤り (2026-10-18 にビューアの `compact` の分岐を消した。prs `viewer-compact-removal-2026-10-18.md`) | AR-115 |
| 静的な管理者の指定は無効にする | `main.rs:649-650` | 無効にした後も、常に空の `admin_uids` が型と引数として全層に残る | AR-6 |
| 旧い JSON の画像の受け渡しを受け続ける | `apps/ai-worker/main.py:162-166` | 「いつまで」の基準が無い。415 からの戻り方を、クライアントごとに別に持っている (2026-10-18 に multipart だけにし、クライアントを 1 つにした。prs `architecture-review-ai-worker-2026-10-18.md`) | AR-108 |

## 文書・コメントと食い違うもの

コードと食い違っていて、読み手を誤らせる記述。

2026-10-19 の時点で、ここに挙げたものは全部直っている (docs/frontend-preview.md の DDS と TGA の書き分け、`api::serve` がどのファイルの内容にも ETag を付けること (AR-29、prs `architecture-review-serve-2026-10-17.md`))。

---

## 全体の構造

AR-1〜7 は 2026-10-17 までに直した。書き換わる static を持ち主の状態へ移したのが最後 (AR-7。prs `architecture-review-chat-state-2026-10-17.md`)。

残った AR-8 は [architecture-review-remaining-2026-10-19.md](../open/architecture-review-remaining-2026-10-19.md) に移した (2026-10-19)。

---

## 書き込み・権限・ストレージ

この領域の項目は、2026-10-17 の段 S で全部直した (最後は AR-23。prs `architecture-review-benchmark-2026-10-17.md`)。

---

## HTTP API と認証

残った AR-27・AR-28 は [architecture-review-remaining-2026-10-19.md](../open/architecture-review-remaining-2026-10-19.md) に移した (2026-10-19)。

---

## 設定

残った AR-37・AR-39 は [architecture-review-remaining-2026-10-19.md](../open/architecture-review-remaining-2026-10-19.md) に移した (2026-10-19)。

---

## ジョブ基盤とワーカー

残った AR-48 は [architecture-review-remaining-2026-10-19.md](../open/architecture-review-remaining-2026-10-19.md) に移した (2026-10-19)。

---

## AI・LLM

残った AR-55 は [architecture-review-remaining-2026-10-19.md](../open/architecture-review-remaining-2026-10-19.md) に移した (2026-10-19)。

---

## 写真

---

## フロントエンド

残った AR-80・AR-81・AR-82・AR-84・AR-86・AR-89 は [architecture-review-remaining-2026-10-19.md](../open/architecture-review-remaining-2026-10-19.md) に移した (2026-10-19)。

---

## セットアップ・運用・他のアプリ

残った AR-105・AR-107・AR-110 は [architecture-review-remaining-2026-10-19.md](../open/architecture-review-remaining-2026-10-19.md) に移した (2026-10-19)。

---

## 使われていないコード

残った AR-116 は [architecture-review-remaining-2026-10-19.md](../open/architecture-review-remaining-2026-10-19.md) に移した (2026-10-19)。

---

## 調べたが問題ではなかったもの

再調査を防ぐために、読んで確かめたうえで指摘しないものを挙げる。

- **バックエンド**
  - `Database::writer()` の 1 本と `begin_write(IMMEDIATE)`: 各ストアは読みに reader()、書きに writer() を使っていて揃っている。
  - 監査ログのまとめ書き: すべての log_audit が audit-log のスレッドを通る 1 本の経路になっている。
  - FUSE の読みと書きのスレッドの分け方、pending-size と getattr の順序: 筋が通っている。
  - PA-86 の列ごとの update_inode と、save_inode を禁じる lint のテスト: 効いている。
  - `durable.rs` の staging と rename、`backend_access.rs` (fs と Google Drive の所有者・ACL の規則)、`local_read.rs` (fs を記述子で読む経路): どれも 1 か所にまとまっている。
  - 削除: Web・WebDAV・AI チャットが `delete_and_announce` と `delete_name` を共有している (PA-112)。上書きと削除の認可 (`authorize_unlink`) も全部の入口で共有している。
  - Range のパーサ (`common::http::parse_byte_range`)、期限の判定 (`is_expired`)、子の一覧 (`resolve_visible_children`、W-17)、AI トークンの許可の一覧、本文の上限 (PA-13)、WOPI の署名の鍵: どれも 1 本。
  - `tasks/*` の 14 ルートと media-jobs の 3 本: インデックスワーカーとダッシュボードが全部使っている。frontchannel-logout は IdP から呼ばれる外部の入口。
  - 外部コマンドの起動: converter を迂回する起動は無い (`converter.rs:1820-1855` のテストが例外を理由つきで並べ、それ以外を落とす)。Converter の 2 つのモード (直接と仲介) の差は、index-worker-converter-broker-2026-10-09.md の判断どおり。
  - task_queue_store の claim・lease・ack の本体と、media_jobs の門の本体 (BinaryHeap による優先、待つのをやめた呼び手を列から抜く処理): 妥当。CatchUp の土台も妥当 (問題は使い方、AR-49)。
  - rag_delete の id が乱数であること: 削除は何度やっても同じ結果になり、delete のキューが常に先に取られるので問題にならない。
  - RemoteGate の unsupported (手元の門に落とす): 計画に書かれた判断で、ERROR を出すので黙ってはいない。
  - Renamed の扱い: 今は `rag_repath` で処理している (「Renamed には対応していない」という旧い記録は解消済み)。
  - 受け手ごとの get_inode の費用: W-24 で測って閉じている (AR-49 は性能ではなく構造の話)。
  - `RAG_NODE_ROLE`: Rust は読まない。ノードの役割による分岐は async-setup.sh と `AI_TOKEN_ALLOWED_PATHS` だけ。
  - ログの出力 (`common/logging.rs` の init 1 か所、本番に println は無い)、`hwaccel.rs` (ffmpeg の実プローブを 1 回だけ)、`gpu_group` と rag_index_worker の `unload_group_endpoints` (後者は委譲): 重複ではない。
  - `KNOWN_QUEUES` と service_health の監視の対象: どちらも `AI_ENDPOINT_SERVICES` から導いている。ConfigStore のキャッシュ (書き手は 1 つで、save が無効にする)。既定値の 3 者 (AppConfig・設定の表・TS) の一致はテストが見ている (AR-37 の直書きの既定は対象外)。
  - src/bin の 4 本: lib を共有する薄い入口で、独自の設定の読み方は持たない。
- **AI**
  - OpenAI 互換の通信: チャット・インデックスのキャプション・死活の確認とも `openai_compat` を使う。
  - 自動承認の `settle_pending_result` (`approval.rs:78`) と、承認待ちを実行する `execute_pending_operation`: どちらも 1 か所で、親も子も通る。
  - `write_file_destination` は提案・実行・loop_guard が共有している。
  - 埋め込みの HTTP (`embedding_native::embed_texts`)、写真の検索語の埋め込み (`photo_embedding.rs`)、文字起こしの送信と保存 (`common/transcription.rs`)、トークン数の見積もり (`estimate_tokens`): どれも 1 本。
  - `code_sandbox.rs`、MCP の承認の鍵 (サーバーとツールの組ごと)、`edit_match` の 5 つの一致の仕方、loop_guard: それぞれまとまっている。
- **写真**
  - 「ラベル」と「似た写真」の撤去 (09-21): 残骸は無い。photo_similarity_worker は類似のタブの upkeep で、残骸ではない。
  - thumbnail_worker と photo_preview_worker: 作るものが違い (一覧のサムネイルと、拡大の表示用の 1280px の WebP・動画の WebM・HEIC の PNG)、二重ではない。
  - 写真に含めるかの判定は `media_kind_for_name` に寄せてある (表の違いは 2026-10-18 に形式の表 1 つにした、prs `architecture-review-ext-info-2026-10-18.md`)。
  - 写真の検索の融合 (RRF) と retriever ごとの足切りは 1 本で、チャットの photo_search もそれを通る。写真の側は RAG の検索を呼ぶだけで、テキストの検索を別に作ってはいない。
  - photo_asset_view (パスと名前は inode の木から、内容は media_metadata から引く)、逆ジオコーディングの直列化: 設計どおり。
- **フロント**
  - 全画面のプレビューの入口は `FullPreviewOverlay` 1 本で、5 か所から使う。全画面の表示 (`fullscreen.ts`)、ErrorBoundary、削除の確認のモーダル (`ConfirmDialog` の薄い包み)、`MediaLightbox` と `ZoomableImage` (`useStagePanZoom` に乗っている): まとまっている。
  - iframe のページ 7 種: それぞれオリジン・CSP・sandbox の要件が違い、まとめられない理由がある。
  - AIChat とエディタの中のチャット (Ctrl+L): 同じ AIChat.tsx を lazy で読む。Markdown の描画は `GrowiMarkdownPreview` 1 本。設定の画面は UnifiedConfigForm 1 つを mode で切り替える。
  - テーマの重複 (`ThemeProvider` と `theme-init.js`) は `themeBootstrap.test.ts` が突き合わせている。ID の生成は `randomId.ts` だけ。外部への送り先は `config/externalServices.ts` に集まっている。
  - 拡張子の索引 `findViewer` は、線形の走査と同じ結果になることをテストが固定している。ビューアごとのサイズの上限のばらつきは、形式ごとに妥当な上限が違うだけ。
- **セットアップ・他のアプリ**
  - 設定の表から env ファイルへの書き分け (`settings_for_dest`)、秘密の扱い (`role_secret_names`)、Caddy の中継の生成 (`caddy_proxy_handle` の case)、ユニットのサンドボックス (`ai_unit_sandbox_lines`): どれも 1 か所。
  - apt の鍵・Ollama・rustup・Real-ESRGAN の版とハッシュ: 固定値は 1 か所ずつで、共通の検証の関数を使う。
  - docs/settings-reference.toml は生成物で、CI が差分を見ている。
  - `scripts/mark-review-fixed.py` と `drop-review-item.py` はセキュリティの修正の手順から使われている。`check-doc-links.py`・`check-proxy-routes.sh`・`audit-deps.sh` も CI から使われている。
  - `install_worker_requirements.py` のロックの選び方 (choose_lock) は 1 本でテストがある。native-stack-dist.sh の fetch は一時ディレクトリに展開してから入れ替える (PA-180)。pnpm の版とハッシュは package.json だけが出所。
  - モバイルの api_client: 使うルートはすべて実在し、同じオリジンにだけ Cookie を付ける。
  - ai-worker の重い処理は `asyncio.to_thread` で逃がしている。
- **remaining.md の開いた項目** (4・8・10・28・33・38・39): 上の指摘と重なるのは、28 (巨大なコンポーネント。AR-115 で死んだ部分を指摘) と 4 (書き込みの接続を握る時間。AR-72 の FTS の書き込みの回数が効く) だけ。

## 見ていない範囲

- dev やブラウザでは何も動かしていない。「実害として出ているもの」の多くは、実機で確かめる必要がある。
- 別のエージェントによる検証の段を設けていない。手でも確かめたのは「調べ方」に挙げた 8 件だけ。
- ベンダリング物 (utaformatix-core・netron・mmd など) と生成コードは、設計の評価の対象外にした。
- 性能は測っていない。AR-49・AR-72・AR-97 (2026-10-18 に直した) などの「回数」「量」はコードから数えた値。
