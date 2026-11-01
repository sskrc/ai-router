# ファイルのジョブを AI-Router に (段 C4、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/open/ai-router-2026-11-01.md) の C4 (設計は §4・§6 ジョブとサービス・§8 仮置き)。前の段は [ai-router-client-and-capabilities-2026-11-01.md](ai-router-client-and-capabilities-2026-11-01.md) (C1)・[ai-router-services-api-2026-11-01.md](ai-router-services-api-2026-11-01.md)・[ai-router-upscale-job-2026-11-01.md](ai-router-upscale-job-2026-11-01.md) (R5)・[ai-router-job-cancel-race-2026-11-01.md](ai-router-job-cancel-race-2026-11-01.md)・[yue2-turbo-cancel-race-2026-11-01.md](yue2-turbo-cancel-race-2026-11-01.md) (取り消しの競合)・[chat-jobs-beside-turn-2026-11-01.md](chat-jobs-beside-turn-2026-11-01.md) (A1)。利用者向けの文書は [docs/ai-router.md](../../ai-router.md) の「ファイルのジョブ」と [docs/ai-features.md](../../ai-features.md)。

## 何が起きていたか

C1 までで、RAG-System は「AI の何が使えるか」を AI-Router の答えで決めるようになったが、エクスプローラとチャットのジョブ (高解像度化・音源の分離・吹き替え・音楽と画像の生成・読み上げ・字幕の翻訳) は、まだ RAG-System の中でエンジンを呼び、GPU の順番待ち (`arbiter`) のグループを自分で借りていた。AI-Router に頼むジョブと API ができた (R5) ので、エンジンを動かす所をそれに替える。

## 変えたもの

ジョブの表 (`user_jobs`)・画面の進み具合・一覧・取り消し・フォルダへの保存 (`FileOps::create_unique`)・上限・失敗の記録は、RAG-System のままにした。

| 何 | どこ |
| --- | --- |
| **ジョブが AI-Router と話す所を 1 つにした** (`Remote`)。入力のファイルをディスクから流して仮置きに送る (取り消しで途中でも切れる)・`POST /v1/jobs` を頼む・1 秒ごとに `progress` と `stage` を読んで画面のジョブに写す・取り消しで `DELETE /v1/jobs/{id}`・出力を大きさと先頭のバイトと `Content-Type` を見ながらジョブの作業場所に取る (画像は作り直し、音は ffmpeg で最後まで読む)・仕事が終わったら (失敗・取り消しでも) 仮置きの入力とジョブ (出力ごと) を消す。AI-Router のコードは、ジョブの失敗の文にする (`engine_failed` → 「The AI engine failed」など) | `services/user_jobs/router_job.rs` (旧 `remote_ai.rs` を消した) |
| 高解像度化 | 元の画像を読み (パーサヘルパー・ImageMagick・向き)、PNG (アルファがあれば RGBA) にして送り、`upscale` のジョブを頼み、PNG を取る。AI-Router が読めない形 (HEIC・AVIF) も PNG にして送る。ローカルのエンジンの実行は、起動時のベンチマーク (C5 で消える) のためだけに残した | `user_jobs/upscale.rs` |
| 音源の分離 | ffmpeg で最初の音声トラックを FLAC (44.1 kHz・ステレオ・16 bit) にして送り (WAV の半分ほど。AI-Router がエンジンの WAV にする)、`separation` (モデルと stem) を頼み、stem を選んだ形式 (flac・wav・mp3) に ffmpeg で書く。切られたときの警告 (`truncated`) を画面に出す | `user_jobs/separation.rs` |
| 吹き替えの伴奏 | 動画の音を 1 分ずつ WAV に切り、1 分ごとに `separation` (stem は `instrumental` だけ) を `interactive` で頼む。モデルは開始のとき、行が許す、`instrumental` の stem を持つ最初のモデル | `user_jobs/dubbing.rs` |
| 音楽・カバー | `music`・`cover` を頼む。カバーは録音の範囲を FLAC にして送る。歌のない曲は、楽譜を先に作り (ジョブ 1)、歌の旋律を伴奏に移して曲を作る (ジョブ 2)。楽譜に作り方の記録をつけるのは今までどおり。AI-Router の行は、行の `service` (`music-gen`・`yue2-turbo`) から、AI-Router が答えた行の id に引く (`router_job::row_of`) | `user_jobs/music.rs`・`user_jobs/generation.rs` |
| 画像の生成 | 行の上限に切って `POST /v1/images/generations` (`response_format: "url"` で仮置きに置かせ、ファイルを流して取る)。呼びかけを切ると AI-Router がエンジンのジョブを止める (取り消し) | `user_jobs/image_job.rs` (新) |
| 読み上げ | `POST /v1/audio/speech` を `interactive` で呼ぶ。文の切り方と WAV の繋ぎは AI-Router のもの (RAG-System の `split.rs` は消し、`wav.rs` は WAV の形と長さを見る所だけ残した)。文は 4,096 字まで (AI-Router の上限) | `services/speech/` |
| 字幕の翻訳・吹き替えの訳 | `POST /v1/chat/completions` を `user_job` で呼ぶ (`reasoning_effort: none`・温度 0.2)。使う行は用途の割り当ての行のうち AI-Router の表にある行 (id で照らす)。LLM の枠・GPU の確保・モデルの使用は RAG-System では取らない | `services/subtitle_translate.rs`・`api/subtitle_translate.rs` |
| 高解像度化が出る・出ない | AI-Router の答え (`upscale` の系統が使えて、落ちていない) で決める。エンジン名 `upscale` を `Liveness::answers` が特別に引く。ローカルのプログラムが入っているかは見ない | `user_jobs/mod.rs` (`upscale_served`)・`services/liveness.rs`・`api/config.rs`・`api/jobs.rs`・`ai_chat/media_host.rs` |
| クライアントに足した | 入力を流して送る `upload_file_body`・出力を読む `file_content_response`・字幕の翻訳の `chat` (どれも足すだけ) | `router/client/src/` |
| RAG-System が再起動したとき、前の run が AI-Router に頼んだジョブを消す (表がメモリにあって出力を受け取る者がいない。走っていればエンジンを塞ぐ)。この run より前に作られたものだけ | `user_jobs/router_job.rs` (`remove_left_jobs`)・`app/startup.rs` |
| `JobRun` の `holder`・`hold_group` を消した (GPU のグループを RAG-System が持たなくなった)。取り消された (`Cancelled`) ジョブを `running` が `Running` に戻さない | `user_jobs/mod.rs` |

## 判断

- **ジョブの GPU の保持は RAG-System では取らない。** グループを借りて AI-Router に頼むと、同じ順番待ちが 2 つ重なる。順番は AI-Router が決める (§3 の `use_model`)。そのため、A1 の「チャットのターンが同じグループを確保していても、ターンが待つジョブは進む」は、**保持を取らない**ことで守られる。ターンが待つジョブ (`beside_turn`) は `interactive`、待たないものは `user_job` で頼むので、AI-Router の順番も A1 の前と同じ (ターン > 利用者のジョブ)。試験: ターンの確保が生きているあいだに、分離と高解像度化が通り、頼んだクラスが `interactive`・`user_job`。
- **エンジンの情報 (分離のモデルと stem・読み上げの声・音楽の能力・画像の上限) は、まだ RAG-System のエンドポイントの表の行のエンジンに尋ねる。** AI-Router にこれを答える API が無い (`/v1/capabilities` は系統の死活と LLM の行の能力だけ)。ジョブの頼み方は、AI-Router の表と RAG-System の表の行が同じ id・同じ service であることを前提にしている (セットアップが同じ表を両方に入れる。dev で、LLM・読み上げ・分離の行の id が一致することを確かめた)。AI-Router は頼まれたときに欄の範囲を確かめ直す (合わなければ 400、それはジョブの失敗の文になる)。C5 で RAG-System の表を消す前に、AI-Router が表のこれらを返す API を持つ必要がある (下の「決めてほしいこと」)。
- **分離の入力は FLAC。** 切り出しは RAG-System (動画の容れ物を AI-Router に渡さない・方針 §4)。WAV (44.1 kHz ステレオ 16 bit) は 1 分で 10 MB なので、20 分で 200 MB を超える。FLAC は半分ほどで、可逆なので音は変わらない。AI-Router は FLAC をエンジンの WAV にする。
- **高解像度化の入力は、いつも RAG-System が PNG にする。** AI-Router は HEIC・AVIF を読まない (415) が、RAG-System の高解像度化は読めるので、その入口を保つ。出力の PNG の作り直しはしない (エンジンのメモリの上限と 4 倍の画素数での重さ。AI-Router が PNG の頭と大きさを確かめている)。
- **画像の生成の出力は仮置きに置かせて流して取る** (`response_format: "url"`)。`b64_json` は答えの JSON の上限 (64 MiB) とメモリに縛られる。
- **音楽の `number` と曲の位置**: AI-Router は出力に、答えに入った曲の順で `music-<n>`・`score-<n>` と番号を付ける。2 曲のうち 1 曲目が失敗して 2 曲目だけが残ったとき、RAG-System からは 1 曲目に見える (記録の seed は 1 曲目の seed + 0)。失敗は `candidate_failed` の警告で知らせる。

## どう確かめたか

- `cargo test -p fs --lib`: 1,640 件のうち 1,637 件が通る。落ちるのは前から落ちる 3 件 (`pdftotext_and_soffice…`・`a_job_reserves_the_disk_until_its_work_is_over`・`a_child_cannot_read_the_workers_environment`)。`cargo test -p ai-router-client --lib`: 7 件が通る。`cargo clippy -p fs -p ai-router-client --all-targets -- -D warnings`: 0 件。番人 `duplicate_functions` (同じ本体の関数を 2 つ書かない) に一度落ちたので、各ジョブの `run` を `runs_on_router!` に 1 つにした。ホストの作業ツリーは他の列の書きかけでビルドできなかったので、`git archive HEAD` に自分のファイルを重ねた写しで流した。
- 偽の AI-Router (`user_jobs/fake_router.rs`。`/v1/files`・`/v1/jobs`・`/v1/audio/speech`・`/v1/images/generations`・`/v1/chat/completions` を HTTP で話す) の試験:
  - ジョブの開始と出力の保存: 高解像度化は、アルファのある画像が PNG のまま入力になり、`upscale` が頼まれ、PNG が出力になる。分離は、入力が FLAC (44.1 kHz・ステレオ・16 bit) で、頼んだ欄 (モデル・stem・クラス) がそのまま届き、stem が選んだ形式でフォルダに入る。吹き替えは、1 分ごとの分離が `interactive` で頼まれ、切り出した音だけが送られ、1 つ済むたびに取れる。音楽は、曲と楽譜の記録・pair の 2 曲目の seed・一方の失敗と警告 (`candidate_failed`・`truncated`)・歌のない曲の 2 つのジョブ (楽譜 → 移した楽譜で曲)・カバーの FLAC。画像の生成は、PNG を 1 枚ずつ作り直して確かめ、フォルダに入る。読み上げは `interactive` で呼ばれ、WAV の形を確かめる。字幕の翻訳は、番号の読み取り・文脈・メモリの写し・`user_job`・`reasoning_effort: none`・温度。
  - 進み具合: 偽のジョブが `running` のまま数回答え、画面のジョブの `stage` と `progress` が動く。
  - 取り消し: 走っているジョブの取り消しで `DELETE /v1/jobs/{id}` が 1 回届き、仮置きの入力とジョブが残らない。ジョブを作る要求の答えを止めて取り消すと、答えのあとにそのジョブが消える (`a_cancel_while_the_router_answers_deletes_the_job_it_made`)。画像の生成は、呼びかけが切られて AI-Router の呼び出しが切れる。取り消されたジョブが `running` で `Running` に戻らない。
  - 出力の確かめ: PNG でない出力・ない stem・失敗の符号 (`engine_failed`・`image_too_large`・`model_down`・`files_full`) が、ジョブの失敗の文になり、作業場所と仮置きが空になる。
  - A1: ターンが同じグループを確保している間、ターンが待つジョブ (`beside_turn`) は `interactive`、待たないジョブは `user_job` で頼まれ、どちらも待たずに通る (分離・高解像度化)。音楽・画像の生成も、ターンが待つとき `interactive`。
  - 高解像度化が出る条件: スイッチが入り、AI-Router が `upscale` を使えると答え、落ちていないときだけ (`up` は出る、`down`・`unavailable`・スイッチ切れ・AI-Router なしは出ない)。
- **dev** (コミット `dc788ccb` の `git archive` を別名の clean-src (`clean-src-c4`) に展開し、`fs`・`rag_index_worker` などを `RAG_BUILD_*` を渡して release で作り直した (2 分 43 秒)。`rag-backend`・`rag-index-worker` を入れ直し、`/api/fs/system/version` が `dc788ccb`・`dirty: false`)。本物の `rag-ai-router` につないで、ジョブをそれぞれ 1 回ずつ流した:

  | ジョブ | 結果 |
  | --- | --- |
  | 読み上げ (kokoro) | 200・WAV 310,844 バイト・17.2 秒 (最初の呼び出しで読み込みを含む) |
  | 高解像度化 (realesrgan) | 96×64 の PNG が 6.5 秒で `completed`、`pic__upscaled-swin2sr-lightweight-x2-64.png` がフォルダに入った。AI-Router の `jobs`・`files` は終わると 0 |
  | 音源の分離 (UVR-MDX-NET) | 14 秒の WAV が 16 秒で `completed`、`song (ボーカル).flac`・`song (伴奏).flac`。進み具合は `extracting` → `queued` → `separating` (10%) → `converting` → 100% |
  | 分離の取り消し | 走っているジョブ (`separating`) を `DELETE /api/fs/jobs/<id>` で取り消し (204)。4 秒後に job は `cancelled`・AI-Router の `jobs`・`files` は 0・フォルダに何も書かれていない |
  | 吹き替えの伴奏 | 読み上げの音声 (6 秒) で 1 分の分離が 11 秒、`instrumental-0000.wav` が取れる状態で `completed`。`jobs`・`files` は 0 |
  | 字幕の翻訳・吹き替えの訳 (gemma4:e4b) | 日本語の cue が英語に (2.2 秒・2.6 秒、`room` つき)。最初の 1 回は、モデルが載っていないところで索引が GPU を使っている最中だったため、120 秒の上限で `translation_failed` になった (原因は下の「残したこと」)。上限を 600 秒にして直した |
  | RAG-System の再起動 | 前の run が AI-Router に頼んだジョブ (走っている分離) が、起動のときに消えた (ログ: `AI-Router: removed the jobs the previous run left removed=1`) |

  試験の資料 (フォルダに入れた画像・音・出力・読み上げの音声、AI-Router の仮置き) は片づけた。dev の `rag-backend` を、片づけのあとで 1 回再起動した。
- **未**: 音楽・カバー (dev の AI-Router に `music` の系統が無い)・画像の生成 (`image-gen` の系統が無い)・HEIC/AVIF の高解像度化・チャットの中の高解像度化と分離を、画面かチャットから流しての確かめ (試験だけ)・設定の画面。

## 残したこと・範囲外

- **二重の順番待ちの間 (C2・C3 まで)**: ジョブは AI-Router の `use_model` で順番を待つが、インデックスと (C3 までの) チャットの LLM は RAG-System の `arbiter` で自分の GPU を決める。2 つの順番待ちは、互いが載せたモデルを知らないので、VRAM を取り合うと片方が待たされる。dev で、索引が走っている最中の最初の字幕の翻訳が 2 分を超えた。C2 (窓) と C3 で解ける。
- 上の「判断」の、エンジンの情報の API。
- 動画の変換 (ffmpeg・NVENC)・起動時のベンチマーク (`benchmarks/`) は、RAG-System に残した。ベンチマークは、ローカルのエンジンを直に呼ぶ (C5 で消える)。`Settings::image_upscale_offered`・`image_upscale::installed` (rag-core) は、ベンチマークだけが使う (C4 は `rag-core` を変えないため。C5 で消す)。
- チャットのターンの中の LLM は C3、インデックスは C2 の仕事で、触っていない。

## 決めてほしいこと

1. C5 の前に、AI-Router がエンジンの情報 (分離のモデル・stem、読み上げの声、音楽の能力、画像の上限) を答える API を足す (たとえば `GET /v1/capabilities` の行に載せる)。そうしないと、RAG-System の表を消せない。
2. 前提を保つために、RAG-System のエンドポイントの表と AI-Router の表が同じ id・service の行を持つことを、セットアップが保証し続ける (いまは同じ表を両方に入れている)。

## コミット

- `dc788ccb` 本体 (コード・試験・`docs/ai-router.md`・`docs/ai-features.md`・この文書)。main に push 済み。
- この文書の「どう確かめたか」と進捗表の C4 の ✅、字幕の翻訳の呼び出しの上限 (120 秒 → 600 秒) のコミット。
