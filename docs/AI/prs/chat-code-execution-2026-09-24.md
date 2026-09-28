# チャットのコード実行 (run_code) を入れた (2026-09-24)

方針: [plan/done/chat-code-execution-2026-09-24.md](../plan/done/chat-code-execution-2026-09-24.md)。
調査: [research/done/chat-code-execution-2026-09-23.md](../research/done/chat-code-execution-2026-09-23.md)。
3 案のうち **B (サーバー側コンテナ)**。ユーザー指示「書き込みには何らかの制限が必要である」。

## 入ったもの

`run_code` ツール 1 本。モデルが Python を書き、バックエンドが使い捨てコンテナで走らせ、
stdout と生成した図を返す。計算・集計・作図を暗算ではなく実行で確かめられる。

| 置き場 | 役割 |
| --- | --- |
| `deploy/code-sandbox/Dockerfile` | 実行する像 (python:3.13-slim + numpy/pandas/matplotlib/pillow + Noto CJK) |
| `common/code_sandbox.rs` | 隔離と実行そのもの。ai_chat から独立 |
| `ai_chat/run_code.rs` | このシステム固有の部分 — ACL・図の置き場・書き戻し |
| `async-setup.sh` | `ensure_code_sandbox_image` と settings_table 11 行 |

## 隔離

緩める口は用意していない。`common/code_sandbox.rs` が毎回すべて付ける。

```
--network none --read-only --user 65534:65534 --cap-drop ALL
--security-opt no-new-privileges --pids-limit N --memory Mm --memory-swap Mm
--cpus C --tmpfs /tmp:rw,noexec,nosuid,size=Xm
```

`--memory-swap` を `--memory` と同値に固定しているのは、省くと docker が swap を
無制限に許し、メモリ上限がディスクを叩く上限に化けるため。
`--cpus` は文字列としてコマンドラインに載るので、数値の形をしたものだけを通す
(`sanitized_cpus`)。

## 書き込みの制限

| 層 | 制限 |
| --- | --- |
| コンテナの中 | rootfs は読み取り専用。書けるのはサイズ付き tmpfs の `/tmp` と作業ディレクトリの bind mount だけ |
| 出力の量 | 件数と総バイトに上限。超えた分は捨てて「捨てた」と報告する |
| 出力の名前 | `file_name()` で正規化し、空・ドットファイル・制御文字・128 バイト超を弾く |
| 入力 | バックエンドが `check_visible` を通して複製したコピーを `:ro` で渡す。storage そのものは見えない |
| storage への書き戻し | 既定で不可 (`FS_CODE_SANDBOX_SAVE_ENABLED=false`)。有効でも `save_outputs` を明示したときだけで、必ず確認待ち操作 (`kind=code_sandbox_save`)。書くのはバックエンドで、`check_writable` を通る場所へ、同名上書き禁止 |
| 機能ごと | `code_sandbox_enabled` が false なら `run_code` はツール定義に出ない |

承認側 (`execute_code_sandbox_save`) は operation に載っている情報を信じず、
`get_attachment(id, uid)` を引き直す。この問い合わせは会話の所有者が一致する行しか
返さないので、他人の添付 id を混ぜた再送は空振りする。

## 図の置き場 — trace には入れられない

`ai_chat_store.rs` の `MAX_JSON_CHARS` は 512KB で、**超えた JSON 列は切り詰めではなく
列ごと捨てられる**。base64 の PNG を trace に載せると、1 枚でそのターンの trace が
丸ごと消える。そこで図は `ai_chat_attachments` に入れ、trace には id だけを置く。

これで会話のカスケード削除・孤児掃除・`GET /ai/chat/attachments/:id` の uid 検査に
そのまま乗り、リロードしても図が残る。ビジョン対応モデルには `llm_images` で
base64 を直接渡す (SSE には出ない既存の口)。

SVG は図として扱わない。添付エンドポイントは SVG を `application/octet-stream` で
返す (自オリジンのインライン SVG はスクリプトなので)。`<img>` を向けても何も出ない。

## 作業ディレクトリは 1 つ

最初は `/workspace/in` を読み取り専用、`/workspace/out` を書き込み用に分けていた。
読むと筋が通っているが、実機で壊れた。モデルは `pd.read_csv("売上.csv")` と
`plt.savefig("chart.png")` のようにファイル名だけを書くので、ディレクトリが 2 つあると
**どちらか片方しか当たらない**。実際 dev のモデルは入力を相対パスで開こうとして
FileNotFoundError を踏み、リトライを重ねた末に「技術的な制約によりグラフの画像出力は
不可能です」と結論して表だけ返した。

いまは 1 つ (`/workspace`) で、入力もコードも成果物も同じ場所にある。
成果物の回収からは `__main__.py` と渡した入力と同じ名前を除く — ユーザーの CSV が
新しい成果物として出てきて、保存しようとして自分自身の隣に書く、という形を避けるため。
変更した入力を返したいときは別名で保存する。

## 図は 1 枚だけ描く

図を `ai_chat_attachments` に入れると、UI はそれを**メッセージの添付カード**としても
描く。実画面で見たら同じグラフが 2 回出ていた — 吹き出しの頭にカード、その下の
`run_code` ブロックの中にもう 1 枚。`attachmentsToShow` で trace の `figures` に
ある id をカードから外し、コードと標準出力の隣という文脈のある側だけを残した。
ユーザーが自分で付けた添付はそのまま。

## 引っかかった 2 つ

**matplotlib は `/etc/matplotlibrc` を読まない。** 黙って読むのは mpl-data の中か
`MPLCONFIGDIR` 配下だけで、`MATPLOTLIBRC` を明示しないと CJK フォントを入れても
日本語ラベルが豆腐のままになる。像で `ENV MATPLOTLIBRC=/etc/matplotlibrc` を指定した。

**ファイル名の ASCII 制限は害が大きい。** 最初は出力名を英数と一部記号だけに
絞っていたが、それだと `売上.png` が黙って捨てられ、「実行は成功したのに何も出ない」
という一番わかりにくい壊れ方になる。`file_name()` が traversal を落とすので、
残りは空・ドットファイル・制御文字・長すぎる名前だけを弾けばよい。

## 設定

UI トグルは `code_sandbox_enabled` の 1 つだけ (既定オフ。docker と像が要るので、
入れたてのインスタンスが必ず失敗するツールをモデルに見せないため)。
上限値は settings_table + `common/env.rs` の env のみ:
`FS_CODE_SANDBOX_{IMAGE,TIMEOUT_SECS,MEMORY_MB,CPUS,PIDS,TMPFS_MB,MAX_OUTPUT_FILES,MAX_OUTPUT_BYTES,MAX_INPUT_BYTES,SAVE_ENABLED}`。

## 検証

`cargo test --lib` 454 件通過 (うち `code_sandbox` 9 件)。docker と像がある機械では
本物のコンテナを起動する 3 件が動き、無い機械では理由を出して飛ばす
(`logging.rs` の console 出力許可リストに 3 行追加した)。dev コンテナでの結果:

| 確認 | 結果 |
| --- | --- |
| 計算し、日本語名の PNG を描く | 通過 |
| `input_files` を `/workspace/in` から読む | 通過 |
| `/workspace/../` への書き込み | OSError (ワークスペース以外は読み取り専用) |
| `__main__.py` と入力ファイルを成果物として返さない | 通過 |
| ネットワーク接続 | 届かない |
| 無限ループ | タイムアウトで打ち切り |

実機のチャット (無認証 dev / gemma4:e4b) で 1 ターン:
`run_code` がツール一覧 24 本に出て、モデルが呼び、1,273 ms で二乗和 338,350 を返し、
PNG を生成。`/ai/chat/attachments/<id>` が `image/png` + `inline` で返し、日本語ラベルの
折れ線グラフが描けている。会話を読み直しても trace に `figures` が残る。

`input_files` と `save_outputs` も 1 ターンで確認した。storage の `売上.csv` を
ファイル名だけで読み (`pd.read_csv('売上.csv')`)、`売上グラフ.png` を保存 →
確認待ち操作 `code_sandbox_save` が「/code-sandbox-verify に 1 件保存します」の
プレビュー付きで返り、`/ai/operations/execute` で `/code-sandbox-verify/売上グラフ.png`
として入った (uid 1000 所有、31,840 bytes、CSV の値と一致する日本語ラベルの棒グラフ)。
途中で 2 回失敗しているが、traceback がモデルに返り自分で直している。

実画面 (headless Chrome + CDP) でパネルも確認した。`run_code` ブロックは既定で開いて
いて、コードは折りたたみ、標準出力と図はそのまま出る。図は 1 枚だけ。

`scripts/check-settings-registry.sh` (a)(b)(c) すべて OK。
`tsc --noEmit` 通過、`eslint` エラー 0、`vitest` 577 件通過。

## やらなかったこと

- 非同期ジョブ化。実行は数十秒で打ち切るのでターン内同期で足りる
- GPU の受け渡し
- Python 以外の言語 (像を増やせば足せる)
