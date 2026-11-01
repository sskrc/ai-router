# ai-worker の VRAM の自己申告と、管理画面の公開の既定 (段 R7b、2026-11-01)

方針は [ai-router-2026-11-01.md](../plan/done/ai-router-2026-11-01.md) の R7 の続き。前の段は [ai-router-setup-2026-11-01.md](ai-router-setup-2026-11-01.md) (R7)・[ai-router-arbiter-windows-2026-11-01.md](ai-router-arbiter-windows-2026-11-01.md) (R3)。利用者向けの文書は [docs/ai-router.md](../../ai-router.md)・[docs/setup.md](../../setup.md)。

## 何が起きていたか

R7 は、ai-worker のモデルの VRAM を、AI-Router が「ユニットの cgroup のプロセスの番号」と「`nvidia-smi` が挙げる番号」を突き合わせて測る道 (`vram.rs` の `Outside`) を入れた。セットアップの形 (dev も本番も LXD のコンテナ) では、コンテナの中の `nvidia-smi` がホストの番号で答えるので、番号が合わず、何も言わなかった。ai-worker 自身の `vram_bytes` (R3) も、自分の番号 (`getpid`・`NSpid`) がドライバの番号と違うので `null` だった。結果、ai-worker のモデルは大きさ不明 = 順番待ちが同じグループに 1 つずつしか載せなかった。

## 何を変えたか

### ai-worker (`apps/ai-worker`)

- **自分の番号を、載せる前後のドライバの一覧の変わり方で知る** (`ai_worker_common.VramMeter`・`main.py` の要求の前後の処理)。whisper が子を起こす前後の差で番号を知るのと同じ考え方。`/api/ai/load`・モデルを載せる推論・`ensure_loaded` の要求の前後 (モデルが出ているとき) に `nvidia-smi --query-compute-apps` の一覧 (番号 → 使用量) を取り、載せたあとに**一覧に加わった・16 MiB 以上増えたプロセス**を候補にする。1 つなら、それが自分 (モデルを動かすプロセス)。`status` は、その番号の今の量を `vram_bytes` に出す
  - 載せたときの量ではなく今の量を答える。モデルのほか、CUDA のコンテキストと実行中に持つ分も含む。順番待ちが予算の中で場所を探すときの大きさとして、これが正しい
  - **モデルを動かすのが子のとき (separator)** も、一覧に加わったのは子なので、そのまま子の量が出る。子が作り直されて番号が消えたら、次の読みで番号を捨て、次に載せるときに見つけ直す
  - **同じ瞬間に別のサービスも載せたとき**は候補が複数になる。番号は決めず (`null`)、候補を覚える。次に自分の持ち物を変える要求 (下ろす・次に載せる) で、増減したプロセスと候補の共通部分に絞る。1 つになったら決める。dev で 3 つのサービスを同時に載せて (2 つが `null`)、1 つずつ下ろしたあとに 3 つとも量が出ることを確かめた
  - 番号が分からないあいだは、これまでどおり自分の番号 (`getpid`・`NSpid`) を一覧と突き合わせる (サービスがドライバと同じ名前空間にいるとき)
  - `process_vram_bytes` は消し、`compute_app_memory` (番号 → 量の 1 つの読み) と `VramMeter` に置き換えた。ai-worker の依存は足していない (`pynvml` があればそれを、なければ `nvidia-smi`)
- モデルごとの大きさ: 1 つの ai-worker のプロセスは 1 つの系統 (yomitoku・face・clip・kokoro・separator) を動かし、AI-Router の行は 1 系統 1 行なので、プロセスの量がそのままモデルの大きさ。系統の中で複数のモデルを分けて申告することはしない
- 試験: 新規 6 件 (番号を前後の差で見つける・すでに一覧にあるプロセスが増えたとき・2 つが同時のとき絞る・何も変わらないとき・要求が載せると覚える・下ろしは番号が分からないときだけ)。ai-worker の試験は dev の venv で 142 件

### AI-Router (`router/src/vram.rs`)

- `Outside` (cgroup の突き合わせ)・`local_unit`・その試験 2 件・それだけのための import を消した。巡回 (`measure`) は、AI サービスの `/api/ai/status` の `vram_bytes` を読んで大きさを渡すだけ (R3 の道。whisper も同じ)。言えないサービスは、大きさ不明のまま 1 つずつ。設定・番人・設定の登録はもともと無かった (`deploy/ai-services.json` の `unit` は他の用途で残る)
- `docs/ai-router.md` と `docs/ai-service-protocols.md` の VRAM の節を、自己申告の説明に直した

### 管理画面の公開の既定

- `AI_ROUTER_ADMIN_PUBLIC` の既定を `true` から **`false`** にした (閉じた既定。外に出すのは明示)。`setup/host/10-settings.sh` の表・`setup/container/80-caddy.sh` と `setup/host/70-summary.sh` の読み側の既定・`docs/settings-reference.toml`・`rag-deploy.toml.example`・`docs/setup.md`・`docs/ai-router.md` を揃えた。`rag-core` の `setup_script.rs` の試験は、既定で `@admin` の 404 の規則が付き、`true` で付かないことを見るように直した (試験だけ。本体は変えていない)。dev の `rag-dev.toml` は `AI_ROUTER_ADMIN_PUBLIC` を書いておらず、dev は外に開かない形 (`AI_ROUTER_PUBLIC=false`) なので影響しない
- 専用の AI ノード (`RAG_NODE_ROLE = "ai"`) も既定は false。別の機械から管理画面を使うなら、設定に `AI_ROUTER_ADMIN_PUBLIC = true` を書く

## 確かめたこと

- ai-worker の試験 142 件 (dev の venv、`python -P -m unittest discover -s tests`)。`cargo test -p ai-router` 277 件 (cgroup の 2 件を消した分)・`cargo clippy -p ai-router --all-targets -- -D warnings` 0 件・`cargo test -p rag-core --lib setup_script` 32 件・`bash -n` (変えた 3 つ)・`scripts/check-settings-registry.sh` (a・b・b2・e・f が OK、c は前からの 14 件)
- **dev の実機** (LXD、RTX 2060、`PrivatePIDs` の ai-worker):
  - clip・face・yomitoku を `/api/ai/load` で載せると、`vram_bytes` が、`nvidia-smi` のそれぞれの行と合う量 (clip 868 MB・face 734 MB・yomitoku 774 MB) で出る。前は `null`
  - 作り直した `ai_router` (`vram.rs` の変更を入れたもの) で、AI-Router の `/admin/arbiter` のグループ (`gpu1`、予算 12,348,030,976) に、`clip` 926,941,184・`face` 884,998,144・`yomitoku` 1,799,356,416 の大きさが出る
  - **同居**: ルーターを入れ直した直後は、`/v1/clip/text` のあとに `/v1/faces` を頼むと clip が下ろされる (大きさ不明 = 1 つずつ。対照)。ルーターが 1 回ずつ見たあと (大きさは載せる前に分かっている必要がある: R3 の `room_by_size` は、次に載せるモデル自身の大きさを、前に見た値から取る) は、clip → face → OCR の 3 つが予算の中で同時に載り、どれも下ろされない (`nvidia-smi` の使用量 7.3 GB / 12 GB)
- トークン (管理・呼び手) は試験用に作り、使い終わって取り消した

## 残したこと・範囲外

- **初めて載せるモデルは、一度見るまで大きさが分からない**: これは R3 の規則で (次に載せるモデルの大きさを、前に見た値から取る)、この段では変えていない。ルーターの再起動で覚えた大きさは消える。載せたことのないモデルを、すでに載っているモデルのそばに初めて載せるときは、1 つずつの道になる
- **CPU で載せたモデルの取り違え**: CPU に載せたモデルは一覧に何も起こさないので自分の番号を持てない。同じ瞬間に別のサービスが GPU に載せると、その 1 つを自分と取り違えうる。AI-Router の表では、ai-worker の系統は GPU のグループに置く (CPU のモデルは `null` のまま)
- 番号を決められなかったままのプロセスは、次に載せる・下ろすまで `null` (1 つずつに戻る。止まりはしない)
- `RAG_NODE_ROLE=ai` の実インストール・LXD の proxy 経由の公開は、R7 の「未」のまま
- `env::nothing_outside_startup_calls_std_env_var` が `core/src/source_scan.rs` の `std::env::var_os` で落ちる件は、この段では触っていない (他の列の書きかけ)
