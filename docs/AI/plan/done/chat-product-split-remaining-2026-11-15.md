# チャットを分ける方針: 残り (2026-11-15)

> **2026-11-24: 閉じた。V1 は行わない。** 2026-11-15 の決め (利用者が頼んだときだけ Opus で) を変えず、今は回さない。利用者は 2026-11-24 に「今の状態が気に入っている・要らないものは閉じてよい」と言った。回すときは、この文書の V1 の行を範囲の一覧として、新しい方針を起こす。
> V1 の項目のうち、2026-11-24 に今の事実で見たもの:
> - (iii) `GET /v1/jobs` の `has_more`: **前提が消えた**。ジョブは 1 本の要求 (F1・jobs-in-one-request-2026-11-20.md) になり、`GET /v1/jobs` は 404/405 (`job_api/tests.rs` が確かめる)。今の `has_more` は `/v1/models` のものだけ。
> - (v) A3 の D-Bus の穴: **まだある**。ルーターのユニットは root で、`InaccessiblePaths` は `/run/docker.sock`・`/run/containerd` だけ。dev には `/run/dbus/system_bus_socket` (0666)・`/run/systemd/private`・`/run/systemd/io.systemd.Manager` ほかがある。ユニットは `CAP_SYS_ADMIN` も持つ。dev のコンテナは非特権 (`/proc/self/uid_map` が `0 1000000 1000000000`)。直していない。見立て (確かめていない): root で `CAP_SYS_ADMIN` を持つルーターには、ほかにも封じ込めを外す道がありうるので、D-Bus だけを塞いでも、最後の壁が LXD のコンテナであることは変わらない。
> 調べた事実は open-docs-review-2026-11-24.md。

元の方針 (済んだ段・設計・決めたこと): [chat-product-split-2026-11-07.md](../done/chat-product-split-2026-11-07.md)。2026-11-15 に、V1 を除く全部の段が ✅ になったので、元の文書を `done/` に移し、残りの V1 だけをここに分けた。コードのコメントが指す設計は元の文書に残る。
実行するエージェントへのプロンプト (タスク T-V1): [ai-chat-split-prompts-2026-11-07.md](ai-chat-split-prompts-2026-11-07.md)。前回の見直し: [ai-router-security-review-2026-11-01.md](../../research/done/ai-router-security-review-2026-11-01.md)。
✅ は、検証が通ってから付ける。

## 進捗表

| 番号 | 内容 | 先に要る | 状態 |
| --- | --- | --- | --- |
| V1 | 両方のプロダクト (AI-Router と ai-chat) のセキュリティの見直しを回し直す。読むだけの子が調べ、結果を各リポジトリの `research/open/` に書き、直しは別の子が行う。次を含む: (i) AI-Router の関門-4 (変えた範囲の見直しの再実行。[ai-router-security-fixes-remaining-2026-11-02.md](ai-router-security-fixes-remaining-2026-11-02.md)) (ii) **C2b と C3 の注記・A3・B1・K2・C4・C5・C6 の注記**: 元の文書の V1 の行の「内容」にある (MCP の結果が `confirm_reads` の行でも読み取りのカードにならない扱い・yt-dlp の「常に許可」の鍵・道具の一時の置き場・短いトークンの鍵の元の秘密・`chat.db` の守りほか)。元の文書の V1 の行を読む (iii) AI-Router の `GET /v1/jobs` の `has_more` (100 件を超えても `false`。`router/src/job_api.rs`。V1b の範囲の外) (iv) A3 で変えた変換の子・ユニットの封じ込めの見直し (v) **A3 の D-Bus の穴**: ルーターのユニットが `RestrictAddressFamilies` で `AF_UNIX` を許し `CAP_DAC_OVERRIDE` も持つので、乗っ取られたルーターは `/run` の socket (D-Bus・`/run/systemd/private`) から systemd に制限の無いユニットを頼めうる。`InaccessiblePaths=-/run/dbus -/run/systemd/private` で塞げるかを確かめる ([chat-product-split-a3-2026-11-15.md](../../prs/chat-product-split-a3-2026-11-15.md) の「見つけたこと」。ルーターが systemd に話す道はコードに見つからなかった) (vi) **RS5 の残り** (ai-chat 側): Landlock の scope (abstract socket・signal。`network=true` のサーバー同士の道 N3)・`McpLease` の `Drop`・HTTP/SSE の B 案・許すホストの欄・家の uid ごとの quota (N4) (元の文書の RS5 の行・ai-chat の `chat-product-split-rs5-2026-11-14.md`) (vii) **パーサ** (F12 の観点。元の文書に `F12` という ID は見つからなかった。変換の子・メディアの入力のデコーダ (ffmpeg・画像・音声) に当たると読む。点検役が範囲を決める) (viii) 実機でまだ見ていない封じ込め: ai-chat の I2 の「見ていないもの」 (Chromium 型の MCP・既にある `daemon.json`・画像の爆弾 2 つ同時・`docker.socket` の起こし直し)・A3 の「I2 へ」 (GPU の子が `/run` を覆われて動くか) | A3・I1 (済み) | **未。2026-11-15 利用者の指示: この段は自動では実行しない** (Opus を使う安全の最終再点検は、利用者が頼むまで起こさない。各段の ★ のレビューは今までどおり)。**2026-11-24: 行わない (冒頭の注)**。V1a・V1b (AI-Router の置き場と入力の道の直し) は済み: 記録 [chat-product-split-v1a-2026-11-08.md](../../prs/chat-product-split-v1a-2026-11-08.md)・[chat-product-split-v1b-2026-11-08.md](../../prs/chat-product-split-v1b-2026-11-08.md) |

## 決め (2026-11-15)

- **V1 は自動では実行しない**。利用者が頼んだときだけ、**Opus** で行う (各段の ★ のレビューは今までどおり)。この文書は、頼まれたときの範囲の一覧であり、起こす予定の表ではない。
- 直しは、点検役とは別の子が行う。結果は各リポジトリの `research/open/` に事実だけで書く。
