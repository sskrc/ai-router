# sskrc/ai-router#7〜#15 (自動の監査が出した Issue) を今のコードで見た事実 (2026-11-24)

> **済み (2026-11-30)。** ここから出た修正は全部入った ([issue-audit-fixes-2026-11-24.md](../../prs/issue-audit-fixes-2026-11-24.md))。#12・#13 の残りの 4 項目は [issue-audit-fixes-remaining-2026-11-24.md](../../plan/done/issue-audit-fixes-remaining-2026-11-24.md) で、3 つを入れ (#16・#17・#19)、1 つ (#18) は行わないと決めた。

2026-11-24 に、自動の監査 (HEAD `c9bf2c9`) が Issue を 9 つ立てた (#7〜#15)。利用者の頼みは「Issue に書いてあることが本当に正しいか、本当に実装したほうが良いかを確かめて、ちゃんとしているものだけ実装する。意味のないもの・直したものは Issue を閉じる」。

ここには、項目ごとに**コードを読んで確かめた事実**と、その見方 (正しい・一部正しい・誤り・済み) を書く。どう扱うか (直す・行わない) は方針 [issue-audit-fixes-2026-11-24.md](../../plan/done/issue-audit-fixes-2026-11-24.md) に、変えたことは記録 [issue-audit-fixes-2026-11-24.md](../../prs/issue-audit-fixes-2026-11-24.md) に書く。

行番号は `c9bf2c9` のもの。Issue の行番号は古いところがあり、ここでは実物の行を書いた。

## 前提になる事実

- **ai-worker・whisper・embedding の口に届くのは root (= AI-Router) だけ。** どれも `127.0.0.1` で待ち (`apps/ai-worker/main.py:662`)、`setup/container/90-loopback-guard.sh:266-268` の nftables が `meta skuid != { 0 } reject` で root 以外の接続を断る。利用者の要求は、ルーターの上限 (画像 1 枚 64 MiB・1 回 32 枚・128 MiB、`router/src/vision_api.rs`。HEIC/AVIF は断る、`sniff.rs`。OCR の `device` の検査、`vision_api.rs:62-71`) を通ってから届く。
- **ルーターは 127.0.0.1 で待ち、つなげるのは root と caddy だけ** (`92-ai-router.sh:122`・`90-loopback-guard.sh:249-254`)。外からは Caddy を通る。
- **ホスト側の段は全部 `run_timed_step` (`setup/lib/common.sh:42`、`if "$@"; then`) の中で走る。** そのため段の中と非同期の仕事の中では errexit が効かない。`cmd_apply_config` のように最上位から直に呼ぶものでは効く。
- `apps/backend-rs/core/` は RAG-System の `rag-core` の写しで、`llm-wire` は RAG-System へ tarball で渡す。`core` 自体は渡さない (`scripts/pack-crates.sh` は contract・router/client・llm-wire)。

## #7 認証のたびに全トークンを読み、全部の方針を JSON として読む

| 項目 | 事実 | 見方 |
| --- | --- | --- |
| 全行を読む | `router/src/tokens.rs:198-210` は `db.with(all)` で全行を読む。`record_of` (`:80`) が行ごとに `Policy` を JSON として読む | 正しい |
| 1 つの Mutex | `db.rs:24-26` `Arc<parking_lot::Mutex<Connection>>`。呼び手 (`api.rs:211`) は `db.run` (spawn_blocking) を通すので、非同期の worker は止めない | 正しい |
| 遅くなる | トークンは手で作るものと、セットアップが作る `AI_ROUTER_APP_TOKENS` だけで、数十行。1 要求あたり数 µs。`Call::begin` も毎回 `endpoints::load` (表全体と JSON) を同じ Mutex の下で読むので、トークンだけ直しても全体の姿は変わらない | 実害はほぼ無い |
| 案 1: hash に索引 | `schema.sql:13` が `hash TEXT NOT NULL UNIQUE` で、SQLite は UNIQUE に自動で索引を張る。`CREATE INDEX` を足すと、`ensure_schema` (`db.rs:113-127`) が既存の DB を `SchemaMismatch` で断る (移行のコードは書かない決まり) | 済み (索引はもうある)・足すと壊れる |
| 案 2: 読んだものを覚える | 管理の CLI は別のプロセスで、同じファイルに書く (`db.rs:3-5`「失効は次の要求で効く」)。プロセスの中で覚えると、CLI の失効が見えない | 誤り (危ない) |
| 全行を比べる理由 | `tokens.rs:194-197` の注釈・`prs/ai-router-skeleton-2026-11-01.md`・`research/done/ai-router-security-review-2026-11-01.md` が、「全行を定数時間で比べてから失効を見る」を決めとして書いている | 決めごと |

## #8 Rust のバックエンド: 認可・速さの制限・SSRF・DoS

| 項目 | 事実 | 見方 |
| --- | --- | --- |
| 8.1 流す音声で同時数の枠が早く外れる | `Call` (`calls.rs:70-81`) はトークンの同時数の枠 `_permit` と窓の枠 `window` を持つ。`audio_api.rs` の文字起こし (`:139-164`) と読み上げ (`:444-468`) は、流す道で `turn` (行の席) だけを `tokio::spawn` へ渡し、`call` はハンドラが返ったときに落ちる。`completion.rs:465,537-539` (`Held`) と `job_api/stream.rs:51` は流し終わるまで持つ。「無制限」は言い過ぎで、`engage` で取る行の席 (`max_parallel`) は流し終わるまで持つので、走る数の上限は、トークンの `concurrency` の代わりに行の席の数になる | 一部正しい (仕組みは正しい) |
| 8.2a 探索の URL の IPv4 写像 | `admin.rs:382` の IPv6 の分岐は `fe80::/10` だけを見て、`[::ffff:169.254.169.254]` を通す。管理者だけの道 (`admin_only`)。Caddy は公開の口で `/admin` を 404 にする | 正しい (重さは低い) |
| 8.2b 行の URL の検査 | `core/src/config.rs:451-479` は scheme・利用者名・? と #・リンクローカルを見ない。行の URL は管理者がどこへでも向けてよいもので、生きているかの `GET` はどのみちそこへ行く (`prs/admin-models-discover-unload-2026-11-16.md` が残る危うさとして書いている) | 事実は正しい・決めごと |
| 8.3 `/v1/dialogue` が許可を見る前に upgrade する | `dialogue.rs:73-78`。モジュールの注釈 (`:5`, `:21-23`)・クライアント (`router/client/src/dialogue.rs:343`)・試験 (`dialogue/tests.rs:99-121`) が「先に upgrade し、許されていないことは WebSocket の `not_allowed` で言う」を約束にしている。トークンが無い・違うものは upgrade の前に 401 | 事実は正しい・決めごと (変えると約束が変わる) |
| 8.4 whisper_service の欄を上限なしで読む | `core/src/whisper_service/mod.rs:513-548` は `field.text()`。ただし `127.0.0.1` で待ち、呼べるのは root (ルーター) だけ。ルーターは欄を 64 KiB で切ってから送る (`upload_guard.rs` `MAX_TEXT_FIELD`)。拡張子は `Path::extension` で、`/` は入らない | 事実は正しい・届かない |
| 8.5a `X-Forwarded-For` の 2 つ目 | `api.rs:178-185` は、相手が loopback のときだけ XFF を読み、最後の要素を取る。ルーターにつなげるのは root と caddy だけで、Caddy は `trusted_proxies` を持たない (`80-caddy.sh:44-49`)。「2 つ目を足すプロキシ」は置いていない | 誤り (今の構成では起きない) |
| 8.5b `auth_failures` が膨らむ | `limits.rs:117-128` は、4,096 を超えると 1 分より古いものだけを消す。1 分の間に多くのアドレスから断られると増え続ける。さらに、4,096 を超えた新しいものが 1 分の間にあると、断るたびに表の全部を `retain` で回す (Issue が書いていない、CPU の増幅) | 正しい |
| 8.6a `forward_wav_piece` の `header_buf` | `tts_wrapper::speech_stream` (`core/src/ai_service_client/tts_wrapper.rs:517-566`) が流れ全体を `SPEECH_MAX_BYTES` で切り、頭 44 バイトを検査する | 済み |
| 8.6b `reqwest::Error` の URL | `core/src/http.rs:271`・`llm-wire/src/http.rs:168,208` が `error.to_string()` で、URL (行の URL に利用者名・パスワードがあればそれも) が状態と記録に出る。ほかの所 (`search.rs`・`heavy.rs`・`tts_wrapper.rs`) は `without_url()` を使う | 正しい |
| 8.6c embeddings が JSON を読んでから許可を見る | `router/src/embeddings.rs:180-188`。16 MiB の本文はハンドラの前にもう読まれているので、省けるのは JSON を読む CPU だけ | 正しい (小さい) |
| 8.6d 窓の更新・閉じるに `check_rate` | `window_api.rs:173-186` は自分の窓の表を O(1) で触るだけ。窓は 20 秒ごとに更新する約束 (`docs/ai-router.md`) で、速さの制限に数えると正しい使い手が窓を失う | 誤り (入れると害) |

## #9 Rust のバックエンド: 桁あふれ・止まる I/O・接続

| 項目 | 事実 | 見方 |
| --- | --- | --- |
| 9.1 `Demand::score` の桁あふれ | `windows.rs:173-176` の `1 + pending` と `oldest_age_seconds + 経過` は、`POST /v1/windows` の値 (`window_api.rs:39-41`、検査なし) で `u64::MAX` になりうる。release は `overflow-checks` 無しで wrap し `ln(0) = -inf`、debug と試験では panic。順番は先に `served` で決まり、`score` は同じトークンの中の順だけなので、困るのは送った本人 | 正しい (High は言い過ぎ) |
| 9.2 async の中の `std::fs` | `upscale.rs:404` (`make`) の `copy_out` は、拡大した PNG (既定の上限 1 GiB) を同期でコピーする。ほかは小さい: `upscale.rs:209` (8〜64 MiB)・`video_job.rs:183-197` (8 MiB 以下)・`job_runner.rs` (stat と 256 KiB 以下の書き込み)・`files.rs` の `spool` (mkdir と open)・`triposr.rs`・`yue2_turbo.rs` (open 1 回)・`whisper_service` (ヘッダーだけ、別のプロセス) | 1 か所だけ意味がある |
| 9.3 haru の IPv6 でポートの無い URL | `core/src/ai_service_client/haru_server.rs:143-150` は `authority.contains(':')` でポートの有無を見るので、`http://[::1]` は `[::1]` のまま `TcpStream::connect` に渡って失敗する。`user:pass@host` も「ポートあり」と取る | 正しい (起きにくい) |
| 9.4a llm-wire の `std::sync::Mutex` | どの所も毒を `if let Ok` で読み飛ばす。速さは変わらない。`ollama::PullRegistry` は `pub type` で、RAG-System へ渡す API が変わる | 入れ替えは意味が無い |
| 9.4b `remembered_answer` の掃除 | `llm.rs:694-707` は `remembered` (`:719-722`) にある `len() > 64` の掃除を持たない。同じ表を、呼び手の `props()` が毎回先に `remembered` で掃除するので、実際には膨らまない | 一貫性だけ |
| 9.4c `Hold::grow` の戻し | `files.rs:136-142` は足してから `Busy` を返すが、ただ 1 つの呼び手 (`inputs.rs:91`) が `?` ですぐ `Hold` を落とし、`Drop` (`:147-161`) が同じ量を引く | 見える害は無い |

## #10 ai-worker: 上限・DoS・プロセスの守り

| 項目 | 事実 | 見方 |
| --- | --- | --- |
| 10.1 アップロードの上限 | `main.py:136-138` は全部を読む・`post_separate` の `Content-Length` の検査は、ルーターが chunked で送るので効かない。ただし届くのはルーターだけで、ルーターが枚数と大きさを切る。分離の WAV はルーターが作り、20 分 (約 212 MB) まで | 事実は正しい・ルーターが済ませている |
| 10.2 分離のエンジンの子が dumpable | `separator_engine.py` は `forbid_inspection()` を呼ばない。ふつうの execve で dumpable は 1 に戻ることを、このホストで確かめた。`PrivatePIDs`・`ProtectProc=invisible` で他のユニットからは見えず、残る道はクラッシュ時のコア | 正しい (重さは低い) |
| 10.3 展開爆弾 | OCR の `cv2.imread` (`ocr_worker.py:448`) は OpenCV の既定の大きな上限まで展開する。Pillow は既定の `MAX_IMAGE_PIXELS` (約 8,950 万画素で警告・約 1 億 7,900 万画素で例外) が効くが、その手前でも 1 枚 500 MB を超え、CLIP は 16 枚を一度に開く。ルーターは画素数を見ない。ユニットに `MemoryMax` は無い | 正しい (ルーターが止めない唯一の DoS) |
| 10.4 Pipe の pickle | 子は同じ uid・同じユニット・同じコードで、侵されれば親を殺すことも、同じ /tmp を読むこともできる | 脅威の筋が弱い |
| 10.5 OCR の `device` | ルーターが先に許す値だけにする (`vision_api.rs:62-71`) | 済み |
| 10.6 例外の文をそのまま返す | `main.py` の 500/400 の `detail` はルーターが `502 upstream_error` にし、断りの文からはパスを消す (`calls.rs:341-366`)。ただし、束の要素ごとの `error` (`face_worker.py:436,442`・`clip_worker.py:500` と 1 枚ずつのやり直し) は、ルーター (`vision_api.rs:158-176`) がそのまま呼び手に返す | 要素ごとの文だけ正しい |
| 10.7 ほか | `_ocr_suffix` (`Path.suffix` に区切りは入らず、OpenCV は中身で形式を見る)・`JOBS_DIR` の 0700 (`PrivateTmp` の中)・`fetch_models.py` (全部 sha256 と大きさで固定、zip の symlink は普通のファイルとして書く) は、影響が無いか誤り。`requests.get` だけを止める件は正しい (ほかの道は開いている) が、重さは低い | ほぼ影響なし |

## #11 ai-worker: 読み込みの失敗・競合・終わりの片付け

| 項目 | 事実 | 見方 |
| --- | --- | --- |
| 11.1 OCR の読み込みが失敗しても 200 | `RuntimeManager.load` (`ocr_worker.py:584-585`) が `ocr_status(ensure_loaded=True)` の結果を捨て、`YomitokuOcrProvider.status` (`:494-507`) は `_load()` の例外を握って `{"status":"error"}` を返す。呼ぶのはベンチマークだけ (`benchmark/measure.rs:441`) | 正しい (影響は小さい) |
| 11.2 OCR の競合 | 推論の道と `/load`・`/unload` は 1 つの `asyncio.Lock` を通るが、30 秒ごとの片付けのスレッド (`main.py:483-494` の `unload_idle`) は通らない。`_load()` と `with self.lock:` の間に片付けが入ると `self.analyzer` が None で `TypeError` | 正しい |
| 11.2 顔の競合 | `face_worker.py:298-304` は `face_app` の有無をロックの外で見る。間に片付けが入ると `AttributeError` (その 1 枚の `error`)、または、OpenCV の代わりの検出へ黙って落ち、`embedding: None` で成功として返る | 正しい (Issue より悪い) |
| 11.2 分離の競合 | `_run`・`delete`・`unload` が、ロックの外で `job.state` とエンジンの停止を触る。窓は µs で、ルーターは分離を行の席 1 つで流す | 事実は正しい・まれ |
| 11.3 終わりの片付け | `lifespan` に止める処理は無いが、`PrivatePIDs=yes` で `main.py` が名前空間の PID 1 なので、終わると名前空間ごと消え、`KillMode=control-group` もある。`JOBS_DIR` は `PrivateTmp` で、止めると消える。**実際に残るのは 2 つ**: `_stop_engine` (`separator_worker.py:225-227`) が `wait(timeout=10)` の `TimeoutExpired` を握らない (`delete` が 500 になり、ジョブの置き場が残る)・失敗や取り消しのジョブの途中の stem (`JOBS_DIR/engine/<id>-*`、利用者の音声) が、次の再起動まで残る | 一部正しい |
| 11.4 イベントループを止める I/O | `post_separate` は 1 MB ずつ書いて `await` するので、1 GB の間止まるわけではない。ほかは小さいファイル | 言い過ぎ |
| 11.5 `except Exception: pass` | NVML から nvidia-smi へ落ちる・`malloc_trim`・`empty_cache` など、わざと黙って先へ進む所 | 意図どおり |
| 11.6 | Cascade の XML は代わりの道だけで読む・`ensure_loaded` はルーターが送らない・Pillow の `close()` は BytesIO で fd が無い | どれも影響が小さいか誤り |

## #12 セットアップ・systemd・CI の守り

| 項目 | 事実 | 見方 |
| --- | --- | --- |
| 12.1 `[env]` のキーを見ない | `scripts/setup/load_toml_config.py:46-48` はキーを検査せず、出力は `setup/host/20-config.sh:116-119` で `eval` される。`"X; echo INJECTED #"` というキーがそのまま 1 行になることを確かめた。`PATH` や自動で作る値の名前も通る。トップの `DEV_MODE = "true"` も通り、`--dev` の指定を上書きする。TOML は、もう root 相当の運用者のもので、権限の境は越えない | 正しい (誤りを止める守りとして) |
| 12.2 本番の `pnpm install` | pnpm 10 は許可した依存の build script しか走らせず、許可の設定はどこにも無い。どの package.json にも install の script は無い。dev は同じものを `--ignore-scripts --ignore-pnpmfile` で組める | 一部正しい (実害は既に無い) |
| 12.3 ai-worker の 5 つのユニットが守りに依らない | `95-units.sh:110-115` には `Requires=`・`After=ai-loopback-guard.service` が無い。embedding・whisper・router・searxng・Caddy・Ollama にはある | 正しい |
| 12.4 守りの再起動で表が一時消える | `99-main.sh:93` は `static.nft` を `unit ai-loopback-guard` に結び、`:181` で restart する。`ExecReload=nft -f static.nft` (中で原子的) があり、入れるときは `reload-or-restart` (`:387`) を使う。restart すると `Requires=` の先が全部止まって立ち直る | 正しい |
| 12.5 `ai_unit_sandbox_lines` の守り | `LimitCORE`・`CapabilityBoundingSet`・`LockPersonality`・`RestrictSUIDSGID`・`ProtectKernel*`・`ProtectControlGroups`・`UMask` が無い。同じコンテナのルーターのユニット (`92-ai-router.sh:178-185`) が多くを使っている。GPU の道 (CUDA・ROCm) で `ProtectKernel*` などが効くかは、ここでは確かめられない | 正しい |
| 12.6 `/tmp/<name>-current` | `ln -sfn` は名前の先のリンクを辿って書かない。コンテナの中で /tmp を分ける信用しない利用者はいない | 影響はほぼ無い |
| 12.7 CI の Action を SHA で固定 | 事実は正しい。`permissions: contents: read`・秘密は使わず、`ci.yml:14` のとおり、今は Actions を回していない (課金) | 重さは低い |
| 12.8 `/dev/dri` の 0666 | 事実は正しい。GPU を使う利用者は全部 `video`・`render` に入っていて、困るのは実質 Caddy だけ。gid はコンテナを立ててからでないと分からず、CDI の ID に効くかは GPU のホストでしか確かめられない | 重さは低い |
| 12.9a 設定のファイルの権限 | `50-payload.sh:100-107` は 0700 の作業場所で作るが、ファイル自体は umask のまま、`--mode` 無しで押し込む | 正しい (小さい) |
| 12.9b curl の `--proto` | どれも https の固定の URL で、落とした後に指紋か sha256 で確かめる | 一貫性だけ |
| 12.9c Caddy の `bind 127.0.0.1` | `80-caddy.sh:35` はコンテナの全部の口で待つので、lxdbr0 の隣から `PUBLIC_BIND_ADDRESS` を経ずに届く。LXD の proxy device は 127.0.0.1 へつなぐ。ほかのコンテナがコンテナの IP で直に使っていないかは、利用者の構成次第 | 正しい・利用者の構成の確認が要る |

## #13 セットアップの誤り

| 項目 | 事実 | 見方 |
| --- | --- | --- |
| 13.1 `cmd_apply_config` の `diff` | `80-commands.sh:51` の `changed="$(diff … \| sed … \| tr …)"` は、`INSTALL_*` に差があると `diff` が 1 を返し、pipefail と errexit で即座に終わる (再現した)。`:53-54` の案内は出ず、`$new`・`$old` (0600 の設定の写し) が /tmp に残る | 正しい |
| 13.2 `${DEV_MODE:+ --dev}` | `DEV_MODE` は常に `true`・`false` (`ai-router-setup.sh:40,42`) なので、本番でも `--dev` を案内する | 正しい (見た目) |
| 13.3 既存のコンテナを毎回 `lxc stop --force` | `40-lxd.sh:186,198`。GPU の機器を毎回外して付け直し、強く止めて立て直す。DB は SQLite で壊れはしないが、走っている仕事が切られる | 正しい・LXD の実機でしか確かめられない |
| 13.4 待ちの上限 | `20-tree-and-data.sh:45-48` `wait_for_repo_archive` に上限が無い。ホストの押し込みが失敗しても、非同期の仕事は errexit が効かず成功と言うことがあり、そのとき永久に待つ | 正しい |
| 13.4 一時ファイル・assets-dist・policy.xml | `run_timed_step` の下では途中の失敗で止まらず、消す行に届く。残るのは `die` か signal のとき。assets-dist の固定の名前は、同じキャッシュを 2 つのセットアップが同時に使うときだけ。`policy.xml` は中身が固定で、ImageMagick は毎回読むので、監視しても動くことが無い | 影響が小さい |
| 13.5 `chown -hR` | `-R` は既定の `-P` で symlink を lchown する (strace で確かめた) | 誤り |
| 13.5 ほか | 128 回の `lxc` (遅いだけ)・tmux の監視のサブシェル (中断時に孤児になりうる)・`cmd_settings` が知らない引数を黙って受ける・ホスト側で `OLLAMA_HOST` のポートを見ない | どれも正しい (小さい) |

## #15 使っていないコード・重複・古い構成の残り

| 項目 | 事実 | 見方 |
| --- | --- | --- |
| Rust `ByteRange`・`parse_byte_range` | 試験からしか呼ばれない。`ai-router-core` は RAG-System へ渡さない。写しの番人の表に無い | 正しい |
| Rust `Part::text` | 呼び手は無い (`inputs.rs:81` は `text_up_to`) | 正しい |
| Rust `async-trait` | 試験の中だけで使う | 正しい |
| Rust `image_api` の二度読み | 正しいが、本文は小さい | 見た目だけ |
| Python `encode_images`/`encode_texts` | 似ているが同じではない (`text_encoded`・入力の作り方・特徴の関数)。ロックの順に注意書きがある | 共通化の得は小さい |
| Python `prototypes/dub_prototype.py` | 「サービスでも CI でもない」と自分で書いた実験。写した記録が名指す | 意図して置いたもの |
| Python `python-dotenv` | `prs/architecture-review-ai-node-settings-2026-10-17.md` が残すと決めた。`uvicorn[standard]` が引く | 決めごと |
| Python `import requests`・`"disabled"` の分岐・`DocumentAnalyzer` | どれも使わない・届かない | 正しい |
| Python `_separator_routes` の `lock` | `_ROUTES[family](app, lock)` の形で要る | 誤り |
| Python の例外の共通化・CUDA の解決・`Protocol` | 文が違う・`mps` と不正な `cuda:x` の扱いが違う・型を見る道具が CI に無い | 得が無い |
| 管理画面の翻訳のキー | 使わないのは 37 (Issue の 36 のほかに `rowEditor.row.add`。内訳は Issue と少し違う) | 正しい |
| 管理画面のポーリングの重複・エラーの変換 | ほぼ同じ形が 4 か所・9 か所 | 正しい (整理の得は小さい) |
| 管理画面の使わない関数・型・CSS | 7 つの名前と `.unsaved`・`.heading`。`RunPanel` の `.lead, .hint` は `.hint` を使う | ほぼ正しい |
| setup `url_hostport`・`REMOVED`・`ai_install` | 使わない | 正しい |
| setup `admin_ui_async_job` | `CONTAINER_JOBS[admin-ui]` で使う | 誤り |
| setup `vendor-packages.py` | 今は取るものが無いが、README と試験が「置いておく道具」としている | 意図して置いたもの |
| setup の非同期の後半の重複 | `50-payload.sh` と `70-phases.sh` の終わりの 15 行が同じ | 正しい (小さい) |
| 古い構成の注釈 | `60-builds.sh:344`・`99-main.sh:50` (`async-setup.sh`)・`90-loopback-guard.sh:11` (Ollama に Caddy もつなげると書くが、規則は root と ollama だけ)・`10-settings.sh:53` (A1 で消したターン API)・`constants.sh:3-6`・`deploy/ai-services.json` の `$comment`・`scripts/check-code-doc-refs.py:33`。Issue に無いもの: `core/src/logging.rs:48` (`async-setup.sh`) | 正しい |
| 古い構成の注釈 `assets-dist.py` | RAG-System の道具の写しで、注釈は今もある機能のこと | 直さない (写しがずれる) |
