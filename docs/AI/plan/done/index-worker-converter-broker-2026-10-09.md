# 索引ワーカーの子を変換の仲介で動かす (SC-18) の方針 (2026-10-09)

調査: [security-review-2026-10-07.md](../../research/open/security-review-2026-10-07.md) の SC-18。
元の計画: [security-review-fixes-2026-10-07.md](../open/security-review-fixes-2026-10-07.md) の段 9 の SC-18 (規模 L なので、「決めること 3」のとおりここに切り出した。結果は元の計画の SC-18 の行に書く)。

## 何を直すか

索引ワーカー (rag-index) と文字起こしサービス (rag-whisper、rag-ai) は root でないので、変換器 (`common/converter.rs`) は「替わる先が無い」として自分と同じ利用者で動かす。pdftotext と soffice は変換器を通らず、`contained` で環境を空にするだけ。どれも細工したファイルを読むのに、乗っ取られると次のものに届く。

- 同じ利用者の後の子 (dump 可) と、子孫 (残っていれば)
- 書ける HOME (`/var/lib/rag-index`) と作業場所 (`data/tmp/index`)。再起動の後も残る
- 後から索引される他の利用者の文書の写しと、その抽出結果 (索引を汚す)

## 決めたこと

決めること 3 の推奨 (変換の仲介。root の小さなサービスが記述子を受け取り、SO_PEERCRED で rag-index と rag-ai だけを通す) を、**systemd のソケット起動**で作る。root で動く新しいコードは書かない。

- `rag-convert.socket` (`/run/rag-convert.sock`、`Accept=yes`) が接続ごとに `rag-convert@.service` を 1 つ起動する。その実体は小さなバイナリ `rag_convert_run`。
  - 実行ごとに新しい uid (`DynamicUser=yes`)、空のネットワーク (`PrivateNetwork=yes`)、自分だけの /tmp、書けないシステム (`ProtectSystem=strict`)、データディレクトリとストレージは見えない (`ai_unit_hide_lines` と同じ)。
  - タスク数・メモリ・実行時間の上限はユニットに書く。終わると systemd が cgroup ごと消すので、子孫は残らない。
  - root が uid を替えるのは systemd (PID 1) で、索引ワーカーに CAP_SETUID は要らない。
- `rag_convert_run` は、接続の相手を SO_PEERCRED で確かめ (引数の `--clients` に書いた利用者だけ)、要求 (JSON) と記述子 (SCM_RIGHTS) を受け取り、決まったプログラム (ffmpeg・ffprobe・pdftotext・soffice) だけを起動する。終わったら終了の状態を返す。相手が接続を切ったらプロセスグループごと殺す。
- 呼ぶ側は変えない。`Converter` が、root でないプロセスで仲介を求められているとき (`converter::use_broker()` を索引ワーカーと文字起こしサービスが起動時に呼ぶ) は、ソケット越しに同じ要求を送る。
  - 記述子の番号は、仲介の側で同じ番号に置く。呼ぶ側は 100 から順に振った番号を返し、引数 (`-fd N`) はそのまま使える。
  - stdout と stderr は呼ぶ側が作ったパイプを渡す。上限 (SC-14) と期限は呼ぶ側の読み手がそのまま効かせる。
  - ソケットが無いときは何も起動しない (root で変換の利用者が無いときと同じ)。黙って元の動きに戻すと、この修正が無言で外れるため。
- pdftotext と soffice も `Converter` を通す。pdftotext は stdin から読む (`-`)。soffice は作業場所への写し (`copy_in`) と `--cat` (テキストを stdout へ) にする。`--convert-to txt:Text` と同じフィルタで、xls のように変換できない形式も同じに失敗する (dev で確かめた)。
- whisper.cpp は GPU を使うので rag-index のまま (決めること 3)。入力はすでに ffmpeg で作った WAV だけ。

### 推奨の文との違い

推奨の文は「root で動く小さなサービスが…2 の Converter で動かして」。バックエンド (root) の中に仲介を置くと、要求の解析が root のコードになり、変換器の cgroup をバックエンドの変換と分け合う (索引ワーカーが乗っ取られると、バックエンドのサムネイルを止められる)。systemd のソケット起動なら、root で動く新しいコードは無く、実行ごとの uid・空のネットワーク・cgroup ごとの片付けを systemd が持つ。実行ごとの uid と空の netns という「2」の中身は同じ。

## 段

| 段 | 内容 | 状態 |
| --- | --- | --- |
| 1 | pdftotext と soffice を `Converter` に移す (stdin・`copy_in`+`--cat`)。`run_extraction_command` を消す。テスト (pdftotext と soffice が今と同じ文を返す) | ✅ soffice には `-env:UserInstallation=file://$HOME/profile` も渡す。プールの uid は passwd に無く、soffice が自分で HOME を引くと「User installation could not be completed」で止まるか固まる (dev で確かめた) |
| 2 | `rag_convert_run`: 相手の確認・要求の読み取り・記述子の配置・起動・切断で殺す・終了の状態。テスト (socketpair で、知らない相手は断る・決まったプログラムだけ・記述子が同じ番号に来る・切ると殺す) | ✅ `common/convert_broker.rs` の `serve` と `bin/rag_convert_run.rs`。テストは socketpair でなく、一時ソケットで接続ごとにスレッドで `serve` を回す (systemd の `Accept=yes` と同じ形)。断るときも要求を読み切ってから答える (先に閉じると、送り途中の呼び手には EPIPE しか見えない)。終わった子は刈り取る前にグループを殺す (刈り取った後だと、その番号が別のグループに渡りうる) |
| 3 | 呼ぶ側: `Converter` の仲介の形 (`use_broker`)、パイプ、取り消し。索引ワーカーと文字起こしサービスの起動で呼ぶ。テスト (同じプロセスの中の仲介を相手に、ffmpeg・pdftotext・soffice が通る) | ✅ 仲介に渡らない手 (`stdin`/`stdout`/`stderr` に呼び手の Stdio、共有の作業場所、ネットワーク付き) は、その実行を失敗にする。環境は、ここで変換器に渡す変数のうち `LD_` で始まらないものだけを送る。ffmpeg と ffprobe の入力の守り (`-fd 100`) と、ソースを読む 2 つの検査の除外に仲介を足した |
| 4 | セットアップ: ソケットとテンプレートのユニット、索引ワーカーと文字起こしサービスのユニットからの依存、AI ノードでも書く。設定の表 | ✅ 新しい設定は作らず、1 回ごとの `TasksMax`・`MemoryMax` に `FS_CONVERTER_TASKS_MAX`・`FS_CONVERTER_MEMORY_MAX` を使う (説明に足した)。同時の実行は `MaxConnections=32`。AI ノードでは `--clients` が rag-ai だけで、`rag_convert_run` も単体ビルドする。ソケットは 0666 (誰でもつなげるが、実行が相手を確かめ、実行で得るものはローカルの利用者がすでに持つものより少ない) |
| 5 | dev で確かめる: ユニットを入れ、rag-index 相当の利用者から PDF・doc・動画のフレーム・WAV を通し、子が実行ごとの uid・空のネットワークで動き、データディレクトリが見えないことを見る | ✅ 下の「結果」。同時の実行が 1 つの uid を分け合うと分かり、`User=rag-convert-run` と `PrivatePIDs=yes` を足した |

## 結果 (2026-10-09)

全部の段を入れた。記録は [security-review-fixes-2026-10-07.md](../../prs/security-review-fixes-2026-10-07.md) の段 9 の SC-18。

dev (rag-system-dev) に、セットアップが書くのと同じ 2 つのユニットを入れ、rag-index から Python の小さなクライアント (同じフレームと SCM_RIGHTS) で確かめた。

- pdftotext (stdin)・soffice (写しと `--cat`)・ffprobe・ffmpeg (フレームを stdout へ、WAV を記述子 101 へ) が通り、`sh` は断られた。nobody と root からの接続は「may not use」で断られた。
- 動いている ffmpeg は動的な uid で、NoNewPrivs=1、自分だけのネットワーク (lo だけ)、自分だけの /tmp。`/srv/rag-data` と `/mnt` は空で、`/var/lib/rag-index` は無く、`/` は読み取り専用。
- 呼び手が切ると、ffmpeg もユニットも残らなかった。

確かめる中で 1 つ設計を直した。`DynamicUser=yes` だけだと、動的な利用者の名前はユニットの前置き (`rag-convert`) になり、同時に動く実行は 1 つの uid を分け合う (dev で 2 本同時に流して同じ uid を見た)。しかも本番にはバックエンドの変換器の静的な利用者 `rag-convert` があり、systemd は同じ名前の静的な利用者を動的なものより先に使う。実行ごとの名前は、利用者名の 31 文字に収まらない (インスタンス名が接続の番号・pid・uid を持つ)。そこで、

- `User=rag-convert-run` で名前を分けた (バックエンドの変換器の利用者と重ならない)。
- `PrivatePIDs=yes` で実行ごとに PID 名前空間を分けた。同時の実行は互いのプロセスを見られず、シグナルも ptrace も届かない (dev で、それぞれから見える pid が自分の 3 つだけなのを確かめた)。書けて残る場所は無い (ProtectSystem=strict・PrivateTmp・PrivateDevices・PrivateIPC) ので、uid を分け合っても、前の実行のものは後の実行に残らない。

