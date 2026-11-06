# git に載せない資産の配布を 1 本にし、ノードに要る束だけを送るようにした (段 O5、2026-10-18)

方針: [architecture-review-2026-10-16.md](../plan/done/architecture-review-2026-10-16.md) の段 O5 (AR-103・AR-97 の後半)。前の段: `architecture-review-setup-render-2026-10-18.md` (O4)。

- **配布の仕組みが 2 つあった** (AR-103)。`scripts/native-stack-dist.sh` と `scripts/web-assets-dist.sh` が、取得・検証・展開・アップロードの関数 (約 130 行) を写しで持ち、分割と完了の印は native の側だけにあった。モデルの URL はシェルの中の Python の dict にあった。
- **native-stack は機械を問わず全部入りの 1 束だった**。x86_64 で CPU だけの機械も、arm64・CUDA・ROCm・OpenVINO の版を含む 2 GB の束を取った。
- **毎回の送る段が 9 GB 級だった** (AR-97 の後半)。ペイロードは作業ツリー全体の tar.gz で、gitignore の native-stack を含み、設定を 1 つ変えても詰めて送っていた。コンテナでは native-stack を木の中に置き、木は毎回入れ替わるので、manifest が同じときだけ移し替えていた。

## 変えたこと

- **道具は `scripts/assets-dist.py` の 1 つ** (Python の標準ライブラリだけ)。`fetch` (キャッシュへ、sha256 の名前で)・`unpack` (束のディレクトリの印 `.bundle-sha256` が同じなら展開しない、モデルはキャッシュからのハードリンク)・`ensure` (手元の木に)・`verify`・`pack` (2 GiB を超える束は分ける)・`upload`。展開は `tarfile` の `data` の filter で、束のディレクトリの外・デバイス・set-uid を書かない。private のリポジトリは `gh` か、0600 の一時ファイルのヘッダに書いたトークンで取る (SR-81)。2 つのシェルのスクリプトは消した。
- **manifest は同じ形 (version 2)**: `bundles` (`name`・`dir`・印・`size`・`sha256`・`parts`) と `files` (URL のモデル)。native は 15 の束に分けた (部品 `llama`・`whisper`・`source`、機械 `x86_64`・`aarch64`、バックエンド `cpu`・`cuda`・`rocm`・`openvino`・`vulkan`)。新しいリリース `native-stack-20261018` と `web-assets-20261018` に上げた。

  | 機械 | 取る束 (モデル 2.2 GB を除く) |
  | --- | --- |
  | x86_64、GPU なし | ソース 45 MB・llama の CPU 16 MB・whisper の CPU 9 MB |
  | x86_64、NVIDIA | 上に加えて CUDA (715 MB・712 MB) と Vulkan (32 MB・17 MB) |
  | x86_64、AMD | 上に加えて ROCm (gfx の 4 つ) と Vulkan |

- **セットアップは要る束だけを送る**: ホストの `native_selection` が、機械 (`uname -m`)・渡す GPU (`gpu_attach_plan.py` の CDI の名前: NVIDIA は CUDA、AMD は ROCm、Intel は OpenVINO、GPU があれば Vulkan も)・部品 (メインのノードは埋め込みの llama、`INSTALL_AI_WHISPER` なら whisper) から選ぶ。ホストは `.assets-cache/` に取り、送る段の `assets` のジョブが、コンテナの `/var/lib/rag-system/assets-cache/` に無い束だけを送る。コンテナは workers の段の最初 (`unpack_assets`) に展開する。
- **native-stack はコンテナの木の外** (`RAG_NATIVE_STACK_ROOT` の既定を `/var/lib/rag-system/native-stack` に)。木の入れ替えで移し替える処理を消した。dev でも同じ場所 (ホストの木の native-stack は使わない)。web-assets は本番ではコンテナの木に、dev ではホストの木に展開する。
- **ペイロードは git が追跡するファイルだけ** (`git ls-files`、モバイルのアプリは除く)。作業ツリーに人や道具が置いたもの (SD-95)・設定と秘密 (SC-78)・native-stack・web-assets・node_modules は追跡されていないので入らない。git の外のコピーからは流せない (止まる)。それまでの除外の一覧と、追跡されていない隠しディレクトリを探す関数は消した。
- 埋め込みのモデルの既定 (`AI_EMBEDDING_NATIVE_MODEL`) は、ホストに無いコンテナのパスがあるかを見て決めていた (いつも HF の名前に倒れていた) ので、llama の束と一緒に置く bge-m3 のパスを表の既定にした。
- CI の registry のジョブで道具の試験 (`scripts/tests/test_assets_dist.py`) を流す。

## 確かめたこと

- `pack` で 15 の束 (2.5 GB) と web-assets の 3 つを作り、キャッシュに置いて `unpack` (x86_64・CPU と CUDA と Vulkan・全部品) したら、選んだ束だけが置かれ、中身は元のディレクトリと同じだった (ソースとモデルも)。
- 新しいリリースから `fetch` で束 (aarch64 の whisper の CPU) と Hugging Face のモデルを取り、sha256 が合った。
- 道具の試験 (7 件: CPU の機械・NVIDIA の機械・AI のノードの選び方、manifest の形、展開し直さない・入れ替える、束の外に書けない、モデルの置き方)・shellcheck・設定の表の検査・バックエンドの試験 (1,580 件) が通った。
- **入れる手順 (送る・展開する) は、コンテナでは流していない。** dev のコンテナに入れるときにまとめて確かめる。

## 残したもの

- `public/` の下で git が追跡しているランタイム (voice・netron・excalidraw、約 75 MB) は、木と一緒に送るまま。
- GPU の判定を 1 か所にするのは段 O6 (`gpu_probe`)。ここでは LXD に渡す GPU の種類から束を選ぶ。
