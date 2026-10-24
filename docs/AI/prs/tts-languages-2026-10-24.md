# 吹き替えを日本語以外の言語でも作れるようにした (2026-10-24)

[tts-kokoro-2026-10-24.md](tts-kokoro-2026-10-24.md) で、Kokoro の声は日本語だけにしていた。依頼は「TTS モデルが対応している他の言語の吹き替えも作れるように」。

## 原因

制限は吹き替えの側ではなく、読み上げのワーカー (`tts_worker.py` の `LANGUAGES = {"j": "ja"}`) にあった。吹き替えの言語は、エンジンの声の一覧から決まる (`dubLanguages`、バックエンドの `engine.voices`)。声の一覧が日本語だけだったので、吹き替えも日本語だけだった。

日本語以外を止めていた理由は、espeak-ng だった。英語などの読みは espeak-ng を通り、`espeakng-loader` 0.2.4 に入っている espeak-ng は起動のときに `Error processing file .../phontab` と出してプロセスごと終わる。**システムの espeak-ng (apt の `libespeak-ng1`) を使えば落ちない**ことを dev で確かめた (米・英・西・仏・ヒンディー・伊・葡・独・韓・露の読みを作れた)。

## 何を変えたか

- **言語**: Kokoro の言語 9 つ (`a`・`b` 英語の米・英、`e` スペイン語、`f` フランス語、`h` ヒンディー語、`i` イタリア語、`j` 日本語、`p` ポルトガル語、`z` 中国語) を声の一覧に出す。声は各言語 1〜7 個 (計 25)。`models.json` に 20 個足し、sha256 を固定した。
- **使える言語は、実機の状態で決める** (`available_letters`): 日本語は今まで通り、中国語は `jieba`・`pypinyin`・`cn2an`・`ordered_set` が入っているとき、`e f h i p` は eSpeak NG が入っているとき、英語 (`a b`) はそれに加えて spaCy の `en_core_web_sm` があるとき。足りない言語は声の一覧に出ず、その言語の要求は 422 (`unsupported`)。
- **システムの eSpeak NG を使う**: `phonemizer` (misaki の eSpeak の読みの経路) に、システムのライブラリとデータのパスを渡す (`_use_system_espeak`)。misaki は import のときに espeakng-loader のパスを入れるので、kokoro を入れた後に上書きする。場所は Debian の multiarch を含む数か所を glob で探す。
- **英語は取得済みの spaCy のモデルを使う**: misaki は `en_core_web_sm` を名前で頼み、パッケージが無いとダウンロードする。実行時に取りに行かないため、`spacy.load`・`spacy.util.is_package` を、取得済みの場所を指す形に差し替える (`_use_local_spacy`)。
- **eSpeak の言語は 1 文 1 行にして渡す**: Kokoro は eSpeak の読みを切らず、上限を超えた分を落とす (警告に「長い文は `\n` で切れ」とある)。`.?!;:。？！` の後を改行にする。
- **取得**: `models.json` に声 20 個と、spaCy のモデル (`en_core_web_sm-3.8.0` の wheel、約 12.8MB、`spacy/en_core_web_sm` に展開) を足した。`fetch_models.py` は変えていない (既存の `unzip` で足りた)。
- **依存**: `pyproject.toml` に `cn2an`・`jieba`・`ordered-set`・`pypinyin`・`pypinyin-dict` (misaki の `zh` の中身)。`jieba` は sdist だけなので `sdists` に足した。`uv.lock` と `locks/{cuda,cu126,cpu}.txt` を `scripts/hashed-locks.py lock` で作り直した (uv は一覧の見出しの 0.13.5)。
- **セットアップ**: `setup/container/10-packages.sh` の基本パッケージに `libespeak-ng1` (データの `espeak-ng-data` も依存で入る)。
- **クレジット**: 中国語 (misaki・jieba・pypinyin・cn2an、MIT) と、eSpeak NG (GPL-3.0)・spaCy のモデル (MIT) を `about` に足した。
- **翻訳の言語**: ヒンディー語を足した (`subtitle_translate::LANGUAGES` と `SUBTITLE_LANGUAGES`)。吹き替えの言語は「声がある言語」なので、`ko`・`de`・`ru` は Kokoro に声が無く、吹き替えには出ない (字幕の翻訳には出る)。

## 試験

- ai-worker (unittest、dev の venv): `test_tts_api.py` (使える言語に応じた声の一覧・言語の足りない声の拒否・eSpeak/spaCy/中国語の有無から文字を決める・eSpeak の言語だけ文を切る・声の言語ごとの合成) と `test_fetch_models.py`、21 件。
- フロント: `dubLanguages.test.ts` (Kokoro の言語で出る言語の並び、`ko`・`de`・`ru` が出ない)。全体 240 ファイル 2,084 件、tsc、eslint が通った。
- バックエンド: `services::subtitle_translate` の試験。
- **実物 (dev)**: 声の一覧が 8 言語・25 声 (en は米英 7)。10 文を各言語の声で合成し、Whisper で聞き取り直した。日本語・英語 (米・英)・スペイン語・フランス語・ヒンディー語・イタリア語・ポルトガル語・中国語 (簡体) は、元の文として聞き取れた (ヒンディー語は「मछली」を「मचली」と 1 語聞き違えた)。繁体字の文は、Mandarin の声が一部の語を読み違えた (「輕觸」→「清楚」)。
- **吹き替えを通しで**: 同じ動画の 4 文を、`purpose: "dub"` で 9 言語に訳し (取りこぼし 0)、その言語の声で読んだ。読みの長さを、その文の room で割った比 (速さ 1 のとき。画面は 1.3 まで速める): 英語 0.84〜1.30、スペイン語 1.01〜1.71、フランス語 1.07〜1.60、イタリア語 1.14〜1.72、ヒンディー語 1.25〜1.88、日本語 1.26〜1.59、中国語 0.88〜1.50、ポルトガル語 0.98〜1.39。

## 確かめていないこと

- 吹き替えの画面で、音を出して聞くこと。耳では聞いていない (聞き取りは Whisper で、音の自然さは見ていない)。
- 読みの長さが room を超える言語がある (西・仏・伊・ヒンディー語)。翻訳の指示の「1 秒あたりの量」(`speech_rate`) は、日・中・韓以外を一律 1 秒 2.5 語にしている。言語ごとの値は、測ってから決める。
- 繁体字 (`zh-TW`) は Mandarin の声で読む。読み違いが残る。
- arm64 の dev での確認 (`libespeak-ng1` の入る場所は Debian の multiarch を glob で探す)。
- 声の名前の見せ方 (一覧の `name` は声の ID から作っている)。
