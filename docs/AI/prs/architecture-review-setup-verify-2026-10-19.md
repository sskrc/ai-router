# 段 O の入れる手順を dev のセットアップで確かめ、見つけた不具合を直した (2026-10-19)

方針: [architecture-review-2026-10-16.md](../plan/done/architecture-review-2026-10-16.md) の段 O。段 O4〜O9 (`architecture-review-setup-render-2026-10-18.md`・`architecture-review-assets-dist-2026-10-18.md`・`architecture-review-gpu-probe-2026-10-19.md`・`architecture-review-dev-profile-2026-10-19.md`・`architecture-review-uv-lock-2026-10-19.md`・`architecture-review-support-table-2026-10-19.md`・`architecture-review-workspace-2026-10-19.md`) は、どれも「入れる手順はセットアップを通しては流していない」と書いていた。dev のコンテナ (rag-system-dev) で `./async-setup.sh --dev` と `apply-config` を流して確かめた。

## 流した手順と結果

- **設定**: 手元の rag-dev.toml は、認証なし (`FS_AUTH_ENABLED=false`) のまま Tailscale のアドレス (100.89.33.65) に出す設定で、セットアップの検査 (`ALLOW_NO_AUTH_REMOTE`) が止めた。無認証のまま外へ出すかは運用者が決めることなので、確認は待ち受けだけをループバック (127.0.0.1) にした写し (rag-dev-verify.toml、秘密のサイドカーも写した) で流した。rag-dev.toml は、`AI_EMBEDDING_NATIVE_MODEL` の古い場所 (`/opt/rag-system/native-stack/...`) をコメントにしただけ。
- **セットアップ** (8 分、rc=0):
  - GPU を調べる段が、コンテナの中で `nvidia` (RTX 2060、7.5) を書き、束は x86_64 の cpu・cuda・vulkan を選んだ (O6)。
  - 木 (git が追跡するファイル) の送りは 3.5 秒、束はコンテナに無いものだけ (初回で約 3.7 GB、16 秒) (O5)。ホストのキャッシュは、O5 で作った束と手元のモデルを sha256 で確かめて置いた (リリースからの取得は O5 で確かめ済み)。
  - bootstrap で uv と Python 3.14.8 が入り、yt-dlp の venv がそれで作られた (O9a)。
  - workers の段 (3 分半) のあと木を付け替え、dev の段 (2 分半) がビルド用の利用者で backend・whisper_service・llama-native-launcher を組み、AI ワーカーの venv を uv の Python で作り直して `cuda` の一覧を入れた (O7・O8・O9b)。
- **動いたもの**:
  - バックエンド・インデックスワーカー・埋め込みのサーバー・whisper・AI の 3 サービス・Vite・変換の仲介・Ollama・Caddy が起動した。
  - 埋め込み (llama.cpp) と文字起こし (whisper.cpp) は `/var/lib/rag-system/native-stack` の CUDA 13.2 の版を選んだ。
  - 顔は ONNX Runtime の CUDA の provider、画像の埋め込みは CUDA の fp16、OCR の起動時のベンチマークも通った。
  - 公開の設定の `image_upscale_enabled` は true (x86_64 で Real-ESRGAN が入る)。
- **インデックスワーカーの停止が遅い**: 起動の直後の再起動で、SIGTERM から 90 秒で止まらず SIGKILL になった (そのあと起動した)。

## 見つけて直した不具合

- **`apply-config` が、設定が変わると何も再起動せずに rc=1 で終わっていた** (O4)。変わったファイルの一覧を `changed="$(diff … | sed … | sort -u)"` で作っていた。`diff` は違いがあると 1 を返すので、`pipefail` と errexit の下で、その行で黙って終わっていた。変わらないときの確かめ (diff が 0) だけが通っていた。しかも新しいファイルは書いた後なので、次の `apply-config` は「何も変わっていない」と答え、読み手は古い値のまま動き続けた。
  - `diff` の終わりの状態を見ないようにした。
  - 変わったファイルの一覧を「処理中」(`/var/lib/rag-system/apply-config.pending`) として、読み手を全部動かし終えるまで残す。書き手が `die` で止まった場合も、EXIT の trap が残す。次の回は、その読み手も再起動する。
  - 中身・モード・持ち主が同じファイルは置き換えない (`emit_file`)。置き換えると、同じ中身でも systemd が daemon-reload を求めた。
  - 試験 (rag-core の setup_script): 再起動が失敗した回・書き手が止まった回のあとに次の回が読み手を再起動すること、何も変わっていなければ何も再起動しないこと。前の関数では、同じ場面で何も再起動せずに 1 で終わることも確かめた。
- **Caddy の検査が、まれに「proxy_protocol の listener wrapper が無い」と止まる**: `caddy list-modules | grep -qx …` は、`grep -q` が一致で読むのをやめて caddy が SIGPIPE で終わり、`pipefail` の下で失敗に数えていた (出力の量とタイミングで変わる)。最後まで読む `grep -x … >/dev/null` にした。O6 で書いた `gpu_kind_present` も同じ形だったので直した。
- **チャットの画像の写し (JPEG) が、セットアップが当てる ImageMagick の方針に拒まれていた**: 方針は JPEG を読むだけで、書けるのは PNG と WebP だった。dev の方針が今のものになって初めて表に出た (チャットの画像の写しと run_code の図の写しの試験が落ちた)。JPEG の書き込みを許し、コードが ImageMagick に書かせる形式 (`Sink`) が全部、方針で書けることを試験にした。

## 確かめたこと

- 直したインストーラで `apply-config` を流した。
  - 何も変えなければ「何も変わっていない」。
  - `AI_WORKER_MODEL_IDLE_TIMEOUT` を変えると、`/etc/rag-system/ai-worker.env` だけが変わり、AI の 3 サービスだけが再起動した (バックエンドはそのまま)。「処理中」の印も消えた。
  - 一度 daemon-reload した後は、systemd の警告 (NeedDaemonReload) は出なかった。
- clippy (警告 0 件)・試験 (fs 1,318 件、rag-core 270 件)・shellcheck が通った。

## 残したもの

- dev は今、127.0.0.1 で待ち受けている (確認の写しで流したため)。Tailscale から使うには、rag-dev.toml で認証を有効にするか、`ALLOW_NO_AUTH_REMOTE = true` を書いてからセットアップか `apply-config` を流す (どちらにするかは運用者が決める)。
- インデックスワーカーが SIGTERM で 90 秒止まらないことは、調べていない。
- AI ノードのセットアップ (rag-core だけを組む) は流していない (AI ノードの環境が無い)。
