# 音楽生成を YuE2 単体と YuE2-Turbo の 2 つで動かし、楽譜・手直し・カバーを通す (2026-10-29)

> 2026-11-15: **AI-Router の側の写しとして、B1〜B10 が ✅ のものを `done/` に移した。** B0 (別の PC を用意する、利用者の作業) と B11 (本物のエンジンでの確認) は未なので、残りを [yue2-music-backends-remaining-2026-11-15.md](../open/yue2-music-backends-remaining-2026-11-15.md) に分けた。AI-Router の側の実装 (`yue2_turbo.rs`・`music.rs`・`MusicEngine`・模擬のエンジン・取り決めの文書) は B1・B2 の行のとおり入っている。RAG-System の側の同名の文書 (生きている正) は動かさない。

元: [yue2-capabilities-2026-10-29.md](../../research/open/yue2-capabilities-2026-10-29.md) (research。Turbo の API は 9 節)。

この計画は、行わないことにした 2 つの計画の続き。
- [yue2-music-features-2026-10-29.md](../done/yue2-music-features-2026-10-29.md): 単体の取り決めを広げる。
- [yue2-turbo-music-2026-10-29.md](../done/yue2-turbo-music-2026-10-29.md): Turbo の API に合わせる。

どちらにも手を付けていない。

## 決めたこと (ユーザーの指示)

- **YuE2 単体と YuE2-Turbo の両方を使う。** 行は同時に置ける。Turbo は負荷が高いので、単体だけ、Turbo だけ、両方、のどれでも動く。
  - 単体: 別の PC の今の層 (`:18500`、`yue2` 0.1.5)。自前の取り決めで話す。
  - Turbo: Turbo の API に準拠する。
- **単体の取り決めは楽譜まで広げる。** 別の PC の層も直す (利用者)。音からのカバーは Turbo だけ (単体には SheetSage2 が無い)。
- **道具を分け、どちらを使うかは LLM が判断する。**
  - 片方しか使えないときは、使えない方の道具を隠す。
  - 両方使えないときは、どちらの道具も渡さない。
- モデルは足さない。

## 2 つのバックエンド

| | YuE2 単体 (`music-gen`) | YuE2-Turbo (`yue2-turbo`) |
| --- | --- | --- |
| 話し方 | 自前の取り決め (広げる) | Turbo の API (コミット 7c88813b) |
| 作る・楽譜を受け取る | ○ | ○ |
| 楽譜だけ先に作る | ○ (音を作らないので軽い) | × (API に無い) |
| 楽譜から作る・手直し | ○ | ○ |
| 楽譜のファイルからのカバー | ○ | ○ |
| 音からのカバー | × | ○ (SheetSage2) |
| 歌の無い曲 | ○ (楽譜だけ → 移す → 作る) | ○ (作る → 移す → 作る。1 回目の音は捨てる) |
| 2 本作って選ぶ | × | ○ (`n: 2`) |
| GPU | 使うときだけ載せる。下ろせる。グループで順番を待つ | 常駐 (約 18GB+)。下ろせない。並列に作る |
| 速さ | 4090 で 3.6 分の曲に約 71 秒 | 1 本で 1.68 倍・4 本同時で 3.31 倍 (5090、自己申告) |

## 道具

| 道具 | 送り先 | 出すとき |
| --- | --- | --- |
| `generate_music` | 単体 | 単体の行が 1 つでも生きている |
| `generate_music_turbo` | Turbo | Turbo の行が 1 つでも生きている |
| `cover_music` | Turbo | Turbo の行が 1 つでも生きている |

- 出すかどうかは、今の `Switch` (行の死活の巡回の結果) で決める。`MusicGeneration` を単体用と Turbo 用の 2 つに分ける。
  - 片方が落ちても、もう片方の道具は残る。
  - 確認待ちのカードを作った後に送り先が落ちたら、今と同じく `off_error` で止める。
- **欄の名前と意味はそろえる。** LLM が乗り換えやすくするため。
  - 共通の欄: `tags`・`lyrics`・`cot`・`score`/`score_path`・`based_on`・`seed`・`title`・`parent_path`・`output`。
  - 単体だけ: `only_score`。
  - Turbo だけ: `candidates`。
- `based_on` は、どちらで作った楽譜も受ける (方言は同じ)。例: Turbo の `cover_music` で起こした楽譜を、単体の `generate_music` で手直しできる。
- 道具の説明には、使い分けの手がかりを書く。LLM はそれで選ぶ。
  - 単体: 楽譜だけ先に作れる。歌の無い曲が軽い。GPU を他の仕事と順番に使う。
  - Turbo: 速い。2 本作れる。音からのカバーができる。楽譜だけは作れない。
- 両方とも使えるときに、同じ頼みをどちらへ送るかの既定は置かない (LLM の判断。ユーザーの指示)。

## 方針

### 1. 別の PC の作業 (利用者)

**単体の層** (`:18500`) を、2 の取り決めに合わせて直す。

1. `GET /api/ai/music` を返す: `{"length": "lyrics", "max_seconds": 360, "score": "abc-yue2", "plans": ["full", "melody", "off"], "instrumental": false}`。
2. 欄を写す: `tags` → `style`、`plan` → `cot`、`score` → `abc`。`only_score` は `pipe.plan()` で楽譜だけを作る。
3. 出力 `music` (音) と `score` (`score.abc`、`plan` が `off` でなければ) を返す。
4. `duration` が `null` でなければ `400`。`lyrics: null` も `400` (歌の無い曲はバックエンドが 7 の手順で作る)。
5. `truncated` を `warnings` で返す。楽譜の誤りは `400 invalid_score`。
6. 楽譜を作る段の途中でも、取り消し (`DELETE`) で止まる。

**Turbo** は、使うときに立てる。
- コミット 7c88813b に固定する。
- env は `YUE2_API_KEY` (行の `api_key`)・`YUE2_HOST`・`YUE2_PORT`・`YUE2_SHEETSAGE_DEVICE=cuda`。`PATH` に ffmpeg を置く。
- 作ったものとカバーで受けた音は 24 時間残る (消す API は無い)。

**同じ GPU に両方を置くとき:**
- 行のグループ名を分ける (3 の「Turbo のグループは専用」)。
- VRAM は Turbo の常駐分と単体のピーク (約 14GiB) の和が要る。Turbo の vLLM は既定で GPU の 30% を取る。

### 2. 取り決めの文書 (`docs/ai-service-protocols.md`)

- **`music-gen` (自前、単体) を広げる。** 前の計画の 1 節と同じ。
  - `GET /api/ai/music` (能力: `length`・`max_seconds`・`score`・`plans`・`instrumental`)。
  - 要求に `plan`・`score`・`only_score`。`duration` は `null` にできる。
  - 出力は `music` と `score` (`text/vnd.abc; charset=utf-8`)。
  - ジョブの `warnings` (`truncated`)。誤り `invalid_score`。
  - 能力を答える形なので、秒で作るエンジン (`length: "duration"`) も同じ取り決めで話せる。
- **`yue2-turbo` の節を足す。**「YuE2-Turbo の API (コミット 7c88813b) に従う」。
  - 使う道: `/internal/load`・`POST /v1/jobs`・`POST /v1/covers`・`GET /v1/jobs/{id}`・`/cancel`・`/audio`・`/score`。
  - 欄の範囲は Turbo の値をそのまま使う。
- 試験の模擬のエンジン (`common::ai_service_mock`) に、両方の話し方を持たせる。

### 3. 行と、2 つの話し方を見分ける所

- `deploy/ai-services.json` に `yue2-turbo` を足す。系統も `yue2-turbo` にする (10-29 実装時に変えた。このリポジトリでは「系統 = バックエンドが話す取り決め」で、Turbo は取り決めが違う。サービス名で分岐する所を作らずに済む)。
  - 行の欄は `api_key`・`license_note`・ベンチマーク。`max_duration` は持たない。
  - 単体の `music-gen` の `max_duration` は、`length: "duration"` のエンジンのときだけ効く。
- **話し方を見分けるのは 1 か所。** `common::music_engine` に `MusicEngine` を置く (単体の口と Turbo の口)。
  - 中身は、生成・カバー・様子・取り消し・結果の取り出しを同じ形で返すこと。
  - ジョブや道具の側は、行のサービス名で分岐しない。LLM の `LlmServer` と同じ形にし、外で見分けたら番人の試験で落とす。
- Turbo の口 (`ai_service_client/yue2_turbo.rs`):
  - 鍵は `Bearer`。`Idempotency-Key` に利用者のジョブの id を入れる。
  - `429`・`503` は `Retry-After` だけ待つ。
  - 様子は 1 秒ごとに聞き、段を画面の言葉にする。
  - 取り消しは `POST /cancel`。
  - 状態の対応: `succeeded`・`truncated` (切れたと添える)・`failed` (`error.code` を言葉に)・`cancelled`・`partial_failed`。
- 死活:
  - 単体は今どおり `/api/ai/status`。
  - Turbo は `/internal/load` (鍵付き。`ready` と待ち行列の深さ)。
- GPU:
  - 単体は今どおり。グループの排他の保持を取り、他を下ろし、終わったら下ろす。
  - **Turbo は下ろさず、共有の使用 (`share`) で並べて送る。** Turbo の行のグループに他のサービスを置けないよう、`Settings::validate` で断る。
- `seed` を省いたらバックエンドが乱数で決めて記録する。Turbo の既定は固定の 831001。単体も同じ扱いにそろえる。
- ベンチマーク (`src/benchmarks/heavy.rs`) は 2 つの話し方の両方を測る。

### 4. YuE2 の ABC の方言の解析器 (`core/src/music_score/`)

- 前の計画と同じ。公式の `abc_tools.py` (Apache-2.0) と同じ方言を受ける。

  | 機能 | 使う所 |
  | --- | --- |
  | 確かめる (誤りを声・小節・位置付きで) | 楽譜を送る前。LLM に直させる |
  | 要約 (区切り・小節数・調・拍子・テンポ・和音・名目の長さ) | 道具の結果 |
  | 比べる (鳴る音・和音・テンポ・調・拍子の違いを小節の範囲で) | 手直しの違い |
  | 和音を外す | 楽譜のファイルからのカバー |
  | 歌の旋律を楽器へ移す (`instrumentalize.py` (MIT) と同じ規則) | 歌の無い曲 |
  | MusicXML へ / MusicXML・MIDI から | 表示と再生 / 楽譜のファイルからのカバー |

- 画面も、2 つの道具も、この 1 つを使う。

### 5. 楽譜を受け取り、残す (両方)

- 出力は音と楽譜。楽譜は解析器を通るものだけを受ける。通らなければ音だけ残し、そのことを添える。
- フォルダには、音と同じ名前の `.abc` を隣に置く。
  - `X:` の前の注釈に、作ったときの要求を書く: `tags`・`seed`・`cot`・歌詞・送り先 (単体か Turbo か)・カバーの元の path。
  - 送るときは、バックエンドが `X:` より前を落とす。
- チャット欄に出すときは `.abc` も添付にする。
- 道具の結果で LLM に返すもの: 楽譜の全文・要約・切れたかどうか。

### 6. 楽譜を見る

- `.abc` を形式の表に足す。中身で判定する (文字列で、`X:` の行がある)。
- バックエンドに `POST` の変換を足す: ABC → `{musicxml, problems}`。保存しない純粋な変換で、64,000 字まで。
- `.abc` のビューアは `MusicXmlViewer` の部品を使い回す。タブは楽譜 (`ScoreView`)・再生 (`MidiDAWPlayer`)・文字 (`TextEditor`)。
- チャットの生成の行に「楽譜」を足す。

### 7. 歌の無い曲 (`lyrics` を省いたとき、両方)

- 手順はバックエンドの 1 か所に置き、公式のスキルに合わせる。
  1. スタイルの頭に `Instrumental` を付け、「no vocals, no singing, no choir, no spoken words」を足す。
  2. 区切りの見出しだけの歌詞で、楽譜を作る。
     - 単体: `only_score` で、音を作らない。
     - Turbo: 1 回作り、楽譜だけを取る。
  3. 解析器で `Vocal` の音符を `Ins` に移す。
  4. 移した楽譜の区切りの見出しを歌詞にして作る。
- 楽譜を渡したときは、移してから 1 回で作る。
- 進み具合は「1/2・2/2」と出す。

### 8. 楽譜から作る・自然言語で手直しする (両方)

- 楽譜は送る前に解析器で確かめ、誤りは道具の失敗として LLM に返す。名目の長さが約 6 分を超える楽譜は断る。
- `based_on` があれば:
  - 元と比べた違いを、確認待ちのカードと道具の結果に出す。例: 「旋律: 同じ / 和音: 5〜12 小節の 9 か所 / テンポ: 88 → 76」。
  - `seed` を省くと元の値を使う。
- 道具の説明に、公式のスキルの要点を書く。
  - 守るものを先に決める。
  - 区切りを変えたら歌詞の見出しも直す。
  - 和音の記号は方言にあるものだけ。
  - 編曲はスタイルの文にも書く。
  - 毎回、曲は全部作り直される。
- 楽譜のファイルからのカバー (`score_path`):
  - `cot: "melody"` なら和音を外して送る。
  - MusicXML は、歌詞の付いたパートの最上声を旋律にする。MIDI は、最も音の多い単旋律のトラック (指定もできる)。
  - 格子に寄せて変わった所と、元の歌詞の下書きを返す。
- **既存の曲の旋律を LLM の記憶から書かせる道は作らない。** カバーの元は利用者が渡すファイル。

### 9. 音からのカバー (`cover_music`、Turbo)

- 欄:

  | 欄 | 意味 |
  | --- | --- |
  | `source` | フォルダの音か動画 (チャットの添付は保存してから使う。B9 の実装で決めた) |
  | `start`・`end` | 使う範囲 |
  | `tags`・`lyrics` | 新しいスタイルと歌詞 (歌詞は必須) |
  | `seed`・`title`・`parent_path`・`output` | 共通 |

  - 書き込みは確認待ち。
- 送る音:
  - ffmpeg (メディアの順番待ち) で、範囲を切った 24 kHz・モノラルの FLAC にして `POST /v1/covers` に送る。
  - SheetSage2 はこの形に直してから読むので、失うものが無い。40MiB に約 20 分まで収まる。
  - 約 6 分を超える範囲は、送る前に断る。
- 歌詞は、今ある `transcribe` (Whisper)・`separate_audio` で下書きを取り、LLM が整える流れを説明に書く。
- 結果の旋律の楽譜を `based_on` にして、どちらの `generate_*` でも手直しを続けられる。
- 元の曲の権利は利用者が確かめる。カードに一言出す。

### 10. 2 本作って選ぶ (`candidates`、Turbo)

- `n: 2` で送る。子は `seed` と `seed+1`。
- `<名> (1)`・`<名> (2)` で残し、チャットに並べる。

### 11. 本物で確かめる

単体と Turbo の両方を、別の PC で動かして確かめる。音は利用者が聴く。

1. 単体: 作る・楽譜だけ・手直し・楽譜のファイルからのカバー・歌の無い曲・取り消し
2. Turbo: 作る・2 本・手直し・音からのカバー (動画も)・カバーの楽譜を単体で手直し・歌の無い曲・`429`・取り消し
3. 出し分け:
   - 両方が生きている: 3 つの道具が出る。
   - Turbo を止める: `generate_music` だけになる。
   - 単体を止める: Turbo の 2 つだけになる。
   - 両方を止める: どれも出ない。
   - 確認待ちの間に送り先が落ちる: カードが止まる。
4. LLM の選び方: 「楽譜だけ見せて」・「この音源をカバー」・「2 案ほしい」・ただの「曲を作って」で、どちらを選ぶかを記録する。選び方が偏るなら、道具の説明を直す。

## 判断

- **道具を分け、LLM に選ばせる (ユーザーの指示)。** 欄をそろえ、楽譜を共通にするので、片方で作った曲をもう片方で直せる。既定の送り先は置かない。
- **隠す基準は死活。** 行があっても応答しないバックエンドの道具を出すと、LLM が呼んでから失敗する。今の `Switch` の仕組みをそのまま分ける。
- **話し方の違いは `MusicEngine` の 1 か所。** ジョブ・道具・ベンチマークがサービス名で分岐すると、3 つ目の話し方を足すときに全部を探すことになる。
- **歌の無い曲の手順はバックエンドの 1 か所。** 層にも書くと、同じ手順が 2 つになり、単体と Turbo で結果が食い違う。単体は楽譜だけ作れるので、無駄な 1 回が無い。
- **単体の取り決めは能力を答える形のまま。** YuE2 以外のエンジンも、同じ取り決めで話せる。
- **Turbo は下ろさず、専用のグループで並べて送る。** Turbo は常駐の作りで、下ろす道が無い。単体はこれまでどおり下ろせるので、他のサービスとグループを分け合える。
- **`seed` はバックエンドが決める。** Turbo の既定は固定で、「もう 1 曲」が同じ曲になる。両方を同じ扱いにする。
- **楽譜の解析器はバックエンドの 1 つ。** 確かめ・違い・表示が同じ解釈でないと、通した楽譜が違って描かれる。
- **カバーの音は 24 kHz・モノラルの FLAC。** SheetSage2 の読み方に合わせ、40MiB に収める。

## 進み具合

| 段 | 内容 | 状態 |
| --- | --- | --- |
| B0 | 別の PC: 単体の層を取り決めに合わせる・Turbo を立てる (利用者) | ☐ |
| B1 | 取り決めの文書 (`music-gen` を広げる・`yue2-turbo` の節)・模擬のエンジン 2 種 | ✅ `docs/ai-service-protocols.md`・`mock.rs` (`/api/ai/music`・楽譜・`warnings`)・`mock_turbo.rs` (本物の FLAC を返す)。B2 の試験で使って確かめた |
| B2 | 行 (`yue2-turbo`)・`MusicEngine`・Turbo の口・死活 2 種・GPU (Turbo は専用・共有・下ろさない)・`seed`・長さ・ベンチマーク | ✅ 系統 `yue2-turbo`・`yue2_turbo.rs`・`music.rs` (`MusicEngine`)・`user_jobs/music.rs` (`MusicWork`)・死活 (`/api/ai/music`・`/internal/load`)・`Settings::validate` の `group_of_its_own`・ベンチマーク。cargo test --workspace --lib (1,541 件と 339 件)・clippy (新しい警告なし)・tsc が通る。チャットの道具は B6 まで今の `generate_music` のまま (楽譜の扱いの `plan` だけ読む) |
| B3 | ABC の方言の解析器 | ✅ `core/src/music_score/` (確かめる・要約・比べる・和音を外す・旋律を移す・MusicXML へ)。公式の 3 つの例と同じ解釈。49 件の試験・clippy が通る。公式の helper と違う所 (誤りを 50 件まで集める・比べる結果に場所を出す・旋律を移すのは既定の規則だけ) は mod.rs の冒頭に書いた。MusicXML・MIDI から方言へは B7 |
| B4 | 楽譜を受け取る (`.abc` の保存・添付・道具の結果・切れた知らせ) | ✅ `.abc` の頭に要求の記録 (`% rag-music ...`、`ScoreRecord`)・受けた楽譜を解析器で読み、読めなければ `score_unreadable`・切れたら `truncated` (`UserJob.warnings`)・送る楽譜も解析器で確かめて頭を落とす・道具の結果に楽譜の全文と要約。XML のエスケープを `core/src/xml_text.rs` の 1 つにした (WebDAV と MusicXML)。cargo test --workspace --lib・clippy・tsc・vitest が通る (vitest の `PersonDetailView` の 1 件は HEAD から落ちている別件) |
| B5 | 楽譜を見る (形式の表・変換の API・ビューア・チャットの「楽譜」) | ✅ `.abc` は中身で決める (`media_types::SHARED`。文字で `X:` の行がある。頭が要求の注釈で埋まって切れたときも楽譜。名前だけでは何でもなく、Alembic を文字として読まない)・`POST music/score/render` (`api/music_score.rs`。`/api/fs` と共有の根の下、64,000 字まで、誤りは 200 で返す、重い読み取りの枠)・`AbcScoreViewer` (MusicXML のビューアとタブ・再生・保存を `ScoreTabs`・`ScorePlayback`・`useTextFileSave` で共有。編集は 400ms 待って描き直す。要約の 1 行・誤りの一覧・楽譜のタブの知らせ)・チャットの「楽譜」(フォルダの楽譜はファイルのプレビュー、会話に置いた楽譜は `ChatScoreDialog`)。cargo test (music_score 4 件・media_types)・clippy・tsc・vitest (`PersonDetailView` の 1 件は前からの別件)・eslint が通る |
| B6 | 道具を分ける: `generate_music`・`generate_music_turbo`・`cover_music` の欄と説明・`Switch` を 2 つに | ✅ `generate_music` (単体)・`generate_music_turbo` を別の道具にし、`Switch::MusicGeneration`・`MusicTurbo` でそれぞれのエンジンの死活に従って出す。欄はエンジンの能力で出し分け (`plan`・`score`・`score_path`・`based_on`、単体だけ `only_score`、秒で作るエンジンだけ `duration`)。`based_on` は元の楽譜の記録から tags・lyrics・seed・楽譜を引き継ぎ、違い (旋律・和音・テンポなど) をカードと結果に出す。手直しの決まりは道具の案内 (`EDIT_GUIDE`)。チャットの見出しの案内はどちらかが出ていれば出す。cargo test --workspace --lib・clippy・tsc・vitest (AIChat) が通る。`cover_music` は B9 |
| B7 | 楽譜から作る・手直し・楽譜のファイルからのカバー (両方) | ✅ 楽譜から作る・手直しは B6。`score_path` は `.abc` に加えて MusicXML (`.musicxml`・`.xml`・`.mxl`) と MIDI (`.mid`、`track` で選べる) を `music_score::import_*` で方言の楽譜にして使う (旋律は歌詞のあるパート・旋律らしいトラックの最上声、和音は `<harmony>` から、格子に寄せて変わった所はカードと結果に出す)。`lyrics` を省くとファイルの歌詞を歌う。`plan: melody` で送る楽譜は和音を外す。ZIP と XML の深さの番人のため `zip_open`・`xml_depth` を rag-core に移した。画面の台本に楽譜のビューアの場面 (`vwa-abc-score`・`-daw`) を足して本物の Chrome で描けることを見た (区切りの印が和音の記号に重なっていたので上へ、DAW の見出しは元のファイル名に)。cargo test --workspace --lib・clippy・tsc・vitest が通る |
| B8 | 歌の無い曲 (両方) | ✅ 歌詞を省くと、YuE2 では区切りの見出しだけの歌詞で楽譜を作り (単体は楽譜だけ・Turbo は 1 曲作ってその楽譜)、`instrumentalize` で `Vocal` を `Ins` へ移し、移した楽譜の区切りを歌詞にして作る。スタイルは公式どおり `Instrumental, ... no vocals, no singing, no choir, no spoken words.`。楽譜を渡したときは移して 1 回。記録の歌詞は無し。試験 (単体で 2 回・Turbo で 2 回・楽譜からは 1 回)・cargo test --workspace --lib・clippy が通る |
| B9 | 音からのカバー (`cover_music`) | ✅ `cover_music` (Turbo の道具)。元はユーザーのフォルダの音か動画 (カードで `source_uuid` に固定)・範囲 `start`/`end` (約 6 分まで)・歌詞は必須で、足りなければ `media_transcript` を案内。ジョブは ffmpeg (メディアの順番待ち) で 24 kHz モノラルの FLAC を作って `POST /v1/covers` に送り、旋律の楽譜を曲の隣に残す (記録に元の path)。カードに権利と送り先の注意。チャットの添付を元にするのは行わない (保存してから使う)。試験 (FLAC が送られる・歌詞が届く・楽譜の記録)・cargo test --workspace --lib・clippy・tsc・vitest (AIChat) が通る |
| B10 | 2 本作って選ぶ (`candidates`) | ✅ `generate_music_turbo` の `candidates: 2` を Turbo の `n: 2` で送り、`<名>-1`・`<名>-2` の曲と楽譜を残す (記録の seed は 2 本目が次の値)。片方が失敗したら、ジョブの枠組みの `forgo_output` でその出力を外して `candidate_failed` を知らせる。2 本は Turbo の歌詞か楽譜からだけ (カバー・楽譜から作る歌の無い曲・楽譜だけは不可)。結果に両方の楽譜。試験 (2 本・片方の失敗)・cargo test --workspace --lib・clippy が通る |
| B11 | 本物で 11 の 4 つを確かめる | ☐ |
