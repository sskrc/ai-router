# YuE2 でできること: 楽譜・カバー・自然言語での手直し・その他 (2026-10-29)

利用者の問い: YuE2 には楽譜・既存の曲のカバー・自然言語での曲の手直し、ほかにも機能があるらしい。何ができるのか。

この文書は事実だけを書く。前の調査は [ai-media-services-and-settings-2026-10-23.md](../done/ai-media-services-and-settings-2026-10-23.md) の「音楽生成」、方針は [chat-features-2026-10-22.md](../../plan/done/chat-features-2026-10-22.md) の R。

見たもの (10-29 の時点):

- 公式のリポジトリ `multimodal-art-projection/YuE` の main。README・`docs/` (generation・covers・editing・benchmarks)・`examples/`・`src/yue2/` (版は `yue2-infer` 0.1.6)・エージェントのスキル `skills/yue2-music/` (v1.2.0)。
- モデルのカード (`m-a-p/YuE2-3B`・`m-a-p/SheetSage2`)、arXiv の要旨 (2609.33757)。
- デモのページ `map-yue2.github.io` のデータ (`data/cases.js`・`data/agentic-editing.js`)。
- ComfyUI の文書、NOIZ の `YuE2-Turbo` (README と `src/yue2/service.py`)。

音は聴いていない。技術報告の PDF は本文を読んでいない (要旨と README・docs の数字だけ)。

## 結論

YuE2 は 1 つの重み (YuE2-3B) で「作る」「カバー」「手直し」をする。3 つの違いは**楽譜をどこから持ってくるか**だけだ。

| | 楽譜の出どころ | YuE2 に渡すもの |
| --- | --- | --- |
| 作る | YuE2 が自分で書く | スタイル+歌詞 |
| カバー | 別のモデル SheetSage2 が元の曲の音から書き起こす | スタイル+歌詞+書き起こした楽譜 |
| 手直し | 外の LLM のエージェントが前の楽譜を書き換える | スタイル+歌詞+書き換えた楽譜 |

- **楽譜**は ABC 記譜法の文字列。歌の旋律 (`Vocal`) と楽器の旋律 (`Ins`) の 2 声と、和音の記号だけを持つ。YuE2 は楽譜を書き出せ、渡された楽譜どおりに曲を作れる。
- **カバー**で YuE2 は音を受け取らない。SheetSage2 が音を楽譜に起こし、YuE2 はその旋律で新しいスタイル・歌詞の曲を作り直す。元の歌い手の声は残らない。歌詞は別に用意する。
- **自然言語での手直し**は YuE2 の機能ではない。外の LLM のエージェント (公式のおすすめは GPT-6 Astra) が、頼まれた変更を楽譜・スタイル・歌詞の書き換えに直す。YuE2 はそれを受けて曲を**最初から全部**作り直す。区間だけの差し替えは無い。
- **YuE2-3B が YuE2 そのもの。** 公開された生成の重みはこれ 1 つで、論文・デモ・評価もこの重み (約 3.58B) で作られている。どの機能も 3B で動く (8 節)。
- **今の `music-gen` が使えるのは「作る」の一部だけ。** 楽譜・カバー・手直しは、どれも約束に通り道が無い。長さの扱いも YuE2 と合わない (7 節)。

## 1. 全体の形

- 1 つの AR–NAR Mixture-of-Transformers が、楽譜 (ABC) → 意味のトークン → 音響の潜在を順に作り、VAE が 48 kHz ステレオの音にする。
- 段ごとの API: `pipe.plan()` → `generate_semantic()` → `synthesize()` → `decode()`。まとめて呼ぶなら `pipe(**request)`。
- 要求の欄は `style` (別名 `tags`)・`lyrics`・`cot`・`seed`・`abc`・`cfg_scale`・`id` だけ (`src/yue2/protocol.py` の `SongRequest`)。
  - **無い欄** (公式のスキルが明言): 参照の音 (`reference_audio`)・音素 (`phonemes`)・`bpm`・ネガティブプロンプト・編集する区間・参照の歌い手。
  - **長さの欄も無い。** 曲の長さは歌詞と楽譜で決まる。
- 出力 (`save_artifacts`): `audio.flac`・`score.abc`・`plan.json`・意味のトークン・`latent.npy`・設定・時間・モデルの識別・ハッシュ。`result.json` に `truncated` (`abc` と `semantic` の 2 つ)。
- 関わるモデル:

  | モデル | 役目 | ライセンス |
  | --- | --- | --- |
  | `m-a-p/YuE2-3B` | 生成・楽譜の計画・カバー・手直し | CC BY-NC 4.0 + 作者の追加の許諾 |
  | `m-a-p/YuE2-Vae` | 既定の復号器 (聴く用) | 同上 |
  | `m-a-p/YuE2-Vae-legacy` | 論文の評価を再現する復号器 | 同上 |
  | `m-a-p/SheetSage2` | 音 → 楽譜 (カバーと手直し用) | CC BY-NC 4.0 |
  | `m-a-p/MERT-v2-FullSong`・`-30s` | 音楽の特徴量。SheetSage2 の符号器 | |

- ライセンス (README): 個人・クリエイター・音楽家は無料で、作った曲で収益を得てよい。学術は非商用。企業の商用は重みの商用ライセンスの相談。コード・スキル・文書は Apache-2.0。

## 2. 曲を作る (歌詞+スタイル → 楽譜 → 曲)

- `cot` で楽譜の扱いを選ぶ。

  | `cot` | 動き |
  | --- | --- |
  | `full` (既定) | 旋律と和音の楽譜を書いてから曲にする |
  | `melody` | 和音の無い旋律だけの楽譜を書く。伴奏は自由 |
  | `off` | 楽譜を書かずに直接曲にする。`abc` は渡せない |

- `style` にジャンル・楽器・声・言語・テンポを書く。例: `"English, warm piano pop, expressive female voice, ..., 88 BPM"`。
- `lyrics` は `[Verse]`・`[Chorus]` などの見出しの付いた歌詞。
- 長さの上限:
  - 公式の評価に「6 分の上限 (six-minute cap)」とある (`docs/benchmarks.md`)。
  - 意味のトークンの既定の上限は 9000、楽譜は 4096 (`protocol.py` の `GenerationConfig`)。9000 が 6 分に当たる (毎秒 25) というのは推測。
  - 上限に当たると `truncated` が立つ。音は再生できることがある。
  - ComfyUI のノードの `Max Duration` は 900 秒まで (ComfyUI の文書による。公式の実装との関係は確かめていない)。
- 言語:
  - 公式の一覧は無い。モデルのカードの札は中国語と英語だけ。
  - デモの曲のデータの `language` は、英語 56・中国語 31・**日本語 9**・ロシア語/韓国語/スペイン語 各 1。日本語の歌は作れる。品質は聴いていない。
- 速さと VRAM:
  - 4090 で 3.6 分 (214.85 秒) の曲に 71 秒。
  - VRAM は推奨 24GB。最大の文脈でのピークは 14.08GiB、普段は約 11GiB。
  - 要るもの: Linux・**BF16 の使える NVIDIA の GPU** (量子化しない既定は BF16 必須)・ホストの RAM 24GB・Python 3.12。
  - 1 つのパイプラインで同時に 1 曲。
- `seed` を固定しても、GPU・版・設定が違えば同じ曲にならない。

## 3. 楽譜 (ABC)

形 (`skills/yue2-music/references/abc-editing.md`):

```abc
X:1
T:
M:4/4
L:1/16
Q:1/4=88
V: Vocal clef=treble name="Vocal Melody" snm="Vocal"
V: Ins clef=treble name="Ins Melody" snm="Inst."
K:C
% verse
V: Vocal
"C"E2G2A2G2E2D2C4|"G"D2E2G2E2D2C2D4|...
V: Ins
Z4|
```

- 声は `Vocal` と `Ins` の 2 つ。**どちらも単旋律**。`Ins` は前奏・間奏・ソロの旋律で、ピアノの和音の譜ではない。
- 和音は `Vocal` の中の `"Am7"` のような記号。歌が休みの間も `Vocal` に書く。
- 曲の区切りは `% verse`・`% chorus` などの注釈。1〜4 小節ごとに `Vocal` と `Ins` の塊が交互に並ぶ。テンポは `Q:`、拍子は `M:`、調は `K:`。
- **歌詞は楽譜に入らない** (`w:` は使えない)。歌詞は `lyrics` で別に渡す。
- ABC の全部ではなく、限られた方言。三連符・装飾音・和音の積み重ね・繰り返し記号・スラーなどは、付属の検査の道具が断る。
- 楽譜の出し入れ:
  - 書き出す: `pipe.plan(...)` → `plan.save(dir)` で `score.abc`。CLI は `yue2 generate --stage plan`。
  - 渡す: `abc=` (CLI は `--abc-file`) と `cot="full"` か `"melody"`。渡すと YuE2 の計画の段を飛ばす。`cot="melody"` でも和音の記号は自動では消えない。
  - 保存した計画の中のファイルを直接書き換えると、読み込みの検査で落ちる。書き換えた楽譜は新しい要求として渡す。
- 検査の道具 `scripts/abc_tools.py` (GPU 不要):
  - `inspect`: 音の高さ・長さ・小節・和音の位置を JSON に出す。
  - `compare`: 2 つの楽譜で、鳴る音・時間・拍子・テンポが同じかを見る (`--voices Vocal`・`--allow-tempo-change`)。
  - `strip-chords`: 和音の記号だけを外す (`--keep-voice` で片方の声だけ残す)。
- 楽譜どおりに鳴るか (公式の評価、192 曲・3,844 録音、`docs/benchmarks.md`):

  | 書き換え | 書き換えが音に出た割合 (0〜100) | 書き換えていない所の旋律が残った割合 |
  | --- | --- | --- |
  | 旋律 (サビの 4 小節まで、2 音階上げる) | 84.17 | 93.10% |
  | 和音 (根音と低音を替える) | 79.54 | 93.43% |
  | リズム (4 分と 8 分を入れ替える) | 73.43 | 94.34% |
  | 調 (−5〜+5 半音) | 90.58 | |
  | テンポ (0.8 倍・1.2 倍) | 95.68 (Acc2) / 75.92 (Acc1) | |

- 楽譜の画像・PDF・MIDI は SheetSage2 の `render.py` が出せる (PDF・SVG・PNG・ピアノの WAV)。YuE2 自身は ABC の文字列だけを出す。デモのページには、録音に合わせて音符が赤くなる楽譜のプレーヤーがある。

## 4. 既存の曲のカバー

手順 (`docs/covers.md`・スキル):

1. SheetSage2 で元の録音を楽譜に起こす (`infer.py song.mp3 --output cover-score --melody-only`)。
2. 書き起こしを聴いて直す (音の取りこぼし・拍子・調・曲の区切り)。誤りはそのままカバーに出る。
3. 和音の記号を外す (`abc_tools.py strip-chords`)。
4. 歌詞を用意し、見出しと順番を楽譜の区切りに合わせる。
5. `cot="melody"`・新しいスタイル・歌詞・楽譜で生成する。

- 和音を残して `cot="full"` にすると、元の和声も保つ (公式は「旋律と和声の楽譜からの作り直し」と呼ぶ)。外すと伴奏を新しいスタイルに合わせやすい。
- 評価 (948 曲): 楽譜全部 (旋律+和音) を渡すと、元の曲と同じ曲と判定される割合 (CLEWS mAP) が 0.647。楽譜無しでは 0.006。和音を外すとスタイルへの寄せと音の質が上がり、元の曲らしさは下がる。カバー専用の学習はしていない。
- **元の歌い手の声・音そのものは保たない。** 旋律を条件として渡すだけ。
- SheetSage2 は旋律 (歌と楽器を別に)・和音・拍・調・曲の構造を起こす。**歌詞は起こさない。** 歌詞は元の歌詞を使うか、聞き取って直す。訳すときは音節の数・強勢・母音の長さを音符に合わせる。
- SheetSage2 の動かし方:
  - YuE2 と依存の版が違うので別の環境に入れる (Python 3.10/3.11、FFmpeg 6.1 の共有ライブラリ、PyTorch 2.8.0 cu126)。
  - カードの「57.2M」は、SheetSage2 の頭と MERT の LoRA の分だけ。読み込むと MERT-v2-FullSong (632.4M、F32 で 2,412.6MiB) も載る。合わせて約 690M。
    - 重みは BF16 で約 1.3GiB。ComfyUI の `sheetsage2_bf16.safetensors` は 1,322.6MiB。
    - FP32 では約 2.6GiB (218.1MiB + 2,412.6MiB)。
  - 推論の既定は BF16。`dtype="fp32"` も選べる。GPU が無ければ CPU (FP32) で動く。
  - **VRAM の実測値はどこにも出ていない** (カード・スキル・技術報告・yue2.cpp)。
    - 公式のスキルは「モデルが実行ごとに報告する `peak_gpu_mib` で見積もれ」と書くだけ。
    - YuE2-Turbo は、YuE2 が載った後に 8GiB 空いているときだけ SheetSage2 を GPU (BF16) に置き、足りなければ CPU に置く (`YUE2_SHEETSAGE_MIN_FREE_GIB` の既定 8)。
    - 公式の CLI と Turbo の CLI は、書き起こしを先に済ませ、SheetSage2 を下ろしてから YuE2 を載せる。
  - 長い曲は 300 秒の窓で区切る (24 kHz のモノラル)。窓の長さは曲の長さで変わらない。
  - 入力はモノラル 24 kHz に直される。長い曲は 300 秒の窓を重ねて処理する。
  - 2 つのモデルは順に動かして同じ GPU を使う。
- 公式の文書は、既存の曲の権利には触れていない。

## 5. 自然言語での手直し (エージェントによる編集)

### 仕組み

- YuE2 は「ここをこう直して」という文を受け取らない。手直しは**外の LLM のエージェント**と YuE2 の分業。
  1. 元の楽譜・スタイル・歌詞で、元の曲を作って残す。
  2. 守るもの (旋律の音の高さとリズム・歌詞・テンポ・曲の構成など) を決める。
  3. エージェントが、利用者の文を受けて、新しい楽譜・新しいスタイルや歌詞・変更の記録 (どの小節の何を変えたか) を書く。
  4. `abc_tools.py compare` で、守るはずのものが守られたかを見る。
  5. YuE2 が曲を作り直す。前後を聴き比べる (`scripts/listen.py` が比べる HTML を作る)。
- エージェントは `SKILL.md` の束を読める物なら何でもよい。公式のおすすめは GPT-6 Astra。スキルには OpenAI 向けの設定 (`agents/openai.yaml`) が付く。手直し専用の重みは無い。
- スキルは、別のエージェントに前後の楽譜を見比べさせることも勧めている。

### 直せるもの・直せないもの

- 直せる:
  - 和音 (リハーモナイズ)・旋律・テンポ・曲の構成 (区切りの削除・繰り返し・並べ替え) → 楽譜
  - 楽器・雰囲気 → スタイルの文
  - 歌詞・訳詞 → 歌詞
- 楽器を外すことはスタイルの文に書くだけで、音から本当に消える保証は無い。
- 区切りを消す・並べ替えるときは、楽譜と歌詞の見出しを両方直す。
- **毎回、曲を最初から全部作り直す。** 直した所の外でも、歌い方・声色・波形は変わる。同じ `seed` でも同じにはならない。区間だけの差し替え (インペインティング) は無い。

### デモ「The Last Train」の 9 段

デモのデータ (`data/agentic-editing.js`) にある利用者の頼みは次のとおり。14 の版ができた。

| 段 | 利用者の頼み (要約) |
| --- | --- |
| 1 | ポップの曲を作る。モデルに楽譜を書かせてから曲にする (中国語の歌) |
| 2 | 旋律と歌詞はそのまま、和音をジャズ寄りにする。スタイルも変える |
| 3 | ギターを外す。もっとスウィングさせる。旋律も少し変えてよい |
| 4 | 中間に「きらきら星」を自然につなげて入れる |
| 5 | つなぎが唐突。歌詞を直し、テーマを入れてからジャズのソロに発展させる。`[saxophone solo]` を足し、テンポを落とす |
| 6 | テーマを 1〜2 回戻してから発展させる |
| 7 | 冒頭だけでなく、旋律を全部使う (度数で 6 フレーズを指定) |
| 8 | 2 回目は新しい和声にする。調を離れ、リズムも変える |
| 9 | 歌詞を英語にし、音節と音素を音符に合わせる。旋律と和音のぶつかりを直す |

## 6. その他の機能

- **歌の無い曲** (スキルの `instrumental/`、09-25 に追加):
  - YuE2 に楽譜を書かせ、`Vocal` の音符を全部 `Ins` に移し、歌詞を空か見出しだけにして作り直す。
  - 楽譜や音から作る「楽器だけのカバー」もできる。`--keep-harmony` で元の和声を残す。
  - 音源から歌を消す処理 (分離) ではない。歌が混じらないかは聴いて確かめる。
  - 公式の API の `lyrics` は空の文字列を断らない。楽譜を移さずに空の歌詞で歌の無い曲になるかは、文書に無い。
- **段の結果の使い回し**: 同じ潜在を別の復号器で復号し直せる (`YuE2-Vae` と `-legacy`)。曲を変える手直しには使えない。
- **`cfg_scale`** (0〜20、既定は `full`/`melody` で 1.0、`off` で 1.01): スタイルへの寄せを強める。実験扱い。
- **何本か作って選ぶ**: 論文の評価は 2 本 (標準) と 8 本 (best-of-8) から選んでいる。選ぶのは API の外。YuE2-Turbo は 1 回の要求で 2 本 (`n=2`) まで。
- **まとめて流す**: `yue2 batch --input requests.jsonl` (順に 1 つずつ)。`yue2 doctor` で環境を確かめる。
- **VRAM と速さの選択肢** (`YuE2Pipeline.from_pretrained` の引数):
  - `quantization="fp8"`: 実験。AR の段だけ。compute capability 8.9 以上。
  - `offload_ar`: AR を退避する。
  - `backend="vllm"`: vLLM で動かす。
  - `memory_budget_gib`: 12 以下なら VAE を小さい塊で復号する。
- **MERT2**: 音楽の特徴量 (毎秒 25 フレーム・1024 次元)。生成には要らない。
- **ComfyUI** (v0.36.0 以上):
  - 雛形は「YuE2: Text to Music」と「YuE2: Music Cover」。
  - ノードは `YuE2 Generate ABC`・`YuE2 Generate Music`。
  - 重みは int8 の `yue2_3b_int8_convrot.safetensors` と `sheetsage2_bf16.safetensors`。
- **YuE2-Turbo** (NOIZ、Apache-2.0、09-21 作成、公式の README からリンク): HTTP のジョブの API とブラウザの画面 (Studio)。
  - 要求と取り出し:
    - `POST /v1/jobs`: 欄は `style`・`lyrics` (空は不可)・`cot`・`seed`・`abc` (64,000 字まで)・`cfg_scale`・`n` (1〜2)。
    - `POST /v1/covers`: multipart、40MB まで。中で SheetSage2 → `cot=melody`。
    - `GET /v1/jobs/{id}`: 様子を聞く。
    - `GET /v1/jobs/{id}/audio`・`/score`: FLAC と ABC を取る。
    - `POST /v1/jobs/{id}/cancel`: トークン・ODE の段・復号の塊の境目で止まる。
  - 鍵は Bearer (`YUE2_API_KEY`、16 字以上)。
  - 状態は `queued`・`running`・`succeeded`・`truncated`・`failed`・`cancelled`。
  - 試したのは RTX 5090 (32GB)。常駐で約 18GB を使う。24GB の板では同時の数を下げるよう書いてある。1 本の要求で 1.68 倍、4 本同時で 3.31 倍速い (自己申告)。
- **すぐ試せる所**: NOIZ の無料のデモ (`yue.noizai.net`)、ローカルの画面 Maestro。

## 7. このリポジトリの `music-gen` で使える機能

パスは `apps/backend-rs/` からの相対。行番号は 2026-10-29 (717203d1) の時点のもの。

### 今の `music-gen` がすること

- チャットの道具 `generate_music` (`src/ai_chat/schema.rs:396-415`) が AI に見せる欄は `tags`・`lyrics` (省くと歌の無い曲)・`duration` (秒)・`seed`・`title`・`parent_path`・`output` だけ。
- エンジンに送るのは `tags`・`lyrics`・`duration`・`seed` (`core/src/ai_service_client/heavy.rs:130-134`)。`lyrics` は空白だけなら `null` にして送る (`src/services/user_jobs/generation.rs:297-302`)。
- 取るのは `music` という名前の**音の出力 1 つだけ** (`generation.rs:292-296`)。エンジンが楽譜を出しても、取りにいかない (`src/services/user_jobs/remote_ai.rs:251-262` は期待した出力だけを取る)。
- できた音が行の上限の秒数 (`max_duration`、既定 120、最大 600、`core/src/config.rs:153-155,199-201`) より長いと、ジョブは失敗になる (`src/services/user_jobs/output_check.rs:96-97`)。
- エンジンの側 (約束で話す層) はこのリポジトリに無い。本物のエンジンではまだ試していない (prs の chat-generate-image-music-2026-10-23.md)。
- 層は別の PC で動いている。dev の `music-gen` の行は `http://100.121.100.50:18500` (グループ `H100`、`max_duration` 600)。10-29 に GET で確かめたこと:
  - `/api/ai/status` は `{"status":"ok","loaded":false,"busy":false,"ready":true,"queued":0}`。
  - `/api/ai/about` は `engine: "yue2"`・`version: "0.1.5"`・`model: "m-a-p/YuE2-3B"`・`license: "CC-BY-NC-4.0"`。
  - 約束に無いパス (`/health/ready` など) は `404`。
  - 層のソースはこの PC に無い。`duration` と `lyrics: null` をどう扱うかは分からない。

### YuE2 の機能ごとの対応

| YuE2 の機能 | 今の `music-gen` で | 理由 |
| --- | --- | --- |
| 歌詞+スタイル → 曲 | **一部だけ使える** | `tags` → `style`、`lyrics` → `lyrics` は渡せる。`cot` は選べない |
| 曲の長さ | **合わない** | YuE2 に長さの欄が無い。`duration` は伝わらず、行の上限 (既定 120 秒) を超えた曲は失敗になる |
| 歌の無い曲 (`lyrics` 無し) | 層しだい | YuE2 は歌詞を受ける前提。歌の無い曲はスキルの手順 (楽譜の声を移す) を層が再現する必要がある |
| 楽譜を書き出す | **使えない** | 出力は音 1 つ。楽譜は取らない |
| 楽譜を渡して作る | **使えない** | 要求に `abc` も `cot` も無い |
| カバー | **使えない** | 元の曲の音を送る道が無い。SheetSage2 も無い |
| 自然言語での手直し | **使えない** | AI が前の楽譜を読めず、書き換えた楽譜を渡せない。`tags` や `lyrics` を変えて作り直すと、旋律ごと別の曲になる |
| `cfg_scale`・何本か作って選ぶ | 使えない | 欄が無い。出力も 1 つ |
| 種 | ほぼ使える | 約束は 0〜2^32-1、YuE2 は 0〜2^63-1 |

- YuE2 の手直しは、外の LLM が楽譜を書き換える作りになっている。チャットの AI はこの「外の LLM」に当たる。ただし今の道具では、楽譜を読むことも渡すこともできない。

### 約束の欄の違い

約束は `docs/ai-service-protocols.md` の `music-gen`。

| | 約束 (今) | YuE2 |
| --- | --- | --- |
| スタイル | `tags` (1〜1,000 字) | `style` (別名 `tags`)。Turbo は 2,000 字まで |
| 歌詞 | `lyrics`、`null` で歌の無い曲 | 文字列が要る。歌の無い曲はスキルの手順 (楽譜の声を移す)。Turbo は空を断る |
| 長さ | `duration` (5〜600 秒) | 欄が無い。歌詞と楽譜で決まり、上限は約 6 分 |
| 種 | 0〜2^32-1 | 0〜2^63-1 |
| 楽譜 | 無い | `cot` と `abc` で出し入れする |
| カバー | 無い | SheetSage2 → `abc`。Turbo は `POST /v1/covers` |
| 出力 | 1 つ (`music`) | 音 (FLAC) と楽譜 (ABC) |
| ジョブの API | `POST /api/ai/generate`・`GET /api/ai/jobs/{id}`・`DELETE` | Turbo は `POST /v1/jobs`・`/cancel`・状態の名前も違う |

- Turbo の URL を行にそのまま入れても話せない。約束の形に直す層が要る。
- 10-23 の調査の「HTTP のサーバーは無い」は、公式のリポジトリについては正しい。ただし、そのときすでに Turbo (09-21 作成) があり、公式の README から指されていた。
- 10-23 の調査の「日本語の歌に対応」は、デモの 9 曲で裏が取れる。モデルのカードの札には無い。
- BF16 が要るので、Pascal の機械 (compute capability 6.x) では既定のままでは動かない。FP8 の選択肢は 8.9 以上。方針どおり別の機械で動かす前提と食い違いは無い。

## 8. YuE2-3B との関係

- Hugging Face の `m-a-p` (作者の組織) にある YuE2 は `YuE2-3B`・`YuE2-Vae`・`YuE2-Vae-legacy` の 3 つ (10-29 に API で確かめた)。**生成の重みは YuE2-3B だけ。** 大きい版・小さい版は出ていない。
- 技術報告は「本体のモデルは約 3.58B」と書き、リンク先は `m-a-p/YuE2-3B`。
  - 構造: 28 層・幅 2,048・文脈 24,576・音響は 25 Hz の 64 次元・学習は bfloat16。
  - 学習の音源は 346,000 時間。
- 作る・カバー・楽譜の手直し・エージェントの手直しは、どれも「同じ重み (the same checkpoint)」で評価している (技術報告・README)。カバー用・手直し用の別の重みは無い。
  - カバーの評価は「一般の生成の重み」を使い、カバー用の学習はしていない (`docs/benchmarks.md`)。
  - The Last Train の手直しも「同じ YuE2 のモデル」が毎回の版を作った (技術報告 5.4 節)。
- だから、1〜6 節の機能はどれも YuE2-3B でできる。違いが出るのは動かす道具の側だけ。

  | 動かす道具 | 重み | 作る | 楽譜の出し入れ | カバー | 手直し |
  | --- | --- | --- | --- | --- | --- |
  | 公式 (`yue2-infer` + スキル) | YuE2-3B (BF16) | ○ | ○ | ○ (SheetSage2 は別の環境) | ○ (外の LLM+スキル) |
  | YuE2-Turbo | 同上 | ○ | ○ (`abc`・`/score`) | ○ (`/v1/covers`) | 道具は無い |
  | ComfyUI | int8 に変えた 3B | ○ | ABC を出すノードと受ける口がある | ○ (雛形あり) | 道具は無い |
  | yue2.cpp (GGML) | Q8_0 などに変えた 3B | ○ | ○ (`yue-plan` が `score.abc`) | ○ (書き起こしも同梱) | 道具は無い |
  | audio.cpp | BF16・Q8_0・Q4_0 の 3B | ○ | 楽譜を受ける (`abc_file`) | ○ (`cot=melody`) | 書いていない |

- 有志の量子化 (GGUF・MLX・FP8・NVFP4 など) や LoRA・マージが多数ある。重みは同じ 3B を縮めたもので、別のモデルではない。質の変化は作者の評価に無い。
- yue2.cpp は BF16 を要らず、CPU・CUDA・Vulkan で動くと書いている (Q8_0 で 65 秒の曲のピークが 5.8GB)。古い GPU で動くかは書いていない。yue2.cpp は Q4 を出していない (「Q5 より下で壊れる」)。

## 9. YuE2-Turbo の API (ソースで確かめた形)

`NoizAI/YuE2-Turbo` の main (7c88813b、2026-09-22。これより後のコミットは 10-29 の時点で無い) の `src/yue2/service.py`・`service_store.py`・`cover.py`・`pipeline.py`。

### サーバー

- FastAPI (`Noiz YuE2` 0.1.0)、uvicorn のワーカー 1 つ。待ち受けの既定は `127.0.0.1:8000` (`YUE2_HOST`・`YUE2_PORT`)。
- 鍵は `Authorization: Bearer <YUE2_API_KEY>` (16 字以上)。違えば `401`。`/health/*` だけは鍵が要らない。
- 重みは GPU に常駐する (`YUE2_RESIDENT_MODELS` の既定は true)。**モデルを下ろす API は無い。**
- 1 つの仕事の時間の上限は 1,200 秒 (`YUE2_TASK_TIMEOUT_SECONDS`)。超えると `failed`・`timeout`。
- サーバーが走っている途中で止まると、走っていたジョブは次の起動で `failed`・`worker_interrupted` になる。待っていたジョブは残る。

### 道

| 道 | 鍵 | 中身 |
| --- | --- | --- |
| `GET /health/live` | 不要 | `{"status": "alive"}` |
| `GET /health/ready` | 不要 | `200 {"status": "ready"}`。読み込み中は `503 {"status": "loading"}`、起動に失敗したら `503 {"status": "failed"}` |
| `GET /internal/load` | 要 | 待ち行列の様子: `active_requests`・`queue_depth`・`items`・`ready`・`capacity`・`ar_concurrency`・`nar_batch_size` |
| `POST /v1/jobs` | 要 | 曲を作る (JSON)。`202` でジョブを返す。同じ `Idempotency-Key` と同じ本体なら `200` で前のジョブを返す |
| `POST /v1/covers` | 要 | 音からカバーを作る (multipart)。`202` でジョブ |
| `GET /v1/jobs/{id}` | 要 | ジョブの様子 |
| `POST /v1/jobs/{id}/cancel` | 要 | 取り消す。待っているジョブはその場で `cancelled` |
| `GET /v1/jobs/{id}/audio` | 要 | `audio/flac` |
| `GET /v1/jobs/{id}/score` | 要 | `text/plain; charset=utf-8` の ABC |

- 結果のファイルは、`succeeded` か `truncated` のジョブだけが返す。それ以外は `409`。`cot: "off"` のジョブは楽譜が無く `404`。
- **楽譜だけ・書き起こしだけを返す道は無い。** 楽譜は、音まで作り終えたジョブからしか取れない。
- ジョブを消す道は無い。結果は 24 時間か、全部で 5GiB を超えるまで残る (`YUE2_ARTIFACT_RETENTION_SECONDS`・`YUE2_ARTIFACT_MAX_GIB`、300 秒ごとに片づけ)。カバーで受けた音は `covers/<sha256>.bin` に置かれる。
- 待ち行列が `YUE2_MAX_PENDING` (既定 16) で埋まると `429`、準備ができていなければ `503`。どちらも `Retry-After: 5`。同じ `Idempotency-Key` で本体が違えば `409`。
- 誤りの本体は FastAPI の形 `{"detail": "..."}`。`POST /v1/jobs` の欄の誤りは `422 {"detail": [{"loc": ..., "msg": ..., "type": ...}]}`。

### `POST /v1/jobs` の本体

欄の外は断る (`extra="forbid"`)。

| 欄 | 範囲 | 既定 |
| --- | --- | --- |
| `n` | 1 か 2 | 1 |
| `style` | 1〜2,000 字、空白だけは不可 | 必須 |
| `lyrics` | 1〜16,000 字、空白だけは不可 | 必須 |
| `cot` | `full`・`melody`・`off` | `full` |
| `seed` | 0〜2^63-1 | **831001 (固定)** |
| `abc` | 1〜64,000 字。`cot: "off"` とは組めない | なし |
| `cfg_scale` | 0〜20 | なし |

- 見出しは `Idempotency-Key` (1〜128 字) と `X-Admission-Id` (128 字まで)。
- `cfg_scale ≠ 1` と `cot: "off"` は、Turbo の速い道でなく元の PyTorch の道で作る。
- `seed` を省くと毎回 831001 になる。同じ歌詞とスタイルなら、同じ曲を作り直すことになる。

### `POST /v1/covers` の本体 (multipart)

- 欄は `audio` (ファイル、空でなく 40MiB まで)・`style`・`lyrics`・`seed` (既定 831001)・`cfg_scale`。`n`・`cot`・`abc` は無い。
- 中の流れ:
  1. SheetSage2 で旋律だけの楽譜に起こす (`melody_only`。段は `transcribing`)。
  2. 起こした楽譜を `abc` に、`cot` を `melody` にして、ふつうの生成に回す。
- 書き起こしは GPU なら BF16、CPU なら FP32。SheetSage2 は最初のカバーで読み込み、その後も載ったまま (`close` を呼ぶ所が無い)。
- 和音を残す書き起こしは選べない。
- 返る楽譜 (`/score`) は、起こした旋律の楽譜。

### ジョブの形

```json
{ "id": "…", "admission_id": null, "status": "running", "stage": "semantic",
  "created_at": 0, "updated_at": 0, "started_at": 0, "finished_at": null,
  "cancel_requested": false, "tokens": {"abc": 120, "semantic": 3400},
  "result": null, "error": null }
```

- `status` は `queued`・`running`・`succeeded`・`truncated`・`failed`・`cancelled`。
- `stage` は `queued` → `claimed_waiting` → (`transcribing`) → `planning` → `semantic` → `synthesis` → `decode` → `saving` → `finished`。
- 進み具合の割合は無い。`tokens` の数だけ。
- `result` (終わったとき) の欄:
  - `audio_url`・`score_url` (`cot: "off"` なら `null`)
  - `audio_seconds`・`sample_rate`
  - `truncated: {"abc": bool, "semantic": bool}`
  - `timing`・`configuration`
- `error` は `{code, message}`。`code` は `timeout`・`invalid_generation` (入力の誤り。楽譜と文脈の長さを見よ)・`inference_failed`・`worker_interrupted`。
- `n: 2` のとき:
  - 返るのは「組」(`kind: "group"`・`candidate_ids`)。子は `seed` と `seed+1` の 2 つ。
  - 組の `status` には `partial_failed` もある。
  - `result.outputs` は子ごとの結果。音と楽譜は、子の `id` で取る。

## 確かめていないこと

- 日本語の歌の質 (聴いていない)。
- 楽譜を移さずに空の歌詞で歌の無い曲になるか。
- ComfyUI の 900 秒と、公式の約 6 分の上限の関係。
- デモの手直しに使った LLM (データに名前が無い)。
- 24GB の板での Turbo の実際の VRAM と速さ。
- 既存の曲のカバーの権利の扱い (公式の文書に無い)。
- 量子化した 3B (ComfyUI の int8・GGUF) で、楽譜どおりに鳴る割合や音の質がどれだけ落ちるか。
- yue2.cpp が Pascal の機械で動くか。

## 出典

- https://github.com/multimodal-art-projection/YuE (README・`docs/generation.md`・`docs/covers.md`・`docs/editing.md`・`docs/benchmarks.md`・`examples/`・`src/yue2/protocol.py`・`src/yue2/pipeline.py`・`skills/yue2-music/`)
- https://huggingface.co/m-a-p/YuE2-3B ・ https://huggingface.co/m-a-p/SheetSage2
- https://arxiv.org/abs/2609.33757 (YuE2) ・ https://arxiv.org/abs/2610.05336 (SheetSage2)
- https://map-yue2.github.io/ (`data/cases.js`・`data/agentic-editing.js`)
- https://docs.comfy.org/tutorials/audio/yue2/yue2
- https://github.com/NoizAI/YuE2-Turbo
- 技術報告 `docs/technical_report.pdf` (3.58B・Table 13・5.4 節)
- https://huggingface.co/api/models?author=m-a-p&search=YuE2 ・ https://huggingface.co/Serveurperso/YuE2-GGUF (yue2.cpp) ・ https://huggingface.co/audio-cpp/Yue2-3B-GGUF
- https://gigazine.net/news/20260911-yue2-music-generation-ai/
