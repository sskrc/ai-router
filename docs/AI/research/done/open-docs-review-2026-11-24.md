# open に残っていた方針・調査の今の事実と、記録との食い違い (2026-11-24)

> **済み (2026-11-24)。** この調査から出た扱い (閉じる・行わない・小さな直し) は全部入った。記録: [open-docs-close-out-2026-11-24.md](../../prs/open-docs-close-out-2026-11-24.md)・[deps-audit-2026-11-24.md](../../prs/deps-audit-2026-11-24.md)。

利用者の頼み (2026-11-24): `plan/open/`・`research/open/` に残っているものを、今の状態を正として見直す。要らないもの・前の決めに反するものは閉じてよい。過去のコミットとの相違も調べる。

ここには事実だけを書く。どう扱ったかは記録の側。

## 1. 項目ごとの今の事実

| 文書・項目 | 2026-11-24 に見た事実 | 見方 |
| --- | --- | --- |
| admin-redesign の段 M | `sskrc/tts-wrapper`・`HyperFlow-H3-Flash-V100`・`QwenImage2.1-V100`・`YuE2-V100` の PR #1 は全部 `MERGED` (2026-11-16 03:35〜03:37Z) | `gh pr view` |
| admin-redesign の段 D | dev の journal に、ベンチマークの実行 `a row was measured … status=Ok` が 11-17 (`bench_32f34fabee96583e`・music-gen の行を含む) と 11-18 にある。管理画面は、その後 11-20 (admin-ui-usability)・11-22 (admin-tree・admin-tables) に作り直された | `journalctl -u ai-router` |
| 関門-1 (依存の監査) | `cargo audit`: 脆弱性 14 件 (libsqlite3-sys 0.28.0・quinn-proto 0.11.17 ×5・quinn-udp 0.5.14・rustls 0.23.45 ×4・rustls-webpki 0.103.15・url 2.5.8・webpki-roots 1.0.7)。どれも直った版がある。`pnpm audit --prod`: moderate 1 件 (i18next 25.10.10、直るのは 26.3.4 以上 = major)。`cargo-audit` は今はこのホストにある (`~/.cargo/bin`) | `scripts/audit-deps.sh` |
| libsqlite3-sys の取り込み | `rusqlite` を使うのは `ai-router` (router) だけで、router は RAG-System へ渡す crate の tarball に入らない (`pack-crates.sh` は contract・router/client・llm-wire) | `cargo tree -i libsqlite3-sys` |
| 関門-2 (Caddy の遮断) | dev の Caddy は 2.11.9。dev の Caddyfile は `AI_ROUTER_ADMIN_PUBLIC=true` の形で `@admin` の遮断が無い。`80-caddy.sh` と同じ照合を仮の口 (`:28999`) で立てると、`/admin/x`・`//admin/x`・`/x/../admin/x`・`/./admin/x`・`/%61dmin/x`・`/ADMIN/x`・`/Admin/x`・`/admin`・`/admin%2Fx`・`/ui/`・`//ui/`・`/%75i/`・`/UI/` が全部 404、`/v1/models` は 200。`request_body { max_size 2GB }` は描いた Caddyfile にある | `lxc exec ai-router-dev` |
| 絞り-1 (`read_header`) | dev の Caddy (28190) に、要求の頭を途中まで送って黙る接続を張ると、60.0 秒で切られた | Python の socket |
| 非特権の LXD か | 非特権。`lxc exec ai-router-dev -- cat /proc/self/uid_map` が `0 1000000 1000000000` (root がホストの uid 1000000 に写る)。`lxc config show --expanded` に `security.privileged` は無い | |
| V1 (iii) `GET /v1/jobs` の `has_more` | `GET /v1/jobs` はもう無い (F1 でジョブは 1 本の要求に。`job_api/tests.rs` が 404/405 を確かめる)。`has_more` を返すのは `/v1/models` (`completion.rs`) だけ | `rg has_more` |
| V1 (v) A3 の D-Bus の穴 | ルーターのユニットは `User=` 無し (root)・`CAP_SYS_ADMIN` を含む・`InaccessiblePaths=-/run/docker.sock -/run/containerd` だけ。dev の `/run` に `dbus/system_bus_socket` (0666)・`systemd/private` (0700)・`systemd/io.systemd.Manager` ほか varlink の socket がある。ルーターのコードに systemd・D-Bus を呼ぶ所は無い | `setup/container/92-ai-router.sh`・`systemctl show` |
| RN13 ⑧ | router の `CONVERT_FORMATS` は無い (2026-11-15 と同じ) | |
| RN14d | `apps/ai-types/src/aiSettings.generated.ts` は 11-16 (strata)・11-21 (dialogue) にも手で直された | 各記録 |
| music-gen-oom | 2 つの失敗のうち `duration_not_accepted` は v0.7.1 の `capped` (95c896d) で直った。11-22 より後の dev の journal に `out of memory` は 0 件だが、音楽のジョブそのものも無い | `journalctl` |
| yue2 B0 | dev の music-gen の行 (`100.119.12.1:18500`・V100) は YuE2-V100 で、`/api/ai/music` が取り決めの形で答え、ベンチマークが通った (music-gen-oom の調査の §3)。YuE2-Turbo の行は無い | |
| 環境: 管理トークン | dev の `token list` に `dev-admin-20261115` は無い (いちばん古い行が 2026-11-20 15:39Z。v0.6.0 での入れ替えで DB が作り直されたと見るが、確かめていない)。`dev-admin-20261121`・`check-20261122` は `revoked`。`admin-20261121` (2026-11-20 22:44Z) は `live` | `ai_router token list` |
| 環境: dev の Ollama | `qwen3:1.7b` だけ (2026-11-15 と同じ) | `ollama list` |

## 2. 記録と食い違っていたこと

1. **admin-redesign の段 M が「未着手」のまま**だった。4 本の PR は表を書いた日 (2026-11-16) にマージされていた。
2. **yue2-music-backends-remaining の本文と README** は「調査 `yue2-capabilities-2026-10-29.md` はこの残りが済むまで open」と書くが、その調査は前から `research/done/` にあった。
3. **`docs/AI/imported-from-origin.txt`** は、`yue2-capabilities-2026-10-29.md` を `research/open/` のパスで載せていた (実物は `done/`)。
4. **`docs/api/admin-api.md`** (管理画面の文書にも出る) は、R1 (`/admin/models/discover`・`/admin/endpoints/unload`) を「計画・作業中」と書いていた。R1 は 2026-11-16 に実装済み (`admin.rs` が答え、文書の誤りの code 6 つは全部 `admin.rs` にある)。
5. **`docs/AI/README.md` の「いま open/ にあるもの (2026-11-15)」** は、11-16 の admin-redesign の方針と 11-19 の music-gen-oom の調査を載せておらず、11-20 に done へ移った v0.6.0 の方針を載せていた。
6. **music-gen-oom の調査はコミットされていなかった** (作業木に置かれたまま)。
7. **コードの注が無い文書を指していた**:
   - `router/src/dialogue.rs`・`router/client/src/dialogue.rs` が `docs/backends/dialogue.md` を指していた。実際の名前は `docs/backends/haru-server.md` (dialogue-haru-2026-11-21.md の「文書の名前は `backends/haru-server.md`」)。
   - `llm-wire/src/anthropic_compat.rs` の `docs/DETAILS.md` は Strata のリポジトリの文書で、このリポジトリには無い。`scripts/check-code-doc-refs.py` は、これら 3 か所で失敗していた。
8. **V1 (iii) の前提が消えていた** (上の表)。
9. **`apps/ai-router-admin-beta/`** が作業木に残っている。中身は `dist/` と `node_modules/` だけで、追跡されていない。ベータの画面は 09879a1 (U1) で消えている。
10. 過去の決めと**ぶつかる**変更は見つからなかった。2026-11-22 に覆った用語の判断 (admin-redesign の J7) は、その方針の中にすでに取り消し線と注がある。
