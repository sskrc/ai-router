# dev (`ai-router-dev`) への配備と実機の確認: 起動の途中の SIGTERM の直し (2026-11-15)

対象は main の HEAD `79224d7` ([early-sigterm-and-probe-warn-2026-11-15.md](early-sigterm-and-probe-warn-2026-11-15.md))。前回の配備は [dev-redeploy-after-cleanup-2026-11-15.md](dev-redeploy-after-cleanup-2026-11-15.md) (`beebff8`)。

**コードは変えていない** (配備と実機の確かめだけ)。dev の DB は作り直していない。

## 配備

- ホストの作業ツリーは HEAD `79224d7` で、追跡されるファイルの変更は無かった (未追跡は `docs/NewBackends/` だけ)。
- `git archive HEAD` を `~/ai-router-2026-11-09-clean` に入れ替え、1 コミット (`e8fde0c`) にした (git の外の `ai-router-dev.toml`・`*.secrets.env`・`vendor/` は残した)。
- `DEV_PUBLIC_BIND_ADDRESS=10.172.186.1 ./ai-router-setup.sh --dev` を `~/claude-heavy.sh` の枠 (`CARGO_BUILD_JOBS=3`・`CARGO_INCREMENTAL=0`) で流した。**`rc=0`・3 分 57 秒** (枠待ち無し。前回は 4 分 36 秒で、枠待ちの約 4 分を除いた時間)。
- **配備の中の約 90 秒の待ちは、今回も残った**。setup はコンテナを起こし直し、起動した旧ビルドの `ai-embedding` を、起動の途中 (約 2 秒後) に止める (`Control process exited, code=killed, status=15/TERM`)。この止めは**入れ替える前の旧ビルド**に当たるので、旧ビルドの動作どおり 90 秒かかった (`22:57:45` の止めの要求 → `22:59:15` の `State 'stop-sigterm' timed out. Killing.`)。直したバイナリが入ったあとの止めは速いので、**次の配備からは待たないはず** (今回の配備では確かめられない。旧ビルドを止める 1 回だけの話)。
- ルーターは `version="0.5.0"` で起動。コンテナの `/opt/ai-router/apps/ai-worker/early_stop.py` があり、`main.py` の最初の行が `import early_stop`。`embedding_service` のバイナリの時刻は配備のビルドの時刻 (23:00)。

## 結果

| # | 項目 | 結果 |
| --- | --- | --- |
| ① | `ai-embedding` を起こして 0.4 秒で止める 5 回 | ✅ **0.01 / 0.04 / 0.03 / 0.14 / 0.08 秒** (前は 90 秒)。起動の 0.05・0.2・1・2・4 秒後に止めても 0.00〜0.04 秒 |
| ② | `ai-whisper` で同じ 5 回 | ✅ **0.01 / 0.44 / 0.31 / 0.31 / 0.00 秒** (前の 0.4 秒後の止めは 90.13 秒。今回の配備の前に実測した)。0.05・1・3 秒後は 0.01・0.39・0.01 秒 |
| ③ | 起動の途中の `systemctl restart` | ✅ 起動の 0.3 秒後の `restart ai-embedding` 2.22 秒 (新しい起動の分を含む)、0.1 秒後 1.15 秒、`ai-whisper` は 0.2 秒後で 0.46 秒。どれも `active` に戻った。モデルの読み込みの最中 (リクエスト 1.2 秒後。`llama-server` は走っていた) の `stop` は **0.19 秒** |
| ④ | 停止の後の孤児 | ✅ 全部の試験のあとで `pgrep -a "llama-server\|whisper-server"` は空 (読み込みの最中・使用中・`ai-loopback-guard` の停止のあとも) |
| ⑤ | ai-worker の停止 | ✅ 下の表 |
| ⑥ | `systemctl restart ai-router` | ✅ 0.06〜0.07 秒 (3 回)。起動の 0.05・0.2・0.5 秒後の `stop` は 0.00〜0.01 秒。落ち着いたあとの `stop` は、ルーターが INFO `the AI-Router stopped` を出して即座に終わった |
| ⑦ | 配備後の通し | ✅ ほぼ。下の「通し」と「見つけたこと」 |
| ⑧ | `ai-loopback-guard` を止めて起こし直す | ✅ **前と同じ**。下の「守り」 |

### 停止の時間 (前 → 後)

| ユニット | 場面 | 前 | 後 |
| --- | --- | --- | --- |
| `ai-embedding` | 起動の 0.4 秒後に stop | 90 秒 (前回の記録の実測) | 0.01〜0.14 秒 (5 回) |
| `ai-whisper` | 起動の 0.4 秒後に stop | 90.13 秒 (配備の前に実測) | 0.00〜0.44 秒 (5 回) |
| `ai-embedding` | モデルの読み込みの最中に stop | (計っていない) | 0.19 秒 |
| `ai-embedding` / `ai-whisper` | 使用後 (載っている) の stop | (計っていない) | 0.00 / 0.09 秒 |
| `ai-yomitoku` `ai-face` `ai-clip` `ai-kokoro` `ai-separator` | 起動の 0.4 秒後に stop | 0.07〜0.10 秒 | 0.07〜0.17 秒 |
| 同上 | 起動の 3 秒後に start して落ち着いたあとの stop | 0.33〜0.44 秒 | 0.30〜0.50 秒 |
| `ai-yomitoku` `ai-clip` `ai-face` | 起動の 1・2・4・8 秒後に stop | (計っていない) | 0.20〜0.31 秒 (12 回すべて) |
| `ai-kokoro` | 使用後 (TTS を 1 回通した後) の stop | (計っていない) | 2.29 秒 |
| `ai-router` | restart | (計っていない) | 0.06〜0.07 秒 |

- ai-worker (Python) の前は、**旧ビルドのときに配備の前に計った**もの (起動の 0.4 秒後は 0.07〜0.10 秒で、旧ビルドでも 90 秒にならなかった。0.4 秒では `ExecStartPre` の `nft` の段で、Python がまだ起動していない)。今回は、Python の import の最中を狙って 1〜8 秒後にも止めた (12 回、全部 0.31 秒以下)。`early_stop` が効いて、きれいに終わっている。**悪くなっていない**。
- `ai-kokoro` の使用後の 2.29 秒は、前を計っていない (モデルの解放の時間だと思われるが、確かめていない)。

### 守り (⑧)

- `systemctl stop ai-loopback-guard`: 0.71 秒。**`ai-embedding`・`ai-whisper`・`ai-router`・`ai-searxng`・`ollama`・`caddy` が止まった** (`Requires=`)。python の ai-worker (`ai-clip`・`ai-face`・`ai-kokoro`・`ai-separator`・`ai-yomitoku`) は止まらなかった。`ai_loopback_guard` の nft テーブルは消えた。孤児は無い。
- 手で `systemctl start ai-loopback-guard ai-embedding ai-whisper ai-router ollama ai-searxng caddy`: 1.21 秒。全部 active、テーブルも戻った、`systemctl --failed` は空。前回の E6 の記録 (止めると依存するユニットが止まる・起こし直しは手で) と同じ。

### 通し (⑦)

- 全サービス (`ai-clip`・`ai-embedding`・`ai-face`・`ai-kokoro`・`ai-loopback-guard`・`ai-router`・`ai-searxng`・`ai-separator`・`ai-whisper`・`ai-yomitoku`・`ai-convert.socket`・`ollama`・`caddy`) active、`systemctl --failed` は空 (最後)。
- 通常の起動 (止めずに `restart ai-embedding`) の journal は INFO だけ。**`native_binaries` の `probe rejected the native binary … backend=vulkan` の WARN は、通常の起動では出ない**。前回は起動のたびに 1 行残っていた。直った。
- ホストから `http://10.172.186.1:28190`: `/healthz` 200 (`0.5.0`)・トークン無しの `/v1/capabilities` は 401・`rag-system`・`rag-index`・`ai-chat-dev` のトークンの `/v1/capabilities` は 200。**配備の前に保存したものと、`checked_at`・`latency_ms` を除いて同じ** (3 つとも)。
- 埋め込み (`POST /v1/embeddings`・`bge-m3`): 200・2 件・1024 次元・2.2 秒 (冷たい起動込み)。
- チャット (`POST /v1/chat/completions`・別の機械の行 `Qwen3.8Flash-Next`・`max_tokens` 30): 200・`OK`・9.0 秒。(dev の Ollama には `gemma4:e4b` が無く、表の最初の LLM の行は前から失敗する。ローカルの Ollama の行は表に無いので、今回は通していない。)
- 読み上げ (`POST /v1/audio/speech`・kokoro の行 `9d99f3eb0dff`・`wav`) 200・24 kHz・16 ビットの wav・11.8 秒 (冷たい起動込み) → 文字起こし (`POST /v1/audio/transcriptions`・whisper の行 `bce95fa79616`) 200・`{"text":"Hello, this is a test of the transcription service."}` (5.2 秒)。入力と一致した。
- journal の warning 以上 (配備のあと): この機械のほかの出所 (コンテナの `console-getty`・`networkctl`) と、下の「見つけたこと」の 1・2・3 だけ。**消した処理・変えた処理の異常は無い**。

## 見つけたこと (直していない)

1. **起動の途中の止めで、取り消された試し起動の WARN が 4 行出る**。`stop requested while starting; not started` の直後に、`probe rejected the native binary` (cuda・vulkan・cpu の 3 候補) と `no candidate passed the startup probe; keeping the static order` が WARN で出る (止めのたびに 4 行。試験で 6 回)。取り消されて返った結果が「候補が全部だめだった」として数えられている。動作 (停止の速さ・孤児) には影響しない。直すなら、取り消された結果のときは `probe_selection` と `select_launches` の WARN を出さない。
2. **起動の途中で止めると、ユニットが `failed (Result: signal)` で終わる**。`ExecStartPost` の `curl` ループが SIGTERM で殺され (`Control process exited, code=killed, status=15/TERM`)、systemd は `Failed with result 'signal'` と記録する (`ai-embedding` 8 回・`ai-whisper` 1 回)。サービス本体はきれいに終わっている。stop したあとに `systemctl --failed` へ残るので、次の `start` までは「失敗」に見える (今回は次の `start` で消えた)。warning の journal にも出る。直すなら `ExecStartPost` を止めの SIGTERM で失敗にしない形にする (`SuccessExitStatus=` の `TERM`・`||` など)。
3. **モデルの読み込みの最中の止めで `llama-server did not come up` の WARN が子の標準エラー付きで出る** (1 回)。止めた子は kill されて孤児にはならず、停止も 0.19 秒だが、「起きなかった」と誤読される WARN。止めの要求で手放したときは INFO にする方が合う。

## 見られなかったこと

- **旧ビルドの ai-worker (Python) で 90 秒の再現**: 旧ビルドでも `ExecStartPre` の段で止まるので、起動の 0.4 秒後は 0.07〜0.10 秒だった。Python の import の最中の止め (1〜8 秒後) は、旧ビルドで計っていない (前の値が無い)。新ビルドの値だけ。
- **次の配備の setup の約 90 秒がなくなること**: 今回の setup の 90 秒は旧ビルドを止めた分で、新ビルドの停止の速さは次の配備で見られる。
- ローカルの Ollama の行でのチャット (表の最初の LLM の行のモデルが dev に無い)。
- `rag-system-dev`・`ai-chat-dev` のコンテナの中からの到達 (触れない指示。ホストから同じ URL に届くことまで)。

## dev の状態

- **新しい build (`79224d7`) を載せたまま**。全サービス active・`systemctl --failed` は空・`/v1/capabilities` は 3 つのトークンで 200。`router.db` は作り直していない。
- 止めた間 (ルーターの再起動・`ai-loopback-guard` の停止で最長で数秒) は `rag-system-dev`・`ai-chat-dev` から届かなかった。終わりに届くことを確かめた。
- 後始末: コンテナの `/root/` に置いた試験用の道具・ログ、ホストに取り出したトークンの写し・音声の wav を消した。トークンの値はこの文書に書いていない。`~/ai-router-2026-11-09-clean` は HEAD `79224d7` の写し (コミット `e8fde0c`)。

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>
