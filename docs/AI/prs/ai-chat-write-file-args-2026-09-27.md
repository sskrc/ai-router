# AI チャットの write_file を小さいモデルでも通るようにする — 実装記録 (2026-09-27)

調査: [research/done/ai-chat-write-file-args-2026-09-27.md](../research/done/ai-chat-write-file-args-2026-09-27.md) /
方針: [plan/done/ai-chat-write-file-args-2026-09-27.md](../plan/done/ai-chat-write-file-args-2026-09-27.md) /
利用者向け: `docs/AI_Chat.md` の「失敗時」の後段・`write_file` / `move_file` の節。

## 何を変えたか

### 書き込み先の決定を 1 か所に (`write_file_destination`)

- `ai_chat/operations.rs` に `write_file_destination(args)` を新設し、提案 (`tools.rs`) と承認後
  (`execute_edit_operation`) の両方から呼ぶ。
  - `target` だけ → そのまま。`target` + `filename` → `target` をフォルダ、`filename` をその中の名前として読む
    (名前が `target` の末尾と同じなら重複とみなして `target`、`filename` が `target` の下の完全な path ならそれ)。
  - `filename` だけ → `/` から始まる完全な path なら使い、名前だけなら**拒否** (以前はルートの `/<名前>` に解決し、
    dev では別件の `/index.html` に当たっていた)。
  - `target` と `filename` が別の場所・`filename` にフォルダを含む → 拒否。
- 提案時に決まった path を pending の `arguments.target` に書き戻し、`path` / `file` / `filename` / `name` を落とす。
  カードの summary も解決後の path。

### エラー文に直し方を書く

- `write_file` にフォルダを渡した: 「`/X` はフォルダです。target にはフォルダではなく、作成するファイルの完全な path を
  (例: /X/index.html)」(`write_file_directory_error`、提案と承認後の両方)。
- `write_file` の引数なし・`filename` だけ: 完全な path を例付きで求める。
- 既存ファイルを `overwrite=true` で指したが未読: read 強制の文言に「既にあるファイルです」「新しいファイルを作るつもりなら
  まだ無い path を」を前後に足す。
- `read_file` / `open_original_file` にフォルダ: 「list_files で一覧できます」(`directory_read_error`、`fs_helpers.rs`)。
- 編集系にフォルダ: 「フォルダはテキスト編集できません。編集するファイルの path を…」。`error_is_permanent` の
  マーカー「テキスト編集できません」は残した。

### スキーマ (`schema.rs`)

- `write_file`: 場所の引数を `target` 1 本にし (`filename` は外した。実装は別名として受け続ける)、`target` と `content` を
  required に。`target` に「フォルダではなくファイル名まで含める (例: /サイト/index.html)」、`overwrite` に「丸ごと
  置き換えるときだけ true」の description。ツール説明に「保存先フォルダが無ければ先に create_directory」
  「ファイルごとに呼ぶ」。
- `move_file`: `destination` と `new_name` に、フォルダかファイルかの読み方の description。
- 固定費を増やさないため、ほかのツールの引数には足していない。

### 繰り返し失敗ガードと最終回答前の差し戻し (`ai_chat/loop_guard.rs` 新設)

- `call_signature` を `prompt.rs` から移し、`write_file` の `content`、`edit_file_replace` の `replace` 系、
  `edit_file_lines` の `replacement` 系を署名から外した。
- `RepeatGuard` (`ChatSessionState.failed_signatures` を置き換え): 2 回失敗した署名を拒否する。拒否文に
  前回の本当のエラーを入れる (拒否文自体は「前回のエラー」にしない)。確認なしで操作が実行された
  (`auto_approved` 付きで成功した) ら全部数え直す。親ループ (`runtime.rs`) とサブエージェント (`subagent.rs`) の両方。
- `FileOperationLedger` (`ChatSessionState.file_operations`): ファイル操作 5 種の失敗を、同じ種類の操作が同じ path か
  その下で成功するまで持つ (`write_file` と編集 2 種は同じ種類)。path を持たない失敗は同じ種類の成功で消える。
- 親ループで、モデルが tool を呼ばずに答えたとき、台帳に失敗が残っているか `todos` に `pending` / `in_progress` が
  あれば、`unfinished_work_reprompt` を 1 ターン 1 回だけ差し込んで続けさせる。最大ステップの最後の 1 手では
  差し込まない (差し戻すと回答が「最大ステップ数に到達しました」に置き換わるため)。サブエージェントには入れていない
  (報告は親が読む)。

- 差し戻しの文面は「この確認はシステムからのもので、ユーザーには見えていません。最終回答ではこの確認に触れず…」で
  終わる。実機 1 回目でモデルが差し戻しに返事をし、最終回答が「ご指摘の通り、作業リストの項目はすべて完了しています」
  で始まったので足した。

## 検証

- rag-system-dev で `cargo test --release --lib ai_chat::`: **113 passed / 0 failed** (着手前 106)。新しい 7 件:
  - `operations::create_directory_tests`: 引数の形 11 通り (調査で観測した gemma / qwen の形を含む) の書き込み先と拒否・
    確認待ちの `arguments.target` が解決後の path で `filename` が残らない・フォルダだけ / `filename` だけの拒否文・
    `read_file` / `open_original_file` / `edit_file_replace` にフォルダを渡したときの文面
  - `schema::tests`: `write_file` のスキーマに `filename` が無く、`target` と `content` が required
  - `loop_guard::tests`: 本文だけ違う呼び出しが同じ署名になる (`run_code` は別)・拒否文が前回のエラーを引き、
    拒否自体では上書きされない・数え直し・台帳が同じ種類の同じ path (か下) の成功でだけ消え、フォルダ作成では消えない・
    差し戻し文に失敗の path と未完了の todo が入る
- dev 実機 (release ビルド → `rag-backend.service` 再起動、無認証、`/api/fs/ai/chat` に POST して SSE を読んだ。
  モデルは調査と同じ `6600b5867acd` = gemma4:e4b @ gpu1。`session_id` を付けていないので会話一覧には残らない):
  - `ask`「/GemmaTest の中に、スクロールしたら月面の基地が出来上がっていくサイトを作って」→ todo_write の次に
    `write_file target: /GemmaTest/index.html` を 1 回目で送り、確認待ちで止まった。承認していないので `/GemmaTest` は空のまま。
    修正前は同じモデルが `target: /GemmaTest` + `filename: index.html` を 11 回送っていた。スキーマから `filename` が
    消えたことで、最初の形から変わった。
  - `full`「ai-write-file-check という Dir を作成しその中に…」(調査の依頼文と同じ形) → create_directory → todo_write →
    write_file × 3 (`index.html` 1,845 B / `style.css` 2,825 B / `script.js` 2,925 B) → present_files。エラー 0、112 秒。
    step 7 でモデルが todo を未着手のまま答えようとして差し戻しが働き、step 8 で todo を全部 completed にしてから答えた。
    このときの回答が「ご指摘の通り…」で始まったので、差し戻し文に上の 1 文を足した。
  - 文面を足した後に `full`「ai-write-file-check/v2 という Dir を…」→ 同じ手順で 3 ファイル、エラー 0、100 秒。
    今回はモデルが自分で todo を更新したので差し戻しは起きず、足した 1 文は実機では通っていない (単体テストのみ)。
  - 検証で作ったもの: dev の `/ai-write-file-check/` (3 ファイル) と `/ai-write-file-check/v2/` (3 ファイル)。

## 残したもの

- 調査の「同じ形の定義」→ remaining.md 36 (ほかのツールの別名引数と description。固定費と合わせて決める)。
- 調査の「分からなかったこと」(`content` だけの write_file、`status=stopped`) はトレース無効で追えないまま。
- `field_str` が `content` を trim する件は PA-119 (project-audit-fixes-2026-09-26.md) のまま。
