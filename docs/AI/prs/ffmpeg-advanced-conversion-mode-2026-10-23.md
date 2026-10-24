# FFmpeg 変換の詳細モード (2026-10-23、段 Q1・Q2)

方針は [chat-features-2026-10-22.md](../plan/done/chat-features-2026-10-22.md) の Q。測ったことは [ffmpeg-advanced-conversion-2026-10-23.md](../research/done/ffmpeg-advanced-conversion-2026-10-23.md) (段 Q0)。

変換のダイアログに「詳細」を足した。コンテナと、映像・音声・字幕のそれぞれを「既定・エンコード・コピー・書き出さない」から選び、エンコーダを名前で選べる。解像度・フレームレート・CRF かビットレート・サンプルレート・チャンネル数・トラックの選択と除外・メタデータ・切り出しも選べる。チャットの `ffmpeg_convert` も、同じ型を `advanced` で受ける。通常のモードは今のまま。

## 何を変えたか

| 何 | どこ |
| --- | --- |
| 書けるコンテナの表。1 つのファイルに書く muxer だけを、id (拡張子)・muxer・持てるストリーム・静止画か・決まったエンコーダで持つ。ffmpeg が持つほかの muxer は全部 `LEFT_OUT` に理由ごとに置き、どちらにも無い muxer は試験が名指す (入力の `DEMUXERS` と同じ形) | `src/common/ffmpeg_containers.rs` |
| ffmpeg の能力の写し。起動時に 1 回 `-muxers`・`-encoders` を読み、表のうちこの ffmpeg が持つコンテナと、使えるエンコーダを持つ。実験的なもの・`wrapped_avframe`・ハードウェアのうち `hwaccel` の実プローブで見つからなかった系統のものは外す。ffmpeg が無ければ空 | `src/common/ffmpeg_capabilities.rs`、起動は `app/workers.rs` の `ffmpeg-capabilities` |
| 詳細の型 (`AdvancedConversion`・`StreamPlan`) と検査。名前は写しから引き、数は範囲を見る。コンテナが持てない種類は、既定なら落とし、頼まれたなら断る。コピーや除外の流れに映像・音声の設定があれば断る。CRF とビットレートは一方だけ | `src/services/user_jobs/conversion_advanced.rs` |
| 組み合わせの検査。ジョブを作る前に、生成した 0.2 秒の映像・無音 (と 1 行の srt) を、同じエンコーダ・設定・muxer で記述子に書かせる。落ちたら ffmpeg の理由を 400 で返す。答えは組み合わせごとに `UserJobManager` が覚える | 同上 `check_combination`・`CombinationAnswers` |
| ffmpeg の引数は `build_ffmpeg_command` 1 か所 (詳細は `build_advanced_command` に分けて、同じ入力と出力の口を使う)。入力は今の `-format_whitelist`・`fd` のまま、出力はジョブが開いたファイルだけ | `src/services/user_jobs/conversion.rs` |
| 失敗の文を、stderr の**最後の行**から、後に続く決まり文句 (`Nothing was written into output file` など) を除いた最後の行にした。muxer がコーデックを断ったとき、前は理由の無い行を出していた。通常のモードの変換にも効く | `failure_reason` |
| API: `POST /jobs` の変換は `target_format` か `advanced` のどちらか一方 (両方・どちらも無しは 400)。`advanced` は型にない項目を断る。`GET /jobs/capabilities` の `conversion.advanced` に、コンテナ・エンコーダ・上限 | `src/api/jobs.rs` |
| 型は ts-rs で `userJobs.generated.ts` に生成 | `the_frontend_types_are_generated_from_the_jobs` |
| チャット: `ffmpeg_convert` に `advanced` を足した。カードを出す前に名前と数を確かめ、承認のあと同じ `start_job` を通る。ツールの説明に、この ffmpeg で使えるコンテナの id を並べる | `ai_chat/schema.rs`・`tools.rs`・`operations.rs`・`fs_helpers.rs` の `ffmpeg_conversion_from_args` |
| 画面: ダイアログの見出しの「詳細」(`aria-pressed`)。詳細の欄は `ConversionAdvancedFields` (部品)・`useAdvancedConversion` (フック)・`advancedConversion.ts` (純粋な関数) に分け、`ConversionModal.tsx` には差し込みだけを足した。1 ファイルのときは、そのファイルのストリームを並べて除外できる。始められなかったときは、閉じずにサーバーの理由を出す (前は `alert` で「コンソールを見て」だった) | `components/FileExplorer/Modals/` |
| `ConversionModal.tsx` に残っていたインラインの `style` (形式のボタンの枠) を CSS Modules に移した | `ConversionModal.module.css` |
| 静的な変数の番人 (`mutable_statics`) は、写しの型 `FfmpegCapabilities` を「1 回だけ作る値」に足した | `src/lib.rs` |

## 決めたこと

- **1 つのファイルに書ける muxer は表で決める。** ffmpeg は「ファイルを自分で開くか」を答えない (Q0)。入力の `DEMUXERS` と同じく、全部の muxer をどちらかの表に置き、新しい ffmpeg の muxer は試験が決めさせる。
- **組み合わせの検査は ffmpeg に聞く。** コンテナとコーデックの対応表を手で持つと、ffmpeg の版で食い違う。生成した入力で 1 回書かせれば、ffmpeg 自身の理由が返る (0.06〜0.13 秒、答えは覚える)。コピーする流れは元のファイルのものなので、ここでは聞かない (ジョブが落ちたときに同じ理由の行が出る)。既定のまま (`keep`) の字幕も聞かない (元に字幕が無いことがある)。
- **詳細のモードは、映像の復号に GPU を使わない。** GPU を使うのは、名指しのハードウェアのエンコーダ (`*_nvenc`・`*_vaapi`) のときだけ。そのエンコーダが落ちても、ソフトウェアでやり直さない (利用者が選んだものなので)。
- **トラックの除外は 1 ファイルのときだけ。** ストリームの番号はファイルごとに違う。

## 試験

- `cargo test -p fs --lib`: 1,351 件が通り、既知の環境の理由の 2 件 (`child::a_child_cannot_read_the_workers_environment`・`pdftotext_and_soffice_give_the_text_through_the_converter`) が落ちた。`cargo test -p rag-core --lib`: 283 件が通り、既知の `converter_sandbox` の 1 件が落ちた。途中の 1 回では `shares::a_share_deleted_during_the_body_takes_nothing` と `jobs::a_job_on_a_disk_at_its_floor_is_answered_507` が負荷の下で 1 回ずつ落ち、どちらも単独と次の全体の実行では通った。
- 追加した試験: 表の並びと重なり・インストールされた ffmpeg の muxer が全部どちらかの表にあること・一覧の読み (凡例を読まない)・実験的とハードウェアの外し方・ffmpeg が無いと空・名前を引くだけで文字列を渡さないこと・数の範囲・コンテナと元の種類に合わせた流れの扱い・静止画・引数の組み立て・失敗の理由の行・実物の ffmpeg での組み合わせ (mp4 + mov_text は通り、mp4 + SubRip と WebM + H.264 は理由付きで断られ、答えは覚える)・API の「どちらか一方」と未知の項目。
- `cargo clippy --workspace --all-targets -- -D warnings`: 今回の変更には警告が無い。ただしこのホストの clippy (1.93) では、変更前から `core/src/openai_compat.rs:788` (nonminimal_bool)・`core/src/scratch.rs:138` (unnecessary_cast)・`src/vfs/link.rs:31` (collapsible_else_if) が落ちる。
- フロント: `tsc`・ESLint・vitest (`advancedConversion.test.ts`、`controlNames`・`clickables`・`modalDialogs`・`theme/__tests__`・locales) が通った。
- 画面: e2e の場面 `ex-conversion-advanced` を足し、ダーク・ライトで撮った。`ex-conversion` の前後の比較の差は、見出しに「詳細」のボタンが増えた分 (見出しの高さ 65→79px) と、本体のスクロール (`overflow-y: auto`) と、ダイアログの最大の大きさだけ。

## 実機で確かめていないこと

- dev のバックエンドに入れて、実物のファイルで詳細の変換を流すこと (共有の dev を差し替えないため)。dev の ffmpeg 8.0.1 での組み合わせは Q0 で手で確かめた。
- NVENC・VAAPI を名指ししたときのジョブ (GPU の持ち分を数えること)。
- スマホの幅での詳細の欄 (CSS は 768px で 1 列になる)。
