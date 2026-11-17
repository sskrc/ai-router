# tts-wrapper (VOICEVOX・COEIROINK のラッパー) と AI-Router の約束の差 (2026-11-15)

対象: `sskrc/tts-wrapper` (手元の clone はなし。調べた時点は `main` の初期コミット `0be3b6b`)。AI-Router の約束は `docs/ai-service-protocols.md` の「`tts-wrapper`」と「1 回で返す要求 (tts)」、共通の節。実行できる約束は `core/src/ai_service_client/tts_wrapper.rs`・`mock_tts_wrapper.rs`・`speech.rs`。参考の写しは `docs/NewBackends/VOICEVOX and COEIROINK.md`。

この文書は事実だけを書く (直し方は方針の文書が持つ)。ラッパー側の修正は Pull Request にした: <https://github.com/sskrc/tts-wrapper/pull/1> (ブランチ `ai-router-contract`。マージはしていない)。AI-Router のコードと docs は変えていない。

## 結論

AI-Router の client はラッパーの今の API (`/health`・`/engines`・`/speakers`・`/tts`・`/unload`、`X-API-Key`) の形を前提に書かれていて、**道と認証は元から合っていた**。差は次の 5 つだった (すべて PR で直した)。

1. `GET /engines` の `running` が「プロセスを作った」で `true` になり、起動の待ち中も `true` だった。AI-Router は `running` のときだけ VOICEVOX の声 (`GET /speakers?engine=voicevox`) を聞くので、起動中の巡回が、まだ答えない engine へ繋ぐ `502` になりえた。同じ理由で、起動中に 2 番目の要求が来ても同じ失敗になった。
2. `/tts` が段 (VOICEVOX の query → synthesis、COEIROINK の VOICEVOX 音素化 → synthesis) ごとに `inflight` を数え、段の間で 0 に落ちた。`POST /unload` の `409` はその隙に抜けて、読み上げの途中で engine が止まりえた。確認と停止の間にも隙があった。
3. 無い VOICEVOX スタイルを、VOICEVOX の 4xx のまま `422` で返していた。AI-Router は `404` で `detail` に `style` を含むものだけを `unknown_voice` にするので、`502 upstream_error` になっていた (COEIROINK の無いスタイルは元から `404`)。歌唱用 (`type` が `talk` でない) のスタイルも同じ。
4. 入力の範囲が無かった: `text` の長さ (約束は 1〜1,000 字・超えたら `413`)・`speed` の 0.5〜2.0・`voice` の綴り (`int()` で緩く読み、符号・空白・全角数字・`voicevox:3:4` を通した)。
5. エンジンの WAV をそのまま返していた (AI-Router は 16 bit PCM・1〜2ch・`fmt ` が RIFF の直後・RIFF 長が実長のものだけ受ける)。エラー本体は FastAPI の `{"detail": ...}` だけで、約束の共通の節の `{"error": {"code", "message"}}` が無かった。

## 差分表

| 項目 | 約束 (AI-Router) | 変更前のラッパー | PR の後 | 要変更だったか |
| --- | --- | --- | --- | --- |
| 認証 | `X-API-Key`、`/health` は不要、断りは `401`、`3xx` は辿らない | `TTS_API_KEY` (カンマ区切り複数)。`X-API-Key` と `Bearer` を定数時間で比較。`/health` と `/ui` は開き、`/docs`・`/openapi.json` も開く | 同じ。`401` の本体に `error` を足した | いいえ |
| `GET /health` | `{"ok": true}`・起動しない | 同じ | 同じ | いいえ |
| `GET /engines` | `running`・`inflight` を `loaded`・`busy` に写す。VRAM は言わない | `running`=プロセスがある (起動の待ち中も)・`inflight`・`memory_mb` | `running`=答えられる。`starting` を足した | はい |
| `GET /speakers?engine=coeiroink` | ディスクから読む・何も起動しない | 同じ | 同じ | いいえ |
| `GET /speakers?engine=voicevox` | 起動する (`running` のときだけ聞く) | 同じ。起動中に来ると 502 になりえた | 起動の完了を待つ | はい |
| `GET /speakers?engine=<不正>` | — | `404` | `400 invalid_request` | 約束にない |
| `POST /tts` の項目 | `text`・`voice`・`speed` だけ送る | `text` が必須で他は既定値あり | 範囲を検査 (`text` 1〜`TEXT_MAX_CHARS` 既定 1000・`speed` 0.5〜2.0・他にも範囲) | はい |
| `voice` の形 | `voicevox:<n>`・`coeiroink:<n>`・`coeiroink:<uuid>:<n>` | 緩く読む | 正規表現で ASCII 10 桁・`u32` だけ、他は `422` | はい |
| 無いスタイル | `404`・`detail` に style | COEIROINK は `404`。VOICEVOX は `422`・歌唱用も `422`/500 | 両方 `404 unknown_voice` | はい |
| 長すぎる文 | `413` | 検査なし | `413 too_large` | はい |
| 応答の WAV | 16 bit PCM・1〜2ch・標準の形・32 MiB まで | エンジンのまま | 標準形に整える。整えられなければ `502` | 保険として |
| 起動の時間 | 最初の 1 片は 240 秒 (起動 120 秒 × 2) | 起動の上限 120 秒 (COEIROINK は VOICEVOX も起動するので最大 240 秒) | 同じ | いいえ |
| `POST /unload` | `force` なし・`409` は 5 秒おきに最大 3 回やり直す | `409`。事前確認のみ | lock の中でも確認。`/tts` は全体を保持 | はい |
| エラーの形 | 共通: `{"error": {"code", "message"}}`。tts-wrapper の節は形を言わない (client は `detail` を読む) | `{"detail": ...}` | `{"detail": ..., "error": {"code", "message"}}` の両方 | 約束が曖昧 |
| 待受 | 行の URL は私的アドレス | `0.0.0.0` 固定 | `HOST` で選べる | 任意 |
| 取り消し・進捗 | 無い (ジョブではない) | 無い | 無い | いいえ |
| CORS | 約束なし (サーバー間) | 設定なし | 設定なし | いいえ |
| 画面 (`/ui`) | — | `running` を見て出す | 起動中は「停止」と出る | 副作用 |

## できなかった確認

- 実際の VOICEVOX 0.26.1・COEIROINK 2.13.0・GPU での動き (この機械に無い)。VOICEVOX が無いスタイルにどう答えるか・歌唱用スタイルの `type` の値・COEIROINK の WAV のヘッダは、偽の engine (`tests/fake_engine.py`) の想定で、実物では確かめていない。
- 本番の venv の fastapi・pydantic の版 (リポジトリには `requirements.txt` が無かったので、PR で足した。版は固定していない。pydantic v2 を前提)。
- 本物の AI-Router を向けた通しの確認。

## 約束の曖昧な点 (AI-Router 側の docs の修正案)

`docs/ai-service-protocols.md` の「`tts-wrapper`」に、次を足すと、ラッパーを替える・作り直す人が迷わない。

1. **`running` の意味**: 「`GET /engines` の `running` は、そのエンジンが**要求に答えられる**ときだけ `true` (起動の待ち中は `false`)」。いまの文は「`running` のときだけ聞く」と言うだけで、起動の待ち中を含むかが決まっていなかった。
2. **ラッパーのエラー本体**: client は `detail` (FastAPI) を読んで 1 行にする (`tts_wrapper.rs` の `failure`)。共通の節の `{"error": {"code", "message"}}` は読まない。tts-wrapper の節に「本体は FastAPI の `{"detail": 文字列}` を読む。`error` があっても読まない」と書くか、下の提案 (コード) で `error` を先に読む。
3. **`404` の「声が無い」の見分け方**: client は `detail` に `style` (小文字にして) を含む `404` だけを声の誤りにしている (`says_no_style`)。これは文字列に頼る約束なので、「`404` で `detail` に `style` を含む」と書くか、`error.code == "unknown_voice"` を約束にするか決めたい。
4. **ラッパー側の上限**: 「`/tts` の `text` は 1,000 字まで受けること (`TEXT_MAX_CHARS` を 1,000 未満にすると AI-Router の送る文が `413` になる)」と書く。client は `speech_text` が文で区切るとき 1 片を 1,000 字まで送る。
5. **WAV の標本化周波数**: 約束は「16 bit・モノラル」と書くが、client は 1〜2ch・8,000〜192,000 Hz を受ける。ラッパーは既定 24,000 Hz。「PCM の WAV (16 bit・1〜2ch・8〜192 kHz)」と合わせるとよい。
6. **`voice` の綴り**: client は先頭の 0 と符号を断る (`voicevox.3` の 1 通り) が、ラッパーは 10 桁まで先頭の 0 も受ける (`voicevox:03`)。ラッパー側の綴りの約束は、AI-Router が書き換えて送る形 (`wrapper_voice` の出力) と書くとよい。
7. **鍵**: ラッパーは `X-API-Key` と `Authorization: Bearer` の両方を受ける。AI-Router の他の系統は Bearer を送るので、tts-wrapper の行だけ `X-API-Key` であることは今の節の通りで、ラッパーが両方受けると書き添えると混同しない。

## AI-Router 側のコードに必要な変更の提案

どれも必須ではない (ラッパーが約束に合ったので、今のコードで動く)。

- `tts_wrapper.rs` の `failure`: `error.message` があればそれを優先し、なければ `detail` を読む。`error.code == "unknown_voice"` があれば `says_no_style` の文字列判定の代わりにする (古いラッパーのために文字列判定も残す)。
- `tts_wrapper.rs` の `state`: `GET /engines` に `starting` (ラッパーが言う) が `true` のときは、`loaded` を `false`・`busy` を `true` に写すと、起動の待ちを巡回が「仕事中」と見られる。いまは `inflight>=1` が同じことを言うので、必須ではない。
- `mock_tts_wrapper.rs`: ラッパーに合わせて、`running` が起動の待ちの間 `false` になる模擬と、`error` を含むエラー本体の模擬を足すと、上の変更を試験できる。
- 試験の足りない点: VOICEVOX が起動の待ち中に `GET /speakers?engine=voicevox` を聞かない (`running` を見る) 経路が、`mock_tts_wrapper.rs` にまだ無い。

## 参照

- ラッパーの PR: <https://github.com/sskrc/tts-wrapper/pull/1> (差分表・破壊的変更・試験の結果を本文に持つ)。
- ラッパーの README「AI-Router から呼ぶときの API」と `docs/API.md` は、PR で書き直した。
- 試験は PR の `tests/` (偽の engine を実プロセスで起動する 51 件。`venv/bin/python -m pytest tests`)。
