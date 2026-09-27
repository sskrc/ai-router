# AI チャットの write_file を小さいモデルでも通るようにする (2026-09-27)

調査: [ai-chat-write-file-args-2026-09-27.md](../../research/done/ai-chat-write-file-args-2026-09-27.md)

## 方針

- **モデルが自然に読む形を実装側で受ける**。「`target` = フォルダ + `filename` = 名前」は gemma4:e4b も
  qwen3.8 も最初に試す形で、意図は一意に読める。拒否して言い直させるより、そのまま受けた方が往復が減る。
  - 書き込み先の決定は 1 つの関数 (`write_file_destination`) にまとめ、提案時と承認後の両方で通す。
    提案時に決まった path は pending の `arguments.target` に書き戻し、`filename` は落とす
    (カードに出る path と実際に書かれる path が同じであることを、引数の形でも保証する)。
  - `filename` **だけ**のときは推測しない。ルート直下に解決して無関係な既存ファイルに当たるのが調査の原因 3。
    「target に完全な path を」と返す。`filename` が `/` から始まる完全な path ならそれを使う。
- **スキーマは 1 つの読み方しか許さない形にする**。`write_file` から `filename` を外し、`target` に
  「ファイル名まで含む完全な path」と description を付けて required にする。実装は別名として
  `filename` を受け続ける (上の寛容さはスキーマに載せない)。
  - tool 定義は毎リクエストの固定費 (chat-prompt-fixed-overhead-2026-09-22.md) なので、description は
    **場所を表す引数** (フォルダかファイルかで意味が変わるもの) にだけ付ける。今回は `write_file` と
    `move_file` の `destination` / `new_name`。
- **エラー文は直し方まで言う**。「target is a directory」のような事実だけの文は、小さいモデルが理由を
  推測で埋める。何を入れればよいかを例付きで返す。
- **繰り返し失敗ガードは「どこへ」で数える**。本文 (`content` など) を署名から外す。本文だけ書き直した
  再試行は同じ失敗になる。拒否文には前回のエラーを入れる。フォルダを作るなど**実際に何かが変わった**
  ときは数え直す (本文を外したことで、状態が変わった後の正当な再試行まで止めないため)。
  親ループとサブエージェントで同じものを使う。
- **終わっていないのに最終回答にしない**。最終回答の直前に、(a) 失敗したまま後で成功していない
  ファイル操作、(b) 作業リストの未完了項目、があれば 1 回だけ差し戻す。2 回目は受け取る
  (正直に「できなかった」と答えるモデルを延々止めない)。

やらないこと (調査の「同じ形の定義」→ remaining.md 36): `edit_file_replace` / `edit_file_lines` / `present_files` /
yt-dlp 系の別名引数の整理、その他のツールへの description 付与。今回の失敗には関わっておらず、
固定費とのかね合いを別に測ってから決める。

## 段

| # | 内容 | 原因 | 状態 |
| --- | --- | --- | --- |
| 1 | `write_file_destination` で書き込み先を決める (完全 path / フォルダ + filename / filename だけは拒否)。提案時に解決済み path を pending に書き戻し、承認後も同じ関数を通す | 1・3 | ✅ |
| 2 | エラー文: `write_file` のフォルダ指定・引数なし・既存ファイル未読、`read_file` / `open_original_file` / 編集系の「target is a directory」 | 2・3 | ✅ |
| 3 | スキーマ: `write_file` の description と `target` 必須化・`filename` を外す、`move_file` の `destination` / `new_name` に description | 1 | ✅ |
| 4 | 繰り返し失敗ガード: 本文を署名から外す・拒否文に前回のエラー・実行された操作で数え直し。親と子で共有 | 4 | ✅ |
| 5 | 最終回答前の差し戻し (失敗したままのファイル操作・未完了の作業リスト)、1 ターン 1 回 | 5 | ✅ |
| 6 | `docs/AI_Chat.md` の `write_file` 節と安全機構の節 | — | ✅ |
| 7 | 検証: dev で `cargo test --lib ai_chat::`、dev 実機 (gemma4:e4b) で調査と同じ依頼を流す | — | ✅ |

記録: [prs/ai-chat-write-file-args-2026-09-27.md](../../prs/ai-chat-write-file-args-2026-09-27.md)
