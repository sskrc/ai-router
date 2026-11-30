# Caddy をコンテナの 127.0.0.1 だけで待たせる (2026-11-30)

sskrc/ai-router#19。方針: [issue-audit-fixes-remaining-2026-11-24.md](../plan/done/issue-audit-fixes-remaining-2026-11-24.md) の R4。

## 何が起きていたか

コンテナの Caddy は、AI-Router のサイト (`AI_ROUTER_PORT`) と、LXD の proxy device が PROXY ヘッダを送る口 (`CADDY_PROXY_PORT_AI`) を、コンテナの全部の口で待っていた。外からの入口は proxy device (ホストの `PUBLIC_BIND_ADDRESS`) で、それは 127.0.0.1 へつなぐ。そのため、lxdbr0 の隣のコンテナからは、コンテナの IP で Caddy に直に届き、`PUBLIC_BIND_ADDRESS` の絞りを通らなかった。

dev で入れる前に確かめた (`rag-system-demo` から `ai-router-dev` へ):

| 宛先 | 前 | 後 |
| --- | --- | --- |
| `10.172.186.1:28190` (lxdbr0 のゲートウェイ = proxy device) | 200 | 200 |
| `10.172.186.98:28190` (コンテナの IP、公開の口) | 200 | つながらない |
| `10.172.186.98:18403` (コンテナの IP、PROXY ヘッダの口) | 200 | つながらない |
| ホストの `127.0.0.1:28190`・`10.172.186.1:28190` | 200 | 200 |

利用者の構成: `rag-system-demo` の `/etc/rag-system/backend.env` は AI-Router を `10.172.186.1:28190` (ゲートウェイ) で使っていて、コンテナの IP は使っていない。`docs/setup.md` も同じホストのアプリにはゲートウェイを使うよう書いている。

## 変えたこと

| 何 | どこ |
| --- | --- |
| サイトの区画に `bind 127.0.0.1` | `setup/container/80-caddy.sh` (`ai_router_caddy_block`) |
| 全体の設定の `servers :<port>` を `servers 127.0.0.1:<port>` にした。Caddy は `servers` のキーを listener の住所として字のとおりに合わせるので、`bind` を付けると `:18403` では合わなくなり、PROXY protocol の listener wrapper が黙って外れる (`caddy adapt` で確かめた) | `setup/container/80-caddy.sh` (`caddy_global_options`) |
| ホストの「Caddyfile が PROXY の口を持つか」の grep を新しい形に合わせた | `setup/host/40-lxd.sh` (`caddy_proxy_protocol_ready`) |
| 試験: サイトに `bind 127.0.0.1`、wrapper のキーが `127.0.0.1:<port>` | `apps/backend-rs/core/src/setup_script.rs` |

PROXY ヘッダが今も読まれていることは、ゲートウェイからの要求が 200 であることで見た (proxy device は `proxy_protocol=true` でヘッダを送るので、wrapper の無い口なら壊れた要求として断られる)。

## 確かめたこと

`cargo test --workspace`・`python3 -m unittest discover -s scripts/tests` が通った。`scripts/check-shell.sh` は、あとで PyPI の `shellcheck-py` (ShellCheck 0.11.0) で通した (この機械に `shellcheck` が無く、CI は課金の理由でジョブが始まらない)。dev の `rag-system-dev` も AI-Router をゲートウェイ (`10.172.186.1:28190`、`/etc/rag-system/*.env` の `AI_ROUTER_URL`) で使っていて、入れたあとも 200 だった。dev (`ai-router-dev`) の Caddyfile は、描画したものと同じ 2 行を手で入れて reload した。
