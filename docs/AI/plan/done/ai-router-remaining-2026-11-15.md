# AI-Router: 実機で見られなかったことと環境の事実 (2026-11-15)

> **2026-11-24: 閉じた。RM1〜RM8 は未確認のまま、行わない。** どれもコードの試験は通っていて、実機でしか起きない場面だけが残っていた。今の状態を正とし、実機の場面を作りにはいかない。RM8 は一部を見た (dev の music-gen の行 (YuE2-V100・V100) でベンチマークが通った・実ジョブは music-gen-oom-2026-11-19.md のとおりエンジン側の OOM)。RM9・RM10 の行き先の文書も閉じた。
> 環境の事実の今 (2026-11-24): 管理トークン `dev-admin-20261115` は dev の `token list` に無い (いちばん古い行が 2026-11-20 15:39Z なので、v0.6.0 で dev を入れ替えたときに DB が作り直されたと見る。確かめてはいない)。dev の Ollama は今も `qwen3:1.7b` だけ。調べた事実は open-docs-review-2026-11-24.md。

2026-11-15 に、RAG-System の同じ名前の文書の写し [ai-router-remaining-2026-11-02.md](../done/ai-router-remaining-2026-11-02.md) を `done/` へ移し、その中で今の AI-Router の側にまだ生きている項目と、2026-11-15 までに「見られなかった」と記録に残った項目を、ここに集めた (行き先は写しの冒頭の表)。
元の記録: [embedding-not-resident-e7-2026-11-15.md](../../prs/embedding-not-resident-e7-2026-11-15.md)・[dev-redeploy-after-cleanup-2026-11-15.md](../../prs/dev-redeploy-after-cleanup-2026-11-15.md)・[embedding-not-resident-e6-2026-11-15.md](../../prs/embedding-not-resident-e6-2026-11-15.md)。
✅ は、実機 (`ai-router-dev`) か試験で確かめて通ってから付ける。

## 進捗表: 実機で見られなかったこと

どれもコードの試験は通っている。実機でしか起きない場面だけがここに残る。

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| RM1 | **識別が変わったとき**の見積りの取り下げ (`size_book` の識別 = `<URL>|<モデル名>` が前と違うと、`model-sizes.json` の古い大きさを見積りに使わない)。実機で別の埋め込みのモデルに替えて、`model-sizes.json` の行が取り下げられることを見る | dev で埋め込みのモデルを替えてよいこと | 行わない (2026-11-24。冒頭の注) |
| RM2 | **30 日の古さ・掃除・書き込みの失敗**: 見た時刻が 30 日より古い行を読み戻さない・掃除すること、`model-sizes.json` の書き込みが失敗したとき (ディスク満杯・権限) の挙動 (試験だけ) | dev のファイルをいじってよいこと | 行わない (2026-11-24。冒頭の注) |
| RM3 | **ホストの冷たいディスクでの起動**: ページキャッシュを落とした直後の `ai-embedding` の最初の要求の時間 (E6 は温かいディスクで 2.2〜2.4 秒) | ホストでキャッシュを落とす許可 | 行わない (2026-11-24。冒頭の注) |
| RM4 | **予算を狭めた場面**と、窓付きの `204` の再現 (E6 の場面 C)。窓の試験・arbiter の試験は通っている | dev の予算の設定を一時的に狭める | 行わない (2026-11-24。冒頭の注) |
| RM5 | **`images` が実際に変わる条件の行**: サーバーが答えない行の `images` が、割り当ての削除で「画像を受ける」から「分からない」に変わる場面。dev には答えない行 (`gemma4:e4b`) があるが、前から欄なしで差が出なかった。変わる条件の行 (画像を受けると名乗る行で、サーバーが答えない) を用意して前後を見る | 条件の行を作れること | 行わない (2026-11-24。冒頭の注) |
| RM6 | 実機の SDK (Claude Code・OpenAI SDK) で `/v1/models`・互換のチャットを通す ([ai-router-compat-api-2026-11-01.md](../../prs/ai-router-compat-api-2026-11-01.md)) | 利用者の道具 | 行わない (2026-11-24。冒頭の注) |
| RM7 | 枠が 1 の行で 2 人が同時にチャットを送り、順番が交互になること (chat-turn-limits-and-fair-slots-2026-11-01.md (AI-Router の `prs/` には写していない。RAG-System の記録)。チャットは ai-chat へ移ったが、枠の順番は AI-Router の arbiter が持つ) | 2 つの呼び手 | 行わない (2026-11-24。冒頭の注) |
| RM8 | 本物の realesrgan・音楽 (YuE2 単体)・画像の生成の実機 ([ai-router-upscale-job-2026-11-01.md](../../prs/ai-router-upscale-job-2026-11-01.md)・[ai-router-engine-info-2026-11-01.md](../../prs/ai-router-engine-info-2026-11-01.md))。YuE2 の別 PC の実機は [yue2-music-backends-remaining-2026-11-15.md](yue2-music-backends-remaining-2026-11-15.md) | 別 PC の エンジン | 行わない (2026-11-24。冒頭の注) |
| RM9 | インストーラの本番の形・`apply-config`・arm64・RAG-System からの往復は [installer-remaining-2026-11-07.md](installer-remaining-2026-11-07.md) の I-1〜I-4 が持つ (写しの C5-実機 の行はそこへ) | | 別の文書 |
| RM10 | 実機の Caddy の遮断・`cargo audit` は [ai-router-security-fixes-remaining-2026-11-02.md](ai-router-security-fixes-remaining-2026-11-02.md) の関門-1・2 が持つ | | 別の文書 |

## 環境の事実

- **dev の Ollama に `gemma4:e4b` が入っていない** (`ollama list` は `qwen3:1.7b` だけ)。dev の表の最初の LLM の行 (`Gemma4-E4B`) は状態が `up` のままで、チャットを頼むと `the model gemma4:e4b is not on its server` で失敗する。前からの状態で、AI-Router のコードの不具合ではない (ルーターはモデルを pull しない)。直すなら dev の Ollama に入れるか、行を `qwen3:1.7b` に替える。**RM5 の「答えない行」の材料でもある**。
- **別の機械のエンジンの実機の確認は、計画から削除した**: 新しいバックエンド 4 つ (VOICEVOX・COEIROINK・TripoSR・HyperFlow・llama.cpp router mode) を実エンジンで見て直す作業は、2026-11-15 の利用者の指示で外した。**未確認のまま・直さない**。この削除と未確認の事実は、`done/` の [new-backends-2026-11-15.md](../done/new-backends-2026-11-15.md) の本文の先頭 (と調査 [new-backends-2026-11-15.md](../../research/done/new-backends-2026-11-15.md) の先頭) に書いてある。各段の記録 (`new-backends-*-2026-11-15.md`) の「見られなかったこと」が、確認していない事実の一覧。

## 利用者にしかできないこと

- **管理トークン `dev-admin-20261115`** (`ai-router-dev` で作った管理者のトークン) の取り消し。使い終わったら取り消す。(`dev-redeploy-after-cleanup-2026-11-15.md` の「dev の状態」は「作った管理トークン (取り消した)」と書くが、この名前と同じものか、`ai_router token list` で確かめていない。`token list` は取り消したものも `revoked` の行で残す。)
- 実機の SDK・外のエンジンを用意する操作 (RM6・RM8)。
