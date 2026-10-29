# 音楽生成を YuE2 単体と YuE2-Turbo の 2 つで動かし、楽譜・手直し・カバーを通す (2026-10-29)

方針 [yue2-music-backends-2026-10-29.md](../plan/open/yue2-music-backends-2026-10-29.md)、調査 [yue2-capabilities-2026-10-29.md](../research/open/yue2-capabilities-2026-10-29.md)。
コミットは 3a12a0ba (B1・B2) から b32ef620 (B7) まで。別の PC の作業 (B0) と本物での確認 (B11) は残っている。

## 変えたこと

### エンジンとの話し方 (B1・B2)

- `docs/ai-service-protocols.md`
  - `music-gen` の取り決めを広げた: `GET /api/ai/music` (能力)・`plan`・`score`・`only_score`・楽譜の出力 (`text/vnd.abc`)・ジョブの `warnings`・`invalid_score`。
  - `duration` は能力 (`length`) で出し分ける。
  - YuE2-Turbo の節を足した。
- **系統 `yue2-turbo` を足した** (`deploy/ai-services.json`・`Family::Yue2Turbo`)。
  - 方針では `music-gen` の中に入れる予定だった。実装では、このリポジトリの「系統 = 話す取り決め」に合わせて別の系統にした。サービス名で分岐する所が無くなる。
- `core/src/ai_service_client/`
  - `yue2_turbo.rs`: Turbo の API (`/v1/jobs`・`/v1/covers`・様子・取り消し・FLAC と楽譜の取り出し・`429`/`503` の `Retry-After`・`Idempotency-Key`)。
  - `music.rs`: 2 つの話し方を `MusicEngine` 1 つにまとめた。
  - `mock_turbo.rs`: Turbo の模擬。本物の FLAC を返す。
  - `mock.rs`: 広げた取り決めを話すようにした。
- `src/services/user_jobs/music.rs` (`MusicWork`)
  - 音楽のジョブを `RemoteAiWork` から分けた。
  - Turbo は下ろさず、GPU のグループを共有で使う。
- 死活
  - `music-gen` は状態に続けて `/api/ai/music` を聞く。答えなければ止まっていると見る。
  - Turbo は `/internal/load` で見る。
- `Settings::validate`: Turbo の行の GPU グループに他のサービスを置くと `group_of_its_own`。
- `seed` は、省くとバックエンドが決める。
- ベンチマークは `MusicEngine` 経由にした。

### 楽譜 (B3・B4・B5)

- `core/src/music_score/`: YuE2 の ABC の方言の解析器。
  - 確かめる・要約・比べる・和音を外す・歌の旋律を楽器へ移す・MusicXML へ。
  - 公式の `abc_tools.py` (Apache-2.0) と `instrumentalize.py` (MIT) の読み方に合わせた。
- 楽譜を受け取る
  - `.abc` の頭に、作ったときの要求 (`% rag-music ...`、`ScoreRecord`) を書く。
  - 読めない楽譜は `score_unreadable`、切れた曲は `truncated` を `UserJob.warnings` で知らせる。
  - 送る楽譜も解析器で確かめ、頭の注釈を落とす。
- XML のエスケープを `core/src/xml_text.rs` の 1 つにした (WebDAV と MusicXML)。
- 楽譜を見る
  - `POST music/score/render` (`api/music_score.rs`): `/api/fs` の下と、開いた共有の下。
  - `.abc` は中身で決める (`media_types::SHARED`)。
  - `AbcScoreViewer`: 楽譜・DAW・文字のタブ。MusicXML のビューアと `ScoreTabs`・`ScorePlayback`・`useTextFileSave` を共有した。
  - チャットの生成の行と添付に「楽譜」を足した。
  - `ScoreView`: 区切りの印を和音の記号の上へ上げた (`RehearsalMarkYOffset`)。
  - DAW の見出しは元のファイル名 (`MidiDAWPlayer` の `displayName`)。

### チャットの道具 (B6〜B10)

- 道具を分けた: `generate_music` (YuE2 単体)・`generate_music_turbo`・`cover_music`。
  - それぞれのエンジンの死活で出し、隠す (`Switch::MusicGeneration`・`MusicTurbo`)。
  - 欄はエンジンの能力で出し分ける。
- 手直し: `based_on` の元の記録から tags・lyrics・seed・楽譜を引き継ぎ、元との違いをカードと結果に出す (`ai_chat/music.rs`)。
- 楽譜のファイルから作る: `score_path` で `.abc`・MusicXML・MIDI を受ける。
  - 変換器は `music_score::import_*`。
  - `zip_open`・`xml_depth` は rag-core に移した。
  - `plan: melody` で送る楽譜は和音を外す。
- 歌の無い曲: 区切りの見出しだけの歌詞で楽譜を作り、歌の旋律を `Ins` に移して作る。
  - 単体は楽譜だけを先に作る。Turbo は 1 曲作ってその楽譜を使う。
- 音からのカバー: `cover_music`。
  - フォルダの音か動画を ffmpeg で 24 kHz モノラルの FLAC にして `/v1/covers` に送る。
  - チャットの添付を元にするのは行わない (保存してから使う)。
- 2 本: Turbo の `n: 2`。名前は `-1`・`-2`。
  - 片方が失敗したら、その出力を外す (ジョブの枠組みに `forgo_output` を足した)。

## 確かめたこと

- `cargo test --workspace --lib`: fs 1,539 件・rag-core 438 件。clippy の警告は既存の 2 件だけ。
- 画面: `tsc`・`eslint`・`vitest` (落ちる 1 件は HEAD から落ちている `PersonDetailView`)。
- 画面の台本: `vwa-abc-score`・`vwa-abc-score-daw` で、本物の Chrome が楽譜を描き、DAW が 2 声を鳴らす形で並ぶのを見た。
  - 模擬の答えは、本物の変換器で `samples/vwa/song.abc` から作ったもの。
- dev: 今の `music-gen` の行 (`:18500`) は `/api/ai/music` に答えないので、止まっていると見なされ、`generate_music` は出ない。取り決めどおり。

## 次に確かめること (B0・B11)

- **別の PC の単体の層** (`:18500`) を、取り決めの文書の `music-gen` に合わせて直す。方針の 1 節の 6 項目。
  - 直すと、dev の死活が「動いている」になり、`generate_music` が出る。
- **Turbo**: コミット 7c88813b に固定して立て、行 (サービス `yue2-turbo`) を足す。
  - 鍵は `YUE2_API_KEY`。GPU のグループは他のサービスと分ける。
- そのうえで、方針の 11 節の 4 組を本物で流す。音は利用者が聴く。
  - 単体で作る・楽譜だけ・手直し・歌の無い曲。
  - Turbo で作る・2 本・カバー。
  - 片方を止めたときの道具の出し分け。
  - 2 つが出ているときの LLM の選び方。
