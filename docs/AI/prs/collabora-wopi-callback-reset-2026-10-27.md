# Collabora の WOPI の呼び戻しを、無認証を許す構成の守りの規則が落としていた (2026-10-27)

調査: [collabora-unauthorized-wopi-host-2026-10-27.md](../research/done/collabora-unauthorized-wopi-host-2026-10-27.md)

## 変えたこと

- `setup/container/90-loopback-guard.sh` の `guard_app_input_chain`: アプリのポートを受けるインターフェースに、Collabora のネットワークのブリッジ (`office_network_bridge`。セットアップが作ったものは `rag-office`) を加えた。`br-<id>` のとき (compose が作った古いネットワーク) は `br-*` に入るので足さない。ネットワークがまだ無い並列の段では、今までどおり `lo`・`docker0`・`br-*` だけ。後の `write_loopback_guard require` が書き直す。
- `apps/backend-rs/core/src/setup_script.rs` の SD-40 の試験を、文字列の照合から、関数を実際に流して出る規則を見る形にした。`rag-office` が入ること、`br-<id>` と空のときは入らないこと、無認証を許さない構成と AI ノードでは何も出ないことを確かめる。

Collabora のネットワークから届く先は、今までどおり `rag_office_guard` がアプリのポートだけに絞っている (SE-53)。LXD のブリッジ (eth0) からアプリのポートへの接続は、今までどおり拒む (SD-40)。

## 確かめたこと

- `cargo test -p rag-core --lib setup_script`: 27 件通った。

## 次のセットアップで確かめること

- dev に `./async-setup.sh apply-config` を当てると、`/etc/rag-system/loopback-guard/static.nft` の input の規則が `iifname != { "lo", "docker0", "br-*", "rag-office" }` になり、`rag-loopback-guard` が読み直される。
- その後、Office の文書を開くと「認証されていないWOPIホストです」が出ず、coolwsd のログに `CheckFileInfo returned 0` が出ないこと。
