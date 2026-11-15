# tts-wrapper (VOICEVOX・COEIROINK のラッパー) の中身 (段 T1)

方針は [new-backends-2026-11-15.md](../plan/done/new-backends-2026-11-15.md) の §1 (b) と §4 の T1、骨と埋める場所は [new-backends-p0a-2026-11-15.md](new-backends-p0a-2026-11-15.md)、事実は [同名の調査](../research/done/new-backends-2026-11-15.md)。2026-11-15。進捗表の ✅ は付けない (親が付ける)。実エンジン (VOICEVOX・COEIROINK・ラッパー) は一切起動していない。試験は模擬のラッパーだけ。

## 変えたもの

- `core/src/ai_service_client/tts_wrapper.rs` (`TtsWrapper::{state, about, voices, speech, unload}`):
  - `state`: `GET /health` (認証不要・起動しない) が `{"ok": true}` なら上がり、`GET /engines` で `busy` (処理中の数)・`loaded` (どれかが動いている) を読む。`vram_bytes` は無い。鍵を断られたら「API キーを断られた」で下がる。`/engines` が答えないだけなら上がりのまま。
  - `voices`: COEIROINK は `GET /speakers?engine=coeiroink` を毎回 (ディスクから読む・起動しない)。VOICEVOX は `GET /engines` が `running` のときだけ `GET /speakers?engine=voicevox` を聞き、**最後の答えを URL ごとにメモリに覚える**。動いていない間は覚えた分を出す。**`/speakers` を引くと VOICEVOX を起動する**ので、巡回は起動させない。並びは COEIROINK が先 (VOICEVOX の写しがあるかで先頭の声が変わらないため)。
  - 声の `id`: `voicevox.<styleId>`・`coeiroink.<styleId>`。エンジンの JSON は信じない: 番号は `u32` に収まる整数だけ・同じ番号は 1 つ・歌のスタイル (`type` が `talk` でない) は除く・名前は `<話者> (<スタイル>)` を 64 字・制御文字と向きを変える文字を除く・話者 1,000・スタイル 64・声 2,000 まで・一覧は 4 MiB まで。100 件を超えても壊れない (試験は 215 件)。
  - `speech`: 送る前に文 (1〜1,000 字)・速さ (0.5〜2.0)・声の形 (`voicevox.<数>`・`coeiroink.<数>`、数は 10 桁・`u32`) を検べ、`POST /tts` に `text`・`voice` (ラッパーの `voicevox:3`)・`speed` だけ送る。音は上限 (32 MiB) まで読み、`Content-Type` が WAV・`RIFF`/`WAVE`/`fmt `・16 bit PCM・1〜2 チャンネル・RIFF の長さが受けた大きさに収まる、を確かめる (`0xFFFFFFFF` の流れ用のヘッダは断る)。`404`・`422` は `is_voice_refusal` (声の拒否) で返す。
  - `unload`: `POST /unload` (`force` なし)。`409` は 5 秒おきに最大 3 回やり直し、だめなら諦める。
  - `about`: ラッパーは答えないので作る。VOICEVOX・COEIROINK の公式 URL の 2 行と、「キャラクターごとの規約がある。選んだ人・使う人の責任」の 1 行。
  - 鍵は `RowServer::x_api_key` (P0a) で、行の URL にだけ `X-API-Key`。リダイレクトは辿らない。
- `core/src/ai_service_client/mock_tts_wrapper.rs`: 模擬のラッパー (`/health`・`/engines`・`/speakers`・`/tts`・`/unload`)。**`/speakers` (engine なしと voicevox) と `/tts` が VOICEVOX を起動し、`voicevox_starts()` が数える**。鍵・リクエストの記録 (`seen()`)・`WrapperBehavior` (話者の数・敵対的な話者・409・WAV でない音・流れ用の WAV・終わらない音・型違い・16 bit でない・知らないスタイル・`/engines` の失敗・`unwell`)。
- `router/src/audio_api.rs::speech`: ラッパーの行で、声が `voicevox.<数>` の形なら**一覧を聞かずにそのまま送る** (VOICEVOX の一覧は起動してからしか分からない)。それ以外の声は一覧にあるものだけ (無ければ `400 unknown_voice`)。ラッパーの `404`・`422` も `400 unknown_voice`。声を言わなければ一覧の先頭。
- `router/src/engine_info.rs::Register::takes`: `tts-wrapper` の行は、一覧に無くても `voicevox.<数>` の声を引き受ける (ほかの `tts` の行と並ぶとき、一覧に無い VOICEVOX の声がほかの行に行かないため)。
- `docs/ai-service-protocols.md`: `tts-wrapper` の節 (使う道・声の `id` の写しと VOICEVOX の声の写し・`voicevox.<数>` の形・`about`・**利用規約は呼び手の責任**・GPU のグループ・信じないもの)。
- 試験の直し: `own_api.rs` (ラッパーは「書かれていない」でなく自分の理由で下がる)・`new_backends_tests.rs` (P0a の「骨」の 2 件を中身に置き換え、声の一覧・読み上げ・長い文の 3 件を足した)。

liveness・vram・`gpu_group::unload_service` の分岐は P0a が `own_api::state_of`・`unload` に置いてあり、系統の分岐は変えていない (T1 の中身が入っただけ)。

## 決めたこと

- **声の一覧が 2〜3 本の要求になる**: `voices()` は `GET /engines` と COEIROINK の `GET /speakers` (と、VOICEVOX が動いていれば VOICEVOX の)。読み上げの要求の中で一覧を聞くのは、`voicevox.<数>` 以外の声のときだけ。
- **利用規約**: AI-Router は判断しない。クレジットを要求に足さず、声を断らない。`license_note` (行の欄) と文書の節 (「呼び手の責任」) に書く。`about` の 3 行目も同じ。
- **ラッパーの鍵を断られたとき**: `/health` は鍵なしで通るので、鍵の間違いが liveness に出ないと呼ぶまで分からない。`state` は `/engines` の `401`/`403` を下がり (理由つき) にした。

## 検証

- `cargo test --workspace --locked --no-fail-fast`: 853 件 (今まで 839) すべて通る。clippy `-D warnings --all-features --all-targets`・`scripts/tests` (23 件)・`check-doc-links.py`・`check-code-doc-refs.py`: 通る。
- 足した試験: クライアント 13 (`tts_wrapper/tests.rs`: 起動しない・写し・100 件超・敵対的な一覧・リストでない応答・片方の失敗・鍵の `X-API-Key` と断り・別サーバーへのリダイレクト・状態・読み上げ・声の形と先の検査・WAV でないもの・409 のやり直しと `force` なし・`about`) と模擬 1、ルーター 4 (`/v1/engines` が起動させずに声を出す・読み上げ・長い文・liveness)。
- **変異** (全部 `tts_wrapper.rs`。試験が落ちるのを確かめて戻した): (1) 動いていなくても VOICEVOX の `/speakers` を引く: 3 件落ちた (2) WAV の検査 (`OutputShape`・`check_wav`) を外す: 1 件落ちた (3) 鍵を `X-API-Key` でなく Bearer で送る: 1 件落ちた (4) 声の形の数字の検査を外す: 最初は**落ちなかった** (`"+3".parse::<u32>()` が通る)。`voicevox.+3` を試験に足して落ちるようにした。

## 見られなかったこと

- 本物のラッパーと VOICEVOX・COEIROINK (利用者の機械が要る。`/engines` の `inflight`・`/tts` の WAV の形・`/speakers?engine=coeiroink` が本当に起動しないこと・鍵つきの `X-API-Key` は、文書の言葉だけ)。
- 声の選択の画面が 100 件超でたいへんになること (方針どおり後の UI)。

## 次の段への注意

- D (文書の束ね): 規約の注意の本体は `ai-service-protocols.md` の `tts-wrapper` の節の「利用規約は呼び手の責任」。README と `ai-router.md` はここを指す。
- 実機の確認のとき、`/engines` の `running` が VOICEVOX の起動直後に偽のままで、一覧が出るのが 1 巡 (15 秒) 遅れることがある (起動を呼んだ読み上げのあと)。

## レビューでの直し

レビュー (壊れる欠陥なし・低 6 件) を受けた直し。

1. **404/422 を全部 `unknown_voice` にしない**: 声の形で弾ける分は送る前に弾いてあるので、ラッパーの `404` のうち `detail` に `style` を含むものだけ (`says_no_style`) を声の拒否にした。それ以外の `404`・`422`・`400`・`5xx` は `HTTP <状態>: …` のままで、`audio_api` は `502 upstream_error` にする。模擬の「知らないスタイル」は `404` + `style N is not installed` にし、`tts_status` (別の拒否) を足した。
2. **`clip`**: 見えない文字 (Cc・Zl/Zp・Cf: 軟ハイフン・U+061C・向きの文字と孤立・幅の無い文字・BOM・タグ文字など) を除き、前後を trim してから切り、もう一度 trim する。名前が空になるスタイル (話者名も空) は声から落とす。
3. **`wrapper_voice`**: 先頭が 0 の綴り (`voicevox.0003`・`voicevox.00`・`coeiroink.007`) を断る (`voicevox.0` は通る)。
4. **最初の 1 片の時間切れ**: `audio_api::piece_timeout`。ラッパーの行の**最初の 1 片だけ** 120 秒 + 120 秒 (起動の余裕)。2 片目以降とほかの系統は 120 秒のまま。指示は `voicevox.` の形の声のときだったが、`coeiroink.` の声も VOICEVOX とあわせて起動するので、**ラッパーの行の声は全部**に広げた (声の形でなく行の系統で決める。`coeiroink.` だけ除くほうが良ければ 1 行で戻せる)。
5. **COEIROINK が無い構成**: 実装は元から、COEIROINK の一覧の失敗を覚えておき、VOICEVOX の声が出せればそれを答えにし、どちらも空のときだけ失敗を返す。直さず、試験 (`a_wrapper_without_coeiroink_still_gives_voicevoxs_voices`: どちらも出ない→失敗・動いている→VOICEVOX の声・止まったあと→写し) を足した。
6. **許容: `GET /engines` と `GET /speakers?engine=voicevox` の間に VOICEVOX が止まって再起動する**: 間は 2 つの要求だけで、`running` が真だった VOICEVOX が間に止まるのは、ほかの呼び手の `POST /unload` か、`IDLE_UNLOAD_SEC` の自動停止が同時に起きたときだけ。そのとき `/speakers?engine=voicevox` はエンジンを (ラッパーが) 起動して答える。ずれの害は **VOICEVOX が 1 度余分に起動すること** で、次の巡回では `running` が真なら聞き、偽なら聞かない。起動が続くことはない (巡回が起こすのでなく、間に止まって聞くのが重なった 1 回だけ)。避けるには `/speakers` を起動しない形にラッパーを直してもらうしかなく (方針で頼まない)、確かめて聞き直す手は、確かめと聞くの間の窓をなくせない。害が小さいので直さない。

追加の変異 (1 と 3): (1) `says_no_style` を常に真に (404/422 を全部拒否に戻す): `a_voice_must_be_of_the_form…` が落ちた (3) 先頭の 0 の検査を外す: 同じ試験が落ちた。検証は T1 の試験・clippy・`cargo test --workspace` 1 回・doc-links・code-doc-refs (結果は返信のとおり)。
