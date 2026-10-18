# lib.rs の公開を入口だけにし、関数の写しを見つける番人を入れた (段 O11、2026-10-19)

方針: [architecture-review-2026-10-16.md](../plan/done/architecture-review-2026-10-16.md) の段 O11 (AR-117 の根・AR-119)。前の段: `architecture-review-mobile-2026-10-19.md` (O10)。

- **AR-117 の根**: バックエンドの lib.rs は 13 のモジュールを全部 `pub mod` で出していた。そのため rustc の dead_code は、どこからも使われない `pub` の項目を「外から使われうる」とみなして警告しなかった。使われない項目が溜まるたびに、人が探して消していた (段 U8 で消した分を含む)。
- **AR-119**: モジュールをまたいで、同じ本体の関数を写していた。前に見つかった写し (Ollama のクライアント・`photo_asset_changed_event` など) は消したが、新しい写しを止める仕組みは無かった。

## 変えたこと

- **lib.rs のモジュールは全部非公開** (`mod`)。外に出すのは、バイナリの入口の `entry` (`start`・`start_setup_server`・`warn_about_unprofiled_models`・`create_mount_point`・`SettingsStore`・`FuseDispatcher`・`rag_index_worker`) だけにした。rag-core の持つものは、バイナリが rag-core から直接取る。
  - 埋め込みのサーバーの起動役 `llama-native-launcher` は rag-core のモジュールしか使わないので、rag-core のバイナリに移した。
  - これで rustc の dead_code がクレート全体を見て、使われない `pub` の項目は CI の clippy (`-D warnings`) で落ちる。
- **出てきた 15 件を片付けた**。
  - どこからも使われないもの: `push_names_match`・`primary_gid`・`photo_search_jobs::enqueue`・`AppError::code`/`message`、使われない再エクスポート (fs の `common` の 7 つ、fsops の `CreatePlan`・`Op`・`FolderChain`、photo_store の `SeenFaces`・`GeoPoint`・`PlaceFacet`)。
  - `services::access::ensure_copy_fits` (フォルダの写しの木の深さの検査、SE-54) も使われていなかった。いまは `fsops::copy` が自分で測るので、古い経路だった。
  - 試験だけが使う薄い包み (`api::util::authorize_unlink`・`authorize_entry_below`、`durable::replace_user_file`、`FileAccess::for_owner`) は、試験の側に寄せた (`#[cfg(test)]` か試験の中の補助)。
- **関数の写しの番人** (`lib.rs` の `duplicate_functions`)。両方のクレートの本番のコードの関数を、本体 (コードの空白とコメントを除き、文字列は残す) で比べる。80 字以上の同じ本体が 2 か所にあれば落ちる。
  - 走査の土台に `source_scan::classify` (各バイトがコード・文字列や文字・コメントのどれか) を足した。`production_lines` もこれで中括弧を数える。前は行単位で数えていたので、試験の文字列の中のソースの見本 (http.rs) で数え違えていた。
- **番人が見つけた写しを 1 つにした**。
  - 現在の Unix の秒: 8 か所 → `util::unix_now_secs` と、SQLite に置く `unix_now_secs_i64`。
  - `{base}/{path}` の URL: 4 か所 → `http::join_url`。
  - worker の API の JSON の答え (`answer`): 2 か所 → `api::util::answer`。
  - HEIF の拡張子の判定: 2 か所 → `photo_derivatives::is_heic_extension`。
  - `read_json_capped` は `read_json_as_capped` を呼ぶだけにした。
  - Drive のマウントかどうか: 2 つの述語 → `Sources::is_drive` を読む形。
- 文書: docs/architecture.md の内部構成 (入口だけを出すこと、起動役が rag-core のバイナリであること)。

## 確かめたこと

- `cargo clippy --workspace --all-targets -- -D warnings` が警告 0 件で通った。試験は fs が 1,317 件、rag-core が 269 件で、全部通った。新しい試験は 3 件で、写しの番人とその走査、文字列・文字・コメントの中の中括弧が試験の項目を終わらせないこと。
- 番人のしきい値は、手元の別の走査と照らして決めた。160 字では 0 件、80 字で上の 8 組が見つかった。
- 設定の表の検査 (起動役の新しい場所) が通った。

## 残したもの

- 80 字に満たない同じ本体 (構造体の `new`・別の状態の型を持つ 2 つのルーター `public_branding_router` など) は数えない。
- rag-core の `pub` は、バックエンドが使う口なので、rag-core の中の dead_code は見ていない。
