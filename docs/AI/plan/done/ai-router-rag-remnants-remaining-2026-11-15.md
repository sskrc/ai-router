# AI-Router から RAG-System の名残を取る: 残り (2026-11-15)

> **2026-11-24: 閉じた。残りは全部行わない。** 利用者の判断 (今の状態を正とする) に沿って、動きや約束を変えるものは足さない。理由は項目ごとに次のとおり。
>
> - RN13 ⑦ 前半 (`FS_CONVERTER_*`・`FS_LOG_FORMAT`・`FS_MEDIA_JOB_SLOTS` の名前): 今の AI-Router が読む設定で、名前を替えると dev と運用者の環境が切れる。名前が古いだけで害は無い。
> - RN13 ⑧ (`ffmpeg::output_format_args` を表に): 前提の router の `CONVERT_FORMATS` が無くなった (2026-11-15 に `rg` で確かめた)。1 か所にそろえる相手が無い。
> - RN13 ⑨・RN14c (注の「index worker」・`converter_sandbox::hidden_for` ほか): ai-chat の写しと一語一句そろえ、指紋で見ている部品。片方だけ直すと指紋が食い違う。
> - RN13 ⑪ ⑫・RN14e (`docs/ai-features.md` の前半・`docs/ai-service-protocols.md` の呼び手の仕事): RAG-System のリポジトリの変更が先に要る。この作業の範囲 (AI-Router だけ) の外。
> - RN14a (`ThinkingAsk::Least`)・RN14b (`MediaJobClass` の 6 階級): 呼び手の契約の型と、枠の規則。v0.6.0〜v0.7.1 はこのまま出た。消すと呼び手の取り込みと規則の判断が要る。
> - RN14d (`aiSettings.generated.ts`): 手で保つと決める (2026-11-16 の strata の追加も手で足した。今のヘッダは「手で保つ」)。
>
> 調べた事実は open-docs-review-2026-11-24.md、閉じた記録は open-docs-close-out-2026-11-24.md。

元の方針 (済んだ段・設計・決めたこと): [ai-router-rag-remnants-2026-11-07.md](../done/ai-router-rag-remnants-2026-11-07.md)。2026-11-15 に、RN1〜RN12 が ✅ になったので、元の文書を `done/` に移し、残りの RN13 だけをここに分けた。
元の調査: [rag-system-remnants-2026-11-07.md](../../research/done/rag-system-remnants-2026-11-07.md) の §2。RN3 の記録: [ai-router-rag-remnants-rn3-2026-11-07.md](../../prs/ai-router-rag-remnants-rn3-2026-11-07.md) の「残したこと」。
✅ は、検証が通ってから付ける。

## 進捗表

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| RN13 | RN3 で残したものの持ち越し (元の文書の RN13)。どれも AI-Router が読まないか、RAG-System の道だけが読む (詳しくは [RN3 の記録](../../prs/ai-router-rag-remnants-rn3-2026-11-07.md) の「残したこと」)。① `core/src/settings.rs` の設定の表 (`Settings`・`SettingsLayer`・`SETTINGS`・`Environment`) の `FS_*` の RAG-System の行 (`instance_name` の既定は RN7 で `"AI-Router"` にした)と、それだけが読む `audit`・`external_services` ② `config::BackendConfig` (保存先の設定) と、それだけが読む `inode::Permission` (`BackendConfig` を消すと `inode.rs` も消える) ③ 呼ぶ所の無い `converter_sandbox::hide_from_converters` と、それだけが読む `data_dir::system_config_db_path`・`metadata_db_path` ④ `arbiter::media::use_backend_gate`・`RemoteGate` と、それだけが読む `loopback_owner::require_listener_owner` ⑤ `transcription` の 4 関数 (`moment_for_query_ms`・`media_transcription_payload`・`transcription_from_stored`・`extract_audio_for_transcription`) と、それだけが読む `text_tokens` ⑥ `http.rs` の `internal_api_token_from_env`・`Clients::from_env`・`INTERNAL_TOKEN_HEADER`・`Clients::backend`・`Clients::office` と、番人の一覧 `AI_SERVICE_FILES` (RAG-System の `src/…`) ⑦ AI-Router のコードが読む `FS_` の環境変数 (`FS_CONVERTER_TASKS_MAX`・`FS_CONVERTER_MEMORY_MAX`・`FS_LOG_FORMAT`・`FS_MEDIA_JOB_SLOTS`。RN4 の `RAG_*` の対象外) と、RAG-System の `FS_` を読むコード (`FS_COLLABORA_ACCEPT_INVALID_CERTS`・`FS_SHARE_COOKIE_SECRET` の `util::cookie_signing_secret`・`FS_SYSTEM_CONFIG_DB`) ⑧ `ffmpeg::output_format_args` を表にし、試験がその表を回して、router の `CONVERT_FORMATS` (12 形式) と 1 か所にする案 (今は試験に 9 形式の写しがある) ⑨ 注の中の `rag-index` (`converter.rs`・`convert_broker.rs`・`bin/rag_convert_run.rs`。RN6 が見る) と、`arbiter/models.rs` の試験の持ち主の名前 `rag-index-worker` ⑩ `core/src/lib.rs` と `core/Cargo.toml` の冒頭の注の「fs のクレートが `common` で読み直す」。RN7 の番人の語 (`RAG-System`・`rag-system`・`rag-`・`RAG_`・`rag_core`) では、`FS_*`・`use_backend_gate`・`X-Internal-Token` を捕まえられない。実行する段は親が決める ⑪ `docs/ai-features.md` の前半は、呼ぶ側 (RAG-System) の実装の説明の写しで、AI-Router のコードの説明ではない (インデックスのパイプライン・写真 AI・字幕・吹き替え・設定の画面など)。RN10 は事実を消さずに言い方と案内だけを直した。**RAG-System の文書へ移して AI-Router の文書から外す**。外す前に、RAG-System 側に無い AI でない 3 項目 (変換の詳細モード・`.ani`・シークバーの場面) を RAG-System 側へ移す (RAG-System のリポジトリの変更。S3・RN12 と一緒に行う)。⑫ `docs/ai-service-protocols.md` の「バックエンド」の一部は呼び手のする仕事 (カバーの音の切り出し・画像の大きさを切るなど) を指す。行ごとの書き分けをする。`docs/ai-router.md` の「ファイルのジョブ」の表の「呼び手がすること」の列は前の RAG-System の説明のまま。 | RN3 | **一部済み (2026-11-15、[dead-code-rag-system-remnants-2026-11-15.md](../../prs/dead-code-rag-system-remnants-2026-11-15.md))**: ① ② ③ ④ ⑤ ⑥ の本体 (設定の表・`audit`・`external_services`・`language`・`inode`・`BackendConfig`・`hide_from_converters`・`use_backend_gate`/`RemoteGate`/`LeaseTable`・`transcription` の 3 関数と `text_tokens`・`http.rs` の `backend`/`office`/`identity`/内部トークン・番人の名簿の `src/…`)、⑩ の `lib.rs`・`Cargo.toml` の冒頭の注、`FS_COLLABORA_ACCEPT_INVALID_CERTS`・`FS_SHARE_COOKIE_SECRET`・`FS_SYSTEM_CONFIG_DB` の読み (⑦ の後半) は消えた。**まだ**: ⑦ の前半 (`FS_CONVERTER_*`・`FS_LOG_FORMAT`・`FS_MEDIA_JOB_SLOTS` は AI-Router が今読む設定。名前の変更は互換を切る決め)・⑧ ⑨ ⑪ ⑫、`converter*.rs`・`ffmpeg.rs` ほかチャットと一語一句そろえる部品の注の FUSE・索引ワーカーの言い方 (指紋の写しを動かす)。全部 ✅ になるまで未。(2026-11-15 に確かめた: ⑪ の `docs/ai-features.md` の前半は呼ぶ側の説明のまま残っている。V2 ではチャットの記述だけを外した ([docs-cleanup-v2-2026-11-15.md](../../prs/docs-cleanup-v2-2026-11-15.md))。残りの項目は、この日付で 1 つずつは確かめていない) **2026-11-24: 残りは行わないと決めて閉じた (冒頭の注)** |

### RN13 の各項目を、2026-11-15 に今のコードで見た結果

`rg` で 1 つずつ確かめた。✅ は付けない (まだ全部は済んでいない)。

| 項目 | 今の状態 |
| --- | --- |
| ① ② ③ ④ ⑤ ⑥ ⑩ | 済 ([dead-code-rag-system-remnants-2026-11-15.md](../../prs/dead-code-rag-system-remnants-2026-11-15.md))。`hide_from_converters`・`use_backend_gate`・`require_listener_owner` は `rg` で見つからない |
| ⑦ 前半 | **未**。`FS_CONVERTER_TASKS_MAX`・`FS_CONVERTER_MEMORY_MAX` (`core/src/converter.rs`)・`FS_LOG_FORMAT` (`logging.rs`)・`FS_MEDIA_JOB_SLOTS` (`arbiter/media.rs`) が AI-Router の今の設定。名前を替えると、運用者の環境の互換を切る (互換のコードは書かない方針で、誰にも配布していないので切ってよい)。替えるなら 3 か所の読みと `docs/ai-router.md`・`setup/` の設定の表・試験を同時に |
| ⑧ | **未**。`ffmpeg::output_format_args` は今も `match` の関数 (表ではない)。試験 `every_conversion_target_is_written_through_a_descriptor` に 9 形式の写しがある。router の `CONVERT_FORMATS` は `rg` で見つからない (呼び手の変換の形式は、今は `job_runner.rs` の `"flac"` だけ)。**表にする必要が残っているか、先に確かめる** (消えた前提なら「行わない」で閉じる) |
| ⑨ | **一部**。`rag-index`・`rag-index-worker` の文字は `rg` で見つからない。「index worker」「Whisper service」と書く注 (`convert_broker.rs`・`native_binaries.rs`・`process.rs`・`logging.rs` の `src/bin/rag_index_worker.rs`) は残る |
| ⑪ | **未** (RAG-System のリポジトリの変更を伴う。V2 ではチャットの記述だけを外した) |
| ⑫ | **未** (行ごとの書き分け) |

## RN14: 残してある死んだコード・名前の候補 (2026-11-15)

元の記録: [dead-code-rag-system-remnants-2026-11-15.md](../../prs/dead-code-rag-system-remnants-2026-11-15.md)・[dead-code-after-chat-split-2026-11-15.md](../../prs/dead-code-after-chat-split-2026-11-15.md)・[benchmark-leftovers-removed-2026-11-15.md](../../prs/benchmark-leftovers-removed-2026-11-15.md)・[docs-cleanup-v2-2026-11-15.md](../../prs/docs-cleanup-v2-2026-11-15.md) の「残したもの」。どれも**判断に迷って残した**もので、消す前に理由を確かめ直す。

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| RN14a | `ThinkingAsk::Least` (`contract/src/thinking.rs`)。「考えさせない」呼び出しの一般の仕組みで、今は**試験だけが呼ぶ**。呼び手の契約の型なので、呼び手 (ai-chat・RAG-System) が使わないことを確かめてから消す | |行わない (2026-11-24。冒頭の注) |
| RN14b | `MediaJobClass` の 6 階級 (`arbiter/media.rs`。ルーターが使うのは `ConvertMedia` だけ。`Thumbnail`・`Preview`・`Storyboard`・`Index` は RAG-System の道の名前) と、media の `Arbiter::snapshot`・`ArbiterSnapshot`・`MediaJobSnapshot` (読むのは試験と型の生成だけ)。**畳むのは枠の規則の変更** (階級の順・「変換は枠の半分まで」SD-19) で、`process.rs`・`converter.rs` (チャットと写しをそろえる部品) が階級を引数に取る | 規則の判断 |行わない (2026-11-24。冒頭の注) |
| RN14c | `converter_sandbox::hidden_for` ほか、FUSE・索引ワーカー向けの注と、呼び手の無い補助。`converter.rs` の指紋のある試験が 4 つの引数で呼ぶので、**引数を変えるとチャットの側の写しと指紋が食い違う**。直すなら、チャットの写し (`ai-chat` の `apps/backend-rs/base`) と指紋を同時に | ai-chat の写し |行わない (2026-11-24。冒頭の注) |
| RN14d | `apps/ai-types/src/aiSettings.generated.ts` を作る試験が、8b60ad9 の分割で消えている。今は手で保っていて、ヘッダは「手で保つ」に直した。**生成の試験を足すか** (足すなら `Settings` の表が無くなったので、生成の元の型 (`AiEndpoint`・`RowField` ほか) をどこで書くか決める)、手で保つと決めて閉じるか | 利用者の判断 |行わない (2026-11-24。冒頭の注) |
| RN14e | `docs/ai-features.md` の前半 (RN13 ⑪)・`docs/ai-service-protocols.md` の呼び手の仕事 (⑫)。RAG-System 側に無い 3 項目 (変換の詳細モード・`.ani`・シークバーの場面) を先に RAG-System へ移す (RAG-System のリポジトリの変更) | RAG-System 側の変更 |行わない (2026-11-24。冒頭の注) |
| RN14f | `Offered` (`contract/src/ai_services.rs`) | | **✅ 閉じた (2026-11-15)**: 呼び手が読むことを確かめた。RAG-System の `apps/backend-rs/src/services/ai_router.rs` が `Offered::of`・`Offered::all` を使う。消さない |

RN14 のうち、RAG-System の `ConfirmDialog`・`GrowiMarkdownPreview` の `variant` は **RAG-System の plan** の話で、ここには置かない。

## 決め (2026-11-15)

- 名前を替える (⑦ 前半) と、運用者の環境の変数を切る。互換のコードは書かない・誰にも配布していない方針なので、切ってよいが、**実行する段は親が決める**。
- 消すと呼び手の契約の型が変わるもの (RN14a) は、次の Release (v0.6.0。[ai-router-release-v0-6-0-2026-11-15.md](../done/ai-router-release-v0-6-0-2026-11-15.md)) の前に決めると、呼び手の取り込みが 1 回で済む。

