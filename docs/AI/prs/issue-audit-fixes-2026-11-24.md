# 自動の監査の Issue (sskrc/ai-router#7〜#15) のうち、正しくて直す価値のあるものを直した (2026-11-24)

元: 2026-11-24 に自動の監査が立てた Issue 9 つ。利用者の頼みは「本当に正しいか・本当に実装したほうが良いかを確かめて、ちゃんとしているものだけ実装する。意味のないもの・直したものは Issue を閉じる」。

- 項目ごとの事実 (正しい・誤り・済み・決めごと): [issue-audit-2026-11-24.md](../research/done/issue-audit-2026-11-24.md)
- 項目ごとの扱いと、行わない理由: [issue-audit-fixes-2026-11-24.md](../plan/done/issue-audit-fixes-2026-11-24.md)
- 実機か利用者の構成を見てから入れる 4 項目 (#12・#13): [issue-audit-fixes-remaining-2026-11-24.md](../plan/done/issue-audit-fixes-remaining-2026-11-24.md)

Issue の確かめは、領域ごとに分けた読むだけのエージェントが行った。どの報告も、重い項目は自分でコードを読んで確かめてから扱いを決めた。直すところは、Python・セットアップ・管理画面の掃除をエージェントに分け、どの差分も読んでから入れた。

## 変えたこと

### ルーター (Rust)

- **流す音声が、トークンの同時数と窓の枠を流し終わるまで持つ (#8.1)**: `audio_api.rs` の文字起こしと読み上げの流す道で、`call` を spawn の中へ移した (`completion.rs` の `Held`・`job_api/stream.rs` と同じ)。今までは答えを返したところで枠が外れ、`concurrency: 1` のトークンでも、行の席の数まで流せた。
- **探索の URL の IPv4 写像 (#8.2a)**: `check_discover_url` が `[::ffff:169.254.169.254]` も断る。
- **断った相手の表 (#8.5b)**: `Limits::auth_failed` の表を 4,096 で頭打ちにし、溢れたら古い半分を落とす。今までは 1 分の間に多くのアドレスから断られると増え続け、しかも断るたびに表の全部を回していた。
- **URL を出さない (#8.6b)**: 生きているかの確かめとモデルの一覧の失敗の文 (`core/src/http.rs` の `probe_status`・`llm-wire/src/http.rs` の 2 か所) を `without_url()` に。行の URL に利用者名・パスワード・問い合わせがあっても、状態の画面と記録に出ない。
- **embeddings の許可を先に (#8.6c)**: `allows_service` を JSON を読む前に。
- **`Demand::score` (#9.1)**: `saturating_add`。`u64::MAX` を送られても debug で panic せず、release で `-inf` にならない。
- **拡大の書き出し (#9.2)**: `upscale.rs` の `copy_out` (拡大の結果と、画像の写し) を `spawn_blocking` へ。拡大した PNG は既定の上限 1 GiB で、今までは async の worker の上で同期でコピーしていた。呼び手が途中で落ちても、コピーは最後まで走る (落ちた後に `dest` ができうる。置き場は呼び手の一時の場所で、その掃除に任せる)。
- **haru の宛先 (#9.3)**: `open_dialogue` のつなぐ先を `url::Url` のホストとポート (省略は 80) から作る。`http://[::1]` と `user:pass@host` を取り違えない。
- **`remembered_answer` の掃除 (#9.4b)**: `remembered` と同じ `len() > 64` の掃除を足した (一貫性。実際には呼び手が先に掃除している)。
- **使わないもの (#15)**: `ByteRange`・`parse_byte_range` とその試験、`upload_guard::Part::text` を消し、`async-trait` を `[dev-dependencies]` へ。

### ai-worker (Python)

- **展開爆弾 (#10.3)**: 写真 (`photo_input.py`) は、ヘッダーの大きさ (JPEG は `draft` の後) で 64 MP を超えると、展開の前に要素の `error` (`failed to read image: too large (…)`)。OCR は 100 MP (A4 600 dpi で約 35 MP・A3 で約 70 MP) を Pillow でヘッダーから見て、超えると警告 (今の「cv2 が読めない画像」と同じ扱い)。Pillow が読めない形式のために、`OPENCV_IO_MAX_IMAGE_PIXELS` も同じ値にした (`ocr_worker` を読み込むすべてのファミリーの過程に効く。`imread`・`imdecode` にだけ効く)。OpenCV は上限を超えると `None` でなく例外を出すので、それも同じ警告にした。
- **エンジンの子を undumpable に (#10.2)**: `separator_engine.py` の `__main__` で `forbid_inspection()`。ふつうの execve で dumpable が 1 に戻ることは、このホストで確かめた。
- **要素ごとの例外の文 (#10.6)**: 顔と CLIP の束の要素の `error` を決まった文 (`failed to read image`・`face detection failed`・`image embedding failed`・`perceptual hash failed`) にし、詳しくは記録へ。ルーターはこの文をそのまま呼び手に返す。
- **OCR の読み込みの失敗 (#11.1)**: `POST /api/ai/load` が失敗を 200 `ok` と答えていたのを、500 に。
- **片付けのスレッドとの競合 (#11.2)**: OCR と顔は、ロックの中でモデルを取り、消えていたらロックを離して読み直し、1 回だけやり直す (`_load` も同じロックを取る)。顔は、読み込みに失敗した (Haar に落ちる) のと、片付けで消えた (読み直す) のを分ける。今までは片付けが間に入ると、500 か、黙って Haar の結果 (`embedding: None`) を成功として返した。
- **分離のエンジン (#11.3)**: `_stop_engine` の `TimeoutExpired` を記録して先へ (今までは `delete` が 500 になり、ジョブの置き場が残った)。失敗・削除したジョブの途中の stem (`JOBS_DIR/engine/<id>-*`、利用者の音声) を消す。
- **使わないもの (#15)**: `ai_worker_common.py` の `import requests`・`face_worker.py` の届かない `"disabled"` の分岐・`ocr_worker.py` の読まない `DocumentAnalyzer`。

### インストーラ

- **`apply-config` が黙って終わる (#13.1)**: `diff` を `{ diff … || true; }` に。入れるものが変わったとき、案内が出て、一時ファイル (0600 の設定の写し) も残らない。
- **`--dev` の案内 (#13.2)**: `dev_flag` (dev のときだけ ` --dev`)。
- **`[env]` の名前 (#12.1)**: `load_toml_config.py` が、変数名の形でない名前・表の設定・自動生成の値・インストーラやシェル自身の変数と同じ名前を断る。トップの `DEV_MODE` も断る (今までは `--dev` を黙って上書きした)。空の `REMOVED` を消した (#15)。設定例の `[env]` の例は表の設定 (`AI_ROUTER_NATIVE_BACKEND`) だったので、表に無い名前に替え、`check-settings-example.py` が `[env]` の下に表の名前が無いことを見る。`docs/setup.md` にも書いた。
- **ai-worker のユニットが守りに依る (#12.3)・守りは reload (#12.4)**: 5 つのユニットに `Requires=`・`After=ai-loopback-guard.service`、守りの `Before=` に足した。`apply_config` は `static.nft` と守りのユニットの変化で守りを `reload-or-restart` する (restart すると `Requires=` の先が全部止まって立ち直り、その間 ai-worker は守られていなかった)。
- **サンドボックス (#12.5 の一部)**: `ai_unit_sandbox_lines` に `LimitCORE=0`・空の `CapabilityBoundingSet=`・`LockPersonality=yes`・`RestrictSUIDSGID=yes`・`ProtectKernelLogs=yes`。使うユニット (embedding・whisper・ai-worker・Ollama) は全部 root でない。GPU に触れうるものは残りの R2。
- **本番の `--ignore-scripts` (#12.2)**: 本番の `pnpm install` に `--ignore-scripts --ignore-pnpmfile`、`npm install -g` に `--ignore-scripts`。
- **設定のファイルの権限 (#12.9a)**: 0600 で作り、`lxc file push --mode 0600`。
- **待ちの上限 (#13.4)**: `wait_for_repo_archive` は 1 時間で `die`。
- **`settings` の知らない引数・`OLLAMA_HOST` のポート (#13.5)**: 知らない引数は `die`。ホスト側で `OLLAMA_HOST` のポートを `validate_port`。
- **使わないもの・古い注釈 (#15)**: `url_hostport`・`95-units.sh` の `ai_install`・`check-code-doc-refs.py` の `async-setup.sh`。注釈: `60-builds.sh` の `die` の文・`99-main.sh`・`90-loopback-guard.sh` (Ollama に Caddy もつなげると書いていたが、規則は root と ollama だけ)・`10-settings.sh` の `INSTALL_SEARXNG` (A1 で消したターン API)・`constants.sh`・`deploy/ai-services.json` の `$comment`・`core/src/logging.rs` (`FS_LOG_FORMAT` は表の行でなく `[env]` で渡す)。
- 前のコミットからの `check-code-doc-refs.py` の失敗 (`core/src/ai_service_client/speech.rs` の注釈が tts-wrapper のリポジトリの `docs/API.md` を、ここの文書のように書いていた) も直した。

### 管理画面

- **トーストが消えない (#14.1)**: モデルの画面が描き直しのたびに新しい `onClose` を渡し、5 秒ごとの更新で 12 秒のタイマーが毎回やり直していた。`useCallback` で同じ関数に。
- **種別を変えたときに残る欄 (#14.2)**: `OPTIONAL_FIELDS` を `Record<RowField, true>` から作り、`max_images`・`max_image_side`・`max_duration`・`max_session_seconds`・`license_note`・`allowed_models`・`router_mode` も落として知らせる。
- **探索の途中で URL を変える (#14.3、Issue に無い本当の誤り)**: 追加のウィザードで、問い合わせの途中に URL か鍵を変えると、古いサーバーの答えでウィザードが進み、新しい URL の行にそのモデルを付けた。URL・鍵を変えたら探索をやり直しにする (種別の欄と同じ)。`AbortSignal` は足していない (古い答えはもう捨てていて、上限は 30 秒)。
- **見えなかった失敗 (#14.4a・b)**: 状態の画面の失敗の一覧に GPU の取得を、束の一覧が読めないときに「読み込み中」でなくエラーを。
- **束を続けて消すと 1 つ目が戻る (#14.4c)**: 保存中は消すボタンを押せず、再読み込みが来るまでは保存した一覧から次を作る。
- **IME と Escape (#14.5)**: グループの新しい名前の欄は、変換を確かめる Enter を無視し、Escape をウィザードへ伝えない (今まではウィザードごと閉じた)。ほかの 5 か所も `isImeComposing` (Safari の `keyCode` 229 を見る)。
- **`PolicyFields` の `htmlFor` (#14.7)**: 選ぶ形のときは、無い要素を指さない。
- **使わないもの (#15)**: 翻訳のキー 37 (Issue の 36 と `rowEditor.row.add`)・使わない名前 7 つ・CSS (`.unsaved`・`.heading`・`.lead` の選択子)。

## 行わなかったもの

理由は方針の表に項目ごとに書いた。大きいものだけ:

- **#7 は全部**: hash の索引は `UNIQUE` で既にあり、足すと既存の DB が `SchemaMismatch` になる。読んだものを覚える案は、CLI (別のプロセス) の失効が見えなくなる。トークンは数十行で、全行を定数時間で比べるのは記録された決め。
- **決めごと**: #8.3 (dialogue は先に upgrade して `not_allowed` を言う約束)・#8.2b (行の URL は管理者がどこへでも向けてよい)・#8.6d (窓の更新を速さの制限に数えると、正しい使い手が窓を失う)。
- **届かない・済んでいる**: #8.4・#10.1 (ai-worker・whisper に届くのは root のルーターだけで、ルーターが先に切る)・#8.5a (Caddy だけが前に立つ構成では起きない)・#8.6a・#10.5・#11.3 の終わるときの停止 (`PrivatePIDs`・`PrivateTmp`)。
- **誤り**: #13.5 `chown -hR` (`-R` は既に lchown)・#15 の `admin_ui_async_job` (使っている)・`_separator_routes` の `lock` (形のために要る)・#14.7 の `aria-hidden` (lucide が付ける)・#10.7 の `fetch_models.py`。
- **得が小さい・危うさが大きい**: #9.4a (Mutex の入れ替えは RAG-System へ渡す型を変える)・#10.4 (同じ uid の子との pickle)・#11.2 の分離の競合 (窓が µs で、試験で起こせない組み替え)・#12.7 (Actions を回していない)・#14.6 (クッキーにすると CSRF を持ち込む)・共通化の類 (同じでない・得が小さい)。

## 試験

足した試験は、どれも直す前に戻すと落ちることを確かめた (下に「戻すと落ちる」と書いたもの以外は、守りのための試験)。

- Rust: `audio_api::tests::a_streamed_transcription_is_counted_until_it_ends` (戻すと落ちる。模擬の whisper は、流すときに頭を先に答え、ゲートで中身を止める)・`limits::tests::a_flood_of_addresses_does_not_grow_the_refusals_kept`・`http::tests::a_probe_that_reaches_nothing_does_not_say_the_address` (戻すと落ちる)・`windows::tests::the_largest_numbers_a_caller_can_say_do_not_wrap`・`haru_server::tests::the_dialogue_connects_to_the_host_and_port_of_the_address`・`admin` の探索の URL の試験に `[::ffff:169.254.169.254]`・`setup_script` の `the_ai_worker_units_need_the_loopback_guard`・`the_ai_units_sandbox_takes_what_a_parser_has_no_use_for` と `apply_config` の reload (戻すと落ちる)。読み上げの流す道は同じ形の変更で、模擬の tts-wrapper に止める仕掛けが無いので、試験は文字起こしだけ。
- Python: OCR・顔の片付けとの競合・読み込みの失敗・画素の上限 (写真・OCR・OpenCV の例外)・決まった要素の文・分離の途中の stem と `TimeoutExpired`・エンジンの `forbid_inspection` (戻すと落ちる)。145 → 166 件。
- インストーラ: `scripts/tests/test_load_toml_config.py` (6 件。戻すと 25 の subtest が落ちる)。`apply-config` の `diff` と `--dev` は、`lxc` を差し替えた再現で、直す前 (黙って rc=1・一時ファイル 2 つが残る) と後 (案内が出て、何も残らない) を見た。
- 管理画面: `endpointRows.test.ts` に、`router_mode`・`max_images`・`license_note` が落ちて知らされる試験 (戻すと落ちる)。

この記録のコミットの時点で、`cargo test --workspace` (1,055 件)・`cargo clippy --workspace --all-targets -- -D warnings`・`scripts/check-pack-crates.sh`・ai-worker の unittest (166 件、10 件は省略)・管理画面の `typecheck`・`lint`・`test` (178 件)・`build`・`python3 -m unittest discover -s scripts/tests`・`scripts/check-shell.sh`・`scripts/check-code-doc-refs.py`・`scripts/check-settings-example.py` が通った。

## 実機

dev (`ai-router-dev`) には入れていない。dev に入れるための設定ファイル (`ai-router-dev.toml`、追跡しないファイル) が無く、作り直しは利用者に確かめてからにしている (tts-speech-settings-issue2-2026-11-24.md と同じ)。とくに、セットアップの変更 (守りの `Requires=`・reload、サンドボックスの 5 行、`[env]` の検査) と、ai-worker の画素の上限は、実機で入れ直して確かめるのがよい。手元の `ai-router-deploy.toml` に、表の設定を `[env]` に書いたものがあると、次のセットアップで断られる (表の設定として上に書き直す)。

## RAG-System の側

- `rag-core` の `apps/backend-rs/core/src/http.rs:364` (`probe_status`) は、今も `ProbeOutcome::Down(error.to_string())` (2026-11-24 に `~/Desktop/RAG-System-2` の `efccd41b` で見た)。ただし向こうでは、`probe_status`・`StatusProbe`・`ProbeOutcome` を `http.rs` の外で使う所が無く (AI を分けた後に残ったもの)、今は漏れていない。消すか `without_url()` にするかを、sskrc/RAG-System-2#14 に出した。ここからは直していない (RAG-System の側の作業)。
- `haru_server.rs` (`open_dialogue`) は向こうに無い。`ByteRange`・`parse_byte_range` は向こうで使っている (`src/api/serve.rs`) ので、消したのはこちらの写しだけ。
- `llm-wire` は RAG-System へ渡す tarball に入る。この変更は `without_url` と表の掃除だけで、型は変えていない (`scripts/check-pack-crates.sh` が通った)。
