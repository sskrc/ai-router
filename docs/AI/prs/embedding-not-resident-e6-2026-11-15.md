# 埋め込みを常駐から外す E6 (dev での実機の確認と実測)

方針は [embedding-not-resident-2026-11-15.md](../plan/done/embedding-not-resident-2026-11-15.md) の §7 の E6 と §8 (リスク)、前の段は
[E1・E2](embedding-not-resident-e1-e2-2026-11-15.md)・[E3a・E3b](embedding-not-resident-e3ab-2026-11-15.md)・
[E3c](embedding-not-resident-e3c-2026-11-15.md)・[E4](embedding-not-resident-e4-2026-11-15.md)・
[E5](embedding-not-resident-e5-2026-11-15.md)。dev の作り直しの手順は [ai-router-dev-rebuild-2026-11-09.md](ai-router-dev-rebuild-2026-11-09.md)。
2026-11-15。**コードは変えていない** (不具合は直すほどのものが無く、下の「見つけたこと」に書いた)。進捗表の ✅ は付けていない。

## 配備

- ソース: main の HEAD `aa25bca` を `git archive` で出し、`~/ai-router-2026-11-09-clean` (`dev-source` のマウント元) の中身を入れ替えて 1 コミットにした (git の外の `ai-router-dev.toml`・`*.secrets.env`・`vendor/`・`.assets-cache/` は残した)。ホストの作業ツリーは `docs/NewBackends/` (未追跡・無関係) 以外に変更なし。
- `DEV_PUBLIC_BIND_ADDRESS=10.172.186.1 ./ai-router-setup.sh --dev` を `~/claude-heavy.sh` の枠で流し、**3 分 41 秒で `rc=0`**。コンテナは作り直さず (`RECREATE_CONTAINER=false`)、前の build (v0.4.0 相当・埋め込みが常駐) の上に載せた。
- コンテナの `/etc/ai-router/ai-router.toml` に `embedding_mb` は無かった (`grep -c` 0)。`ai-router` は通常どおり起動した。
- 実測と確認のために dev のコンテナだけに足したもの (全部戻した。「dev の状態」): `ai-embedding` のアイドルを 20 秒にする drop-in (`EnvironmentFile=` を 1 つ足す)・Ollama の `qwen3:1.7b` の行 `dev-qwen3` (管理 API の `PUT /admin/endpoints`)・`[groups.gpu1] vram_mb = 2500` (予算を狭める。`ai-router.toml` を退避して戻した)。

## 結果

| # | 項目 | 結果 |
| --- | --- | --- |
| ① | `ai-embedding` が `embedding_service` で起動・`/api/ai/status` が 200・最初は `loaded:false` | ✅ ユニットの `ExecStart` は `release/embedding_service`。`{"enabled":true,"loaded":false,"mode":"embedding","model":"bge-m3-q8_0.gguf","vram_bytes":null}`。ログ: `the model is loaded on the first request idle_timeout_seconds=600`・`listening on the loopback port=6900`・`using llama-server binary selection=…/cuda13.2/llama-server`。ルーターの `/api/ai/status` は無い (404。サービスの口 6900 のもの) |
| ② | 最初の `POST /v1/embeddings` で子が起き、ベクトルが前と同じ | ✅ 古い build (常駐) の応答を **作り直す前に手元へ保存**し (3 件・日本語と英語・`bge-m3`)、新しい build と比べた: 1024 次元・有限・ノルム 1.0・**古い/新しいの成分の差が最大 0 (ビット単位で同じ)**・コサイン 1.0。新しい 2 回の間も差 0。別の入力同士のコサインは 0.305 (自己一致だけでなく区別もできる) |
| ③ | 冷たい起動の実測 | ✅ 下の表。要求からの 1 件目の応答まで **2.16〜2.43 秒 (平均 2.28 秒、7 回)**。方針の見込み 2〜4 秒の下の端。**冷たいディスクでは測っていない** (見られなかったこと) |
| ④ | アイドルのあとの下ろし | ✅ 最後の応答から **27.7〜28.8 秒で下りた** (idle 20 秒+見回り 30 秒ごと。1 回目は 48.5 秒: 見回りの位相)。`unloaded` のログ・`pgrep llama-server` が空・`nvidia-smi --query-compute-apps` が空・`/api/ai/status` が `loaded:false`。管理 API の `/admin/endpoints` の `status` は `liveness: up, loaded: false` (`up` は「サービスが答える」)・`/v1/capabilities` は `{"kind":"embedding","state":"up","rows":1,"up":1}`・`/admin/arbiter` の `models` から埋め込みの行が消える。**管理画面 (`/ui/`) の実画面は見ていない** (API の中身までを確かめた。見られなかったこと) |
| ⑤a | チャットの LLM が部屋を持っているとき、検索の埋め込みが遅れるだけで失敗しない | ✅ 下の「混在の場面」。失敗は 0 件 |
| ⑤b | 窓付きの `batch` が `204` を返す | ✅ 予算を狭めた場合の 1 回目 (チャットが使用中・同じグループ) に **`204` を 20.00 秒の待ちのあとに返した**。チャットの終わりのあとは `200` (`max_in_flight` 4) |
| ⑥ | 守りの規則 | ✅ 下の「守り」 |
| ⑦ | `systemctl --failed` が空・journal に異常が無い・`ExecStartPost` が root で通る・孤児が残らない | ✅ `--failed` は全部空 (わざと kill -9 した `ai-embedding` は自動で戻った)。`-p warning` の journal はこの機械のほかの出所 (`networkctl` の `veth`・`ai-searxng` が見つからない。docker の部品) だけ。`ExecStartPost` (`+` で root・`curl --max-time 2`) はユニットの起動のたび (インストーラ・手での restart・`kill -9` のあとの自動再起動・`ai-loopback-guard` を止めたあとの起こし直し) に通った。孤児は無い (下) |
| ⑧ | 経路の上乗せ | ✅ 下の表。温まった 1 要求は 4.6 ms (子) → 6.0〜6.5 ms (ホストから)。サービスの上乗せは約 0.3 ms |
| ⑨ | whisper が以前どおり | ✅ 下の「whisper」 |

### 冷たい起動 (③)

`AI_EMBEDDING_MODEL_IDLE_TIMEOUT=20` の drop-in で、アイドルで下りたあとの `interactive` 1 件を、ホストから LXD の proxy・Caddy・AI-Router を通して測った (入力 3 件)。

| 回 | 要求から応答まで | `journalctl` の `llama-server ready` (要求の時刻との差) |
| --- | --- | --- |
| 最初の 1 件 (起動直後) | 2.43 s・2.30 s・2.22 s (3 つの計測) | — |
| アイドル後 1 | 2.16 s | — |
| アイドル後 2 | 2.42 s | 19:39:21.63 (要求は 19:39:19.26 の直後) |
| アイドル後 3 | 2.28 s | 19:39:52.05 |
| アイドル後 4 | 2.16 s | 19:40:23.34 (要求は 19:40:21.20 の直後) |

- 子の起動から `ready` まで約 2.1 秒 (E2 の調査 §4 の 2.0 秒と同じ)。要求から応答までの残り (起動のあとの 1 件の計算・経路・アービターの手続き) が 0.1〜0.3 秒。
- **ディスクのキャッシュは温かい** (直前に同じファイルを読んでいる)。冷たいディスクの 3.2 秒の見込みは測っていない (ホストの `drop_caches` は触らない)。
- `nvidia-smi` での子の使用量は **732 MiB**・サービスの自己申告 `vram_bytes` は 767,557,632〜773,849,088 (約 732〜738 MiB)。調査の 736 MiB と合う。

### 混在の場面 (⑤)

チャットは `dev-qwen3` (Ollama の `qwen3:1.7b`・`size_vram` 5.1 GB (`num_ctx` が大きい))・ストリームで長文を書かせ続け、その途中で検索の埋め込み (`interactive`) を 4 回・窓 (`work.row` は埋め込みの行) を 1 回送った。`/admin/arbiter` を 0.4 秒ごとに見ていた。

| 場面 | 埋め込みの 1 件目 | 2〜4 件目 | 窓 | 見えたこと |
| --- | --- | --- | --- | --- |
| A. 大きさが両方分かっていて予算 (12.3 GB) に入る | **0.02 s** (子は既に載っている) | 0.02 s | `200` 0.00 s | 埋め込みとチャットのモデルが同じグループに同時に載る (`models` に 2 行) |
| B. ルーターを再起動した直後 (埋め込みの大きさを一度も見ていない)・チャットの呼び出しが使用中 | **22.86 s**。チャットの終わり (20 秒で切った) まで待った | 0.01〜0.03 s | `200` (チャットの終わりのあと) | チャットのモデルは**下ろされた** (使用が 0 になってから 1.3 秒後に埋め込みが載る)。`model_waiting` が 1 の間は待ち。**200 で通った** |
| C. 予算を 2.5 GB に狭める (チャットのモデルが予算より大きい。1 つずつの扱い) | **22.91 s** (チャットの終わりまで) | 0.02 s | 使用中の間に頼むと **`204` (20.00 s 待ってから)**。チャットの終わりのあとは `200` | チャットの開始で、使用の無かった埋め込みは**すぐ下ろされた** (表の `models` がチャットの 1 行になる)。窓の 204 は設計どおり |

- 失敗は 1 件も無い (`503 model_busy` も 502 も出なかった)。待ちは「呼び出しの終わりまで」で、`MODEL_WAIT` (600 秒) 内。
- 場面 A は B の 2 回目 (大きさが測れたあと) で、方針 §5.5 の言う「12 GB の GPU では普通は一緒に入る」が実機で本当。場面 B・C が §5.5 の「残る代償」で、**見積もりどおり**だが下の「見つけたこと」の 1 に書く大きさがある。
- B で埋め込みの大きさが分かったのは、載ってから 10 秒の見回りのあと (`size` は載った直後は `null`・約 10 秒後に 773,849,088)。

### 守り (⑥)

`embedding.nft` (`ai_guard_embedding`・印 `0x80000000`・cgroup `system.slice/ai-embedding.service`・root と `ai-service`=uid 994 以外を印つけ)・`owner-embedding.nft` (サービスの口 6900 の持ち主はこの cgroup のソケットだけ)・`static.nft` (`tcp dport { 8604, 8601, 8602, 8603, 8605, 8606, 6900 }` は root 以外 `reject`) を読んだ。子が載っているとき (ランダムな口 34371) に `setpriv --reuid=<uid>` で試した:

| 相手 | サービスの口 6900 `/api/ai/status` | 子の口 `/health` | 子の口 `/v1/embeddings` (鍵なし) |
| --- | --- | --- | --- |
| root (uid 0) | 200 | 200 | 401 (子が起動ごとの鍵を要求する) |
| `nobody` (65534) | **接続を断られた** (curl rc 7) | **断られた** | **断られた** |
| `ai-service` (994) | **断られた** | 200 (設計の既知の穴。E4 の「残る穴」1) | 401 (鍵が無いと使えない) |
| 変換用 uid 3000000 / 3000007 | **断られた** | **断られた** | **断られた** |

- **番が断っていることの変異**: `nft delete table inet ai_guard_embedding` で `nobody` の子の口 `/health` が **200 に変わり**、`nft -f embedding.nft` で戻すと断られた。断っているのは番。
- **持ち主の検査**: `ai-embedding` を止めて、`ai-service` の利用者が口 6900 を自分で待ち受けた。root からの接続は**断られ** (`http=000`・待ち受けに接続は届かなかった)。ユニットを起こすと元に戻った。
- **ユニットを止めたときの挙動**: `systemctl stop ai-loopback-guard` で **`ai-embedding`・`ai-whisper`・`ai-router`・`ollama`・`caddy` (とその仲間) が止まり**、子の `llama-server` も消えた (`Requires=`)。`ai-loopback-guard` と `ai-embedding` ・`ai-whisper` を起こし直したあと、`ai-router`・`ollama`・`ai-searxng`・`caddy` は**自動では戻らなかった** (手で `systemctl start`。whisper と同じ作り。事実として記す)。
- 孤児: `systemctl stop ai-embedding` (子が載っているとき) は 0.25 秒で返り、`pgrep llama-server` は空・`nvidia-smi` も空 (ログに `stop requested`)。**`kill -9` でサービス本体を殺した場合** (子が載っているとき) も、直後に子は 0 で、`Restart=always` でサービスが戻って `loaded:false`。

### 経路の上乗せ (⑧)

同じ入力 (1 件・日本語) を、接続を使い回して 200 回 (最初の 5 回は捨てる)・2 組で測った。

| 区間 | 中央値 | p90 |
| --- | --- | --- |
| 子の `llama-server` に直接 (鍵つき・コンテナの中) | 4.60〜4.78 ms | 4.82〜6.27 ms |
| `embedding_service` (6900・コンテナの中) | 4.88〜4.91 ms | 5.52〜6.83 ms |
| AI-Router (8700・コンテナの中・トークン) | 5.40〜5.53 ms | 6.29〜7.83 ms |
| ホストから LXD の proxy・Caddy・AI-Router (28190) | **6.0〜6.5 ms** | 7.6〜9.1 ms |
| (参考) 同じ道を**古い build (常駐・ランチャー)** で測った値 | 5.6 ms | 6.4 ms |

- サービス (`embedding_service`) の上乗せは**約 0.2〜0.3 ms**、ルーターは約 0.6 ms、proxy と Caddy が約 0.7 ms。ホストから測った全体は古い build より **0.4〜0.9 ms** 長い (計測の揺れの範囲に近い。1 回きりの古い build の値との比べ)。方針の見込み「11 ms 前後」は、この GPU が空いているときは 4.6 ms で、上乗せの割合は変わらない。
- GPU が `ai-chat-dev`・`rag-system-dev` と共有なので、計測は静かな時間に取れたとは限らない。

### whisper (⑨)

- 起動: `whisper service listening on the loopback port=8604`・`loaded:false`。`/api/ai/load` で `whisper-server` が起き (`whisper-server ready port=… candidate=…/cuda13.2/whisper-cli`)・`/api/ai/status` は `loaded:true`・`vram_bytes` 1,967,128,576 (1876 MiB)。`/api/ai/unload` で子が消え (`pgrep` 空)・`loaded:false`。以前と同じ作り (E1 は期待値を変えていない)。
- 本物の文字起こし: ルーターの `POST /v1/audio/transcriptions` (行の id を `model` に)・2 秒の 440 Hz のトーン → `200 {"text":"."}`・冷たい起動込みで 4.93 秒。
- **アイドルの下ろしは足していない**: `/api/ai/load` のあと 100 秒たっても `loaded:true`・子が居た (アイドルの設定は無い。方針どおり)。
- whisper が途中で消えたことが 1 回あった (19:47 ごろ)。原因はアイドルでなく、ルーターの再起動のあとの最初の埋め込みの載せ (場面 B と同じ。大きさ不明の 1 つずつで、使用の無い whisper を `unload` した)。大きさが両方分かっているときの埋め込みは whisper を下ろさず、両方載った (`embedding` 773,849,088 と `whisper` 1,967,128,576 が同じ表に居た)。

## 見つけたこと

1. **ルーターを再起動した直後の最初の検索の埋め込みは、使用中のチャットの呼び出しの終わりまで待ち (場面 B)、使用の無いモデルを下ろす**。大きさ不明の 1 つずつの規則で、方針 §4.4・§8 が「全モデルに効く別の話」として分けた (見た大きさの永続化)。dev では長いチャット (20 秒) の終わりまで 22.9 秒待った。ルーターはセットアップを流すたびに再起動する。**記録のみで直していない** (永続化は別の文書。呼び手の時間切れが数秒より長ければ 502 や字句への縮退は起きない。実機でも 200 で通った)。
2. **起動のたびに、使えない候補のプローブの WARN が出る** (`probe rejected the native binary … backend=vulkan detail="probe listed no usable vulkan device"` と `skipping candidate that failed the startup probe`)。CUDA が通る機械では、あとの候補 (Vulkan) の失敗は使われない候補についての警告で、運用者が見て不安になる。古いランチャーは CUDA が通ったあとの候補を試さず、WARN は無かった。直すなら: 1 つ目が通ったあとの失敗は `debug` にする (`select_launches` の `tracing::warn!`)。動作には影響しない。**直していない** (この段は確かめで、ログの水準は親が決めること)。
3. **既存のインストールの古い秘密が残る** (E4・E5 の予告どおり): ホストの `ai-router-dev.secrets.env` (`LLAMA_CPP_EMBEDDING_SERVER_API_KEY` の 1 行)・コンテナの `/srv/ai-data/system/setup-secrets.env` (198 バイト)・AI-Router のデータベースの埋め込みの行の `api_key` (管理 API の `/admin/endpoints` の行に `api_key: ""` = 持っている印) が**そのまま残った**。どのユニット・環境ファイルにも鍵の名前は無く (`grep` 0 件)、サービスはヘッダを見ない。害は無い。要らなければ、ホストとコンテナのファイルを手で消し、行は管理画面で直す (消えるのは書いたとき)。
4. **管理 API の埋め込みの行の `model` が空**: `/admin/arbiter` の `models` で、埋め込みは `{"service":"embedding","model":""}` で出る (ai-worker の各サービスと同じ)。管理画面は `service` だけを出す (`ArbiterScreen.tsx` が `model.model ? … : ''`)。表示の問題は無い。
5. **古い build の `llama-native-launcher` のバイナリが `RUST_TARGET_DIR/release` に残る** (ビルドの成果物の置き場は木を入れ替えても残る)。使われない。

## 見られなかったこと

- 冷たいディスクでの起動 (ホストの `drop_caches` に触れない)。温かいキャッシュの 2.3 秒だけ。
- 管理画面 (`/ui/`) の arbiter の画面の実画面 (CDP で見ていない。API の返りまで)。
- ARM・CPU だけの機械 (`-ngl 0`・別の group の置き方) の確かめ。CPU の行の置き方 (E5) は実機で確かめていない。
- 大きな入力 (64 件・8 MiB) と、`unload` が進行中の要求を待つ場面の実機 (E2 の試験で確かめ済みで、ここでは長い要求を作っていない)。
- `apply-config` で `embedding.nft` が変わったときの `ai-embedding` の再起動 (インストーラは通した。単独の `apply-config` は流していない)。
- RAG-System からの検索 (`rag-system-dev` には触っていない)。

## dev の状態

- **新しい build (`aa25bca`) を載せたまま**。`dev-source` のマウント元 `~/ai-router-2026-11-09-clean` は main の HEAD の写し (コミット `c26031a` 相当)。全部 active・`systemctl --failed` は空・`/v1/capabilities` は 200・`llama-server`・`whisper-server` は居ない・`nvidia-smi` は空。
- 戻したもの: アイドルの drop-in と `/etc/e6-idle.env` (`ai-embedding` を再起動し、ログで `idle_timeout_seconds=600` を確認)・`dev-qwen3` の行 (行は元の 9 行・`api_key` は保たれた)・`ai-router.toml` (退避から戻し、ルーターを再起動)・コンテナの `/root/` に置いた計測の道具とトークン。Ollama の `qwen3:1.7b` は前からある (残した)。
- ルーターを何回か再起動したので、同じ dev を使う `ai-chat-dev` と `rag-system-dev` は一時的に届かなかった。`ai-loopback-guard` を止めた試験のあと、`caddy`・`ollama`・`ai-router`・`ai-searxng` を手で起こし直した (上の「守り」)。
- トークン (`rag-system`・`rag-index`・`admin`) は scratchpad の 0600 のファイルに取っただけで、この文書には書いていない。

## 検証

実機の確かめで、コードもテストも変えていない。写し `~/nb-E6` には、この文書だけを足した。
