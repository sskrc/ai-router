# research/open の優先する修正 (2026-10-26)

> **2026-10-26: 段 10 を除く 12 段が済んだので、元の名前のまま `done/` に移した。** 段 10 (Collabora を別のオリジンで配る) は、運用者が「今回は見送る」としたので、[open-research-priority-fixes-remaining-2026-10-26.md](open-research-priority-fixes-remaining-2026-10-26.md) に分けた。
> 直した内容と、dev で確かめたことは [prs/open-research-priority-fixes-2026-10-26.md](../../prs/open-research-priority-fixes-2026-10-26.md)。

`research/open/` の 13 の文書 (2026-10-26 の時点。うち 2 つは同じ日に済みとして `done/` へ移した) から、コードで直せて実害のあるものを選び、優先の順に段に分けた。
選んだ基準は「直さないと何が起きるか」で、実装の手間では選んでいない。

元の調査:

- [pid-namespace-sigterm-2026-10-19.md](../../research/done/pid-namespace-sigterm-2026-10-19.md) (段 1)
- [security-leftovers-remaining-2026-10-19.md](../../research/done/security-leftovers-remaining-2026-10-19.md) の 38・39・41・43・44・45・46 (段 2・5・7・8・9・10・11)
- [security-review-chat-features-remaining-2026-10-24.md](../../research/done/security-review-chat-features-remaining-2026-10-24.md) の 1〜3 (段 3・4・6)
- [architecture-review-remaining-2026-10-19.md](../../research/done/architecture-review-remaining-2026-10-19.md) の AR-39・AR-48・AR-55 (段 12・13)

2026-10-26 の時点で、どの項目もコードに残っていることを確かめた。
たとえば `rag_index_worker`・`whisper_service` にシグナルを受けるコードは無い。`searxng.rs`・`collabora.rs`・`places.rs`・`google_oauth.rs` は応答を上限なしで読む。
字幕の翻訳は、割り当てが無いとチャットの行へそのまま落ちる (`core/src/ai_backends.rs` の `rows_for`)。

## 優先の順と理由

| 優先 | 段 | 何が起きているか |
| --- | --- | --- |
| 1 | 1 SIGTERM | 再起動のたびに 90 秒待ち、そのあと SIGKILL で止まる。セットアップ・`apply-config`・機械の停止のどれでも起きる。Whisper の文字起こしは途中で失われる |
| 1 | 2 待ち受けの持ち主 | rag-ai の別のユニットが `127.0.0.1:6900` を先に取れる。取れば、全利用者のチャンクと検索語を受け取り、索引を汚せる |
| 1 | 3 字幕の翻訳の送り先 | 割り当てが無いと、字幕の本文が確認なしでホスト型の API や別のノードへ出る |
| 1 | 4 公開のアドレスの警告 | AI サービスの行の URL が公開のアドレスでも内部トークンが付き、管理者に何も見えない |
| 2 | 5 上限なしの読み | 外のサービス (SearXNG・Nominatim・Google・Collabora の中継) の応答 1 つで、バックエンドのメモリを使い切れる |
| 2 | 6 生成の PNG | 乗っ取られた生成のエンジンの出力を、全利用者のファイルを扱うプロセスがデコードする |
| 2 | 7 共有の名前 | 公開共有の訪問者に、共有の外の名前や絶対パスが見える |
| 2 | 8 資源と応答の小さい欠陥 | 期限の切れた共有の写しが前段に残る、容量の下限を通らない書き込み、上限の無い入力 |
| 2 | 9 root の中のパーサ | アップロードの中身を C/C++ のライブラリ (libunrar・SQLite・zstd) が root のプロセスで読む |
| 2 | 10 Collabora の別オリジン | Collabora のクライアントに XSS があれば、アプリの Cookie で API を呼べる。ログアウトしても編集の接続が残る |
| 3 | 11 試験の揺れと記述子 | 全件の試験が揺れる。MCP の子に、親の記述子が渡りうる |
| 3 | 12 埋め込みと Qdrant の設定 | 状態の画面に、実際と違う埋め込みのモデルが出うる。Qdrant の接続先の読み手が 4 つある |
| 3 | 13 ダッシュボードのキュー | `rag_repath` が一覧に無く「GPU 待ち」と出うる |

優先 1 は、運用で毎回当たる不具合 (段 1) と、乗っ取りの後の広がりを止めるもの (段 2〜4) である。どれも小さい。
優先 2 はセキュリティの残りで、段 9・10 は大きい。
優先 3 は、試験の信頼と表示の正しさである。

## 段

先書きで ✅ を付けない。1 段ごとに、試験と dev の確認が通ったら付ける。

| 段 | 内容 | 状態 |
| --- | --- | --- |
| 1 | SIGTERM で止まる (インデックスワーカー・whisper) | ✅ |
| 2 | rag-ai のポートの待ち受けを、持ち主のユニットに縛る | ✅ |
| 3 | 字幕の翻訳の既定の行から、外へ出る行を外す | ✅ |
| 4 | 内部トークンの付く行が公開のアドレスなら、設定画面で警告する | ✅ |
| 5 | 外のサービスの応答の読みを `read_capped` に揃え、番人を広げる | ✅ |
| 6 | 生成のエンジンの PNG を、変換用のユーザーが作り直す | ✅ |
| 7 | 公開共有の名前とパスを、共有の中の名前にする | ✅ |
| 8 | 資源と応答の小さい欠陥 (46 のうち選んだもの) | ✅ |
| 9 | root のプロセスの中のパーサを、変換用のユーザーの子へ出す | ✅ |
| 10 | Collabora を別のオリジンで配る | 行わない (2026-10-27 に運用者が同じオリジンを受け入れた。[残りの方針](open-research-priority-fixes-remaining-2026-10-26.md)) |
| 11 | 試験の揺れと、子に渡る記述子 | ✅ |
| 12 | 埋め込みの状態の表示と Qdrant の接続先を 1 つにする | ✅ |
| 13 | ダッシュボードの内部のキューを型から作る | ✅ |

### 段 1 SIGTERM で止まる

- `rag_index_worker` と `whisper_service` に、`tokio::signal::unix` で SIGTERM のハンドラを置く。
  - PID 名前空間の init は、ハンドラの無いシグナルを捨てる。ハンドラを置けば届く。
  - `PrivatePIDs=yes` は外さない。SE-38 の守りである。
- インデックスワーカーは、SIGTERM を受けたら次の順で終わる。
  1. 新しいタスクを取らない。
  2. 今の項目を止める。子の変換器は、名前空間の init が終われば一緒に終わる。
  3. 取っていたタスクをキューへ返す (`reset_worker` と同じ返し方)。
  4. 作業用のディレクトリを消して、終了コード 0 で終わる。
- whisper は、`axum::serve(...).with_graceful_shutdown` にする。走っている文字起こしは子を止め、呼び手には 503 で返す。呼び手は失敗として扱い、次の機会にやり直す。
- 番人を置く。`PrivatePIDs=yes` のユニットの本体のうち、Rust のバイナリは SIGTERM を受けること。Python と llama-server は、もう受けている。
  ユニットの一覧は `ai_unit_sandbox_lines` を使う所から取る。
- 確かめ: dev で `systemctl stop` を 3 回ずつ流す。数秒で止まり、`Result=success` で、journal に `Killing` が出ないこと。止める直前に取っていたタスクが、次の起動の後に処理されること。
- 済んだら、元の調査を `research/done/` に移す。メモリの「未修正」も直す。

### 段 2 rag-ai のポートの待ち受けを、持ち主のユニットに縛る (41)

- loopback の番人 (`setup/container/90-loopback-guard.sh`) に規則を足す。lo への SYN で、宛先が rag-ai のサービスのポートなのに、受ける socket がそのユニットの cgroup に無ければ、reset で断る。
  - 今の `guard_cgroup_rules` は「誰が繋げるか」を縛る。足すのは「誰が受けるか」で、同じ `socket cgroupv2` で書ける。
- 対象は 6900 だけにしない。rag-ai の uid を共有するユニット (whisper・clip・face・yomitoku・kokoro・separator・埋め込み) は、どれも同じ穴を持つ。
  - 段の初めに、ほかのポートも同じ穴を持つか確かめ、元の調査に事実を足す。
  - ポートの一覧は `deploy/ai-services.json` から取る。ポートをほかに書かない。
- 同じ所で 45 の小さい 2 つも直す。
  - `static.nft` を組むときに、古い `rag_office_guard` の表を消す。
  - coolwsd の既定の `net.post_allow` が 8 件を超えたら、セットアップを止める (今はコメントだけ)。
- 確かめ: dev で `rag-llama-embedding` を止める。rag-ai の別のユニットの cgroup から 6900 を bind し、バックエンドの埋め込みの要求が reset になること。戻したあと、インデックスと検索が通ること。

### 段 3 字幕の翻訳の既定の行から、外へ出る行を外す

[chat-features-remaining-2026-10-24.md](../open/chat-features-remaining-2026-10-24.md) の「未確定」の 2 は、推奨の (a)+(c) で進める。
違う判断なら、この段の前に止める。

- `AiAssignments::rows_for` の `SubtitleTranslation` の既定 (割り当てが無いとき) から、`RowReach::HostedApi` と `RowReach::OtherNode` の行を外す。Caption と同じ形にする。
- 管理者が明示で割り当てた行は信じる。確認は挟まない。
- 行が無いときは、翻訳のメニューに理由を出す。管理者には割り当ての場所を案内する。
- 試験: `ai_backends.rs` の hosted の試験 (今は `["g"]` を期待している) を、空を期待するように直す。OtherNode の場合も足す。

### 段 4 内部トークンの付く行が公開のアドレスなら、設定画面で警告する

「未確定」の 6 は、推奨の (b) で進める。

- `tts`・`separation`・`image-gen`・`music-gen` と ai-worker の系統の行で、URL が `RowReach::HostedApi` なら、設定画面の行に警告を出す。文言は「この行には内部トークンが付きます」。
- 判定はバックエンドの `row_reach` の 1 つにする。行の答えに載せて、フロントでは決めない (AR の「ホスト型か」の食い違いを増やさない)。
- 画面は [ai-backends-settings-ui-2026-10-23.md](../open/ai-backends-settings-ui-2026-10-23.md) の行の詳細に載せる。

### 段 5 外のサービスの応答の読みを揃える (44)

- `searxng.rs`・`api/collabora.rs`・`api/photos/places.rs`・`api/google_oauth.rs` の読みを、`core/src/http.rs` の `read_capped` にする。上限は用途ごとに名前を付けた定数にする。
- 番人を広げる。今の「AI サービスの応答の直読みの禁止」を、バックエンドの全部の reqwest の応答にする。例外は理由付きの名簿にする。
- `BackendClient::download_to_temp`: `Content-Length` が無い応答でも、書いた量で上限と空き容量の下限を見る。
- Ollama の pull と、`LlmClient::chat` のモデルの事実集め・取り直しを、チャットの停止 (`until_turn_stopped`) の下に置く。

### 段 6 生成のエンジンの PNG を、変換用のユーザーが作り直す

「未確定」の 3 は、推奨の (b) で進める。

- `output_check.rs` の `image` のデコードをやめる。変換器 (`common::converter`、利用者 rag-convert の ImageMagick) で PNG を作り直す。寸法と画素数の上限は、変換器の引数で掛ける。
- 作り直した PNG だけを保存する。エンジンの元のバイトは保存しない。
- 試験: 大きすぎる寸法・壊れた PNG・メタデータ付きの PNG を、模擬のエンジンから返させる。

### 段 7 公開共有の名前とパスを、共有の中の名前にする (43)

- 公開共有のダウンロード名・選んだ分の ZIP の項目名・`/metadata` の `name` を、`get_path_below` で選んだ共有の根の下の名前から取る。
- `share_relative_photo_path` は、根の下に無いとき絶対パスを出さない。`virtual_path`・`share_path` は空にする。
- uuid の要求も、根の下の名前を選ぶ。外の名前が先のハードリンクで 404 になっている件も、これで直る。
- `util::get_full_path` の呼び手 (`grep_tool.rs` の `root_path`・`fs_helpers.rs` の `dir_path` ほか) を点検する。SE-24 と同じ型があれば、この段で直す。点検の結果は元の調査に事実として足す。

### 段 8 資源と応答の小さい欠陥 (46 から選んだもの)

1 つ直すごとに、ここに ✅ を付ける。

- [x] 期限 (`expires_at`) のある共有の応答を `no-store` にする。`verify_public_page` の `Set-Cookie` 付きの応答にも `no-store` を付ける。
- [x] 空き容量の下限 (`DiskFloor`) を、`file_staged_upload` の `move_file` が copy に落ちる道・yt-dlp の `Workspace`・Google Drive の `import_file` にも通す。
- [x] 本文の受信に時間の上限を付ける (塊の中の本文を書き続けられる件)。
- [x] `GET /assets` の `q` に長さの上限を付ける。
- [x] `edit_file_replace` のブロックの数・走査・置換後の大きさに上限を付ける (SE-67)。
- [x] `POST /files/<uuid>/metadata/frame-captions` で、`unit_type` と metadata のキーを検証する (AR-26)。
- [x] Qdrant に残った、付け替え済みの点 (payload の `uuid` が運び役と違うもの) を、再インデックスで消す (SE-16)。

実施で分かったこと (事実は元の調査に足した): `GET /assets` の経路は今は無く、長さの上限が無かった `q` は `GET /photos/cameras` のもの (検索語と同じ 512 文字にした)。Google Drive の `import_file` はローカルのディスクへ書かないので、下限を足す所は無かった。

46 のほかの項目 (共同編集の `work_limit` の数え方・7z の差し替え・チャットの承認の束縛・写真の門の外の読み・GPU の CPU 指定など) は、この方針に入れない。
理由は「載せなかったもの」に書く。

### 段 9 root のプロセスの中のパーサを、変換用のユーザーの子へ出す (39・45 の末尾)

- `rag_convert_run` と同じ形で、解析だけをする bin を `core` に作る。結果は JSON で返し、`common::converter` から rag-convert として起動する。
  - 入力は記述子で渡す。環境は空にする。出力の大きさに上限を掛ける。
- 移す順は、メモリの安全を言語が持たないものから。
  1. RAR の一覧 (`unrar`、libunrar は C++)
  2. SQLite のプレビュー (`rusqlite` の同梱の SQLite)
  3. zip の zstd の項目 (`zstd-sys`) と、それを使う OOXML・ODF の抽出
  4. 7z の一覧 (Rust だが、作業量の予算で抑えている件)
- yrs の復号は移さない。共同編集のセッションの状態はバックエンドのメモリにあり、外へ出せない。予算のまま残す。
- 確かめ: dev で 1 回あたりの遅れを測る。一覧とプレビューが前と同じ答えを返すこと (同じファイルで比べる試験を置く)。

### 段 10 Collabora を別のオリジンで配る (38・SD-46)

**着手の前に、運用者が決めること**: 別のホスト名にするか、別のポートにするか。
別のホスト名には、DNS と証明書が要る。別のポートなら、公開するポートが 1 つ増える。

- Caddy のサイト・coolwsd の `server_name` と WOPI の許可ホスト・cool.html の `data-host`・フロントの `collaboraUrl` を、決めたオリジンにする。
- アプリの `rag_session` の Cookie は、Collabora のオリジンに届かない。Collabora 側の認証は WOPI のトークンだけになる。
- `/cool` の WebSocket をバックエンド越しにして、セッションが終わったら切る (SD-46)。
- 確かめ: dev の coolwsd で、開く・編集・保存・共有の経路 (5-8) と、ログアウトで編集の接続が切れること。

### 段 11 試験の揺れと、子に渡る記述子 (46 の末尾)

- `ai_chat::mcp` の stdio の子は、起動の前に 3 以上の記述子を閉じる (`close_range`)。
  - 試験で fd 3 が見えたのは、並んだ試験の記述子が子に渡ったためとみている。本番でも、CLOEXEC の付かない記述子があれば同じことが起きる。
- `common::hwaccel` の `the_probe_reaches_the_gpu_a_converter_without_one_does_not` の揺れの原因を突き止めて直す。
- `benchmarks/mod.rs` の `se60_tests` の `sample_file` が、`/tmp` に残すファイルを消す。

### 段 12 埋め込みの状態の表示と Qdrant の接続先を 1 つにする (AR-55・AR-39)

実施の前に見直したところ、DB の `ai_embedding_model`・env `AI_EMBEDDING_MODEL`・Qdrant の 3 つの env の複数の読み手は、どれもすでに無かった。残っていたのは、状態の画面だけが見る固定のパス `native_binaries::llama_model_path` で、これを消した。

- `/ai/status` の埋め込みのモデルを、`EmbeddingSettings::from_env` から取る。DB の `ai_embedding_model` と env `AI_EMBEDDING_MODEL` を消す。
- Qdrant の `QDRANT_URL`・`QDRANT_API_KEY`・`RAG_COLLECTION_NAME` を、`common::qdrant` だけが読む。番人 `each_variable_is_read_in_one_file` の名簿から 3 つを外す。

### 段 13 ダッシュボードの内部のキューを型から作る (AR-48)

実施の前に見直したところ、キューの一覧 (`enrich_queue_status`) は `TaskKind::ALL` から作られていて `rag_repath` も返していた。手書きだったのは、フロントの `INTERNAL_QUEUES` だけ。`QueueCounts.internal` をサーバーが種類から決めて返す形にした。

- `Dashboard.tsx` の `INTERNAL_QUEUES` の手書きをやめ、ts-rs で生成した `TaskKind` の型から一覧を作る。種類が足されたら、一覧も変わる。

## 載せなかったもの

- **実機確認** ([device-verification-pending-2026-10-13.md](../../research/done/device-verification-pending-2026-10-13.md)): 直す話ではなく、確かめる作業である。この方針の各段の確かめと一緒に、dev で見られる項目は見て、その文書に書き込む。
- **SQLite の書き込みのディスクの待ち** ([sqlite-writer-hold-leftovers-remaining-2026-10-13.md](../../research/done/sqlite-writer-hold-leftovers-remaining-2026-10-13.md)): コードで減らせる手が残っていない。本番のディスクで `writer_hold` を測ってから決める。
- **埋め込みのモデルの比較** ([embeddinggemma2-vs-bge-m3-2026-10-08.md](../../research/done/embeddinggemma2-vs-bge-m3-2026-10-08.md)): 手元の文書で検索の質を測るのが先である。段 12 で状態の表示を 1 つにすると、替えるときに直す所が減る。
- **測定の記録** ([voice-input-whisper-group-2026-10-24.md](../../research/done/voice-input-whisper-group-2026-10-24.md)): 方針は chat-features で済んでいる。残りは GPU での測り直しで、実機確認に含まれる。
- **機能追加の前の現状** ([chat-features-current-state-2026-10-22.md](../../research/done/chat-features-current-state-2026-10-22.md)・[ai-media-services-and-settings-2026-10-23.md](../../research/done/ai-media-services-and-settings-2026-10-23.md)): 対応する方針は [chat-features-remaining-2026-10-24.md](../open/chat-features-remaining-2026-10-24.md) と [ai-backends-settings-ui-2026-10-23.md](../open/ai-backends-settings-ui-2026-10-23.md) にある。
- **フロントの構造** ([frontend-large-files-2026-10-18.md](../../research/done/frontend-large-files-2026-10-18.md) と AR-8・27・28・37・80・81・82・84・86・89・105・107・110・116): 状態の持ち主と経路の重複で、利用者に見える害は小さい。この中では AR-82 (形式の表が 8 系統) と AR-81 (開いた呼び手で編集できるかが変わる) が重い。上の段の後に、別の方針にする。
- **42 (見ていない範囲)**: 直すものではなく、次の精査の範囲である。
- **45 のほか・46 のほか・47**: 安全側に倒れる挙動、多層防御の提案、上流への報告 (yrs) が中心で、漏れや乗っ取りに繋がる道が無い。
- **「未確定」の 1 (共有の訪問者に字幕の翻訳を使わせるか)・4 (カメラの文を履歴に残すか)**: ユーザーの判断で、セキュリティの欠陥ではない。今のまま (403・残す) で害は無い。
