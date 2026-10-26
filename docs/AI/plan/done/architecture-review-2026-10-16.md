# 設計の監査の修正方針 (2026-10-16)

> **2026-10-19: 進捗の表の全段が ✅ になったので done に移した。** 監査の残りの項目は [architecture-review-remaining-2026-10-19.md](../../research/open/architecture-review-remaining-2026-10-26.md)。

調査: [architecture-review-2026-10-10.md](../../research/done/architecture-review-2026-10-10.md) (AR-1〜119)。

## 何をするか

監査で見つかった問題の多くは、「1 か所に寄せた」部品の 2 か所目である。
書き込みの副作用、権限の判定、設定の既定値、Ollama の呼び方、API のパス、ファイル形式の表。どれも共通の部品はあるのに、後から足された入口がそれを通らない。

直すときに同じことを繰り返さないように、この方針では、寄せた先を「唯一の入口」にする。
入口の外で同じことをすると、型か番人のテストで落ちる形にする。
写しを 1 つずつ消すだけでは、次に足された入口がまた写しを作るからだ。

方針は 3 つの層に分かれる。

1. **実害を先に止める (段 Z)。** 監査の「実害として出ているもの」の多くは、構造を直す前に単独で止められる。止めるときも、その場の if ではなく、本来の持ち主に判定を移す形で直す。
2. **使われないコードを消す (段 U)。** 呼び手の無いルート・関数・列・設定を先に消して、作り直す面を減らす。
3. **構造を作り直す (段 F 以降)。** 土台 (エラーの型・スキーマ・種別の列挙型) を先に入れ、そのうえで領域ごとに「唯一の入口」を作る。

## 前提

- **移行・後方互換のコードは一切書かない** (2026-10-16 ユーザー明言)。旧い形を読む分岐、旧い設定名の受け付け、旧い API の残し、データの写し替えを書かない。スキーマは `0001_init.sql` を書き換える。dev のコンテナとデータは壊してよく、作り直して確かめる。
- **複数のバックエンドは正しく動くようにする** (2026-10-16 ユーザーの選択)。fs と Google Drive のマウントは残す。形は下の「ストレージ」に書いた。
- **ほかの方針が持つ項目。**
  - AR-81・84・90・91・115 は [frontend-structure-followups-2026-10-15.md](../done/frontend-structure-followups-2026-10-15.md) の段 (A1〜G1) が持つ。その方針もこの作業の中で実施し、進捗はそちらの表に付ける。この方針の段のうち、その段を前提にするものは「依存」に書いた。
  - AR-60 (死活の調べ方が 3 系統) は [ai-liveness-polling-2026-10-16.md](../done/ai-liveness-polling-2026-10-16.md) が持つ。別のセッションが進めていたが 10-17 から動いておらず、段 L12 の前に、このセッションが段 2〜5 を入れた (2026-10-18、prs `ai-liveness-polling-2026-10-18.md`)。
- **AR-110 (yomitoku のモンキーパッチ) は直さない。** 実測と、出力が変わらないことを確かめるテストが付いていて、判断は妥当である。

## 目標の形

```
app/       AppContext (ストア・チャンネル・マネージャ・HTTP クライアント・管理者の判定を 1 回だけ作る)、Supervisor (全部のワーカーと API を起動し監督する)
storage/   TreeStore (木。1 つの DB)、SystemStore (共有・公開ページ・監査・system_kv。同じ DB)、
           Mounts と ContentSource (Native・LocalDir・Drive)、PoolSet (プール)
fsops/     FileOps (ファイルを変える唯一の入口)、Policy (ACL の評価器 1 つ)、NewChild、Effects、Staging、InodeLifecycle
services/  ハンドラでない処理 (サムネイル・アーカイブ・取り込み・rich metadata・可視性)
search/    RAG の検索と写真の検索
workers/   ワーカー、ResourceArbiter (足りない資源の調停)、stage_batch、user_jobs、fs_subscriber
api/       ハンドラ・層ごとのルーター・抽出子・AppError だけ
common/    葉。api も workers も知らない
```

lib.rs が外に出すのは、バイナリの入口の関数だけにする。そうすると rustc の dead_code が実際の可視性で全体を見るので、使われない pub 項目がまた溜まることを CI の clippy が止める (AR-117 の根)。

## 決めたこと

### ストレージ (AR-1〜4・17・18・21・22・23・31)

1. **木は 1 つの DB に置く。ネイティブのストア (今の object) は 1 つ、外部マウント (fs・Google Drive) は何個でもよい。**
   外部のファイルにも、同じ `inodes` の行と ino を振る。木 (dir_entries・inode_paths・acls・inode_visibility・xattrs) は同じ表に載る。
   全体のデータ (共有・公開ページ・監査・タスク・写真・メディア・チャット・RAG の状態) は同じ DB にあるので、`inodes` へ外部キーを張れる。ファイルを消すと、関係する行が同じトランザクションで消える。
   - object を複数持つ利点は「木の一部を特定のディスクの組に置く」ことだけで、プールとグループで代えられる。要るときは、ネイティブのストアに置き場所の規則を足す。2 つ目の object は持たない。
   - DB のファイルはプールの外 (データディレクトリ) に置く。今は相対のパスが最初のプールの中に解かれ、そのプールがオフラインになると DB ごと消える。
2. **外部のファイルは「中身の出どころ」として扱う。**
   - `mounts(id, config_id UNIQUE, kind native|local_dir|drive, root_ino, attached, background full|metadata|none, sync_cursor)`
   - `inodes` に `mount_id`・`uuid NOT NULL UNIQUE`・`content_version` を持たせる。
   - `external_entries(ino, mount_id, source_key, source_version, checked_at)`。fs の source_key は `st_dev:st_ino`、source_version は `size:mtime_ns`。Drive の source_key はファイル id。
   - uuid は外部のファイルにも見つけた時に UUIDv4 で振り、行が残るので変わらない。数字だけの uuid・`fs<idx>-` の uuid・合成の uuid は無くなる。
   - システムを通した改名は、ソースで rename してから同じ行の dir_entries を書き換える。ino・uuid・共有が保たれる。
   - ホストの側での変更は、マウントごとの Reconciler が照合で拾う。readdir でディレクトリの mtime が記録と違えば差を取り、getattr と lookup で stat して version を比べ、裏で見回る。名前が消えた行の鍵が別の名前で見つかり、size と mtime も一致すれば移動とみなす。inotify は速くするための補助で、無くても正しく動く。
   - Drive は changes API の pageToken を `mounts.sync_cursor` に持ち、改名・移動・ゴミ箱を id で追う。
   - 消えたファイルの後片付けは `FileOps::forget` の 1 つで、利用者の削除も同じ関数を通る。外部キーの連鎖で関係する行が消え、FileDeleted で派生物とベクトルが消える。
   - 設定から消えたマウントは木から外す (attached=0)。行を消すのは管理者の操作のときだけ。設定の書き損じで共有を全部失わないため。
   - 根 `/` は常にネイティブ。マウントの根の改名と削除は EBUSY、マウントをまたぐ rename は EXDEV。
3. **読み出しと書き込みは `ContentSource` を通す。** Native・LocalDir・Drive の 3 つが実装する。できない操作は型の付いた `Unsupported` を返し、黙って成功する既定の実装は持たない。
   - 読み出しは `FileOps::read(&Inode) -> LocalRead` の 1 本。ネイティブはプールのパス、fs は `open_beneath` した記述子、Drive はキャッシュにダウンロードした写し。
   - 派生物 (サムネイル・写真のプレビュー・顔の切り抜き) は、どのマウントのファイルでもネイティブのプールに uuid の名で置く。サムネイル・写真・インデックス・アーカイブ・公開ページ・ZIP が外部のファイルにも効く。
   - 書き込みの口は `create`・`replace(ino, src, KeepMtime)`・`open_write` の 3 つ。EXIF の回転は「exiftool を 1 回 → replace」になり、独自のロックと mtime の付け直しが消える。
   - 指紋は `content_version` (中身を書くと +1) にする。回転のあとに状態を手で捨てる処理が要らなくなる。
4. **消えるもの。** `RoutingMetadataStore`、2^48 の ino の区画と仮想ディレクトリ、`MetadataStore` トレイト (74 メソッド・既定の実装 44)、`StorageBackend`、転送の 2 段、`blobs` 表 (AR-21)、`StorageMode` と「数字だけの uuid」の判定と `FS_PHYSICAL_STORAGE_ACL_BYPASS` (AR-22)、inline のファイル (AR-23。FUSE の作成でも uuid を振り、空の blob をその場で作る。ファイルの inode には必ず blob がある)、写真の foreign 系と `photo_assets.owner_uid`。FUSE の ino は `inodes.ino` そのものになる。
5. **docs/backends.md の制限の表を縮める。** 残る制限は 3 つ: 外部の側の変更は照合するまで見えない、Drive につながらない間は一覧だけ出て中身は読めない、Drive には symlink と特殊ファイルが無い。ファイルごとの ACL と chown は外部のファイルにも効く (DB の acls を使い、ホストのファイルの mode は触らない)。
6. **プール (AR-18)** は `PoolSet` (不変の一覧・識別・オフラインの集合・読む順)、`PoolArea` (Blob・Thumbnail・PhotoPreview・HeicHq・FaceCrop・ChatAttachment・ChatUpload) と置き場所を決める関数 1 つ、`Benchmarks` (数値だけを持ち、プールの集合は変えない) に分ける。
7. **アルバムの共有 (AR-31)** は `enum ShareRoot { Tree(Arc<Inode>), Album { album, owner } }` にし、応答の根は偽の Inode ではなく DTO にする。 (S16a で `ShareNode { Album, Inode }` の名で入れた。根から下へ歩く途中の位置も同じ型で表すため。)
8. **FUSE のベンチマーク (AR-23)** は起動時に自動で走らせない。管理者の操作にし、予約したディレクトリ (root の 0700。その ino を system_kv に持つ) に書く。裏の処理は名前の接頭辞ではなく、その ino で外す。

### ファイルを変える入口 (AR-10〜16・19・20)

1. **`fsops::FileOps` が、ファイルを変える唯一の入口になる。** Web・WebDAV・WOPI・共同編集の保存・アップロード・共有のアップロード・AI チャット・run_code・変換・高解像度化・yt-dlp・FUSE の名前の操作が、すべてこれを呼ぶ。
   - 操作: `plan_create`・`commit_create`・`replace_contents`・`mkdir`・`mkdir_p`・`copy`・`rename`・`delete`・`content_written`・`forget`・`read`。
   - どの操作も同じ順で進む: Policy で認可 → ストアの 1 トランザクションで木・inode_paths・inode_visibility を変える → Effects がイベント・書いた人・監査 1 行・AclUpdated を出す → 最後の名前が消えたら InodeLifecycle に渡す。
   - 身元は入口が `OpCtx { actor, source }` で渡す。`Actor::authority()` は認可に使う uid (共有なら作成者)、`Actor::author()` は書いた人 (共有の訪問者なら誰でもない)。管理者かどうかは認可のたびに引き直す。
   - イベントの種類は inode の種類から決める。アップロードで途中のフォルダを作ると FileCreated が出る件 (AR-13) は、これで構造として消える。
2. **監査は全部の入口で同じ形にする。** `audit_logs` は `source・action・actor_uid・actor_gid・authority_uid・ino・full_path・status・detail` にする。gid 1000 の直書きは消える。FUSE のハンドルごとの write の記録は `content_written` の 1 行にまとめる。
3. **番人。** fsops・storage の外で FsEvent のファイルの種類を組み立てること、ストアの書き込みの関数 (`import_file`・`create_directory`・`replace_file_contents`・`remove_inode_data`・`note_content_writer` など) を呼ぶことを、ソースを読むテストで禁じる。最後は TreeStore の書き込みの面を FileOps だけが持つ形にして、型で守る。
4. **新しい子の規則は `NewChild::derive` の 1 つ (AR-14)。**
   - 親が inherit_owner なら、所有者と gid は親のもの。そうでなければ所有者は actor、gid は親が SGID なら親の gid、そうでなければ actor の gid。
   - mode は要求があればそれ、無ければファイル 0o644・ディレクトリ 0o755。親が SGID のディレクトリには 0o2000 を足す。
   - ACL は親が inherit なら写し、そうでなければ空。FUSE の「ディレクトリは常に inherit」はやめる。
   - AI チャットの「頼んだ本人」は所有者ではなく、書いた人 (content_writer) で表す。
5. **上書きは中身の置き換え (AR-11)。** 既存がファイルなら `replace_contents` で ino・uuid・ACL・所有者を保つ。共有リンク・公開ページ・アルバム・写真の資産が切れない。既存がフォルダなら 409。上書きにはそのファイルへの Write を求める。
6. **可視性 (AR-16)。** 木を変えるストアの関数が、同じトランザクションの中で inode_visibility を直す。呼び手が直す約 34 か所は消える。修復の経路 `verify_visibility` と `rebuild_visibility` を置き、起動時に確かめ、ずれていれば警告して作り直す。
7. **開いているハンドル (AR-12)。** VFS の orphans・removing・削除のスレッドとハンドルの数え方を `InodeLifecycle` に移し、FileOps と VFS が共有する。Web から消しても、SMB で開いているファイルの blob は閉じるまで残る。要求の中で blob を消すこともなくなる。
8. **ACL の評価器は 1 つ (AR-15)。** `names(uid) = [uid] + ["*" if 利用者の範囲の uid]` と `readers(inode) = {所有者} ∪ {Read を持つ principal}` の 2 つから、Rust の判定・SQL の述語・Qdrant の payload とフィルタ・compute_visibility を全部作る。
   - 名前を外す規則は FUSE に揃える (親の Write と Execute、sticky)。所有者の Write は mode に従う。
   - 404 と 403 の使い分け (SR-54) は `Policy::deny_status` の 1 か所に置く。
   - 一致は表駆動のテスト 1 つで守る: 所有者・mode・ACL・inherit・種類・ghost の組を、所有者・名指し・`*`・範囲外・NOBODY・管理者の principal で回し、Rust・メモリ上の SQLite で実際に SELECT した述語・Qdrant のフィルタ・FUSE の答えが同じであること。
9. **受信は `staging::receive` の 1 つ (AR-19)。** 上限 (413)・ディスクの下限 (507)・共有の上限を持ち、途中で切れたら何も残らない。全部の入口が `plan_create → receive → commit_create` を通る。
10. **スキーマは 1 本 (AR-20)。** 0002〜0009 を畳み、移行の連鎖をやめて `stores/schema/metadata.sql` を 1 つのスキーマにする。開くときに、ファイルのスキーマがそれと違えば消すように言って止める (新しい列の無い DB が、後で「列が無い」で落ちるのを開く時点で止める)。設定の DB も `stores::db::Database` で開き、自分の `schema/config.sql` を持つ。
    - golden の写しは置かない (2026-10-17)。スキーマのファイルが 1 本になると、写しはその中身の重複になる。差分はスキーマのファイルの差分に出る。

### HTTP API と認証 (AR-5〜8・24〜35)

1. **エラーは型にする (AR-8)。** `api::AppError { code, status, message, retry_after }` を置き、応答は常に `{"error": code, "message": ...}`。ドメインのエラーは列挙型 (`FsError`・`PhotoStoreError`・`QdrantError` など) で、VFS は errno に、API は AppError に変える。文言の部分一致で分岐する所 (FUSE の EEXIST など) は全部消す。フロントの `errors.ts` は `message` と `error` だけを読み、コードから訳す。モバイルも `message` を読む。
2. **身元はリクエストの extensions に入れる (AR-25)。** ミドルウェアは `Principal` (User・Worker・AiNode・NoAuthOperator) を extensions に入れるだけで、ヘッダには書かない。`extract_uid`・`try_extract_uid`・`NOBODY_UID` は消し、ハンドラは抽出子 (`Actor`・`AdminUid`・`WorkerCaller`・`VisibleInode`・`ShareAccess`) で受ける。内部トークンで uid を選べなくする。Caddy の `X-User-ID` の剥がしは意味を失うので消す。
3. **層はルーターで表す (AR-26・27)。** public・user・admin・worker の 4 つのルーターに分け、層ごとの抽出子を付ける。バックエンドが `/api/fs` を直接受け、Caddy と Vite の書き換えは消す。ワーカー専用のルートは `/api/v1/worker` に置き、ブラウザからは届かない (Caddy が 404)。ハンドラの冒頭の `ensure_internal_request` は消える。
4. **共有は同じハンドラで答える (AR-24)。** `OwnerAccess` と `SharedAccess` (範囲の確認込み。コンストラクタは非公開) の 2 つの実装を持つ `FileAccess` で、同じルートの関数を `/api/fs` と共有のパスの両方に載せる。共有でも URL は `files/:uuid/<sub>` の形にし、`?uuid=` と subpath をやめる。403 だけを返すハンドラは消し、写真の書き込みは共有の表に載せない。監査には訪問者として残す。フロントはベースの URL を 1 か所で決め、`if (shareToken)` の分岐を消す。
5. **公開のリンク (AR-30)** は `LinkGate { scope: Share|Page }` の 1 つにし、HTML のエスケープとパーセントエンコードも 1 つずつにする。
6. **/share のページ (AR-28)** は、セットアップが env で渡す index.html を読む。CSP の正本はリポジトリのファイル 1 つにし、Vite・セットアップ・Caddy がそこから読む。
7. **配信 (AR-29)** は `serve_ranged` の 1 つにし、HEAD・ETag・If-None-Match・200/206/416 をそこで扱う。
8. **サービス層 (AR-5・33)。** ハンドラでない処理を `services/` に移し、`scripts/check-layering.sh` (CI) で依存の向きを検査する。`ApiState` は `AppContext` を中に持つ小さな構造体になり、ワーカーは ApiState を受け取らない。`api/mod.rs` はルーター・認証・ブランディングに、Collabora の中継は `api/collabora.rs` に分ける。
9. **起動と監督 (AR-6)。** main は「設定 → AppContext → Supervisor → FUSE」だけにする。ワーカーは `WorkerSpec { name, kind: Critical|Restartable, start }` の表で起動し、Restartable は指数バックオフで再起動する。起動時の掃除は 1 か所。常に空の `admin_uids` と固定の `db_type` は消す。
10. **static (AR-7)。** 書き換わる登録簿とキャッシュは AppContext のサービスに移す。管理者の判定は `AdminResolver` の 1 つで、API と VFS が共有する。認証の on/off は設定の保存が書く。書き換わる static の数を CI の基準線にする。
11. **HTTP クライアント (AR-34)** は `Clients { ai, support, backend, external }` を AppContext に置く。`common/http.rs` の外でクライアントを作ることと、トークンのヘッダ名を書くことを、テストで禁じる。
12. **言語 (AR-35)。** 言語の型を `common/language.rs` に置く。チャットの催促・画像の説明の指示・loop_guard の催促は、返答の言語に従う。サーバーが作る HTML の文言は小さな表 1 つ、API の文言はコードにしてフロントが訳す。
13. **rich metadata (AR-32)** はパイプラインだけが作る。GET は読むだけで、まだ無ければ `{state: "pending"}` を返す。フロントは取得の部品 1 つ・解釈 1 つ・型 1 つ。

### 設定 (AR-36〜41・105・109)

1. **設定は宣言の表 1 つから作る (AR-36)。** `common/settings.rs` の `settings!` マクロに、項目ごとに 1 行 (型・既定値・env の名前・フラグ boot/public/secret) を書く。マクロが、確定した値 `Settings`、全部 Option の層 `SettingsLayer`、公開の部分 `PublicSettings`、メタの表 `SETTINGS`、env からの読み込み・重ね合わせ・検査を作る。
   - Config・AppConfig・PatchConfig・SetupPayload・SetupDefaultsResponse と手書きの写し 6 本は消える。DB の読み書きもこの表から汎用に行う。
   - 値の検査は `validate()` 1 か所で、エラーは `{field, code}`。フロントの検査は消し、サーバーのコードを訳す。
   - TS の型は ts-rs で生成し、生成物との差をテストで見る。
   - 画面で変えられる設定を 1 つ足すのは、宣言 1 行・セットアップの表 1 行・フォームの行 1 つ・訳になる。
2. **読み方は 1 つ (AR-37)。** 全員が `DB > env > 既定値` で読む `SettingsStore` を通す。`unwrap_or(…)` で既定値を書く読み手は消す。設定の外での `config_store.load()` はテストで禁じる。写真のインデックスを積んでよいかは `photo_index_gate` の 1 つ。
3. **旧い LLM の設定 7 個を消す (AR-38)。** 既定のチャットモデルの行は、既定のエンドポイントの表が持つ。移行のコードも消す。
4. **env のヘルパは厳密に読むものだけ (AR-39)。** 別名を全部消し、`use … as` での別名をテストで禁じる。複数のモジュールが読む値は構造体にまとめる (`EmbeddingSettings`・`WhisperCppParams`)。設定の env は起動時に 1 回だけ読む。
5. **入れるスイッチと使うスイッチ (AR-40)。** AI サービスを使えるかは「エンドポイントの表に行があるか」の 1 つで決め、セットアップが INSTALL_* から既定の表を作る。code sandbox は「像を作る」と「使う」を分け、像の有無を GET /config で返し、画面は無ければ切り替えを無効にする。
6. **AI ノードの設定 (AR-105・109)。** 機能のスイッチの持ち主はバックエンドだけにし、off の機能は呼ばない。OCR のデバイスは要求ごとに送る。worker-config のエンドポイントと、それを取りに行く ai-worker の仕組み (dotenv・トークンの戻り・既定の設定の表) は消す。

### ジョブとワーカー (AR-42〜52)

1. **種別は列挙型 (AR-48)。** `TaskKind` と `Stage` を置き、キューの名前は `TaskKind::queue()` だけで決める。キャプションのキューは `tasks:caption` に改名する。payload は構造体にする。
2. **タスクキューのプロトコルは型 1 つ (AR-45)。** 操作ごとの要求と応答の型とパスを `workers/task_queue/protocol.rs` に置き、ルートもクライアントもそこから作る。`QueueClient` を同じプロセスのキューと HTTP の両方が実装する。claim は件数と待ち時間を持ち、claim してすぐ release する待ち方はやめる。インデックスワーカーは設定を `Settings` のまま受ける。
3. **タスクの結末はキューのストアが持つ (AR-47)。** 状態機械をストアに 1 つ置き、終わった遷移は必ずフックを呼ぶ (rag_index は状態を記録、rag_delete は消す)。HTTP の ack ハンドラの rag の分岐は消す。
4. **インデックスワーカーのその場の処理を消す (AR-44)。** 分類は `IndexPlan::for_file` の 1 つ。子タスクを作れなければ親を失敗にする。子の結果は `StageResult` の型にし、試行切れもどの段の失敗かを持つ。画像とメディアのモデルの呼び出しは子タスクだけが行う。
5. **足りない資源の調停は `ResourceArbiter` の 1 つ (AR-42)。** GPU のグループ (容量 1) と重いメディアの処理を資源とし、lease (クラス Interactive > UserJob > Batch、Exclusive か Shared) で貸す。チャットの優先 (SR-68 の上限と休み、`AI_CHAT_GPU_PRIORITY`、余韻) は Interactive の方針として 1 つ置く。realesrgan と変換の ffmpeg (NVENC) も借り手になる。別のプロセスは同じ lease のプロトコルを HTTP で使う。キューの `queue_slots` の priority と yield は消える。仕事の配り方の使い分けは docs に表で書く (耐久の仕事は task_queue、ファイルの副作用は FsEvent の受け手、利用者が待つものは user_jobs、足りない資源は arbiter)。
6. **ステージ主導のバッチは runner 1 つ (AR-43)。** RAG と写真が `StageProcessor` を実装する。チャット側は `InteractiveLease` 1 つ (チャットのターン・メディアツール)。
7. **FsEvent の受け手は骨組み 1 つ (AR-49)。** `FsSubscriber::spawn` が中継・溢れたときの回復の依頼を持ち、回復の走査は inode を 1 回なめて各受け手に聞く。
8. **記録 (AR-52)。** 利用者から見える派生物が欠けた失敗は `ops_log::failure` (journal と監査表の両方)、内部の診断は tracing。`log_event` と `log_structured_error` は消す。
9. **形式の表は拡張子 1 つに 1 行 (AR-46)。** `ExtInfo { ext, class, photo, convert_in, thumb, browser }` の表と `classify()` を置き、今の並んだ一覧はそこから導く。
10. **利用者が待つジョブは枠組み 1 つ (AR-50・51)。** `UserJobManager` と `JobKind` を置き、変換と高解像度化はそれを実装するだけにする。API は `/jobs` の 1 組、チャットも同じ開始の関数を呼び、フロントも service と provider を 1 つにする。`ai_index_require_idle` は消し、arbiter のクラスの順で代える。

### AI・LLM (AR-53〜59・61〜66・104・108)

1. **ai-worker は 1 プロセス 1 モデル群を作りで守る (AR-104・108)。** `create_app(family)` にし、face と画像の埋め込みのファイルを分ける。機能ごとに別のパスにし、`all` モードと `ensure_loaded` を消す。画像は multipart だけで受け、Rust の側の AI サービスのクライアントは `common/ai_service_client.rs` の 1 つにする。
2. **Ollama のネイティブ API は `common/ollama.rs` の 1 つ (AR-54)。** chat・show (キャッシュ 1 つ)・pull (進捗の表)・ps・unload を持つ。pull は API のプロセスだけが行い、インデックスワーカーは API に頼んで待つ。番人のテストで、Ollama のパスの文字列がこのファイルの外に無いことを確かめる。
3. **プロバイダは `LlmClient` の列挙型 1 つ (AR-58)。** 系統で分ける match はこのファイルだけに置く。temperature と context_length は全部の系統の行が持つ。「外の接続先か」の判定は `row_reach` の 1 つ。
4. **画像を受けるかは `image_capability()` の 1 つ (AR-59)。** 調べた結果 → 行の `images` 欄 → `caption: true` → それ以外は受けない。モデルの名前の一覧は消す。
5. **埋め込みの設定は `EmbeddingSettings` の 1 つ (AR-55)。** DB の `ai_embedding_model` は消す (モデルは llama-server の起動で決まるデプロイの設定で、替えるには索引の作り直しが要る)。
6. **チャットのツールは宣言の表 (AR-56)。** ツールごとに `ToolSpec` (名前・分類・スイッチ・スキーマ・振り分け・承認の後の実行・表示の引数・ソースの扱い) を 1 つ書き、読み取りの一覧・破壊的の一覧・表示の表・loop_guard をそこから導く。テストで、提供するツールと表が一致し、全部に分類があり、表示の引数がスキーマにあることを確かめる。`ToolKind` は消し、`ToolResult` は共通の欄と種類ごとの payload に分ける。
7. **エージェントの 1 歩は `run_agent_step` の 1 つ (AR-61)。** 親とサブエージェントの違いは設定の欄で表す。名前の確認・読み取りのカード・失敗の記録・loop_guard が両方に効く。
8. **ターンの文脈は 1 回だけ作る (AR-65)。** `TurnContext` に行・クライアント・スイッチを持たせる。
9. **組み込みの SearXNG は組み込みの web_search として扱う (AR-66)。** MCP の名前と別名を消し、スイッチは `AI_WEB_SEARCH_ENABLED`。
10. **画像は添付の欄だけで送る (AR-64)。** `image` 欄は消す。
11. **モジュールの置き場所 (AR-62・63)。** RAG と写真の検索は `search/` に移し、写真の API とチャットはどちらも `search/` だけに依存する。ベンチマークは `benchmarks/` に移し、本番と同じクライアントと経路で測る。
12. **Qdrant のクライアントは 1 つ (AR-57)。**
13. **AI サービスの一覧は `deploy/ai-services.json` の 1 ファイル (AR-53)。** セットアップ・Rust・ai-worker・フロントがここから読む。死活の調べ (別の方針) が入ってから行う。

### 写真 (AR-67〜79)

1. **「有効な顔」は生成列とビュー (AR-70)。** `effective_cluster_id` と `counted` を生成列にし、索引とビュー `photo_effective_faces` を置く。Rust は `ManualStatus` の列挙型、API は `counted` を返し、フロントの判定は消す。式の写しはテストで禁じる。
2. **写真とファイルは 1:1 (AR-79)。** `blob_id` (今後は ino) を UNIQUE にし、API は Option を返す。クラスタの文字列の鍵と `face=` の解析は消す。
3. **絞り込みは `MediaFilter` の 1 つ (AR-68)。** 単数と複数の欄は複数に、人物は `person_groups` の 1 表現にする。SQL は `append_media_filter` の 1 本で、写真とメディアの検索は列名だけを差し替える。
4. **場所の名前 (AR-69)。** media_metadata の列は「ファイルが言う値」だけにし、逆ジオコーディングの値はキャッシュの表だけに置く。優先は「ファイルの人が読める名前 > 逆ジオ」の 1 つで、ビューで決める。`/places` は SQL で集め、メモリのキャッシュは消す。
5. **FTS の作り直しは dirty 表 1 つ (AR-74・72)。** 材料の表にトリガーを付けて `photo_search_dirty` に ino を入れ、ワーカーが落ち着いた時点で 1 回だけ作り直す。AssetChanged の理由は列挙型にし、行き先は理由が宣言する (`route()`)。古いキャプションは指紋の合う行だけを読む。
6. **起動時と取りこぼしの突き合わせは 1 つ (AR-71)。** `photo_reconcile` の `freshness`・`plan` の純関数にし、起動時は回収の依頼を出すだけ。削除のイベントは経路によらず同じ。写真のスイッチを変えたら回収を依頼する。
7. **顔のクラスタ (AR-77)。** 数は導出のビューにし、保存する集計値は消す。主クラスタは `photo_person_clusters.is_primary` の 1 表現。照合はクラスタごとの代表の顔 (最大 8) との最大の類似度で行い、手で移した・分けた・確かめた顔を代表に足す。照合の事前計算の前提は変更の通し番号に一般化する。`photo_face_corrections` は消す。
8. **文字から人物を引く処理は 1 つ (AR-78)。**
9. **しきい値と類似度 (AR-76)** は、モデルごとの値の表 `embedding_profile` と、cosine の 1 実装にする。
10. **動画のフレームの抽出は 1 つ (AR-75)。** RAG と写真の順序は `frame_source` (場面か間隔か) で明示し、間隔で作ったキャプションは、場面ができたら作り直す。
11. **写真の検索の入口は 1 本 (AR-67)。** 本人と共有で違うのは範囲と応答の形だけ。人名は両方ともチップだけで、自動で AND しない。
12. **類似のグループ (AR-73)** はスイッチで止まる。off の間はタブを出さない (グループは残す)。比べるのは同じモデルのベクトルだけ。

### フロントエンド (AR-80・82・83・85〜89・92〜95・116)

1. **ビューアの登録表を唯一の宣言にする (AR-80・86・87・85)。**
   - 行は `defineViewer` で型付きにし、props の型はコンポーネントから推論する。
   - 拡張子は長い接尾辞から引く (`a.nii.gz` → `nii.gz`、`gz`)。ファイル名で決まるものは別の表。
   - 中身で決める行は `sniff { bytes, test }` を宣言し、オーバーレイが先頭を 1 回だけ読んで候補を順に試す。外れたら共通のテキストか 16 進に落とす。振り分けの部品 (GbDispatch・EdaSchematic) は消す。gzip は包みにして、中の名前で同じ表を引く。
   - 本文の読み方は行が宣言する (`text: own|sniff|body`)。`needsPreviewText`・`'video-native'` の除外・名指しの特例は消える。
   - TextEditor の中のプレビューも表の行 (`presentation: 'beside-editor'`) にし、遅延読み込みにする。
2. **形式の知識は表から作る (AR-82)。** アイコンは順序付きの規則の表で、全部の種別に規則があることをテストで確かめる。変換のメニューはバックエンドの `media/capabilities` を 1 回だけ読む。
3. **API のパスは型付きの表 (AR-83)。** `lib/api/routes.ts` にメソッドとテンプレートを置き、Rust の `.route("…")` とリテラルで一致することを契約のテストで確かめる。lib/api の外でパスを組み立てることを ESLint で禁じる。応答の型は ts-rs で生成する。
4. **先頭の読み取りは `rangeBuffer` の 1 つ (AR-88)。** Range のヘッダを書く所を ESLint で限る。
5. **画面の土台 (AR-89)。** DOM のパンとズームは `useStagePanZoom` の 1 つ、three.js のビューアは `useThreeHost` (レンダラ・カメラ・操作・リサイズ・後片付け・コンテキストロスからの復帰) の 1 つ、2D のキャンバスは入力の層と変換の層に分けた `useCanvasViewport`。
6. **キーボード (AR-92)。** `useModalLayer` が開いている間だけ排他の modal スコープを登録し、親がモーダルを列挙する仕組みは消す。player のスコープを本物にし、`reference` の行と手での照合は消す。定義の無い photos・chat のスコープは消す。`src/shortcuts/` の外で keydown の listener を付けることを ESLint で禁じる。
7. **URL と履歴は自前の小さなルーター (AR-93)。** ルートの表 1 つ (タブの定義もここ)、popstate の listener 1 つ、リンクの組み立ては画面の持ち主が出す。router の外で history を書くことを ESLint で禁じる。ライブラリを入れないのは、履歴の大半がオーバーレイの entry で、ライブラリを入れても entry の層を別に書く必要があるから。
8. **言語・シェルの設定・利用者・表示領域 (AR-94)。** 言語は「自分の選択 > インスタンスの既定 > ブラウザ」の 1 つの関数で決め、共有のページも同じ。設定のフォームは自分の言語を変えない。シェルの設定は App で 1 回読む。表示領域の寸法は App の store 1 つ。
9. **動画のプレイヤー (AR-95)** は `source: progressive | attach` を受け、MPEG-TS と HLS は取り付けの関数にする。標準の controls で出る経路は無くなる。

### セットアップと運用 (AR-9・96〜109・111〜113・118)

1. **async-setup.sh を本物のファイルに分ける (AR-96)。** `setup/lib/`・`setup/host/`・`setup/container/`・`setup/templates/` に分け、コンテナにはファイルとして送る。写しのジョブ基盤は 1 つになる。shellcheck を CI に入れる。
2. **設定だけを当てる入口 (AR-97)。** `render` (lxc を使わずに env・Caddyfile・ユニットなどを書き出す)・`apply-config` (変わったファイルだけ送り、変わったユニットだけ再起動)・`deploy`・`install` に分ける。ペイロードは追跡されたファイルだけで、native-stack と web-assets は木の外に置いて差分の束だけを動かす。
3. **テストはセットアップの出力を見る (AR-106)。** 2 つの言語で共有する定数は `setup/constants.json` を正本にし、Rust は本番のコードから読む。生成物の性質は `render` の出力に対して確かめる。シェルの関数は lib を source して確かめる。
4. **dev はプロファイル (AR-98)。** dev と本番の差を変数だけにし、venv・pnpm・ビルドの手順とユニットの一覧を 1 つにする。
5. **開発者の環境の既定値を消す (AR-99)。** PUBLIC_BIND_ADDRESS を必須にし、2 つの URL はそこから導く。
6. **GPU の判定は `gpu_probe` の 1 つ (AR-100)。** 結果を `/etc/rag-system/gpu.json` に書き、インストーラ・native の候補・ai-worker が読む。入れない ONNX の provider (ROCm・OpenVINO など) と、その文書を消す。
7. **対応の表は 1 か所 (AR-101)。** venv の Python は uv で入れて distro から切り離す。
8. **ロックは uv の 1 つ (AR-102)。** pyproject.toml と uv.lock にし、インストーラ用の一覧は uv export で出す。requirements.lock と pip-compile は消す。
9. **配布は 1 本 (AR-103)。** `scripts/assets-dist.py` と束ごとの manifest。native は (部品, backend, 機械) ごとの束にし、要る束だけを取る。
10. **AI ノードは Rust のビルドを要らなくする (AR-105)。** Cargo の workspace に分け、whisper サービスはバイナリとして配る。設定はバックエンドから押す。
11. **設定のファイルは TOML だけ (AR-113)。**
12. **CI (AR-107)。** ai-worker のテスト、shellcheck、Python の依存の監査、コードからの文書の参照の検査を足す。ロックの整合と vite build は、それぞれ AR-102・AR-103 の後。
13. **コードからの文書の参照 (AR-9)。** 消えた文書と番号を指すコメントを直し、`scripts/check-code-doc-refs.py` を CI で回す。
14. **モバイル (AR-111)。** android と ios を丸ごと追跡し、setup.sh の生成と sed を消す。設定のキーと既定値は 1 か所。
15. **補助のサービスのポートと名前 (AR-112)** は 1 つの表から compose・Caddy・URL を導く。

## しないこと

- 旧いデータ・旧い設定・旧い API のための移行や互換の処理 (前提のとおり)。
- 2 つ目の object バックエンド。置き場所の規則は、要るとわかってから足す。
- 監査に無い機能の追加。写真とチャットのショートカットは、具体的な行が決まるまで足さない (空のスコープは消す)。
- 別の方針が持つ項目 (AR-60 と、frontend-structure-followups の段) の中身を、この方針で書き直すこと。
- AR-110 の変更。

## 確かめ方

- バックエンド: dev のコンテナで `cargo test --lib` と `cargo clippy --all-targets -- -D warnings` を、専用の target (`/var/lib/rag-system/dev/backend-target-ar`) で回す。
- フロント: `tsc` (ホストの `node_modules/.bin/tsc -p tsconfig.app.json --noEmit`)、eslint (エラー 0、新しい eslint-disable 0)、`pnpm test` (コンテナ)。
- 設定とセットアップ: `scripts/check-settings-registry.sh`、`scripts/check-proxy-routes.sh`、`bash -n async-setup.sh`、`./async-setup.sh settings --toml` の差。
- dev の実機: release を作ってサービスを再起動する。スキーマに触る段は DB を作り直してから確かめる。書き込みを伴う操作も dev で行ってよい (dev は壊してよい)。
- 番人: 段ごとに「その入口の外で同じことをすると落ちる」テストを入れる。番人が無い段は、なぜ要らないかを段の記録に書く。
- 直した AR は調査の本文から消し、要約はコミットメッセージに残す (調査の規約)。まとまりごとに `prs/` に記録を書く。

## 進捗

順番は表の順。✅ は 1 件直して確かめたあとに付ける。

### 段 Z: 実害を先に止める

| 段 | 内容 | AR | 状態 |
| --- | --- | --- | --- |
| Z1 | メディアのメタデータのワーカーが音声・写真の表に無い動画の文字起こしとキャプションを消さない。中身由来の行の寿命は blob と指紋だけで決め、`describes()` も同じ規則にする | 46 |✅ |
| Z2 | ベンチマークがプールの一覧を書き換えない (順位は数値だけ)。チャットの添付・受け取り・バックアップはオンラインのプールにだけ書く | 18 |✅ |
| Z3 | Web の上書きアップロードは中身の置き換えにする (ino・uuid・共有・公開ページを保つ。フォルダへの上書きは 409、Write を求める) | 11 |✅ |
| Z4 | 子タスクを作れなければ親を失敗にし、試行切れの動画のキャプションをその場で走らせない | 44 |✅ |
| Z5 | キュー自身が終わらせた rag_index (claim での park・lease 切れ・解析できない payload) にも failed の印を付ける。結末のフックをキューに置き、HTTP の ack の rag の分岐を移す | 47 |✅ |
| Z6 | `AI_PHOTO_INDEX_QUEUE` を消し、キューの名前を 1 つの関数で決める | 48 |✅ |
| Z7 | チャットのメディアツールの GPU 優先権を `ChatGpuPriorityGuard` に載せる (SR-68 の上限・`AI_CHAT_GPU_PRIORITY=off` が効く) | 43 |✅ |
| Z8 | `ai_processing_enabled` の既定を 1 つにし、FsEvent からの写真のインデックスも同じ判定を通す | 37 |✅ |
| Z9 | `GPU_LAYERS=0` などの埋め込みの数値を 1 つの構造体で読む。既定 off のスイッチ (yt-dlp の private URL、チャットの記録) を opt-in で読む | 39 |✅ |
| Z10 | 画像は添付の欄だけで送る (1 枚目を 2 回説明させない) | 64 |✅ |
| Z11 | ai-worker の状態の取得で、自分のモデル群しか読み込まない | 104 |✅ |
| Z12 | 埋め込みのモデルの決め方を `EmbeddingSettings` の 1 つにする (インデックス・検索・ベンチマーク) | 55 | ✅ |
| Z12b | `/ai/status` の埋め込みのモデルも `EmbeddingSettings` から出し、DB の `ai_embedding_model` と env `AI_EMBEDDING_MODEL` を消す (ai-liveness-polling の後) | 55 |✅ |
| Z13 | チャットの催促・画像の説明の指示・loop_guard の催促を返答の言語に従わせる | 35 |✅ |
| Z14 | 親のループでも提供したツールの名前を確かめ、外した media_search・photo_people の残りを消す | 61 |✅ |
| Z15 | 共有のギャラリーの地図 (公開の `photos/places`)。共有の訪問者の削除・改名・フォルダの作成を、訪問者として監査に残す (gid の固定 1000 も直す) | 24 |✅ |
| Z16 | 設定画面のルートの ACL の再読込のパスを直し、誤ったパスを作る関数を消す。ルートの契約のテスト (v0) を入れる | 83 |✅ |
| Z17 | `.mxl` に UtaFormatix の変換のメニューを出す (入力の表を 1 つにする) | 82 |✅ |
| Z18 | 共有の写真の検索で人名を自動で AND しない。フロントの人物と場所の画面は検索の入口を使う | 67 |✅ |
| Z19 | 類似のグループをスイッチで止める (ワーカー・一覧・タブ)。同じモデルのベクトルだけを比べる | 73 |✅ |
| Z20 | 古いキャプションを消したら FTS を作り直し、FTS は指紋の合う行だけを読む | 74 |✅ |
| Z21 | 取りこぼしの回収も起動時と同じ「最新か」の判定を使い、写真のスイッチを変えたら回収を依頼する | 71 |✅ |
| Z22 | 物理ストレージの迂回 (`FS_PHYSICAL_STORAGE_ACL_BYPASS`・数字だけの uuid の判定) を全部消す | 22 |✅ |
| Z23 | Office の「保存して閉じる」で文書を空にする筋を dev で確かめて直す (frontend-structure-followups の G1)。csv と mhtml の二度読み (AR-80) も同じときに直す | 81・80 |✅ |

### 段 U: 使われないコードを消す

| 段 | 内容 | AR | 状態 |
| --- | --- | --- | --- |
| U1 | 呼び手の無いバックエンドのルート (内部 18 本・公開 14 本と、403 だけのハンドラ) を消す。フロントの対応する関数も | 114 |✅ |
| U2 | common・workers・API の呼び手の無い pub 項目と、テストからしか呼ばれない pub (`#[cfg(test)]` にするか消す) | 117 |✅ |
| U3 | `MetadataStore` の何もしない・呼ばれないメソッド (save_metadata・list_inodes・as_metadata・set_next_inode・可視性の作り直しの鎖)、`VirtualFS.metadata_path`・`Storage::path`・`Inode.flags` | 117 |✅ |
| U4 | チャットの `top_k`・`query_profile`・`tool_plan`、ai-worker の `/api/ai/device-status` | 117 |✅ |
| U5 | 写真の書くだけの列 (`photo_index_task_id`・`has_faces`)、`photo_face_corrections`、`PhotoAssetUpsert` を保存する欄だけにする | 117 |✅ |
| U6 | `MediaGate` トレイトを関数 1 つにする。mknod でデバイスを作らせず `Inode.rdev` を消す | 117 |✅ |
| U7 | 残骸 (コメントアウト・`concat!` の旧キー・冗長な `allow`・`dead_code` のフィールド・古い「for now」) | 119 |✅ |
| U8 | フロントの使われないファイルと export (`__which_viewer.ts`・`UfData*`・`utaformatix-core/texts/`・stub・paths/client の関数など) | 116 |✅ |
| U9 | セットアップの使われない設定・関数・ファイル (`INSTALL_NVIDIA_CUDA_TOOLKIT`・死んだ CUDA のビルド・searxng の例・git-history-prune.sh)。git-update.sh はパスを必須にする | 118 |✅ |
| U10 | 誰も読まない設定 (`AI_EMBEDDING_PROVIDER`・`AI_EMBEDDING_DEVICE`・`RAG_NATIVE_BUILD_ROOT`・`RAG_NATIVE_WORK_ROOT`) と、それを見逃す設定の表の検査を直す | 41 |✅ |

### 段 F: 土台

| 段 | 内容 | AR | 状態 |
| --- | --- | --- | --- |
| F1 | `AppError` と ドメインのエラーの列挙型。文言の部分一致の分岐を消す。フロントの `errors.ts` とモバイル (チャットのツールと写真の子タスクの文言は L7・J2 へ) | 8 |✅ |
| F2 | スキーマを 1 本に畳み、開くときにスキーマの違うファイルを止める。設定の DB も `Database` で開く | 20 |✅ |
| F3 | `TaskKind`・`Stage`・payload の構造体。`tasks:caption` (子の結果の型は J2) | 48 |✅ |
| F4 | env のヘルパを厳密なものだけにし、別名を消す。config.rs の除外をやめる。whisper.cpp の設定を 1 つに (Qdrant は L11、データの場所などは C) | 39 |✅ |
| F5 | 旧い LLM の設定 7 個と移行のコードを消す (設定と移行は U10)。表と並ぶ `*_SERVICE_URL`・ブラウザの旧い保存の掃除・AI の鍵の全権の鍵への戻りも消す | 38 |✅ |
| F6 | コードからの文書の参照を直し、検査のスクリプトを CI に入れる | 9 |✅ |

### 段 S: ストレージとファイルを変える入口

| 段 | 内容 | AR | 状態 |
| --- | --- | --- | --- |
| S1 | `fsops` の骨組み (OpCtx・Actor・FsError) と `NewChild::derive`。番人の雛形 | 14 |✅ |
| S2 | 可視性を木の変更と同じトランザクションで直し、検査と作り直しの経路を置く | 16 |✅ |
| S3 | mkdir を `FileOps::mkdir`・`mkdir_p` の 1 つに (アップロードの途中のフォルダが FileCreated を出さない) | 13 |✅ |
| S4 | `staging::receive` と `plan_create`・`commit_create`・`replace_contents`。受信のループを 1 つに | 19・11 |✅ |
| S5 | ファイルを作る全部の入口 (run_code・変換・高解像度化・yt-dlp・AI・WebDAV・WOPI・共同編集) を FileOps に。監査の形を揃える | 10 |✅ |
| S6 | copy・rename・delete を FileOps に移し、写しを消す | 13 |✅ |
| S7a | スキーマ: inodes に `uuid` (NOT NULL UNIQUE) を持たせ、`blobs` 表と inline の列を消す。メディアの派生物は `inodes(uuid)` への外部キー。FUSE の作成でも uuid と空の blob を作る。フロントの `storage_mode` の分岐を消す | 21・22・23 |✅ |
| S7b | 全体のデータから inodes への外部キー (写真の資産・RAG の状態・写真の索引の規則)。写真の foreign 系と `photo_assets.owner_uid`・`photo_assets.blob_id` を消す。消えた写真の通知は墓標 (`photo_assets_removed`) から。DB をデータディレクトリに固定 | 1・2 |✅ |
| S7c | `Inode.file_uuid` を `String` に (列の NOT NULL と型を揃える。API の `file_uuid` も null にならない) | 21 |✅ |
| S8 | TreeStore・SystemStore・Mounts・ContentSource (Native)。Routing・トレイト・StorageBackend を消し、具体型にする | 1・2・3・4 |✅ |
| S9a | `inodes.content_version` (中身を書くたびに +1)。メディアの派生物・RAG の状態・写真の現在の判定の指紋を `(size, mtime)` から版に。FUSE の書き込みも、大きさを書き戻すときに上げる | 17 |✅ |
| S9b | 読み出しを `FileOps::read` の 1 本に (`get_read_path`・`local_read` を呼ぶ約 40 か所)。番人のテストで、storage・fsops の外からプールのパスを引くことを断る | 3 |✅ |
| S9c | EXIF の回転を「写しに exiftool → `replace_contents` (版を確かめて置き換え、mtime は保つ)」に。独自のロック・mtime の付け直し・キャプションと RAG の状態を手で捨てる処理を消す。番人の NOT_YET から回転を外す | 17・10 |✅ |
| S9d | ミラーの書き込みの経路を数え直し、`rebuild_worker` の古い説明を直す。プールの派生物の新しさは blob のファイルの mtime (内部の値で、書くたびに動く) で見ると決めて書く | 17 |✅ |
| S10 | `InodeLifecycle` (開いているハンドルの下では消さない、を全入口に) | 12 |✅ |
| S11 | ACL の評価器を 1 つにし、SQL・Qdrant・compute_visibility を派生にする。一致の表駆動テスト | 15 |✅ |
| S12a | FUSE の名前の操作 (mknod・create・mkdir・symlink・link・unlink・rmdir・rename) を FileOps に (`fsops::names`)。新しい子は `NewChild::derive`、監査は FileOps の行 (全体のパスと ino、マウントの監査の段階に従う)、ホストのフォルダの名前の EROFS を外す | 10・14 |✅ |
| S12b | FUSE の書き込みの後始末 (書いた人・大きさ・版、書いたハンドルを閉じたときの FileModified と監査) を FileOps に (`fsops::attributes` の `wrote`・`content_size`・`finished_writing`) | 10 |✅ |
| S12c | FUSE の属性 (chmod・chown・utimens・truncate) と拡張属性・ACL を FileOps に (`set_attributes`・`change_access`・`set_xattrs`)。Web の ACL の変更と WebDAV の PROPPATCH も同じ口で監査を残す。番人の NOT_YET を消し、属性の書き込みと AclUpdated も番人に入れる | 10 |✅ |
| S13a | スキーマ (`mounts`・`inodes.mount_id`・`external_entries`) と `storage::mounts` (設定の fs をマウントにし、木の中に根のフォルダを作る・設定から消えたら attached=0)。根 `/` は常にネイティブ | 1 |✅ |
| S13b | `ContentSource` (Native・LocalDir)。LocalDir は消す前の安全のための開き方 (`open_beneath`・`open_regular_beneath`・書き込みの断り) と、記述子を持つ `LocalRead` を戻す。移す試験も | 1・3 |✅ |
| S13c | FileOps と FUSE の中身の操作をマウントで振り分ける (読み・作成・置き換え・rewrite・mkdir・削除・名前の変更・コピー)。マウントをまたぐ rename は EXDEV、マウントの根の改名と削除は EBUSY | 1・3 |✅ |
| S13d | `Reconciler`: 一覧・lookup・getattr で、フォルダの mtime が記録と違えば差を取る (新しい項目に inode と uuid、消えた項目は `FileOps::forget`、鍵と大きさと mtime が合えば移動)。中身が変わったら版を上げて FileModified。裏の見回り | 1・3 |✅ |
| S13e | 設定画面と docs/backends.md (制限の表)。dev でホストのフォルダをマウントして確かめる | 1 |✅ |
| S13f | 管理者が外したマウントを消す操作 (行と下の inode)、設定の保存で再起動せずにつなぎ直す。起動時の名前の無い inode の掃除が、外したマウントの根と、待っている項目を消さないようにする (待っている項目は起動時に待ち直す) | 1 |✅ |
| S14a | `storage::drive`: Drive の API の客 (型付きのエラー `DriveError`、ランタイムの上でも止めない `off_runtime`)。写しは id と版の名で持ち、版ごとに 1 回だけ取る。キャッシュは大きさの上限 (`google_cache_max_gb`) とディスクの下限を守り、古く読んだものから消す。偽の Drive (`storage::test_drive`) で試す | 1・3 |✅ |
| S14b | `Sources` に Drive の出どころ (`MountSource::Drive`・`Place::Drive`)。読み・作成・置き換え・mkdir・名前の変更と移動・削除 (Drive のゴミ箱へ)。FUSE からは読むだけ (作成・書き込み・truncate は EROFS) | 1・3 |✅ |
| S14c | 照合を出どころに依らない形に (`list_source`・`stat_source`・`still_named`、id が書き込みで変わらない出どころでは鍵の違う同名は別の項目)。Drive の変更フィードを `mounts.sync_cursor` から追い、名指されたフォルダを照合する。裏の見回りは Drive を 6 時間ごと、ホストのフォルダを 10 分ごと | 1・3 |✅ |
| S14d | 起動時に設定の fs と gdrive をつなぐ (`FileOps::attach_configured`)。設定画面にキャッシュの上限、docs/backends.md の Drive の節と制限の表。dev で確かめる | 1 |✅ |
| S15 | `PoolSet`・`PoolArea`・`Benchmarks` | 18 |✅ |
| S16a | アルバムの共有の `ShareRoot` (`ShareNode` の名で入れた。共有の記録も `ShareTarget`) | 31 |✅ |
| S16b | FUSE のベンチマークの予約ディレクトリ (起動時に自動で走らせず管理者の操作に。裏の処理は ino で外す) | 23 |✅ |
| S16c | docs/backends.md の制限の表 | 1 |✅ |

S7〜S9 は、次の順に進める (2026-10-17)。外部マウントを新しい形で戻すのは S13・S14 で、その間の版は fs・gdrive の設定を起動時に断る (消す前の 2 つのバックエンドの挙動は [external-mounts-old-backends-2026-10-17.md](../../research/done/external-mounts-old-backends-2026-10-17.md) に控えた。S13・S14 の材料にする)。

1. **S8 の前半** ✅ (2026-10-17): Routing・fs・gdrive・`StorageBackend` を外し、木を 1 つの `TreeStore` (今の SQLite のストア) に、中身をネイティブの `Native` 1 つにする。`MetadataStore` トレイトを消し、呼び手は具体型を持つ。後半 (SystemStore への分け方・`ContentSource`) は S13 と一緒に。
2. **S7a** ✅ (2026-10-17): inodes の `uuid` を木の外での名前にし、`blobs` 表と inline の列を消す。マウントの列 (mounts・mount_id・external_entries) は使い道ができる S13 で、`content_version` は読み書きの口を作る S9 で入れる。
   **S7b** ✅ (2026-10-17): 全体のデータから inodes への外部キー、写真の foreign 系と `photo_assets.owner_uid` を消す。DB はデータディレクトリに置く。
   **S7c** ✅ (2026-10-17): `Inode.file_uuid` の型を列に揃える。
3. **S9** ✅ (2026-10-17): 読み出しを `FileOps::read` に。EXIF の回転を `rewrite` (置き換え) にし、指紋を `content_version` にする。`open_write` (FUSE のハンドル) は S12 で。
4. **S13・S14** を S10〜S12 より先に行い、外部マウントを戻す間を短くする。S13a〜S13e ✅ (2026-10-17、prs `architecture-review-mounts-2026-10-17.md`)。S14a〜S14d ✅ (2026-10-17、prs `architecture-review-drive-2026-10-17.md`)。S13f ✅ (2026-10-17、prs `architecture-review-mount-removal-2026-10-17.md`)。
5. **S10** ✅ (2026-10-17、prs `architecture-review-lifecycle-2026-10-17.md`)。**S11** ✅ (2026-10-17、prs `architecture-review-acl-2026-10-17.md`)。**S12a** ✅ (2026-10-17、prs `architecture-review-fuse-names-2026-10-17.md`)。**S12b・S12c** ✅ (2026-10-17、prs `architecture-review-fuse-writes-2026-10-17.md`)。**S8 の後半** ✅ (2026-10-17、prs `architecture-review-system-store-2026-10-17.md`)。**S15** ✅ (2026-10-17、prs `architecture-review-pools-2026-10-17.md`)。**S16a** ✅ (2026-10-17、prs `architecture-review-shares-2026-10-17.md`)。**S16b** ✅ (2026-10-17、prs `architecture-review-benchmark-2026-10-17.md`)。**S16c** ✅ (2026-10-17、prs `architecture-review-limits-2026-10-17.md`)。段 S はこれで全部済んだ。

### 段 H: HTTP API と認証

| 段 | 内容 | AR | 状態 |
| --- | --- | --- | --- |
| H1 | `Principal` を extensions に。抽出子に移し、`extract_uid` を消す | 25 |✅ |
| H2 | 層ごとのルーター。`/api/fs` を直接受け、ワーカー専用は `/api/v1/worker` | 26・27 |✅ |
| H3 | `LinkGate`、HTML のエスケープとパーセントエンコードを 1 つに | 30 |✅ |
| H4 | /share のページの index.html と CSP の正本 | 28 |✅ |
| H5 | `serve_ranged` | 29 |✅ |
| H6a | 1 つのファイルの道を所有者と共有で同じハンドラに (`FileAccess`・`file_routes`)。フロントのビューアの URL の根を `api.file` の 1 か所に | 24 |✅ |
| H6b | 共有の写真の道・一覧・ダウンロードも同じハンドラで (写真の範囲を `PhotoAccess` に)。フロントの写真の apiBase と共有の判定、ビューアの `shareSubPath` の受け渡しを消す | 24 |✅ |
| H7a | 層の検査 (試験 `layering`: 下の層が上の層を参照すると落ちる。まだ直していない逆向きは表に書き、段ごとに減らす)。下の層を上に依存させない: media_jobs の門を common へ、タスクの型を stores へ、DB のパスを common へ、xattr の名前の規則を common へ、`photo_embedding` は ApiState を受けない、`media_metadata` の FileOps を使う関数を上へ | 5 |✅ |
| H7b | `services::context::AppContext` (ストア・FileOps・プール・HTTP クライアント・イベント・管理者の判定) を作り、`ApiState` はそれを持って Deref する。サムネイルの生成 (common)・写真の派生物・ACL の部品・アプリの設定の解決・写真の検索の再作成の依頼を api から下へ。ワーカーは api を参照しない。常に空の `admin_uids` を消す | 5・6 |✅ |
| H7c | `search/`: 写真の検索 (search_unified の本体) と RAG の検索 (チャットの rag_search のうちツールでない部分) を移す。写真の可視性の規則は `services::photo_visibility` へ。ai_chat は api の写真を参照しない | 5 |✅ |
| H7d | ai_chat の HTTP のハンドラを `api/ai_chat.rs` へ、セッションの束縛 (`SessionBinding`・終わりの知らせ) を `services/` へ。ai_chat は `AuthUid`・`AppError`・`ApiState`・api の関数を参照しない (AppContext と、チャットが使うジョブの部品を受ける) | 5 |✅ |
| H7e | api のファイルの責務を分ける: `api/mod.rs` はルーターだけにし、認証のミドルウェアと WebDAV のログインを `api/auth.rs` の側へ、ブランディングを `branding.rs` へ、Collabora の中継を `api/collabora.rs` へ。`api/files.rs` のアーカイブの解析・ROM の判定・ZIP のストリームを `services/` へ。Google の OAuth のルーターを bootstrap から api へ | 33 |✅ |
| H8 | `Supervisor`・起動時の掃除・`db_type` の削除。AppContext を main で作る (H7b で作った形を、API の中ではなく起動の組み立てで) | 6 |✅ |
| H9 | 管理者の判定を `AdminResolver` の 1 つに (OIDC の付与・NSS のグループ・認証の切り替え `AuthSwitch`)。認証の on/off は起動と設定の保存だけが書く。書き換わる static の数を試験の基準線にする | 7 |✅ |
| H9b | API の登録簿とキャッシュ・services のロックと知らせ・ワーカーどうしの合図の static を持ち主の状態 (`ApiState`・`AppContext`・ストア・ワーカーの実行) へ移す。試験を数の基準線から名簿 (処理に 1 つのもの・まだのもの) にする | 7 |✅ |
| H9c | チャットの登録簿とキャッシュ (実行中のターン・中継・読み取りの記録・アップロード・モデルの取り込み・続きの実行・GPU の優先・MCP など) と、RAG のインデックスのワーカーの AI サービスの答えのキャッシュを持ち主の状態へ移し、試験の名簿の `NOT_YET` を空にする | 7 |✅ |
| H10 | `Clients` と、クライアントとトークンの番人 | 34 |✅ |
| H11 | 言語の型を common に。サーバーの HTML の文言の表、API の文言をコードに | 35 |✅ |
| H12 | rich metadata をパイプラインだけで作る。フロントの取得・解釈・型を 1 つに | 32 |✅ |

**H1** ✅ (2026-10-17、prs `architecture-review-identity-2026-10-17.md`)。AR-25 のうちルーターの層の分け方は H2 に残した。**H2** ✅ (2026-10-17、prs `architecture-review-routers-2026-10-17.md`)。AR-27 のうち、中継の表が Caddy と Vite の 2 つあることは残る (調査の本文に残した)。**H3** ✅ (2026-10-17、prs `architecture-review-links-2026-10-17.md`)。**H4** ✅ (2026-10-17、prs `architecture-review-share-page-2026-10-17.md`)。dev の /share が Vite に行くことは残る。**H5** ✅ (2026-10-17、prs `architecture-review-serve-2026-10-17.md`)。**H6a** ✅ (2026-10-17、prs `architecture-review-file-access-2026-10-17.md`)。**H6b** ✅ (2026-10-17、prs `architecture-review-photo-access-2026-10-17.md`)。AR-24 はこれで全部済んだ。**H7a** ✅ (2026-10-17、prs `architecture-review-layering-2026-10-17.md`)。**H7b** ✅ (2026-10-17、prs `architecture-review-app-context-2026-10-17.md`)。**H7c** ✅ (2026-10-17、prs `architecture-review-search-layer-2026-10-17.md`)。**H7d** ✅ (2026-10-17、prs `architecture-review-chat-layer-2026-10-17.md`)。**H7e** ✅ (2026-10-17、prs `architecture-review-api-files-2026-10-17.md`)。段 H7 は全部済み (AR-5・AR-33)。**H8** ✅ (2026-10-17、prs `architecture-review-supervisor-2026-10-17.md`)。**H9** ✅ (2026-10-17、prs `architecture-review-admins-2026-10-17.md`)。**H9b** ✅ (2026-10-17、prs `architecture-review-static-state-2026-10-17.md`)。**H9c** ✅ (2026-10-17、prs `architecture-review-chat-state-2026-10-17.md`)。AR-7 はこれで全部済んだ。**H10** ✅ (2026-10-17、prs `architecture-review-clients-2026-10-17.md`)。**H11** ✅ (2026-10-17、prs `architecture-review-language-2026-10-17.md`)。**H12** ✅ (2026-10-17、prs `architecture-review-rich-metadata-2026-10-17.md`)。

### 段 C: 設定

| 段 | 内容 | AR | 状態 |
| --- | --- | --- | --- |
| C1 | `settings!` の表と `Settings`・`SettingsLayer`。DB の読み書きを汎用に | 36 |✅ |
| C2 | `SettingsStore` で読み方を 1 つに。読み手の置き換え、`photo_index_gate` | 37 |✅ |
| C3 | PATCH とセットアップの検査をサーバーの `validate()` に (ai-liveness の「保存で 1 巡」の後) | 36 |✅ |
| C4 | TS の型を生成し、フロントの検査を消す | 36 |✅ |
| C5 | `ai_endpoints` と `external_services` を型に | 36 |✅ |
| C6 | 入れるスイッチから既定のエンドポイントの表を作る。code sandbox の像と使うを分ける | 40 |✅ |
| C7 | AI ノードの設定をバックエンドが持つ。worker-config と ai-worker の設定の取り口を消す | 105・109 |✅ |

**C1・C2・C3** ✅ (2026-10-17、prs `architecture-review-settings-2026-10-17.md`)。3 つは同じ書き換えなので 1 つのコミットにした。ai-liveness-polling は 10-17 の時点で動いているセッションが無く、段 2 (保存で 1 巡) は入っていない。C3 はそれを待たずに入れ、入れるときは PATCH の後の処理 (`api/config.rs` の `apply_changes`) に足す。同じ理由で Z12b と AR-38 の残り (liveness の方針のファイルにあった文言) も入れた。写真のインデックスを積んでよいかの判定は `photo_reconcile::wanted_work` の 1 つ (名前は変えなかった)。AR-39 の残りの env も読むファイルを 1 つにし (`common::deployment` ほか)、Qdrant だけが L11 を待つ。
**C4** ✅ (2026-10-17、prs `architecture-review-settings-types-2026-10-17.md`)。型は ts-rs (開発時の依存) で、Rust の試験が `settings.generated.ts` を書く。
**C5** ✅ (2026-10-17、prs `architecture-review-typed-settings-2026-10-17.md`)。AR-36 はこれで全部済んだ。
**C6** ✅ (2026-10-17、prs `architecture-review-install-switches-2026-10-17.md`)。表に行の無いサービスのスイッチは `Settings::in_effect` で off になる (保存したスイッチは変えない)。
**C7** ✅ (2026-10-17、prs `architecture-review-ai-node-settings-2026-10-17.md`)。段 C は全部済んだ。AR-105 のうち、AI ノードの whisper に Rust のビルドが要ることは段 L1 に残る (調査の本文に残した)。

### 段 J: ジョブとワーカー

| 段 | 内容 | AR | 状態 |
| --- | --- | --- | --- |
| J1 | タスクキューのプロトコルの型・`QueueClient`・まとめての claim・待ち。結末の状態機械をストアに | 45・47 | ✅ prs `architecture-review-task-protocol-2026-10-17.md`。プロトコルは `services/task_queue/protocol.rs` (方針の `workers/task_queue/` から、段 Z で services に移っていた)。スロットとチャットの優先もサーバーで待つ |
| J2 | `IndexPlan`・`StageResult`。その場のモデルの呼び出しを消す。写真の子タスクの結果も接頭辞の文でなく型に | 44・8 | ✅ prs `architecture-review-stage-results-2026-10-17.md`。結果の型はキューの層の `StageReport` (済み/失敗+原因) と、段ごとの `StageOutput`・`PhotoStageOutput`。`WhisperRuntime` は Whisper サービスに移した。AR-38 の残り (子の外の OCR のクライアント) も消えた。AR-48 はダッシュボードの一覧だけ残る |
| J3 | `ResourceArbiter` | 42 | ✅ prs `architecture-review-arbiter-2026-10-17.md`。置き場所は `common::arbiter` (メディアの実行枠を common の ffmpeg・ImageMagick が使うため)。クラスは Interactive > UserJob > Batch、exclusive と shared。チャットの方針 (SR-68・スイッチ・余韻) も調停役。`queue_slots` は消した。Whisper サービスは実行枠を持たず、呼び手が FLAC に切り出す |
| J4 | `stage_batch` の runner と `InteractiveLease` | 43 | ✅ prs `architecture-review-stage-batch-2026-10-17.md`。runner は `workers::stage_batch` (`StageRunner`・`StageProcessor`・`GroupTurn`・`LeaseKeeper`)、`InteractiveLease` は `common::arbiter::gpu` |
| J5 | `FsSubscriber` と回復の走査 1 つ | 49 | ✅ prs `architecture-review-fs-subscriber-2026-10-17.md`。中継は `workers::fs_subscriber::relay` (8 つの受け手)、木の走査は `start_tree_recovery_worker` と `TreeRecovery` (メディア・写真・サムネイル)。プレビューと検索のインデックスは資産を歩くので各自の回収 |
| J6 | `ops_log` | 52 | ✅ prs `architecture-review-ops-log-2026-10-17.md`。記録は `fsops::ops_log::OpsLog` (`file_failure`・`content_failure`・`job_failure`、行の action は `failed`)。キューが諦めたインデックスのタスクも `TaskOutcomes::failed` から行になる。`log_event` (VFS・木・各ワーカー) は消した |
| J7 | 形式の表 `ExtInfo` | 46 | ✅ prs `architecture-review-ext-info-2026-10-18.md`。表は `media_types::FORMATS` (拡張子 1 つに 1 行、二分探索)、ファイルの行は `ext_info_at` (`.ts` は先頭のバイトで TypeScript か MPEG-TS、`SHARED`)。並んでいた一覧 (写真・変換・サムネイル・ImageMagick・メタデータの ffprobe/exiftool・RAG とチャットのテキストと文書・写真の解析の raster・高解像度化・回転) は消した |
| J8 | `UserJobManager` (バックエンド・API・チャット・フロント)。`ai_index_require_idle` を消す | 50・51 | ✅ prs `architecture-review-user-jobs-2026-10-18.md`。枠組みは `services::user_jobs` (`UserJobManager`・`Work` の Conversion と Upscale・`start_job` を API とチャットが呼ぶ)、API は `/api/fs/jobs` の 1 組と変化のイベント 1 本、フロントは `UserJobsProvider` 1 つ。`ai_index_require_idle`・アイドルの猶予・高解像度化の並列数と保持秒数を消した |

### 段 L: AI・LLM

| 段 | 内容 | AR | 状態 |
| --- | --- | --- | --- |
| L1 | ai-worker をモデル群ごとのアプリに分け、multipart だけにする。Rust の AI サービスのクライアントを 1 つに | 104・108 | ✅ prs `architecture-review-ai-worker-2026-10-18.md`。`main.create_app(family)` (yomitoku・face・clip)、モデルは `ocr_worker.py`・`face_worker.py`・`clip_worker.py`、道は `/api/ai/ocr`・`faces`・`embed`・`encode-text`。Rust は `common::ai_service_client::AiService` の 1 つで、`api/ai/` の道を外に書くと番人が落ちる |
| L2 | `common/ollama.rs` | 54 | ✅ prs `architecture-review-ollama-2026-10-18.md`。`common::ollama::Ollama` (version・probe・show・chat・chat_stream・ps・unload・pull)・`ShowCache`・`ensure_model`。pull はバックエンドの `Pulls` (進捗の表、モデルごとに 1 本) だけが行い、インデックスワーカーは `POST /api/v1/worker/ollama/pull` に頼んで待つ。Ollama の道と `keep_alive` を外に書くと番人が落ちる |
| L3 | `LlmClient`・行の temperature と context_length・`row_reach` | 58 | ✅ prs `architecture-review-llm-client-2026-10-18.md`。`common::llm` の `LlmServer` (probe・reachable・release) と `LlmClient` (facts・chat・describe_image・residency・unload・measure)、系統は非公開の列挙型で、外で見分けると番人が落ちる。temperature と context_length はどの LLM の行も持ち、Ollama の `num_ctx` は行の値 (無ければモデルの長さを MIN〜MAX に収める)、`AI_OLLAMA_NUM_CTX` は消した。「外か」は `row_reach` だけ。ワーカーの道は `POST /api/v1/worker/llm/ready` (表の行のモデルだけ) |
| L4 | `image_capability()` | 59 | ✅ prs `architecture-review-image-capability-2026-10-18.md`。`LlmClient::image_capability`: サーバーの答え (`/api/show`・`/props`) → 行の `images` 欄 (足した) → `caption: true` → 受けない。チャットとワーカーが呼び、モデルの名前の一覧は消した |
| L5 | 組み込みの web_search | 66 |✅ prs `architecture-review-web-search-2026-10-18.md`。`web_search` は組み込みのツール (`ToolKind::WebSearch`)、スイッチは `AI_WEB_SEARCH_ENABLED` (MCP と別)、別名 `mcp__searxng__web_search` と MCP の状態の `builtin_tools` を消し、管理者の `/ai/status` に `web_search` |
| L6 | `TurnContext` | 65 |✅ prs `architecture-review-turn-context-2026-10-18.md`。`ai_chat::provider::TurnModels` (始めの表・ターンの行・クライアント) を `chat_stream_inner` で 1 回だけ解き、推論・`confirm_reads`・出すツール・カード・振り分け・画像の行・サブエージェント (`on`)・題がそれを受ける。スイッチを 1 か所で持つのは L7 |
| L7 | `ToolSpec` の表 (と `ToolResult` の分割)。ツールの失敗の「再試行しても無駄か」を文言の印でなく型に | 56・8 |✅ prs `architecture-review-tool-spec-2026-10-18.md`。`ai_chat::tool_spec` の `Tool` と行ごとの `ToolSpec` (分類・スイッチ・スキーマ・出す引数・根拠・案内・ジョブ)、振り分けと承認後の実行は `Tool` の match (スイッチは入口 1 か所)、画面は `chatTools.generated.ts`。`ToolResult` は共通の欄と `ToolPayload`。失敗は `ToolError` の `Failure` (Retryable・Final・Repeated) で、`error_is_permanent` は消した |
| L8 | `run_agent_step` | 61 |✅ prs `architecture-review-agent-step-2026-10-18.md`。`ai_chat::agent_step::AgentLoop::step` が会話とサブエージェントの 1 歩 (連鎖は `route`、違いは `AgentRole`)。`dispatch_parent_tool` は消し、子にも台帳・差し戻し・トレースが効く |
| L9 | `search/` | 63 |✅ 段 H7c で済んでいた (prs `architecture-review-search-layer-2026-10-17.md`)。RAG と写真の検索の本体は `search::rag`・`search::photos` で、写真の API とチャットはどちらも `search` に依存し、互いには依存しない (ai_chat から api への参照は試験の手助けだけ)。層の検査 `layering` が向きを止める。10-18 に確かめて、調査の文書から AR-63 を消した |
| L10 | `benchmarks/` を本番の経路で | 62 |✅ prs `architecture-review-benchmarks-2026-10-18.md`。`benchmarks` の層 (services と search の上)、文字起こしは表の whisper サービスで (音声はインデックスと同じ切り出し)。Ollama の pull の表 `common::ollama::Pulls` とキャッシュは `AppContext::llm_models` の 1 つ |
| L11 | Qdrant のクライアントを 1 つに | 57 |✅ prs `architecture-review-qdrant-2026-10-18.md`。`common::qdrant::Qdrant` (`QdrantConfig::from_env` が 4 つの変数を読む唯一の所) を `AppContext::qdrant` とインデックスワーカーが持ち、検索・upsert・削除・payload・scroll・死活 (キー付き) を全部通す。確かめていて見つけた「消したファイルのベクトル・サムネイル・プレビューが残る」(`uuid_in_use`) も直し、RAG の見回りにファイルの無いベクトルの掃除を足した (research `deleted-file-state-kept-2026-10-18.md`) |
| L12 | `deploy/ai-services.json` (死活の方針の後) | 53 |✅ prs `architecture-review-ai-services-2026-10-18.md`。一覧 (name・family・unit・install・port・model) を Rust (`common::ai_services`、画面の型もここから)・ai-worker (系統とポート)・セットアップ (`ai_services` ほかの関数、コンテナのスクリプトには `declare -f` で書き出す) が読む。`AI_ENDPOINT_SERVICES`・`DEFAULT_OLLAMA_MODEL`・`AI_WORKER_PORT`・`AI_WORKER_SERVICE_PORT`・`WHISPER_SERVICE_PORT` とコンテナの写しを消した。前提の死活の方針 (段 2〜5) も先に入れた |

### 段 P: 写真

| 段 | 内容 | AR | 状態 |
| --- | --- | --- | --- |
| P1 | 「有効な顔」の生成列とビュー、`ManualStatus` | 70 |✅ prs `architecture-review-photo-faces-2026-10-18.md`。`photo_asset_faces` の生成列 `effective_cluster_id`・`counted` と索引、Rust は `ManualStatus` (`counted()`、試験で列と突き合わせ)、API とフロントは `counted`、「顔が触れる人物とクラスタ」は `PhotoStore::face_scope_ids` の 1 つ。式の写しは番人が止める。ビューは読む所が無いので置かなかった |
| P2 | 写真とファイルの 1:1、クラスタの文字列の鍵の削除 | 79 |✅ prs `architecture-review-photo-ids-2026-10-18.md`。写真は `get_asset`・`get_asset_by_file_uuid` (Option) と `delete_asset(ino)` の 1 つずつ。`cluster_keys` は要求・問い合わせ・SQL・人物・応答から消し、`extract_face_keys` と search_rag の人物の行の足し込み (`expand_photo_people_query`) も消した。`cluster_key` の欄は表示名に残る |
| P3 | `MediaFilter` | 68 |✅ prs `architecture-review-photo-filter-2026-10-18.md`。`photo_store::MediaFilter` (複数の欄と `Match`、人物は `person_groups`) を要求 (flatten)・`PhotoAssetQuery`・チャットの photo_search・フロントが使い、SQL は `append_media_filter` の 1 本。メディアの検索の写しは前の段で消えていた。SSE の聞き手の絞り込みは目安として別に残した |
| P4 | 場所の名前の優先と `/places` の SQL 化 | 69 |✅ prs `architecture-review-photo-places-2026-10-18.md`。`media_metadata` はファイルの値だけ (座標の文字列は名前にしない)、逆ジオは `photo_geocode_cache` だけ、優先はビュー `media_places` (地点の鍵もビューが作る)。`/places` は `place_facets`・`geo_points`・`unresolved_spots` の SQL で、メモリのキャッシュは消した。一覧から開く写真は `MediaFilter::place_labels` (名前の一致) |
| P5 | FTS の dirty 表と `AssetChange` の列挙型 | 74・72 |✅ prs `architecture-review-photo-search-dirty-2026-10-18.md`。材料の表のトリガーが `photo_search_dirty` に印を付け、検索のインデックスのワーカーが 2 秒落ち着いた写真を 1 回だけ作り直す (書く場所の積み込みと `Text`・`TextIn`・`TextScope` は消した)。`AssetChange` の列挙型と `route()` (preview・vector)、組み立ては `PhotoAsset::changed`、送るのは `send_photo_event` の 1 つ |
| P6 | `photo_reconcile` | 71 |✅ prs `architecture-review-photo-reconcile-2026-10-18.md`。起動時の走査 (`run_photo_index_scan`) を消し、写真のイベントのワーカーが始まるときに回収 (共有の木の走査) を頼む。削除は経路によらず同じ知らせ、走査の終わりに `ScanCompleted { scanned, changed, removed }`。「最新か」は `freshness` の純関数 (値は `AnalysisFacts::read`) |
| P7 | 顔のクラスタ (導出の数・`is_primary`・代表の顔・通し番号) | 77 |✅ prs `architecture-review-face-clusters-2026-10-18.md`。数と代表はビュー `photo_face_cluster_stats` (`recalculate_face_cluster` と削除のトリガーは消した)、主クラスタは `photo_person_clusters.is_primary` (部分一意索引)、照合は `photo_cluster_exemplars` (最初の顔と手で移した・分けた・確かめた顔の新しい 7 つ) との最大の類似度、事前計算の前提は `photo_face_match_version`。API は `primary: bool` |
| P8 | 文字から人物を引く処理を 1 つに | 78 |✅ prs `architecture-review-person-names-2026-10-18.md`。`PhotoStore::people_named(text, allowed)` と規則 `name_match` (完全一致 > 文中の名前 > 名前の一部、ラテン文字は語として、長い名前の中の名前は除く)。見てよい範囲は呼び手が渡し、種類と 20 人の切り取りはその後 |
| P9 | `embedding_profile` と cosine の 1 実装 | 76 |✅ prs `architecture-review-embedding-profile-2026-10-18.md`。`common::embedding_profile` に画像・テキスト・顔の行 (id の一部で引く) と `cosine`。設定 4 つは上書きで既定は空、行の無いモデルは起動時に警告。番人が cosine の写しを止める |
| P10 | `video_extract` と `frame_source` | 75 |✅ prs `architecture-review-video-frames-2026-10-18.md`。切り出しは `common::video_extract` (尺・終端・長辺で抑えた JPEG・キーフレーム・`spaced_times_ms`)。`FrameSource` を `media_frame_captions.frame_source` と `rag_index_state.frames` に記録し、等間隔のキャプションは場面ができたら `FRAMES_SUPERSEDED` で見回りが積む |
| P11 | 写真の検索の入口を 1 本に | 67 |✅ prs `architecture-review-photo-search-entry-2026-10-18.md`。ハンドラは段 F で 1 つ。`SearchScope.people` (`NamedPeople`) でチップの出所も範囲に入れ、`run_page` は 1 つ、検索語の検査はルートで 1 回 |

### 段 W: フロントエンド

frontend-structure-followups の A1 (台本と画面の比較)・B1・B2・E1 を前提にする段がある。

| 段 | 内容 | AR | 状態 |
| --- | --- | --- | --- |
| W1 | `rangeBuffer` の `readRange` を公開し、写しを消す (BinaryPreview の連結の不具合も) | 88 |✅ prs `architecture-review-range-reads-2026-10-18.md`。`readRange`・`joinRange` を公開し、previewText・MediaInfoPanel・BinaryPreview・V86 の写しを消した。Range を書けるのは rangeBuffer だけ (ESLint) |
| W2 | `defineViewer` で登録表を型付きに (E1 の後) | 87 |✅ prs `architecture-review-viewer-registry-2026-10-18.md`。行の props の型をコンポーネントから推論し、共通の 4 つは `resolveViewerProps` が渡す (行に書く props は 11 行)。`PreviewViewerContext` は 9 個に。先に取得した中身の名前 (AR-87 の残り) は W4 |
| W3 | 長い接尾辞から引く拡張子の索引 | 86 |✅ prs `architecture-review-viewer-extensions-2026-10-18.md`。種別の表に複合の拡張子 (`nii.gz`・`tar.gz`・`fb2.zip` など) を置き、名前は最も長い接尾辞の種別、ファイル名で決まるものは `FILE_NAME_KINDS`。述語の特例 5 つと索引の `gz`・`zip`・`data`・`json`・`bin` の特例を消した |
| W4 | `sniff` の宣言と先頭の 1 回の読み取り、gzip の包み、本文の読み方の宣言 | 80・86 |✅ prs `architecture-review-viewer-sniff-2026-10-18.md`。行の `sniff` と `chooseViewer`、先頭は `usePreviewHead` の 1 回 (本文はその続き)、`planPreviewBody` がメディアのページ・`.ts`・先頭が要るかも決める (`needsPreviewText`・`acceptsText`・振り分けの部品 2 つ・`isSpecializedImageFile` を消した)。gzip は中の名前で表を引き `fromBytes` の行に `bytes` を渡す。先に取得した中身は `bytes` の 1 つ (AR-87 の残り)。zip の 4 経路 (AR-86) と `forceEmulatorActive` (AR-80) は残り |
| W5 | TextEditor の中のプレビューを表の行に | 85 |✅ prs `architecture-review-editor-previews-2026-10-18.md`。`EDITOR_PREVIEWS` の行 (名前 → 中身 → 中身の CSV、先に当たったもの) と遅延読み込みの部品にし、HTML・Markdown と図・TSX・CSV・構造のツリーを部品に分けた (TextEditor は 973 行 → 425 行)。仮の箱を描く CAD の部品と、届かない `mhtml` の一致を消した |
| W6 | アイコンの規則の表と `useMediaCapabilities` | 82 |✅ prs `architecture-review-file-icons-2026-10-18.md`。アイコンは `ICON_RULES` (先に当たったもの、全部の種別に規則があることを試験)、UtaFormatix の絵は `utaformatixIcon`、変換と高解像度化の可否は `jobs/capabilities` を 1 回読む `useJobCapabilities` (種別 `upscaleableImage` は消した)。AR-82 の 4〜7 は W4・W5・W11 と残り |
| W7 | `useStagePanZoom`・`useThreeHost`・`useCanvasViewport` | 89 |✅ prs `architecture-review-stage-hooks-2026-10-18.md`。画像の土台は `ImageStage` (`useStagePanZoom` に整数倍の合わせと倍率の知らせ)、three.js は `createThreeHost` (8 ビューア、番人つき)、2D は入力の層 `canvasGestures` と変換の層 `useCanvasViewport` (DXF・Gerber・VCD・EDF・地図、NIfTI は操作が別なので載せない)。写真の画面の `ZoomablePreviewImage` は行わない: 等倍のときにページのスクロールと左右の送りへ操作を譲る、この画面だけの決まりの上に回転と OCR の長押しが乗っていて、共通の土台に入れると土台がそれを抱えることになる |
| W8 | ショートカット (modal スコープ・player スコープ・listener の禁止。B2 と合わせる) | 92 |✅ prs `architecture-review-shortcuts-2026-10-18.md`。ダイアログは `useModalLayer` が開いている間 排他の modal スコープを持ち、Escape は `onEscape` (どのダイアログも背景を押したときと同じ、番人 `modalDialogs.test.ts`)。親の列挙 (エクスプローラとプレビューの「保存せずに閉じるか」) を消し、同じ優先度は後から有効になったスコープが勝つ。メニューは `ShortcutModalScope`。player のスコープは `usePlayerShortcuts` で registry の行から引く (手での照合と `.mid` の名指しを消した)。photos・chat のスコープを消し、`src/shortcuts/` の外の keydown を ESLint で禁じた |
| W9 | 自前のルーター (B1・B2 の後) | 93 |✅ prs `architecture-review-router-2026-10-18.md`。`src/router/` が履歴を書く唯一の所と唯一の popstate の受け手 (`navigate`・`pushEntry`・`replaceEntry`・`setQuery`・持ち主ごとの `historyMark`・`useHistoryPop`・`useLocationValue`)。タブは表 1 つ (`TABS`、シェルは URL から読み、開けないページは `/explorer` に置き換え、サイドバーも表から)。リンクはページの持ち主が出す (`explorerLink`・`photoSubjectPath`)。偽の PopStateEvent と、チャットの「エクスプローラーで開く」でクエリが落ちる不具合を消した。外で history を触ることを ESLint で禁じた |
| W10 | 言語・シェルの設定・利用者・表示領域 | 94 |✅ prs `architecture-review-ui-shell-2026-10-18.md`。言語は `pickUiLanguage` (自分の選択 > インスタンス > ブラウザ、共有のページも同じ、設定のフォームは自分の言語を変えない、検出の部品は外した)。シェルの設定は App の ConfigProvider が 1 回読む (`config/language` のルートは消した)。表示領域は `followViewport` の 1 つ。利用者の情報は認証だけ (`useShowHidden`・`useNetworkSpeed` に分けた) |
| W11 | 動画のプレイヤーの `source` | 95 |✅ prs `architecture-review-video-source-2026-10-18.md`。`VideoPlayer` の `attach` (取り付けの関数 `(video, fail) => undo`、`mediaSources.ts` の `attachMpegts`・`attachHls`) で MPEG-TS・FLV・HLS も自前の操作・ジェスチャ・キー・文字起こしで出る。プレイリストの音声も自前の帯と player のスコープ。`<video controls>`・`<audio controls>` は無くなった |
| W12 | 型付きのルートの表、ESLint、ts-rs | 83 |✅ prs `architecture-review-api-routes-2026-10-18.md`。経路は `lib/api/routes.ts` の表 1 つで URL は `apiUrl` だけ (自由なパスの関数を消し、230 か所を移した。契約のテストは行ごとにバックエンドの `.route` とメソッドを確かめ、呼ばれない行も落とす。`apiUrl(…) + …` は ESLint で禁止)。応答の型は `types/api.generated.ts` を ts-rs で作る: 写真の詳細・共有の一覧 (`ShareListing`、バックエンドの 3 つの `json!` を 1 つに)・ダッシュボード (サービス・キュー・統計・ディスク・AI の状態) で、手書きの重複と `any` を消した |

### 段 O: セットアップと運用

| 段 | 内容 | AR | 状態 |
| --- | --- | --- | --- |
| O1 | 小さな直し: .env の経路を消して TOML だけに、dev のユニットの一覧を 1 つに、完了の表示の管理者名、PUBLIC_BIND_ADDRESS を必須に | 113・98・112・99 | ✅ prs `architecture-review-setup-basics-2026-10-18.md`。`.env` の読み込みと移し替えを消し、`PUBLIC_BIND_ADDRESS` は表の `!required` (公開の URL の既定はそこから作る)、dev のユニットは `dev_app_units`。設定の表の検査の許可リストも今のファイルに合わせた |
| O2 | CI: ai-worker のテスト・shellcheck・Python の依存の監査 | 107 | ✅ prs `architecture-review-ci-2026-10-18.md`。ai-worker はモデル無しのハッシュ付きの `requirements-test.txt` で 105 件、shellcheck は `scripts/check-shell.sh` (ヒアドキュメントの中も、指摘 0 件。実行されていたバッククォートを 1 つ直した)、pip-audit は `scripts/audit-deps.sh python` (urllib3・pillow を上げて 0 件)。一覧を作り直してもほかの版が動かないようにした |
| O3 | async-setup.sh を `setup/` のファイルに分ける | 96 | ✅ prs `architecture-review-setup-split-2026-10-18.md`。`setup/lib` (ホストとコンテナが共有)・`setup/host`・`setup/container` (`bundle-container.sh` が 1 つにして送る)・`setup/dev` (ホストの写しを流し込む)。ジョブの基盤とログの写しを消した。コンテナが無い `SCRIPT_DIR` で CSP を読み込んで止まる不具合 (段 H4 から) も直した |
| O4 | `render` と `apply-config`。テストを出力に向ける。補助のサービスの表 | 97・106・112 | ✅ prs `architecture-review-setup-render-2026-10-18.md`。設定を書く関数を書くだけにし (`emit_file`・`render_config`)、`apply-config` は変わったファイルを読むものだけを動かし、`render` は LXD 無しで書き出す。試験は書き出しを読む。共有の値と補助のサービスのポートは `setup/constants.json` (バックエンドは `common::setup_constants`)。compose はツリーの外へ。apply-config と入れる手順はコンテナで流していない |
| O5 | 配布を 1 本に、ペイロードから native-stack を外す | 103・97 | ✅ prs `architecture-review-assets-dist-2026-10-18.md`。道具は `scripts/assets-dist.py` の 1 つ、native は 15 の束 (部品・機械・バックエンド) にして新しいリリースに上げ、ノードに要る束だけをコンテナのキャッシュに無いときだけ送る。native-stack は木の外 (`/var/lib/rag-system/native-stack`)、ペイロードは追跡されたファイルだけ |
| O6 | `gpu_probe`、入れない provider を消す | 100 | ✅ prs `architecture-review-gpu-probe-2026-10-19.md`。コンテナが起動した直後にホストが `scripts/setup/gpu_probe.py` をコンテナで 1 回流し、`/etc/rag-system/gpu.json` (`RAG_GPU_FILE`) に書く。送る束・AI ワーカーのインストーラ・Ollama の ROCm・native の候補 (`common::gpu_inventory`)・ffmpeg の VAAPI の描画ノードはそれを読む。顔の ONNX は CUDA と CPU だけにし、fp16 の規則は `ai_worker_common` の 1 つ |
| O7 | dev をプロファイルに | 98 | ✅ prs `architecture-review-dev-profile-2026-10-19.md`。違いは木の出どころとビルドする利用者 (`BUILD_USER`・`BUILD_STATE_DIR`) だけにし、venv・pnpm・cargo は本番と同じ関数を `as_build_user` で通す。dev のビルドはインストーラの `dev` の段 (`BUILD_JOBS`)、ユニットの一覧は `app_units` の 1 つ。`setup/dev/` の写しと、もう要らない処理を消した |
| O8 | uv のロック 1 つ | 102 | ✅ prs `architecture-review-uv-lock-2026-10-19.md`。uv のプロジェクト 3 つ (`apps/ai-worker`・`deploy/code-sandbox`・`deploy/yt-dlp`) の `pyproject.toml` と `uv.lock` から、`scripts/hashed-locks.py` が一覧を書き出す (インデックスと sdist も一覧に)。AI ワーカーは extra の `cuda`・`cu126`・`cpu` の 3 つ、上書きは `AI_WORKER_LOCK`。`requirements.lock`・pip-compile・`hashed-locks.sh` は消し、CI が `check` を流す |
| O9a | 対応の表と venv の Python | 101 | ✅ prs `architecture-review-support-table-2026-10-19.md`。venv の Python はプロジェクトの requires-python を版を固定した uv が入れる (`managed_python`)。高解像度化は版のある x86_64 だけで、バックエンドは入っているときだけ出す (`Settings::image_upscale_offered`)。対応の表は docs/setup.md の「対応する環境」 |
| O9b | Cargo の workspace と whisper サービス | 105 | ✅ prs `architecture-review-workspace-2026-10-19.md`。rag-core (`core/`、whisper サービスが使う common の 38 モジュールと whisper サービス・変換の仲介のバイナリ) と fs の 2 クレートにし、AI ノードは rag-core だけを組む (空の target から 47 秒)。試験の補助は feature `test-support`、番人は両方のクレートを走査する。バイナリの配布は行わない (約束事の版のずれと、rag-core を変えるたびのリリースの手間。toolchain だけが残る) |
| O10 | モバイルの android と ios を追跡し、設定のキーを 1 か所に | 111 | ✅ prs `architecture-review-mobile-2026-10-19.md`。android/ios はプラットフォームのプロジェクトとして全部を追跡し (生成物は flutter create の .gitignore が外す)、setup.sh を消した。タスクの識別子は `backgroundSyncTaskId` の 1 つで platform_test が Info.plist・AppDelegate との一致を見る。設定は `AppSettings` の 1 つ。CI に mobile のジョブ |
| O11 | lib.rs の公開を入口の関数だけにし、関数の写しを見つける番人を入れる | 117・119 | ✅ prs `architecture-review-lib-surface-2026-10-19.md`。モジュールは非公開で、外に出すのは `entry` だけ (起動役は rag-core のバイナリへ)。出てきた使われない 15 件を片付けた (使われない SE-54 の古い経路 `ensure_copy_fits` を含む)。番人 `duplicate_functions` は本体 80 字以上の写しで落ち、見つけた 8 組を 1 つにした。走査は `source_scan::classify` で文字列とコメントを見分ける |
