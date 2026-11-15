# A3: ユニットの封じ込めを締め直す (チャットが外れて要らなくなった分を消し、残るものを締める)

方針は [chat-product-split-2026-11-07.md](../plan/done/chat-product-split-2026-11-07.md) の A3。A1 の記録 ([chat-product-split-a1-2026-11-14.md](chat-product-split-a1-2026-11-14.md)) の「A2・A3・V2 へ」と「A3 か V1 に必ず送る」が元。ai-chat 側の穴は ai-chat の `chat-product-split-rs5-2026-11-14.md`。**セキュリティの設定を含む段なので、コミットは読むだけのレビューのあと。**

## 消したもの

使い手は `rg` で確かめた (AI-Router の中・ai-chat・RAG-System)。ai-chat は `ai_router_core` のどの部分も名指さない (番人 `queue_findings` が「`ai-router-core` の部分は 1 つも読まない」と言う)。RAG-System は名指さない。`ai-router-core` は Release の crate ではない (`pack-crates.sh` は `ai-contract`・`ai-router-client`・`llm-wire` だけ)。

| 消したもの | 使い手の確認 |
| --- | --- |
| `RAG_MCP_USER`・`RAG_MCP_HOME` (`setup/constants.json`・`setup_constants.rs`・`setup_script.rs` の名前の一覧と `mcp_home` の検め) | `ensure_mcp_user` と `ReadWritePaths` だけ |
| `85-users-and-storage.sh` の `ensure_mcp_user`・`95-units.sh` の呼び出し | 上と同じ |
| 92 のユニットの `ReadWritePaths` の MCP の家と、MCP の `/dev` のための説明 (`@mount`・`CAP_SYS_ADMIN`・`@sandbox` は変換の子のためなので残した) | |
| core の `egress_proxy.rs` ごと (`EgressProxy`・`EgressPolicy`)、`http.rs` の `EgressClient`・`Clients::egress`・`egress_with` | 呼び手は yt-dlp の道だけで、A1 でその道ごと消えていた (`http.rs` の試験だけが呼んでいた)。**ただし `config.rs` の `row_reach` が `is_public_address` を使っていた**ので、これは `config.rs` に写して残した (下) |
| `Converter::with_network` と、`confined_command_in` の `network` の引数 | 呼び手は試験 2 つだけ |
| `converter.rs` の `rag-mcp` の表の行 (`every_program_the_crate_starts_is_accounted_for`)・番人 RN7 の `ALLOWED` の 10 行 (空になった) | |
| `90-loopback-guard.sh`・`95-units.sh`・`85-users-and-storage.sh`・`92-ai-router.sh`・`setup/lib/constants.sh`・`docs/setup.md` の yt-dlp・MCP の言葉と `ai-mcp` の行 | |
| `guards.rs` (core) の表の `egress_proxy.rs` の 5 行と `a_converter_has_no_network` の行 | ai-chat の表には残る (ai-chat の `egress_proxy` は yt-dlp と MCP の中継で生きている)。header に「もう共有でない」と書いた |

`90-loopback-guard.sh` の「変換用の uid はループバック以外へ送れない」の規則は**残した**: 変換の子の空のネットワークの名前空間が作れない機械では、子はホストのネットワークで動く (ログに残る) ので、その場合の最後の守りになる。説明を yt-dlp の中継の話から、そのことに書き直した。

### `::ffff:0:0/96` の穴

`row_reach` (行の URL が「この機械・別のノード・ホストされた API」のどれかの当て推量。ホストされた API が送る量を決める側) は、`egress_proxy` の `is_public_address` を使っていた。ai-chat の RS5 の記録の 12 番 (`[::ffff:0:7f00:1]` が公開のアドレスと見なされる) は、AI-Router では proxy でなくこの当て推量にだけ効く (安全な向き: ホストされた API として少なく送る側)。`egress_proxy` を消すので `config.rs` に私有の関数として写し、IPv4-translated (`::ffff:0:a.b.c.d`、RFC 2765) を、下 32 ビットの IPv4 として判定するようにした。試験 `only_public_addresses_are_public` (config.rs。元の試験の写しに `::ffff:0:7f00:1`・`::ffff:0:a00:1`・`::ffff:0:c0a8:101`・`::ffff:0:a9fe:a9fe`・`::ffff:0:0:0` を足し、公開側に `::ffff:0:5db8:d822` を足した。`row_reach` が翻訳された loopback を `OtherNode`、公開を `HostedApi` と言うことも見る)。

## 締めたもの

### 変換の子の `/run` の覆い (A1 から A3 へ送られた穴)

直す前を、使い捨てのコンテナ (`ai-router-a3-test`・Ubuntu 26.04・systemd 259) で確かめた: **仲介の `ai-convert@` の実行**では、ネットワークが `lo` だけでも、`/run/systemd/resolve/io.systemd.Resolve`・`/run/systemd/journal/stdout`・`/run/dbus/system_bus_socket` に `connect` できた (`/run` の一覧は 36 件)。ルーターが直に起こす子 (`MountPlan`) も `/run` を覆っていなかった。

| 道 | 直し方 |
| --- | --- |
| ルーターが root で起こす子 (ffmpeg・画像の子・高解像度化。`converter_sandbox::MountPlan`) | ai-chat の RS5 と同じ形: `enter` が、places を重ねる前に `/run` を空の tmpfs (`nosuid,nodev,noexec`・4k・16 inode) で覆い、`/run` の下の places (`/run/lock`・`/run/screen`) を作り直して作業場所を重ね、最後に `/run` を読み取り専用に付け直す。`run_dirs_for`・`MountPlan.run_dirs`・`RUN` は ai-chat の写し。`/run` が無い機械では覆わない (ENOENT は許す)。共有の試験 `what_a_converter_leaves_in_ipc_goes_with_it`・`a_world_writable_directory_is_found_…` は変えていない (指紋の表のまま通る) |
| 仲介の実行 (`ai-convert@.service`。Whisper の ffmpeg) | `TemporaryFileSystem=/run:ro` を足した。`ai_convert_run` は `/run` を開かない (接続は stdin で受け、`users::get_user_by_name("ai-service")` は `/etc/passwd` で引ける)。動的な利用者の名前は引けなくなる (`id` が `62497(62497)` と言う。害は無い) |

覆ったあとを同じコンテナで確かめた: 仲介の実行は `/run` が空で、`/run/x` は `Read-only file system`、3 つの socket は `FileNotFoundError`。

### ユニットの `/run`

A1 までの `ReadWritePaths=… /run` は、**何もしていなかった**: `ProtectSystem=strict` は `/run` を書けるまま残す (`/run` は独立のマウントで、systemd がそうする)。実機で、ルーターの名前空間の `/run` が `rw` で、`touch /run/x` が通った。そこで `ReadWritePaths` を `/run/ai-router` (uid の取り合いの印) だけにし、`ReadOnlyPaths=/run` を足した。同じコンテナで、実際のルーターを、ユニットの封じ込めの行そのままの一時ユニットで起こして確かめた: 起動する・`/run/x` は `Read-only file system`・`/run/ai-router/y` は書ける。変換の子の試験 34 件 (root) をその一時ユニットの中で流すと 32 件通り、2 件 (`a_converter_has_mounts_of_its_own`・`what_a_converter_leaves_in_ipc_goes_with_it`) が落ちた。どちらも**試験の道具が**ホスト側に家 (`/var/lib/…`) や `/run/lock/…` の印を作るところで `Read-only file system` になるもので (変える前の `ProtectSystem=strict` でも `/var/lib` は同じ)、子の振る舞いではない。

### 変換の子の cgroup

実機 (一時ユニット、`Delegate=yes`) で `prepare_cgroup` の結果を読んだ。

| | 直す前 | 今 |
| --- | --- | --- |
| `pids.max` (converters) | 2048 | 2048 |
| `memory.max` | 8 GiB | 8 GiB |
| `memory.swap.max` | 無し (上限を超えた分は swap へ。swap のある機械では、機械を遅くできる) | **0** (`converters/memory.swap.max`。swap を数えない kernel では書けず、黙って飛ばす) |
| `cpu` | `subtree_control` に無く、ルーターのスレッドと子のスレッドが全部同格 | `+cpu` を足した (最初の `+pids +memory` の失敗を変えないよう別の書き込みで、書けなければ飛ばす)。`main` と `converters` が順番に分け合う (`cpu.weight` 100 対 100)。**上限 (`cpu.max`) は付けない**: ffmpeg・高解像度化は CPU を使い切るのが普通で、ほかが要らなければ子が全部使える |
| `io` | `converters` には `io` の controller 自体が無い | 変えない。どの装置か決められない (`io.max` は装置の番号が要る) |
| ユニット | `TasksMax=16384` だけ。`MemoryMax`・`CPUQuota` は無い | 変えない。付けるなら、サービスの割り当てが見えてから |
| 仲介の 1 回の実行 | `TasksMax=2048`・`MemoryMax=8G` | `MemorySwapMax=0` を足した |

### `/tmp`・`/var/tmp`・家

ai-chat の MCP のサーバーが持つ「サーバーごとの 128 MiB の tmpfs」は、AI-Router には要らない (変換の子の `/tmp`・`/var/tmp`・`/dev/shm` は、もとから作業場所を重ねている。`what_a_converter_leaves_in_tmp_goes_with_its_workspace`)。足したのは、家 (作業場所の置き場 `AI_ROUTER_CONVERT_WORKSPACES`) が `/tmp`・`/var/tmp`・`/run`・`/dev` の下に置けない検め (`setup_constants::the_workspaces_are_not_under_a_place_a_converter_sees_replaced`)・その置き場が `converter_sandbox::NEEDED` (覆ってはならないもの) に入っていること (`the_workspaces_of_the_constants_are_never_covered`。`NEEDED` は定数で `constants.json` の値と別に書いてあったので、ずれを見る)。

## 試験の増減

**817 → 818** (A1 の記録の 817 件から。実測: 5 を消し、6 を足した)。

| 増減 | 試験 |
| --- | --- |
| 消した 5 | `egress_proxy` の試験 5 つ (うち `only_public_addresses_are_public` は `config.rs` に移して数え直した) |
| 書き換えた | `only_yt_dlp_keeps_the_network` → `no_converter_keeps_the_network` (`with_network` の語がコードに無いこと。core 全体を見る)・`a_converter_has_no_network` (yt-dlp の後半を外した)・`the_clients_read_no_proxy_from_the_environment` (egress の分の 1 を引いた: 8 → 7)・`the_router_unit_keeps_only_what_its_children_need` (`/run/ai-router`・`ReadOnlyPaths=/run`・MCP の語が無いこと)・`the_installer_carries_the_constants`・RN7 `ai_router_says_nothing_of_the_app_that_calls_it` (`ALLOWED` が空) |
| 足した 6 | `only_public_addresses_are_public` (config.rs。上)・`a_converter_does_not_see_run` (root。ai-chat の写し)・`the_places_under_run_are_made_again_in_the_covered_run`・`the_workspaces_of_the_constants_are_never_covered`・`the_workspaces_are_not_under_a_place_a_converter_sees_replaced`・`a_run_of_the_converter_broker_has_no_run_and_no_swap` |

root の試験 (コンテナ) は、変換の子の試験 34 件が全部通った (`a_converter_does_not_see_run` を含む)。

**変異 1 件** (覆いを外す): `converter_sandbox::RUN` を `/run-none` にして (`/run` が無いものと見て覆わない) 作り直した試験の実行ファイルをコンテナの root で流すと、`a_converter_does_not_see_run` が落ちた (子に `/run` の 36 件が見える)。IPC の試験は通る (それは `/run/lock` の作業場所の話)。戻して作り直し済み。

## そのほかの検査

`cargo test --workspace --locked --no-fail-fast`・clippy `-D warnings --all-features --all-targets`・`cargo check` (feature なし)・`scripts/check-shell.sh` (shellcheck 0.11.0.1、ホストに無いので pip で `~/` の下に一時に入れた)・`python3 -I -m unittest discover -s scripts/tests`・`check-doc-links.py`・`check-code-doc-refs.py` は、最後の版で通した (結果は返信に書いた)。`./ai-router-setup.sh render` の差 (HEAD と作業ツリー。A3 の分だけ): `ai-convert@.service` に `MemorySwapMax=0` と `TemporaryFileSystem=/run:ro`、`ai-router.service` の `ReadWritePaths` が `/srv/ai-data/router -/var/lib/ai-convert /run/ai-router` と `ReadOnlyPaths=/run`。nft の規則は同じ。

## 見られなかったこと

- **GPU の子** (高解像度化。`with_gpu` でホストの `/dev` を持つ) が `/run` を覆われて動くか。この機械のコンテナには GPU が無い。Vulkan のローダは `/run` を要しないはずだが、NVIDIA のドライバが `nvidia-persistenced` の socket (`/run/nvidia-persistenced/socket`) を探すことがある (無くても初期化は進むのが普通)。I2 の実機 (`ai-router-dev` の GPU) で、高解像度化のジョブを 1 つ流す。
- 実際の ffmpeg・画像の子の変換を、`/run` を覆った子で流してはいない (試験は `sh` と `python3` の子。ai-chat の RS5 も同じ)。
- 実機のインストーラ (LXD の全部) は流していない。`render` と一時ユニットの確かめだけ。**dev への入れ直しは親の指示**。ルーターのユニットが `/run/ai-router` を要する (ない場合は 226/NAMESPACE で起動しない。tmpfiles が起動のたびに作る) こと・前の版が作った `ai-mcp` の利用者と `/var/lib/ai-mcp` が dev に残ること (運用者が消す。`docs/setup.md`) は、I2 で見る。
- ルーターが `/run` の socket (名前解決・D-Bus・systemd の `private`) に、書き込みの要らない `connect` で届くこと。**ユニットの `RestrictAddressFamilies` が `AF_UNIX` を許し、`CAP_DAC_OVERRIDE` もあるので、乗っ取られたルーターは D-Bus 越しに systemd へ制限の無いユニットを頼める**。`InaccessiblePaths=-/run/dbus -/run/systemd/private` で塞げるかもしれないが、ルーターが systemd に話す道があるかを確かめていない (コードに見つからなかった)。範囲の外なので足さなかった。V1 へ。

## 親へ

- ai-chat の `egress_proxy`・`converter` の写しは、AI-Router の側からずれた (`with_network`・`egress_proxy` が無い)。ai-chat の指紋の表は ai-chat のファイルだけを見るので、落ちない。ai-chat の `a_converter_does_not_see_run` は指紋の表に載っていない。載せるなら両方の表の仕事。
- `ai-router-core` の設定の表に、RAG-System の名残の行が残る (RN13 の持ち越し。A1 の記録のとおり)。
