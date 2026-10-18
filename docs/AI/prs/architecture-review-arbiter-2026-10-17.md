# 足りない資源の調停役を 1 つにした (段 J3、2026-10-17)

方針: [architecture-review-2026-10-16.md](../plan/done/architecture-review-2026-10-16.md) の段 J3 (AR-42)。前の段: `architecture-review-stage-results-2026-10-17.md`。

GPU と重いメディア処理の順番待ちは、3 つの仕組みが別々の規則で分けていた。

- media_jobs の門: メモリ上にあり、優先度つき。別のプロセスには TTL 30 秒の lease で貸していた。
- task_queue のスロット: SQLite の `queue_slots` で、lease は 3600 秒。優先度は無く、チャットの優先 (`priority:<group>`) と譲った印 (`yield:<group>`) は同じ表の別の行だった。
- 高解像度化 (realesrgan): 自前のセマフォだけで動いた。

どれにも乗らない利用者もいた。

- 高解像度化は、キャプションの段が gpu1 を持っている間も同じ GPU に載った。「同じグループの 2 つは同時に載らない」という gpu_group の規則が守られなかった。
- 変換の ffmpeg は CUDA・NVENC を使うのに、GPU のどこにも数えられなかった。
- Whisper サービスの ffmpeg は、そのプロセス自身の門で数えられた。サービスは AI トークンしか持たず、バックエンドの門を借りられなかった。
- 門の混み具合 (`MediaJobGate::snapshot`) を出す所は無かった。
- ダッシュボードの「チャット優先中」は、`priority:gpu` という既定には無いグループの名前を見ていた。

## 変えたこと

### 調停役 (`common::arbiter`)

- 調停役を 1 つにした。資源は GPU のグループ (`gpu.rs`) とメディアの実行枠 (`media.rs`、もとの media_jobs) の 2 つで、プロセスに 1 つ (`arbiter()`)。
- GPU のグループの規則 (`GpuGroups`):
  - モデルを載せる仕事はグループを 1 つずつ持つ (exclusive)。待つ順はクラス (`LeaseClass`: Interactive > UserJob > Batch)、同じクラスなら来た順。
  - 並べたグループのうち最初に空いているものを渡し、どれも空いていなければ返却で起きて待つ。待つのをやめた要求は列から抜ける (接続が切れたときも)。
  - 別のプロセスの持ち分は lease (`renew` で延ばす) で、延ばされなければ消える。バックエンドが再起動して忘れた持ち分は、空いていれば `renew` で取り直す。
  - 横で使う分 (NVENC) は shared で、数えるだけで待たない。
  - チャットの要求 (`claim_interactive`) があるあいだは新しく貸さない。持ち主は次の区切りで止まって「譲った」印を付け、チャットはそれを待つ (`wait_yielded`)。要求の終わりは余韻 (`AI_CHAT_GPU_PRIORITY_LINGER_SECONDS`) の後で、止まった持ち主はそれをサーバーで待つ (`wait_claims_over`)。
  - チャットの要求の方針 (`InteractivePolicy`) も調停役が持つ: スイッチ (`AI_CHAT_GPU_PRIORITY`) と、10 分続いたら 1 分休む規則 (SR-68)。チャットの側に残したのは、1 人の入力の通知の間隔だけ。
- メディアの実行枠は、もとの門の規則のまま (変換 > サムネイル > プレビュー > インデックス、変換は枠の半分まで)。
- この機械の GPU のグループ (`local_group`) は、ループバックの AI サービスのグループにした。AI サービスが別のノードなら、この機械だけのグループ (`local`) になる。アプリが設定を読む関数を一度渡し、エンドポイントの表の編集に従う。
- 別のプロセス向けのプロトコルは `protocol.rs` にまとめた: パスの定数 (`/api/v1/worker/arbiter/...`)・要求の型・`GpuClient` トレイト。実装はバックエンドの `GpuGroups` と、インデックスのワーカーの `BackendClient` (HTTP) の 2 つ。番人 `the_paths_are_written_here_only` で、パスの文字列はこのファイルの外に書けない。

### 消したもの

- task_queue のスロット: `queue_slots` の表、ストアの `acquire_slot`・`release_slot`・`set_group_priority`・`clear_group_priority`・`group_priority_active`・`group_slot_count`・`slot_free`。
- キューのプロトコルのスロット・優先・譲った印 (`tasks/slots/*`・`tasks/priority`・`tasks/gpu-yield`)。キューの `wait` の `free_groups`。
- media-jobs のルート (`/api/v1/worker/media-jobs/*`) は、調停役のルート (`api/arbiter.rs`) に置き換えた。

### 借り手

- インデックスのワーカー:
  - グループは調停役から借りる (`take_group`)。持ち分の lease は 300 秒で、`LeaseKeeper` が 120 秒ごとに延ばす。
  - 始めるときに、前の回の持ち分を返す (`release_holder`)。
  - チャットの要求の間は止まり、サーバーで要求の終わりを待つ。
  - アイドルの待ちは、キューの `wait` と調停役の `wait_free` を同時に送り、先に答えた方で起きる。どちらも何も取らないので、もう一方は捨ててよい。
- 写真のインデックス: 同じ `GpuClient` を、プロセスの中の調停役に対して使う。
- チャット: ターンの要求・入力中の待機・バッチが譲るのを待つこと・文字起こしのツールが方針の外でグループを持つこと (Interactive) は、どれも調停役を通る。
- 高解像度化: realesrgan を GPU で走らせる間、この機械のグループを UserJob で持つ。待つ間、ジョブは「waiting for the GPU」と出す。CPU に落とす試行は持たない。ジョブの数の上限 (`AI_IMAGE_UPSCALE_MAX_WORKERS`) は、利用者のジョブの枠組み (段 J8) まで残る。
- 変換: ハードウェアのデコードと NVENC のエンコードの間、この機械のグループを shared で使う。
- Whisper サービス: 自分の実行枠を持たない。
  - 呼び手が、バックエンドの実行枠の中で音声を 16 kHz モノラルの FLAC に切り出して送る。チャットはもとからそうしていた。インデックスのワーカーも、動画をそのまま送るのをやめて Index のクラスで切り出すようにした。
  - サービスがするのは、その FLAC のデコードだけになった。

### 見えるもの

- 管理画面の処理キュー (`GET /api/fs/tasks/status`) は、調停役の様子を `resources` で返す: グループの持ち主・クラス・譲ったか・待っている数・チャットの要求、実行枠の使用中と待ちの数 (クラスごと)。
- ダッシュボードはそれを読み、実行枠の混み具合を見出しに出す (`dashboard.queueMonitor.mediaPool`)。型は `types/arbiter.generated.ts` で、`ArbiterSnapshot` から ts-rs で作る (試験 `the_frontend_types_are_generated_from_the_snapshot`)。
- 仕事の配り方の使い分け (耐久の仕事・ファイルの後始末・利用者のジョブ・足りない資源・取りこぼしの回収) を docs/architecture.md の表にした。

## 確かめたこと

- 全体の試験 (Rust 1538 件)・clippy・フロントの tsc と eslint が通った。足した試験は次のとおり。
  - グループの持ち主は 1 つで、並べたうち最初に空いたものを渡す。返却で待つ要求に渡る。
  - クラスの高い要求が先になる。待つのをやめた要求は列から抜ける。
  - チャットの要求の間は新しく貸さない。譲った印でチャットが進み、要求の終わりでバッチが続く。
  - 延ばされない持ち分は消え、再起動の後は `renew` で取り直せる。shared は待たない。
  - SR-68 の休みの規則 (チャットの側から移した試験)。この機械のグループの選び方。
  - 文字起こしのツールは、方針が off ならバッチと同じようにグループを持つ。
- dev に入れて確かめた (`queue_slots` は dev の DB から落とした。控えは `metadata.db.bak-j3-2026-10-17`)。
  - 動画と写真を置き、処理キューの `resources` を 2 秒ごとに見た。
    - キャプションの段が gpu1 を `batch` で持っているときに高解像度化を始めた。ジョブは「waiting for the GPU」で待ち、グループの待ちは 1 になった (前は同じ GPU に載っていた)。
    - キャプションの段が返した 23:19:38 に、高解像度化が `user_job` で gpu1 を取った。待っていたバッチより先で、3 秒で終わった。
    - 返した直後の 23:19:42 に、写真のインデックスが gpu1 を取った (空きを待っていて、返却で起きた)。そのフレームの切り出しで、実行枠が 1 つ使われた。
    - 続いてインデックスのワーカーが、次の段で gpu1 を取った。
    - 終わった後は、どのグループにも持ち主がいなかった。
  - 動画の文字起こしは、インデックスのワーカーが FLAC に切り出して Whisper サービスに送り、文字起こしの単位ができた。動画と写真の `rag_index_state` は `ok`、写真の行は `ready` になった。
  - 入力中の通知 (`POST /api/fs/ai/chat/activity`) で、gpu1 に `chat_claimed` が立った。
  - ダッシュボードの処理キューの見出しに、実行枠の混み具合 (「メディア処理 0/6 (待ち 0)」) が出た (CDP で撮った)。
- チャットのターンがバッチを止めるところ (譲った印と再開) は、試験で確かめ、dev では見ていない (長いバッチの最中にチャットを送ることをしていない)。
