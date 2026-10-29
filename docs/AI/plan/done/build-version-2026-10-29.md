# 版をサーバーのビルドのコミットから出す (2026-10-29)

元: [build-version-2026-10-29.md](../../research/done/build-version-2026-10-29.md) (research)。

## 決めたこと (ユーザーの指示)

- 表示は `v0.1.0 · 8a4adb3 · 10/29 08:54`。番号は区切りで手で上げ、コミットと日時はビルドが自動で付ける。
- `-alpha` は付けない。

## 方針

1. **番号は 1 か所。** `[workspace.package] version` に置き、`fs` と `rag-core` は `version.workspace = true`。
2. **コミットを読むのは `scripts/build-info.sh` の 1 つ。** 出すのは `RAG_BUILD_COMMIT`・`RAG_BUILD_COMMITTED_AT` (コミットの日時、RFC 3339)・`RAG_BUILD_DIRTY` (サーバーの材料がコミットと違えば 1) の 3 行。`--watch` は、変わると 3 行が変わるファイル (git の HEAD と参照・材料) を出す。
   - 材料は 2 つのクレートと、本番のコードがクレートの外から含める 3 つのファイル。試験が `include_str!` を走査し、外のファイルが一覧に無ければ落ちる。
   - git は `-c safe.directory` と `--no-optional-locks` で呼ぶ (持ち主の違うツリー・共有のツリー)。
3. **build.rs は値を env で受けるか、git で読む。** `RAG_BUILD_COMMIT` が env にあればそれを使う (`rerun-if-env-changed` なので値で比べる)。無くてツリーに `.git` があればスクリプトを流し、`--watch` の分を `rerun-if-changed` にする。どちらも無ければ「分からない」にして cargo の warning を出す。
4. **本番は、ホストが tar に 3 行を入れる。** `50-payload.sh` がスクリプトの出力を `build-info.txt` として tar に足す。コンテナの `cargo_build` はそれを env にして cargo に渡す。ファイルの時刻で比べないので、同じコミットでセットアップを流し直してもサーバーはコンパイルし直さない。
5. **サーバーが版を返す。** `BuildVersion` (番号・コミット・日時・dirty) を `common::build_version` に置く。サインインした人なら誰でも読める `GET /api/fs/system/version` で返し、`/system/services` の `core` も同じ型にする (`CoreVersion` は消す)。
6. **画面はサーバーの値を出す。** 文字列は `lib/buildVersion.ts` の 1 か所で作る。サイドバーは読み込んだら出し、ダッシュボードのチップも同じ文字列にする。title にはコミットの全桁と日時を出す。画面の束には焼かない (研究の「ビルドの振る舞い」)。
7. **dev で確かめる。** dev の release を作り直し、サイドバーに今のコミットが出ることを見る。

## 判断

- **サーバーのビルドのコミットを出す。** 画面の束に焼くと、本番では束を作り直さなかったときに古いコミットが残り、dev では Vite の起動時のまま止まる。サーバーのバイナリは、作り直したときのコミットを正しく持つ。dev でサーバーだけ古いことも、この値で分かる。
- **dirty はサーバーの材料だけで見る。** 作業ツリーは共有で、他のセッションの文書の編集が常にある。木全体で見ると、ほぼいつも dirty になる。
- **番号を上げたら `Cargo.lock` も直す。** `cargo update -w` (ワークスペースのクレートだけ) を流して一緒にコミットする。`--locked` のビルドが止まるので、忘れても気付く。

## 進み具合

| 段 | 内容 | 状態 |
| --- | --- | --- |
| 1 | 番号を workspace に寄せ、`-alpha` を消す | ✅ 両クレートが `version.workspace` で 0.1.0 (Cargo.lock は変わらない) |
| 2 | `scripts/build-info.sh` (3 行・`--watch`・材料の一覧) | ✅ ホストと dev のコンテナ (root・`rag-dev-build`) で 3 行と見るファイルが出る |
| 3 | build.rs (env → git → 分からない) | ✅ 単体でコンパイルして 3 つの道の出力を確かめた |
| 4 | セットアップ: tar に `build-info.txt`・`cargo_build` が env で渡す | ✅ tar の足し方と env の組み立て (ファイルあり・なし) を別に試した。セットアップ全体は流していない |
| 5 | サーバー: `BuildVersion`・`/system/version`・`/system/services` の `core`・材料の一覧の試験 | ✅ 型の生成・権限・材料の一覧の 3 つの試験が通る |
| 6 | 画面: ルートの行・生成した型・`lib/buildVersion.ts`・サイドバー・ダッシュボード | ✅ vitest (新しい 4 件・経路の契約)・tsc・eslint |
| 7 | dev で release を作り直し、サイドバーに出ることを見る | ✅ `/system/version` が今のコミットを返し、サイドバーとダッシュボードのチップに `v0.1.0 · 3d1d775-dirty · 10/29 09:36` が出た (コミット前の作業ツリーで作ったので dirty) |
