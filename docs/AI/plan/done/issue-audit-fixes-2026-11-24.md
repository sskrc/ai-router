# sskrc/ai-router#7〜#15 の扱い: 直すもの・行わないもの (2026-11-24)

> **済み (2026-11-24)。** 表の ✅ と — は全部入った。GPU のホストや LXD の実機・利用者の構成を見ないと入れられない 4 項目 (→) は、[issue-audit-fixes-remaining-2026-11-24.md](../open/issue-audit-fixes-remaining-2026-11-24.md) に分けた。

元の調査: [issue-audit-2026-11-24.md](../../research/open/issue-audit-2026-11-24.md) (項目ごとの事実)。変えたことの記録: [issue-audit-fixes-2026-11-24.md](../../prs/issue-audit-fixes-2026-11-24.md)。

決め方: 調査で「正しい」で、実害があり、ここで試験か静的な検査で確かめられるものを直す。誤り・済み・決めごと・得が費用に見合わないものは行わない (理由を書く)。正しいが、GPU のホストや LXD の実機、利用者の構成を見ないと安全に入れられないものは残りとし、その Issue は開けたままにする。

印: ✅ 直して試験が通った・— 行わない (理由)・→ 残り (実機・利用者の確認が要る。別の文書へ分けた)。

## 進捗

### #7

| 項目 | 扱い | 理由・中身 |
| --- | --- | --- |
| 全行を読む | — | 索引は UNIQUE で既にある。足すと既存の DB が `SchemaMismatch`。覚えておく案は、CLI (別のプロセス) の失効が見えなくなる。トークンは数十行で 1 要求あたり µs。全行を定数時間で比べるのは記録された決め |

### #8

| 項目 | 扱い | 理由・中身 |
| --- | --- | --- |
| 8.1 流す音声の枠 | ✅ | 文字起こし・読み上げの流す道で、`call` を流し終わるまで spawn の中で持つ |
| 8.2a 探索の IPv4 写像 | ✅ | `to_ipv4_mapped()` のリンクローカルも断る |
| 8.2b 行の URL の検査 | — | 行は管理者がどこへでも向けてよい (記録済みの決め)。URL が状態に出る件は 8.6b で塞ぐ |
| 8.3 dialogue の upgrade の順 | — | 約束 (注釈・クライアント・試験) としての決め。変えるとクライアントの約束が変わる |
| 8.4 whisper_service の欄 | — | root (ルーター) しか届かず、ルーターが 64 KiB で切ってから送る |
| 8.5a XFF の 2 つ目 | — | 今の構成 (Caddy だけが前に立つ) では起きない |
| 8.5b `auth_failures` | ✅ | 4,096 で頭打ち。溢れたら古い半分を落とす (断るたびに全部を回すこともなくなる) |
| 8.6a `header_buf` | — | 上流が `SPEECH_MAX_BYTES` で切っている |
| 8.6b `without_url` | ✅ | `core/src/http.rs`・`llm-wire/src/http.rs` の 3 か所 |
| 8.6c embeddings の許可を先に | ✅ | JSON を読む前に `allows_service` |
| 8.6d 窓の更新に速さの制限 | — | 20 秒ごとの更新が約束で、数えると正しい使い手が窓を失う |

### #9

| 項目 | 扱い | 理由・中身 |
| --- | --- | --- |
| 9.1 `score` の桁あふれ | ✅ | `saturating_add` |
| 9.2 upscale の書き出し | ✅ | `copy_out` (拡大の結果と写し) を `spawn_blocking` へ |
| 9.2 ほかの `std::fs` | — | stat・open・8 MiB 以下・別のプロセスで、止まる時間は無視できる |
| 9.3 haru の IPv6 | ✅ | `url::Url` でホストとポート (省略は 80) を取る |
| 9.4a Mutex の入れ替え | — | 速さは変わらず、RAG-System へ渡す型 (`PullRegistry`) が変わる |
| 9.4b `remembered_answer` の掃除 | ✅ | `remembered` と同じ掃除を足した (一貫性) |
| 9.4c `Hold::grow` | — | 呼び手がすぐ落とし、`Drop` が同じ量を引く |

### #10

| 項目 | 扱い | 理由・中身 |
| --- | --- | --- |
| 10.1 アップロードの上限 | — | 届くのはルーターだけで、ルーターが枚数と大きさを切る |
| 10.2 エンジンの子を undumpable に | ✅ | `separator_engine.py` の `__main__` で `forbid_inspection()`。親は子の `/proc` を読まない (パイプと終わりだけ、VRAM は nvidia-smi) |
| 10.3 展開爆弾 | ✅ | 写真は 64 MP (ヘッダーの大きさで、JPEG は `draft` の後で、展開の前に)・OCR は 100 MP (Pillow でヘッダーを見る・`OPENCV_IO_MAX_IMAGE_PIXELS` も同じ値)。超えたものは要素の `error`・OCR の警告 (今の「読めない画像」と同じ扱い) |
| 10.4 pickle | — | 子は同じ uid・同じユニットで、侵されれば他の道でも同じことができる |
| 10.5 `device` | — | ルーターが先に検査している |
| 10.6 要素ごとの例外の文 | ✅ | 顔・CLIP の要素の `error` を決まった文に。詳しくは記録 (log) へ |
| 10.7 ほか | — | 影響が無いか誤り。`requests.get` だけを止める件は、エンジンを信じて動かす前提で低い |

### #11

| 項目 | 扱い | 理由・中身 |
| --- | --- | --- |
| 11.1 OCR の読み込みの失敗 | ✅ | `RuntimeManager.load` は provider の `load()` を直に呼び、失敗は 500 |
| 11.2 OCR・顔の競合 | ✅ | ロックの中でモデルを取り、片付けで消えていたらロックを離して読み直し、1 回だけやり直す (`_load` も同じロックを取るので、離してから)。顔は「読み込みに失敗した」(Haar に落ちる) と「片付けで消えた」(読み直す) を分ける |
| 11.2 分離の競合 | — | 窓は µs で、ルーターは分離を行の席 1 つで流す。試験で起こせない組み替えは、得より危うさが大きい |
| 11.3 `TimeoutExpired`・途中の stem | ✅ | `TimeoutExpired` は記録して先へ。失敗・削除のジョブの `engine/<id>-*` を消す |
| 11.3 終わるときの停止・再起動後の掃除 | — | `PrivatePIDs`・`KillMode`・`PrivateTmp` で済んでいる |
| 11.4〜11.6 | — | 言い過ぎ・意図どおり・影響が小さいか誤り |

### #12

| 項目 | 扱い | 理由・中身 |
| --- | --- | --- |
| 12.1 `[env]` のキー | ✅ | 変数名の形・表の設定・自動生成・インストーラとシェルの変数と同じ名前を断る。トップの `DEV_MODE` も断る。設定例の `[env]` の例を表に無い名前に替え、`check-settings-example.py` は `[env]` の下に表の名前が無いことを見る |
| 12.2 本番の `--ignore-scripts` | ✅ | 本番の `pnpm install` に `--ignore-scripts --ignore-pnpmfile`、`npm install -g` に `--ignore-scripts` (dev と同じ) |
| 12.3 ai-worker の `Requires=` | ✅ | 5 つのユニットに `Requires=`・`After=`、守りの `Before=` に足した |
| 12.4 守りを reload | ✅ | `apply_config` は `static.nft` と守りのユニットの変化で `reload-or-restart` (restart しない)。`ExecStop` は残す |
| 12.5 守りの設定 (害の無いもの) | ✅ | `LimitCORE=0`・空の `CapabilityBoundingSet=`・`LockPersonality`・`RestrictSUIDSGID`・`ProtectKernelLogs` (使うユニットは全部 root でない) |
| 12.5 守りの設定 (GPU に触れうるもの) | → | 残り: [issue-audit-fixes-remaining-2026-11-24.md](../open/issue-audit-fixes-remaining-2026-11-24.md) |
| 12.6 `/tmp` のリンク | — | リンクの先を辿って書かず、/tmp を分ける信用しない利用者がいない |
| 12.7 CI の固定 | — | 今は Actions を回しておらず、秘密も持たない。固定し続ける手間に見合わない |
| 12.8 `/dev/dri` の 0660 | → | 残り: [issue-audit-fixes-remaining-2026-11-24.md](../open/issue-audit-fixes-remaining-2026-11-24.md) |
| 12.9a 設定のファイルを 0600 | ✅ | 0600 で作り、`lxc file push --mode 0600` |
| 12.9b curl の `--proto` | — | 全部 https の固定の URL で、落とした後に指紋か sha256 で確かめる |
| 12.9c Caddy の bind | → | 残り: [issue-audit-fixes-remaining-2026-11-24.md](../open/issue-audit-fixes-remaining-2026-11-24.md) |

### #13

| 項目 | 扱い | 理由・中身 |
| --- | --- | --- |
| 13.1 `diff` で終わる | ✅ | `{ diff … \|\| true; }`。読めなかったときも一時ファイルを消してから `die` |
| 13.2 `--dev` の案内 | ✅ | `dev_flag` (dev のときだけ ` --dev`) |
| 13.3 毎回の `lxc stop --force` | → | 残り: [issue-audit-fixes-remaining-2026-11-24.md](../open/issue-audit-fixes-remaining-2026-11-24.md) |
| 13.4 `wait_for_repo_archive` の上限 | ✅ | 1 時間 (`REPO_ARCHIVE_WAIT_SECONDS`) で `die` |
| 13.4 一時ファイル・assets-dist・policy.xml | — | 影響が小さい (調査の表) |
| 13.5 `chown -hR` | — | 誤り (`-R` は既に lchown) |
| 13.5 `cmd_settings`・`OLLAMA_HOST` のポート | ✅ | 知らない引数は `die`・ホスト側で `validate_port` |
| 13.5 128 回の `lxc`・tmux の監視 | — | 遅い・中断時だけで、得が小さい |

### #15

| 項目 | 扱い | 理由・中身 |
| --- | --- | --- |
| Rust `ByteRange`・`Part::text`・`async-trait` | ✅ | 消した・dev-dependencies へ |
| Rust `image_api` の二度読み | — | 本文が小さく、見た目だけ |
| Python の使わないもの (import・分岐・属性) | ✅ | 消した |
| Python の共通化・`dub_prototype`・`python-dotenv`・`lock` の引数 | — | 同じでない・意図して置いた・決めごと・形のために要る |
| 管理画面の 37 キー・7 つの名前・CSS | ✅ | 消した |
| 管理画面のポーリング・エラーの変換の共通化 | — | 得が小さい |
| setup の使わないもの・古い注釈 | ✅ | `url_hostport`・`REMOVED`・`ai_install`・`check-code-doc-refs.py` の `async-setup.sh`、注釈 7 か所 (`60-builds.sh`・`99-main.sh`・`90-loopback-guard.sh`・`10-settings.sh`・`constants.sh`・`ai-services.json`・`logging.rs`) |
| setup `admin_ui_async_job`・`vendor-packages.py`・非同期の後半の共通化・`assets-dist.py` の注釈 | — | 使っている・意図して置いた・得が小さい・写しがずれる |

### #14

| 項目 | 扱い | 理由・中身 |
| --- | --- | --- |
| 14.1 トーストが消えない | ✅ | `onClose` を `useCallback` で同じ関数に |
| 14.2 `OPTIONAL_FIELDS` | ✅ | `Record<RowField, true>` から作り、漏れないように |
| 14.3 探索の中断 | ✅ (一部) | 古い答えはもう捨てている。Issue に無い本当の誤り (問い合わせ中に URL・鍵を変えると、古いサーバーの答えで新しい URL の行を作る) を直した。`AbortSignal` は足さない (上限 30 秒で、捨てる仕組みがある) |
| 14.4a GPU の取得の失敗 | ✅ | 状態の画面の失敗の一覧に `gpus` |
| 14.4b 束の失敗 | ✅ | 読めないときは「読み込み中」でなくエラー |
| 14.4c 束の削除の競合 | ✅ | 2 つ続けて消すと 1 つ目が戻る誤りを直した (保存中は押せない・再読み込みまで保存した一覧から作る)。削除前の参照の確認・Undo は害が無い |
| 14.5 IME・Escape | ✅ | `GroupPicker` は変換中の Enter を無視し、Escape を外へ伝えない。ほかの 5 か所も `isImeComposing` (Safari の 229) |
| 14.6 クッキー・リンクの判定 | — | bearer と厳しい CSP で、クッキーにすると CSRF を持ち込む。リンクの href は全部 `safeHref` を通る |
| 14.7 `PolicyFields` の `htmlFor` | ✅ | 選ぶ形のときは渡さない |
| 14.7 秘密のコピー・タイマー・`、`・`aria-hidden` | — | 秘密をページの別の所に置かない決め・害が無い・小さい・lucide が既に付ける |
