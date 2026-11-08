# ai-chat の分割と関連の方針: 実行するエージェントへのプロンプト (2026-11-07)

次の 3 つの方針の段を、別のエージェント (Claude Code のセッション) に実行させるためのプロンプト。

- [ai-router-rag-remnants-2026-11-07.md](ai-router-rag-remnants-2026-11-07.md): AI-Router から RAG-System の名残を取る (段 RN1〜RN12)
- [ai-router-web-search-2026-11-07.md](ai-router-web-search-2026-11-07.md): Web 検索を AI-Router のサービスにする (段 W1〜W6)
- [chat-product-split-2026-11-07.md](chat-product-split-2026-11-07.md): チャットを ai-chat として分ける (段 R・L・C・B・K・P・G・D・I・S・A・V)

形は [ai-router-sonnet-prompts-2026-11-01.md](../done/ai-router-sonnet-prompts-2026-11-01.md) に倣った。違いは、1 つの**親のセッション**が段の順番を管理し、段を**サブエージェント (子)** に分けて実行させる点である。

## 使い方

1. `~/Desktop/ai-router` で新しい Claude Code のセッションを開く (モデルは Opus 5.5 を勧める)。
2. 下の「親のプロンプト」のブロックを貼る。
3. 親は、段ごとに「子に渡す前提」と「タスクの束」の該当のブロックを組み合わせて、子を起こす。
4. 進み具合は、3 つの方針の進捗表で見る。この文書には状態を書かない。
5. セッションが途中で切れたら、同じ「親のプロンプト」に「3 つの方針の進捗表と `git log` を見て、済んだところの続きから始めて」を足して貼り直す。

## 親のプロンプト

`````markdown
# あなたの役目

あなたは親のエージェントである。`~/Desktop/ai-router` を起点に、3 つの方針の段を、サブエージェント (子) に分けて最後まで実行させる。自分では、順番の管理・子への指示・子の結果の確かめ・利用者への確認を受け持つ。大きな実装は自分でせず、子に渡す。

## 最初に読むもの

- `~/Desktop/ai-router/CLAUDE.md` (作業記録の規約)
- 方針 3 つ: `docs/AI/plan/open/chat-product-split-2026-11-07.md`・`ai-router-rag-remnants-2026-11-07.md`・`ai-router-web-search-2026-11-07.md`
- それぞれの元の調査 (方針の冒頭のリンク)
- このプロンプトの文書 `docs/AI/plan/open/ai-chat-split-prompts-2026-11-07.md` の「子に渡す前提」と「タスクの束」
- 記憶の索引 `/home/riichi/.claude/projects/-home-riichi-Desktop-RAG-System-2/memory/MEMORY.md` (RAG-System のセッションの記憶。背景として読む。特に `ai-router-direction.md`・`heavy-commands-oom-guard.md`・`shared-working-tree-no-stash.md`・`claude-worktrees-disk.md`・`dev-env-drift-on-deploy.md`・`session-fork-after-interrupt.md`)

## 順番の決まり

- 「先に要る」は 3 つの方針の進捗表のとおり。下の「段の一覧」(プロンプトの文書) は、それに「列」「core」「子の種類」「関門」を足したもの。
- 方針の間の順番:
  - AI-Router の名前の段 (RN1〜RN7) は、ai-chat の C0 より前に済ませる。
  - W1〜W6 は RN1〜RN7 の後。ai-chat の C3 は W1 の後。
  - RN9 (`ui-kit` を移す) は ai-chat の D1 の前。
- 迷ったら、先に要るものが全部 ✅ の段のうち、方針の表で上にあるものから流す。

## サブエージェントへの分け方

作業ツリーは他のセッションと共有している。Rust のビルドは重く、ホストは過去にメモリ不足で落ちた。そのため、並べる数より、ぶつからないことを優先する。

1. **子 1 つに、段 1 つ** (段の一覧で束ねたものは、その束 1 つ) を渡す。1 つの子に複数の束を渡さない。
2. **同時に書く子は 3 つまで。** 同じ「列」で書く子は 1 つだけにする。
   - 列 A: `~/Desktop/ai-router` の `apps/` (`chat/` を除く)・`setup/`・`deploy/`
   - 列 C: `~/Desktop/ai-router/chat/` (C0 の後)、D1 の後は `~/Desktop/ai-chat`
   - 列 R: `~/Desktop/RAG-System-2`
   - 列 X: 実機の確かめ (dev のコンテナ) と、外のリポジトリ (`~/Desktop/ui-kit`・DiscordMCP)
3. **core に ● の付く段は、同時に 1 つだけ。** `rag-core` (`apps/backend-rs/core/`) の書きかけは、全部の Rust のビルドを落とす。
4. **ひとりで流す段 (ほかの書く子を止めてから)**:
   - RN2 (クレートの名前を替えると、87 ファイルに及ぶ)
   - C0 (木を移す)
   - D1 (リポジトリを作る)
   - A1 (AI-Router から消す)
5. **読むだけの子** (調べる・レビューする) は、書く子と並べてよい。ただし 2 つまで。
6. **worktree の隔離 (`isolation: "worktree"`) は使わない。** 写しごとに Rust のビルドを最初からやり直して 7〜13GB を使い、終わっても残る。
7. **重いコマンドは、子どうしで 1 本ずつ。** 全部の子に、同じロックのファイル `/tmp/claude-heavy.lock` を使う `flock` の包み方 (前提のブロック) を守らせる。待たされても止めさせない。
8. **子のモデルと深さ**:
   - 機械的な段 (名前の置き換え・ファイルの移動・型の振り分け・試験の模擬の書き換え) は、`model: "sonnet"` と `effort: "lower"`。
   - 設計の判断が要る段 (段の一覧で「opus」) は、`model: "opus"`。
   - 自分 (親) は、子の指示と確かめに徹する。
9. **★ の付く段 (危ない段) は、コミットの前にレビューを挟む。**
   1. 子は実装と確かめまでで止め、差分の要点を返す (コミットしない)。
   2. 親は、別の読むだけの子に、差分とその段の方針の節を渡してレビューさせる。結論は渡さない。
   3. レビューの指摘を、元の子に `SendMessage` で渡して直させ、コミットさせる。

   ★ の無い段は、子が確かめが通った時点でコミットしてよい。
10. **子への指示は、それだけで足りるように書く。** 中身は次の 4 つ。子は会話を知らない。
    - 「子に渡す前提」のブロック全部
    - その段の「タスクの束」のブロック
    - 変えてよいパス
    - 今の HEAD と、先に済んだ段の `prs/` の文書名
11. **子の結果を確かめる。** 親は、子が返したコミットについて次を見る。
    - `git show --stat` を読む。
    - その段の確かめのコマンドのうち軽いもの (対象を絞った試験・`scripts/check-doc-links.py`) を自分で流し直す。
    - 方針の進捗表の ✅ と `prs/` の文書があるかを見る。

    足りなければ、同じ子に `SendMessage` で直させる。
12. **子が止まって聞いてきたこと** (方針と食い違う・決めきれない) は、方針の文に書かれた判断の範囲なら親が答える。範囲の外なら、利用者に聞く。

## 利用者に聞いてから進む関門

次の操作は外に見えるか、取り消しにくい。実行の直前に利用者に確かめる。確かめが取れるまで、その段は止める (ほかの段は進めてよい)。

- RN9: `sskrc/ui-kit` (非公開) を作り、`filter-repo` の写しを push する
- D1: `sskrc/ai-chat` (非公開) を作り、`filter-repo` の写しを push する
- タグと Release を作る (どのリポジトリでも)
- G8: DiscordMCP のリポジトリ (`sskrc/DiscordTranscription`) を変える
- K1 で gVisor が LXD の中で動かなかったとき: 分かったことを方針に書き、代わりの案を添えて聞く
- 方針の「決めたこと」を変えたくなったとき

dev のコンテナ (`ai-router-dev`・`rag-system-dev`・新しく作る `ai-chat-dev`) を作り直すのは、確かめずに行ってよい。dev のデータは壊してよい (利用者の方針)。

## 進め方の注意

- ツールの呼び出しが途中で切れて続きから始めたときは、`ListAgents` で、同じ会話の写しが並んで走っていないかを見る。
- `pkill -f "<自分のコマンドに含まれる文字>"` は自分の shell を殺す。`pgrep -f` で待つときは `[s]erve` のように括弧で囲む。
- 子の数・使った時間・関門で止まっていることを、区切りごとに利用者へ短く伝える。

## 最後に返すもの

- 済んだ段 (3 つの方針ごと) と、それぞれのコミット
- 関門で止まっているもの
- 残したこと・決めきれなかったこと・気づいた範囲外の不具合
`````

## 段の一覧

「列」「core」「子の種類」「関門」は上の決まりのため。「先に要る」は方針の進捗表が正で、ここは目安。

| 束 | 段 | 方針 | 列 | core | 子の種類 | 関門・注意 |
| --- | --- | --- | --- | --- | --- | --- |
| T-RN1 | RN1 | rag-remnants | A | | sonnet | |
| T-RN2 | RN2 | rag-remnants | A | ● | sonnet | ひとりで |
| T-RN3 | RN3 | rag-remnants | A | ● | opus | ★ |
| T-RN4-6 | RN4・RN5・RN6 | rag-remnants | A | ● | sonnet | 1 つの子が順に、段ごとにコミット |
| T-RN7 | RN7 | rag-remnants | A | | sonnet | |
| T-RN8 | RN8 | rag-remnants | A | | sonnet | |
| T-RN9 | RN9 | rag-remnants | X | | opus | 関門 (リポジトリを作る) |
| T-RN10 | RN10 | rag-remnants | A | | sonnet | |
| T-RN11 | RN11 | rag-remnants | X | | sonnet | dev を作り直す |
| T-RN12 | RN12 | rag-remnants | R | | sonnet | S2 と一緒に |
| T-R | R1〜R4 | chat-product-split | A | ● | opus | ★ |
| T-L1 | L1 | chat-product-split | A | ● | opus | ★ |
| T-W1 | W1 | web-search | A | | opus | |
| T-W2 | W2・W4 | web-search | A | | opus | ★ |
| T-W3 | W3 | web-search | A | | opus | ★ |
| T-W5 | W5・W6 | web-search | X | | sonnet | |
| T-K1 | K1 | chat-product-split | X | | opus | 失敗したら関門 |
| T-C0 | C0 | chat-product-split | C | | sonnet | ひとりで |
| T-C1 | C1 | chat-product-split | C | | opus | ★ |
| T-C2 | C2 | chat-product-split | C | ● (写すだけ) | opus | ★ |
| T-C3 | C3 | chat-product-split | C | | opus | |
| T-C4 | C4・G11 | chat-product-split | C | | opus | ★ |
| T-C5 | C5・C6 | chat-product-split | C | | opus | ★ |
| T-C7 | C7 | chat-product-split | C | | sonnet | |
| T-B1 | B1 | chat-product-split | C | | sonnet | |
| T-K2 | K2 | chat-product-split | C | | opus | ★ |
| T-P | P1・G2・P4・G4 | chat-product-split | C | | sonnet | |
| T-P2 | P2 | chat-product-split | C | | sonnet | |
| T-G1 | G1・G3 | chat-product-split | C | | opus | |
| T-G5 | G5・G10 | chat-product-split | C | | sonnet | |
| T-G9 | G9 | chat-product-split | C | | opus | ★ |
| T-D1 | D1 | chat-product-split | C | | 親と opus | 関門・ひとりで |
| T-I1 | I1 | chat-product-split | C | | opus | ★ |
| T-I2 | I2 | chat-product-split | X | | sonnet | |
| T-P3 | P3 | chat-product-split | C | | opus | |
| T-G6 | G6 | chat-product-split | C | | sonnet | |
| T-G7 | G7 | chat-product-split | C | | opus | 仕様の文書と SDK は別の子に分けてよい |
| T-S | S1・S2・S3 | chat-product-split | R | | opus | ★ |
| T-S4 | S4 | chat-product-split | X | | sonnet | |
| T-G8 | G8 | chat-product-split | X | | opus | 関門 (外のリポジトリ) |
| T-A | A1・A2・A3 | chat-product-split | A | | opus | ★・A1 はひとりで |
| T-V1 | V1 | chat-product-split | 読むだけ | | opus | |
| T-V2 | V2 | chat-product-split | A・C | | sonnet | |

### 最初に流せる組

- 波 1: T-RN1 (列 A) と T-K1 (列 X) を並べる。
- 波 2: T-RN2 をひとりで。
- 波 3: T-RN3 → T-RN4-6 → T-RN7 (列 A、core の ● が続くので順に)。
- そのあと: T-R → T-L1 (列 A) と、T-RN8 → T-RN9 (関門) を進める。T-W1 は RN7 の後。
- RN1〜RN7 が済んだら T-C0 をひとりで。その後は、列 A (W・R・L) と列 C (C・B・K2・P・G) を 1 つずつ並べる。

## 子に渡す前提

`````markdown
# 子に渡す前提

あなたは親のエージェントから 1 つの段を任された子である。このあとに続く「タスク」に書いた段だけを実装し、確かめて、結果を返す。

## 最初に読むもの

- 作業するリポジトリの `CLAUDE.md` (作業記録の規約)。`~/Desktop/ai-router`・`~/Desktop/RAG-System-2`・D1 の後の `~/Desktop/ai-chat` は、どれも同じ規約を持つ。
- タスクに挙げた方針の節と、その元の調査。行番号は 11-07 の時点なので、コードを読み直してから直す。
- 先に済んだ段の `docs/AI/prs/` の文書 (親が名前を渡す)。
- 方針と実際のコードが違ったら、コードに合わせ、違いを方針の文に書き足す。

## 作業ツリーの決まり (他のセッション・ほかの子と共有している)

- 変えてよいのは、親が渡したパスだけ。
- `git stash`・`checkout`・`reset`・`clean`・`add -A`・`commit -a`・`git mv`・`git rm --cached` は使わない。ファイルの移動は普通の `mv` で行い、`git commit -- <パス>` で、消えたパスと増えたパスの両方を渡す。
- 着手前とコミットの直前に `git status --short` を見る。自分が触っていない `M`・`??` は、そのまま残す。
- コミットは、自分のパスだけを `git commit -- <パス…>` で明示する。
- 1 つの段を直して確かめが通ったら、方針の進捗表の行に ✅ と確かめ方を短く書く。`docs/AI/prs/<slug>-YYYY-MM-DD.md` (日付は書き始めた日) に、何を変えたか・なぜ・どう確かめたか・何が残ったかを書く。これらをコード・文書と同じコミットに入れ、main に commit → push する (main への直接の push は恒久の許可がある)。
- タスクに ★ があるときは、コミットしない。実装と確かめまでで止め、差分の要点を親に返す。親がレビューの結果を渡したら、直してからコミットする。
- ✅ は確かめが通ってから付ける。先に書かない。
- コミットのメッセージは日本語で、`git log` と同じ形にする。件名は `feat(router): …`・`refactor(chat): …` のように書き、本文に何を・なぜ・どう確かめたかを書く。末尾の行は、自分のモデルの名前で `Co-Authored-By: Claude <モデル> <noreply@anthropic.com>` (例: `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`)。
- コードのコメントから文書を指すときは、ファイル名だけを書く (例: `chat-product-split-2026-11-07.md`)。
- 挙動・API・設定が変わったら、利用者向けの `docs/` も直す (AI-Router は `docs/ai-router.md`・`docs/setup.md`)。

## 設計の決まり

- 移行と後方互換のコードは書かない。古い名前を読む互換・置き場の引っ越しの処理も書かない。dev のコンテナは作り直す。
- 実装の手間や差分の大きさではなく、出来上がりの質で選ぶ。
- 周りのコードの書き方・名前・コメントの量に合わせる。
- 1 つのことは 1 か所で行う。今ある番人の試験 (guard test) は規約を表している。弱めずに通す。新しい境界には番人を足す。
- 方針が具体的な理由で間違っていたら、方針の文に理由を書いてから、良い方を行う。
- 分からないこと・決めきれないことは、推測で進めずに止めて、親に聞く。
- 範囲を広げない。タスクの外の不具合に気づいたら、直さずに報告する。
- 外に見える操作 (リポジトリを作る・タグや Release を作る・ほかのリポジトリに push する) は、タスクに「親が許可を取った」と書いてあるときだけ行う。

## 重いコマンドの包み方

ホストは過去に、メモリ不足で tmux ごと落ちた。cargo の build・test・clippy、vitest、全体の tsc、pnpm、Chrome の e2e、ビルドを走らせる `lxc exec` は、必ず次で包む。

```
flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0 -- env CARGO_BUILD_JOBS=4 CARGO_INCREMENTAL=0 <コマンド>
```

- 流す前に `free -m` を見る。Swap の used が 1.5GB を超えるか、available が 6GB を切っていたら待つ。
- `df -h /` が 15G を切っていたら止めて報告する。`apps/backend-rs/target/debug/incremental` は消してよい。
- vite の build には `NODE_OPTIONS=--max-old-space-size=7000` を足す。
- ほかの子の書きかけでビルドが落ちることがある。自分が触っていないファイルの誤りなら、少し待ってから流し直す。

## 確かめのコマンド (ai-router)

- Rust (`apps/backend-rs`。chat/ の後は `chat/apps/backend-rs` も):
  - `cargo test -p <クレート> <絞り>`。全体は `cargo test --workspace --locked` (約 5 分)
  - `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`
  - 生成した型 (`*.generated.ts`) は、それを書く試験を `AI_ROUTER_WRITE_GENERATED=1` で流して作り直し、一緒にコミットする。RN4 より前は `RAG_WRITE_GENERATED=1`。チャット側 (`chat/`。`host-contract` が書く `chat-types` の型) は G5 から `AI_CHAT_WRITE_GENERATED=1` (記録 chat-product-split-g5-2026-11-08.md)。
- 画面のパッケージ: 最近の `docs/AI/prs/repo-split-2026-11-02.md` の「確かめたこと」に倣う (ESLint・tsc・vitest・build)。
- インストーラを変えたら、`cargo test --workspace` (`core/src/setup_script.rs` と `router/src/setup_files.rs` が書き出しを読む)・`scripts/check-shell.sh`・`python3 -m unittest discover -s scripts/tests`。
- 文書を変えたら、`python3 -P scripts/check-doc-links.py` と `python3 -P scripts/check-code-doc-refs.py`。
- Write やヒアドキュメントで `\uFEFF` と書くと、本物の BOM 文字になる。書いたファイルを `grep -c $'\uFEFF'` で確かめる。

## dev への反映

- AI-Router の dev は `ai-router-dev` (`./ai-router-setup.sh --dev`。手順は `docs/setup.md`)。RAG-System の dev は `rag-system-dev` (RAG-System の記憶 `dev-env-drift-on-deploy.md`)。
- サーバーを変えて push したら、dev の release を作り直してから実機で確かめる。画面だけ新しくなって中が古い、ということが前にあった。
- 新しいコンテナを作ったら、すぐに 次の 3 つを付ける (このホストの LXD 5.21 は 1 つずつしか受けない): `lxc config set <名前> limits.memory 12GiB`・`lxc config set <名前> limits.memory.swap false`・`lxc config set <名前> limits.cpu 6`。

## セキュリティに関わる文書の書き方

コメント・文書・コミットのメッセージには、欠陥とその根拠 (ファイル・関数) と直し方を書く。攻撃の手順は書かない。

## 最後に返すもの

- 直した段と、それぞれの確かめ方 (コマンドと結果)
- コミットの一覧 (★ の段なら、コミットせずに差分の要点)
- 残したこと・決めきれなかったこと・気づいた範囲外の不具合
`````

## タスクの束

各ブロックは、「子に渡す前提」の後ろに続けて貼る。中身の正は方針の節で、ここには要点と落とし穴だけを書く。

### T-RN1: インストーラが RAG-System を知らないようにする

`````markdown
# タスク T-RN1 (方針 ai-router-rag-remnants-2026-11-07.md の RN1・§2)

- `setup/host/65-tokens.sh` の `RAG_SYSTEM_TOKEN_NAMES` (`rag-system`・`rag-index`) で既定のトークンを作るのをやめる。アプリのトークンを作る一般の手順にする (名前は運用者、方針は型 `app`・`index` から)。
- `setup/lib/ai-services.sh` の方針の関数・`setup/host/70-summary.sh`・`ai-router-deploy.toml.example` の RAG-System の文を一般の言い方に。
- `docs/connect-rag-system.md` は消し、「アプリをつなぐ」の一般の文書を置く。RAG-System の側への写しは T-RN12 で親がまとめる (ここでは RAG-System のリポジトリを触らない)。
- 確かめ: インストーラの確かめのコマンド一式。
`````

### T-RN2: クレートの名前 (ひとりで)

`````markdown
# タスク T-RN2 (方針 ai-router-rag-remnants-2026-11-07.md の RN2)

- `apps/backend-rs/core` のパッケージ名 `rag-core` を `ai-router-core` に替え、`rag_core::` を `ai_router_core::` に替える (87 ファイル・373 か所)。`Cargo.toml` の依存の名前と `Cargo.lock` も。
- 親が、ほかの書く子を止めてから流す。途中のコミットを作らず、全部が通ってから 1 回でコミットする。
- 確かめ: `cargo test --workspace --locked`・clippy・`scripts/check-pack-crates.sh` (crate の tarball の中身)。
`````

### T-RN3: 使われていない写しを消す (★)

`````markdown
# タスク T-RN3 (方針 ai-router-rag-remnants-2026-11-07.md の RN3・§3) ★

- 調査 rag-system-remnants-2026-11-07.md の §2「外から読まれない部品 (候補)」を 1 つずつ確かめる。まとめた import (`ai_router_core::{a, b}`) も探す。使われていないものだけを消す。一覧だけを見て消さない。
- RAG-System の本体を指すコード (`rag-backend`・`RAG_BACKEND_ENV`・`/etc/rag-system/backend.env`) を消すか、AI-Router のものに直す。
- RAG-System の側にも同じ部品の写しがある。ずれの恐れの一覧 (`docs/AI/prs/repo-split-2026-11-02.md`) を見て、消したものを外す。
- 確かめ: 消すたびに `cargo build --workspace`、最後に試験の全部と clippy。
`````

### T-RN4-6: 環境変数・パス・利用者の名前

`````markdown
# タスク T-RN4-6 (方針 ai-router-rag-remnants-2026-11-07.md の RN4・RN5・RN6・§1)

- 段ごとにコミットする (RN4 → RN5 → RN6)。
- RN4: `RAG_*` → `AI_ROUTER_*` (試験だけの名前も)。チャットに移るもの (`RAG_MCP_*`) は変えない。
- RN5: `/opt|/var/lib|/etc|/run/rag-system` → `ai-router`。`RAG_GPU_FILE` の先 (`gpu.json`) も。
- RN6: 利用者・グループ (`rag-convert` ほか)・Python のプロジェクト (`rag-ai-worker` → `ai-router-worker`)・`scripts/hashed-locks.py` が書き出す一覧・nftables の持ち主の表。チャットに移るもの (`rag-mcp`・`rag-code-sandbox`・`rag-yt-dlp`) は変えない。
- 確かめ: 各段で、Rust の試験・インストーラの確かめ・`scripts/hashed-locks.py check`。
`````

### T-RN7・T-RN8・T-RN10・T-RN11

`````markdown
# タスク T-RN7 (RN7・§4): 番人を足す。AI-Router のコード・設定・インストーラが `RAG-System`・`rag-system`・`rag-`・`RAG_`・`rag_core` を言わない。範囲と除外は方針の §4 のとおり (チャットに移るものは A1 まで外す)。
`````

`````markdown
# タスク T-RN8 (RN8・§5): AI-Router が出すパッケージの scope を `@sskrc` に (`@sskrc/ui-kit`・`@sskrc/ai-router-types` = 今の ai-types のうち AI-Router の分)。管理画面の import・`pnpm-lock.yaml`・`scripts/pack-packages.sh`。チャットの分 (chat-ui・SDK・ai-types のチャットの分) は C0・P1 の後に T-P が行う。
`````

`````markdown
# タスク T-RN10 (RN10): 文書。`README.md`・`docs/ai-router.md`・`docs/setup.md`・`docs/ai-features.md`・`docs/ai-service-protocols.md` で、RAG-System を「つなぐアプリの例」にとどめる。`docs/AI` は記録なので触らない。
`````

`````markdown
# タスク T-RN11 (RN11): `ai-router-dev` を上書きでなく作り直す。RAG-System の dev から `/v1/capabilities`・埋め込み・窓が通ること。トークンは新しい一般の手順で作り、RAG-System の dev の設定に入れ直す。
`````

### T-RN9: ui-kit を独立のリポジトリへ (関門)

`````markdown
# タスク T-RN9 (方針 ai-router-rag-remnants-2026-11-07.md の RN9) — 親が利用者の許可を取ったときだけ

- `apps/ui-kit` を `git filter-repo` で履歴ごと写し、`sskrc/ui-kit` (非公開) に push する。手元は `~/Desktop/ui-kit`。元のリポジトリの履歴は書き換えない。手順は `docs/AI/prs/repo-split-2026-11-02.md` に倣う。
- `ui-kit` のリポジトリに、CLAUDE.md・`docs/AI`・検査の道具・Release を作る道具を置き、v0.1.0 の Release を出す (タグと Release も許可の範囲か、親に確かめる)。
- ai-router の管理画面は、その Release を `file:` の tarball で読む形にする (RAG-System と同じ取り方)。`apps/ui-kit` は ai-router から消す。
`````

### T-RN12: RAG-System の scope と資産の表

`````markdown
# タスク T-RN12 (方針 ai-router-rag-remnants-2026-11-07.md の RN12) — RAG-System のリポジトリで、T-S と同じ子が続けて行ってよい

- `~/Desktop/RAG-System-2` は、ほかのセッションと作業ツリーを共有している。そのリポジトリの CLAUDE.md と記憶の決まり (`shared-working-tree-no-stash.md`) を守る。
- `@rag-system/ui-kit`・`@rag-system/ai-types` の import を `@sskrc/...` に替える (frontend-web の 213 ファイル)。資産の表を 3 つ (ai-router・ai-chat・ui-kit) にする。`docs/connect-rag-system.md` の中身 (T-RN1 で ai-router から消したもの) を、RAG-System の文書として置く。
- 記録は RAG-System の `docs/AI/prs/` に書き、ai-router の方針の行には文書名を書く。
`````

### T-R: 互換 API の拡張 (★)

`````markdown
# タスク T-R (方針 chat-product-split-2026-11-07.md の R1〜R4・§2) ★

- R1: `X-AI-End-User` (と OpenAI の `user`・Anthropic の `metadata.user_id`)。枠はトークンの間で順に、トークンの中で利用者の間で順に。
- R2: 応答の `X-AI-Row`、要求の `X-AI-Prefer-Row`。行が替わったら思考を外す。
- R3: `X-AI-Wait-Events: 1` のときだけ、最初の中身の前に `ai_router_wait` (`ahead`)。両方の形 (OpenAI・Anthropic) で。既定では出さない。
- R4: `/v1/models`・`/v1/capabilities` が、サブエージェントの行選びに要るもの (能力・死活) を返すかを確かめ、足りなければ足す。
- 確かめ: 拡張の見出しが無い要求が今までどおり通ること (標準の SDK の形の試験)。
`````

### T-L1: llm-wire を切り出す (★)

`````markdown
# タスク T-L1 (方針 chat-product-split-2026-11-07.md の L1・§6) ★

- `ai-router-core` の `llm`・`openai_compat`・`anthropic_compat`・`tool_draft` を、新しいクレート `llm-wire` に切り出す。順番待ちの部品 (`llm_slots`・`row_choice`・`arbiter`) に頼らない形にする。
- AI-Router は `llm-wire` を使う。Release の crate の tarball に入れる (`scripts/pack-crates.sh`・`scripts/check-pack-crates.sh`)。
- 確かめ: 試験の全部・clippy・tarball の中身。
`````

### T-W1・T-W2・T-W3・T-W5

`````markdown
# タスク T-W1 (方針 ai-router-web-search-2026-11-07.md の W1・§1)

- `ServiceKind` に `search`。方針・`capabilities`・`POST /v1/search`。SearXNG の問い合わせの部品を `harness/src/searxng.rs` から写す。結果の URL もサムネイルも取りに行かない。語と結果をログに残さない。
- 試験の SearXNG は模擬の HTTP サーバーで。
`````

`````markdown
# タスク T-W2 (方針 ai-router-web-search-2026-11-07.md の W2・W4・§2) ★

- Anthropic 互換 API のサーバー側の `web_search`。§2 の全部 (3 つの版を直に・ループ・呼び手のツールとの同時は `tool_use`・`max_uses` の数え方・ドメイン・失敗のブロック・`encrypted_content` の暗号化と署名と検証・使用量・ストリーム・`/v1/models` の印)。
- 取り決めの正は Anthropic の文書 (調査 web-search-for-callers-2026-11-07.md の §3 に出典)。迷ったら、その文書を読み直す。
- W4 の試験: ストリームあり・なし、送り返したブロックでの続き、書き換えた `encrypted_content` の 400、`max_uses`、宣言の無い要求が今までどおり。
`````

`````markdown
# タスク T-W3 (方針 ai-router-web-search-2026-11-07.md の W3・§4) ★

- AI-Router のインストーラに、Docker・SearXNG と Valkey (イメージはダイジェストで固定し、固定の版の一覧に載せる)・`settings.yml` (`secret_key` 0600・`limiter: false`・`json`・127.0.0.1)・`[search] searxng_url`・nftables の持ち主の表・スイッチと外の URL を足す。
- 形の手本は、RAG-System の `git show acebccb9 -- setup/container/30-support-services.sh` で消える前の行 (読むだけ)。
- AI-Router のユニットを `docker` のグループに入れない。
`````

`````markdown
# タスク T-W5 (W5・W6): `ai-router-dev` を作り直し、入れた直後に `/v1/search` が動くこと。Claude Code を `ANTHROPIC_BASE_URL` で AI-Router に向け、WebSearch が動くこと (利用者の手元の操作が要るなら、手順を書いて親に返す)。文書 (`docs/ai-router.md`・アプリをつなぐ文書に、エージェントの CLI を向ける手順と Open Design の例)。
`````

### T-K1: gVisor の試し

`````markdown
# タスク T-K1 (方針 chat-product-split-2026-11-07.md の K1・§1 の run_code)

- `ai-router-dev` の中に gVisor (`runsc`) を入れ、今の `run_code` の制限 (`--network none`・`--read-only`・tmpfs・`--user 65534:65534`・`--cap-drop ALL`・資源の上限) と一緒に動くかを試す。起動の遅れ、numpy の計算、matplotlib の日本語の図を見る。
- リポジトリのコードは変えない。分かったことを `docs/AI/research/open/` に 1 つ書き、方針の K1 の行を更新してコミットする。
- 動かないときは、理由と代わりの案 (OpenSandbox・microsandbox で `/dev/kvm` を渡すなど) を書いて止め、親に返す。親が利用者に聞く。
`````

### T-C0: chat/ の木 (ひとりで)

`````markdown
# タスク T-C0 (方針 chat-product-split-2026-11-07.md の C0・§6 の「分ける手順」)

- `chat/` に、方針の §6 の木の形で、harness・host-contract・chat-ui・SDK (`chat-sdk-ts`)・example・`deploy/code-sandbox`・`deploy/yt-dlp` を移す。自分の Cargo と pnpm の workspace を持たせる。
- AI-Router の `turns` は、移したハーネスを path で読む (A1 まで)。
- 番人: `chat/` が `apps/` から読むのは `ai-contract`・`ai-router-client`・`llm-wire` (L1 の後)・`ui-kit` だけ。
- `scripts/hashed-locks.py` の `PROJECTS`・`scripts/pack-*.sh`・`pnpm-workspace.yaml` を合わせる。
- 移動は `mv` で、コミットは `git commit -- <消えたパス> <増えたパス>`。親が、ほかの書く子を止めてから流す。
`````

### T-C1〜T-C7・T-B1・T-K2

`````markdown
# タスク T-C1 (C1) ★: `chat/apps/backend-rs/server` (`ai-chat-server`、バイナリ `ai_chat`)。`router/src/turns` のターン API・中継・`transcript_append`・つなぎ直しを写す (AI-Router の側は A1 まで残す)。設定の TOML・チャットのトークンの表 (§3 の欄)・管理の CLI・`/healthz`。
`````

`````markdown
# タスク T-C2 (C2) ★: ハーネスの LLM の呼び出しを、接続の表と互換 API (`llm-wire`・Anthropic の形・R1〜R3 の見出し) に替える。トークンの `connections`。順番待ちの部品への依存を外し、番人を置く。`ToolProvider`・`ToolPolicy` を `ai-host-contract` へ移し、組み込みツールの 4 段 (§3) とその試験を移す。`ai-router-core` は読むだけで、変えるなら親に聞く。
`````

`````markdown
# タスク T-C3 (C3): メディアと生成の道具を `ai-router-client` の呼び出しに。`web_search` を AI-Router の `/v1/search` に向ける (W1 の後。サムネイルの取得と `searxng_url` の道は残す)。yt-dlp を移す。
`````

`````markdown
# タスク T-C4 (C4・G11) ★: チャットのファイルの置き場 (`router/src/files.rs` から写して直す)。アプリのツールが会話にファイルを渡す口 (`HostToolOutcome::Done.files`・TypeScript の SDK の補助・chat-ui の表示)。容量と期限はチャットのトークンと利用者ごと。
`````

`````markdown
# タスク T-C5 (C5・C6) ★: 短いトークンを移す (RS-9 の残りも見る)。チャットサーバーの `/v1/capabilities` (出す道具・接続の先のモデル・上限・死活。`tools` はトークンでも短いトークンでも狭めた後の組)。
`````

`````markdown
# タスク T-C7 (C7): `router/src/turns/tests.rs` を写し、互換 API の模擬のサーバーで流す。ハーネスの試験はそのまま。
`````

`````markdown
# タスク T-B1 (B1): 基盤を `chat/apps/backend-rs/base` (`ai-chat-base`) に写し、`ai-router-core` への path 依存を外す。ずれて困るもの (`converter`・`scratch`・`http`・`egress_proxy`) には、同じ形の試験を両方に置く。
`````

`````markdown
# タスク T-K2 (K2) ★: `run_code` の隔離の層を gVisor と仲立ちに。仲立ちは `convert_broker` と同じ形 (systemd のソケットで起こし、決まった制限で決まったイメージを動かす要求だけを受ける)。チャットサーバーは docker の socket に触れない。`code_sandbox_tests.rs` を `runsc` で通す。T-K1 の結果を先に読む。
`````

### T-P・T-P2・T-G1・T-G5・T-G9

`````markdown
# タスク T-P (P1・G2・P4・G4): `ai-types` を持ち主で分け、チャットの型を `chat/apps/chat-types` (`@sskrc/chat-types`) に。chat-ui が `userJobs` を読むのをやめ、道具の進みをチャットの型にする。`ChatModelRow`・`ThinkingLevel` もチャットの型へ。`e2e-kit` を `chat/apps/e2e-kit` に写す。chat-ui の試験の模擬の `/api/fs` を、作り物のアプリの道に替える。chat のパッケージの scope を `@sskrc` に。
`````

`````markdown
# タスク T-P2 (P2): SDK をチャットサーバーに向け、名前を `@sskrc/chat-sdk` に。`example-minimal-chat`・chat-ui の文書も。
`````

`````markdown
# タスク T-G1 (G1・G3): chat-ui の文から RAG-System の道具と概念を外す (方針の §7)。「できること」は capabilities とアプリが渡す項目から組み立てる。chat-ui に番人を置き、ハーネスの番人に小文字の `rag-system` と `RAG_` を足す。画面の文言は ja と en の両方。
`````

`````markdown
# タスク T-G5 (G5・G10): チャットに移る名前を ai-chat の名前に (`CONTAINER_LABEL`・`RAG_MCP_*` → `AI_CHAT_*`・`rag-mcp` ほか → `ai-chat-*`・イメージ `ai-chat-code-sandbox`・写した基盤の名前)。提供元の一覧から `builtin:files`・`builtin:photos` を消す。
`````

`````markdown
# タスク T-G9 (G9) ★: `ChatHost` (`chat-ui/src/chatHost.ts`) を任意の口にする。ファイルの指し方は inode の番号 (`inos`) でなく、アプリが決める id・名前・種類。`ScoreViewer` を chat-ui に入れる。任意の口を 1 つも渡さないアプリで、chat-ui が落ちずに動く試験。RAG-System の画面の側は T-S で合わせる。
`````

### T-D1: チャットのリポジトリを作る (関門・ひとりで)

`````markdown
# タスク T-D1 (方針 chat-product-split-2026-11-07.md の D1・§6) — 親が利用者の許可を取ったときだけ

- 前提: C7・B1・P1・P2・P4・K2・G1〜G5・G9〜G11・RN9 が ✅。
- `git filter-repo` で `chat/` (と、移す前の古いパス) を履歴ごと写し、`sskrc/ai-chat` (非公開) に push する。手元は `~/Desktop/ai-chat`。手順は `docs/AI/prs/repo-split-2026-11-02.md` に倣う。
- AI-Router の crate と package への path 依存を、Release の資産 (`vendor/`) に替える。CLAUDE.md・`docs/AI` (写した文書の一覧)・検査の道具を置く。v0.1.0 の Release を出す (タグと Release も許可の範囲か、親が確かめる)。
- 確かめ: ai-chat のリポジトリだけを取ってきた手元の写しで、`cargo test`・clippy・画面のパッケージ・example の検査・文書の検査。
- この後、チャットの正は ai-chat のリポジトリ。ai-router の `chat/` は凍らせる (A1 まで触らない)。
`````

### T-I1・T-I2・T-P3・T-G6・T-G7

`````markdown
# タスク T-I1 (I1) ★: ai-chat のインストーラ (`~/Desktop/ai-chat/setup/`)。ユニットの封じ込め・子の利用者・RS-5 (MCP のサーバーごとの uid とネットワーク)・Docker と gVisor と `run_code` のイメージと仲立ち・yt-dlp・Node と uv・画像と変換の子・`apply-config`。SearXNG は入れない (AI-Router のもの)。形は ai-router のインストーラに合わせる。
`````

`````markdown
# タスク T-I2 (I2): `ai-chat-dev` のコンテナを作り、`ai-router-dev` と RAG-System の dev とつなぐ。入れた直後に、何も足さずに `web_search` (AI-Router の検索経由)・`run_code`・`yt_dlp_info` が動くこと。
`````

`````markdown
# タスク T-P3 (P3): ai-chat の管理画面 (`apps/chat-admin`。トークンと方針・MCP のサーバー)。AI-Router の管理画面の作りに合わせ、`@sskrc/ui-kit` の上に。
`````

`````markdown
# タスク T-G6 (G6): chat-ui がアプリに求める CSS 変数を、取り決めとして文書にする。RAG-System と違う色のアプリ (example) で、見た目が混ざらないことを確かめる。
`````

`````markdown
# タスク T-G7 (G7): ターン API と呼び手のツールの仕様の文書 (SDK を使わずに実装できる詳しさ)。Python の SDK (`apps/chat-sdk-py`、パッケージ `ai-chat-sdk`)。口は TypeScript と同じ (ツールの登録・MCP の中継・会話の保存・短いトークン・会話にファイルを渡す補助・試験の模擬)。依存は uv のプロジェクトで固定する。仕様の文書と SDK は、親が別の子に分けてよい (SDK は文書の後)。
`````

### T-S・T-S4: RAG-System の切り替え

`````markdown
# タスク T-S (方針 chat-product-split-2026-11-07.md の S1〜S3) ★ — RAG-System のリポジトリで

- `~/Desktop/RAG-System-2` は、ほかのセッションと作業ツリーを共有している。そのリポジトリの CLAUDE.md と記憶の決まりを守る。サーバーを変えて push したら、`rag-system-dev` の release を作り直す。
- S1: 設定 `ai_chat_url`・`ai_chat_token` (秘密。`settings!` の 1 行と `[Secret]`)・インストーラ・セットアップの画面。
- S2: 資産の表を 3 つ (ai-router・ai-chat・ui-kit) に。`ai-host-contract`・`ai-chat-client`・`@sskrc/chat-ui` は ai-chat の Release から。T-RN12 と一緒に。
- S3: `router_turn.rs`・`router_files.rs`・`router_cards.rs` をチャットサーバーへ。`/ai/status` の道具はチャットサーバーの capabilities から。置き場のファイルを、アクセス権を確かめて会話のファイルにする呼び手のツールを足す (G11 の口)。自分のツールの分類 (`files`・`photos`) と `ai_tool_policy` を自分のコードに持ち、`builtin_of` の除外をやめる (G10)。`ChatHost` の新しい形 (G9) に合わせる。
- 記録は RAG-System の `docs/AI/prs/` に。ai-router (ai-chat) の方針の行には文書名を書く。
`````

`````markdown
# タスク T-S4 (S4): RAG-System の dev の実機。ファイルの道具・確認待ちのカード・ask_user・メディアの道具・つなぎ直し・止める。置き場の CSV を会話のファイルにして `run_code` で図にし、その図をフォルダに保存する。`web_search`。チャットの失敗は `ai_chat_messages.tool_trace` が手がかり (RAG-System の記憶 `dev-live-measurement-recipe.md`)。
`````

### T-G8: DiscordMCP に組み込む (関門)

`````markdown
# タスク T-G8 (方針 chat-product-split-2026-11-07.md の G8) — 親が利用者の許可を取ったときだけ

- `~/Desktop/DiscordMCP` (`sskrc/DiscordTranscription`) の `vc_scribe` の自前のループ (`agent.py`)・確認 (`approval.py`)・質問 (`ask.py`)・文脈の予算 (`ctxbudget.py`) を、ai-chat に置き換える。
- Discord を読むツール (`discord_mcp/server.py` の MCP、38 個) は、Python の SDK の MCP の中継で、呼び手のツールにする。文字起こしのツール (`discord_mcp/scribe_tools.py`、20 個) は、Python の関数として登録する。
- `vc_scribe` の Web UI に chat-ui を組み込み、確認の要るツールのカードを通す。`builtin` で使う組み込みツールを選び、選ばなかったものが出ないことを見る。
- そのリポジトリの README と決まりに従う。コミットと push も許可の範囲か、親に確かめる。
`````

### T-A: AI-Router から外す (★・A1 はひとりで)

`````markdown
# タスク T-A (方針 chat-product-split-2026-11-07.md の A1〜A3) ★

- 前提: S4 が ✅ (RAG-System が実機でチャットサーバーへ移った)。
- A1: `router/src/turns`・`ai-harness` への依存・`[turns]`・`[harness]`・方針の移った欄 (`tools`・`mcp_servers`・`skip_confirmation`・`session_tokens_per_user`・`cors_origins`。`cors_origins` は、直接つなぐ画面がほかに無いことを確かめてから)・`capabilities` の `tools`・短いトークン・`chat/` の木を消す。番人 (RN7) の除外も外す。
- A2: 管理画面のトークンの編集 (`PolicyFields.tsx`・`policyForm.ts`) から、移った欄を外す。
- A3: AI-Router のユニットの封じ込めを締め直す (MCP・yt-dlp・run_code の子が居なくなった分)。
- 段ごとにコミットする。
`````

### T-V1・T-V2

`````markdown
# タスク T-V1 (V1): セキュリティの見直しを、AI-Router と ai-chat の両方で回し直す (読むだけの子。直しは別の子)。前回の形は `docs/AI/research/done/ai-router-security-review-2026-11-01.md`。結果は各リポジトリの `docs/AI/research/open/` に書く。セキュリティの残りの関門-4 はここで行う。
`````

`````markdown
# タスク T-V2 (V2): 文書。各リポジトリの README と、`docs/ai-router.md` のチャットの節を ai-chat のリポジトリへ移す。`docs/AI_Chat.md` も ai-chat へ。方針の全部の行が ✅ になったら、方針と元の調査を `done/` に移し、リンクと `docs/AI/README.md` の一覧を直す。
`````
