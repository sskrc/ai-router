# AI-Router の側に、チャットの基盤の写しを見る番人を足した (2026-11-08)

チャットの基盤 `ai-chat-base` (`chat/apps/backend-rs/base/src`) は、`ai-router-core` (`apps/backend-rs/core/src`) の `http`・`egress_proxy`・`scratch`・`converter`・`converter_sandbox`・`ffmpeg` の写しで、安全の検査をそのまま持つ。B1 ([chat-product-split-b1-2026-11-08.md](chat-product-split-b1-2026-11-08.md)) で、同じ本文の試験 24 と宣言 6 (`DEMUXERS`・`LEFT_OUT`・`fd_input_args`・seccomp の `DENIED`・`NO_USER_NAMESPACE`・`program`) を、本文の指紋でチャットの側が固定した。しかし AI-Router の側には同じ表が無く、`core` の試験や宣言が変わっても AI-Router の側は何も言わず、チャットの側の固定が黙って古くなっていた (D1 で `chat/` が別のリポジトリになると、チャットの側からは `core` が見えない)。この段は、その AI-Router の側の番人を足した。

**結論**: `core/src/guards.rs` (`#[cfg(test)] mod guards;`) に、チャットの `base/src/guards.rs` と同じ表と同じ読み方の番人を置いた。`core` の試験か宣言の本文が変わると落ち、「写しの表の行を見て、同じ変更を `chat/apps/backend-rs/base` に入れてから、両方の表の指紋を替える」と言う。指紋の見ない属性 (`#[ignore]`・`#[cfg]`・`#[test]` が無い) も見る。D1 までは、チャットの写しを直に読んで比べる。束の uid が重ならないことと、`Workspace::open` の `O_NOFOLLOW` だけが断る形の試験も足した。

## 何を足したか

| 何 | どこ |
| --- | --- |
| 番人の 4 つの試験と、読み手 (`test_body`・`declaration`・`fingerprint` はチャットの字句のまま)、表 `SHARED_TESTS` (24)・`SHARED_DECLARATIONS` (6) | `apps/backend-rs/core/src/guards.rs` (新しいファイル)・`core/src/lib.rs` (`#[cfg(test)] mod guards;`) |
| `the_pool_is_not_the_chats` | `core/src/converter.rs` の試験 |
| `a_link_to_the_converters_own_file_is_not_followed` | 同じ |
| `the_copies_of_the_capped_read_keep_one_test` の注釈に、チャットの写しは `guards.rs` が見ることを足した (本体は変えていない) | `core/src/http.rs` |
| 写しの表の 5 行の「AI-Router の側の番人は親が足す」を実物に直し、チャットの基盤の行の見方の段落を足した | [repo-split-2026-11-02.md](repo-split-2026-11-02.md) |
| 「AI-Router の側は親が足す」の段落の後に 1 行 | [chat-product-split-b1-2026-11-08.md](chat-product-split-b1-2026-11-08.md) |
| RN12 の行に、RAG-System の `rag-core` の proxy の穴を 1 文 | [ai-router-rag-remnants-2026-11-07.md](../plan/open/ai-router-rag-remnants-2026-11-07.md) |

指紋で固定している試験の本体は、どれも変えていない (新しい試験は、既存の試験の間に足しただけ)。

### 番人 (`core/src/guards.rs`)

- **`the_tests_shared_with_the_chats_copies_keep_their_bodies`**: 表の 24 の試験について、`core/src/<ファイル>` に試験があり、3 行以上読め、本文の指紋が表の値であること。加えて、その試験が走ること (`kept_from_running`): `#[test]` か `#[tokio::test…]` が付き、`#[ignore]`・`#[cfg…]` (`#[cfg_attr(…, ignore)]` を含む) が試験にも、試験の居るモジュール (`#[cfg(test)]` のほか) にも無く、ファイルの一番上のモジュールの中にじかにあること。属性は、`source_scan::classify` で文字列と注釈を空けた字句で、試験の行の上から前の項目の終わり (`;`・`{`・`}` で終わる行) までを読む (複数行の属性・空行を挟んだ属性・同じ行の属性も見える)。
- **`the_declarations_shared_with_the_chats_copies_keep_their_text`**: 表の 6 つの宣言の本文の指紋。
- 失敗の文: 本文が変わったなら「写しの表 (repo-split の「ずれの恐れがある写し」) の該当行を見て、同じ変更を `chat/apps/backend-rs/base/src/<ファイル>` (コードと試験) に入れてから、こことチャットの `base/src/guards.rs` の指紋を替える」。止まった試験なら「走らせる (指紋は属性を見ない)」。
- **`the_chats_copies_are_this_crates`** (D1 までの強い検査): `chat/apps/backend-rs/base/src` を同じ木から読み、(1) 24 の試験と 6 つの宣言の、正規化した本文が `core` と同じ、(2) チャットの写しの試験も走る (上と同じ `kept_from_running`。チャットの側の番人は属性を見ないので、D1 まではこちらが見る)、(3) チャットの `guards.rs` の表の行 (`("<ファイル>", "<名前>", "<16 桁>")`) が、こちらの表の行と同じ集まり、(4) 読み手 3 つ (`test_body`・`declaration`・`fingerprint`) の本文が、チャットの `guards.rs` のものと字句で同じ (同じ `declaration` で切り出して比べる)。`chat/` が無ければ `skipped(…)` (`converter::skipped` の書き方) を言って戻る。`chat/` があって `apps/backend-rs/base/src` が無いときは落ちる (動いたのに黙って通らない)。
- **`the_guards_find_what_they_look_for`**: 見本。破る形 18 (本文の 1 行・表の指紋の 1 字・試験の名前が消える・`#[ignore]`・`#[ignore = "…"]`・空行と注釈を挟んだ `#[ignore]`・`#[cfg(target_os = …)]`・複数行の `#[cfg_attr(…, ignore)]`・同じ行の `#[ignore] #[test] fn`・`#[test]` が無い・モジュールの `#[cfg(all(test, …))]`・モジュールに 2 つ目の `#[cfg]`・`impl` の中・`#[cfg]` の付いた内側のモジュール・最初の名指しが注釈の中・宣言に `"concat"` を足す・宣言が消える・`chat/` はあるが基盤が無い) が見つかり、許す形 9 (`#[test]`・`#[tokio::test] async fn`・`#[tokio::test(flavor = …)]` と `#[allow]`・モジュールの `#[allow]`・括弧の無い名指しの注釈・宣言そのまま・宣言の注釈だけの変更・`chat/` が無い (`None`)・基盤がある) が見逃されること。属性の見本は、本文の指紋が元のままであること (指紋が見ないこと) も確かめる。

### `the_pool_is_not_the_chats` (`core/src/converter.rs`)

チャットの束 (3,100,000〜3,104,095) を定数で書き、AI-Router の束 (`CONVERTER_UID_BASE`・`CONVERTER_UID_COUNT`) と重ならないこと、`is_pool_uid` がチャットの束の両端を自分のものと言わないことを見る (チャットの `the_pool_is_not_ai_routers` の逆向き)。D1 までは、チャットの `base/src/converter.rs` の `pub const CONVERTER_UID_BASE`・`CONVERTER_UID_COUNT` を同じ木から読み、書いた数と同じであることも見る (D1 の後は `skipped` を言い、書いた数だけで見る)。読む道はひとつ (`guards::chat_base_source`)。

### `a_link_to_the_converters_own_file_is_not_followed` (`core/src/converter.rs`)

B1 のレビューの指摘 (V1 の (vii)): `Workspace::open` の `O_NOFOLLOW` を外しても、root ではどの試験も落ちなかった。既存の `the_workspace_is_read_without_following_links` のリンクは root のファイルを指すので、持ち主の uid の検査が先に断るため。新しい試験は、変換の子に自分のファイルへのリンク (`printf made > out.png && ln -s out.png l2`) を作らせ、`Workspace::read("l2")` が `ELOOP` で断られ、`copy_out` も断られることを見る。指すファイルは変換の uid のものなので、断るのは `O_NOFOLLOW` だけ。root でないときは `skipped` を言って戻る (root でないと変換の子はこの過程と同じ uid で、既存の試験のリンクがすでに自分のファイルを指し、`O_NOFOLLOW` を外すと落ちる)。既存の試験の本体 (指紋 `b43ddee45390519f`) は変えていない。

**チャット側に同じ試験を足す** (V1 の子): `chat/apps/backend-rs/base/src/converter.rs` に同じ名前・同じ本文で足し、そのとき両方の `guards.rs` の `SHARED`/`SHARED_TESTS` に同じ行 (同じ指紋) を足す。片方だけに行を足すと、D1 までは `the_chats_copies_are_this_crates` が落ちる。

## どう確かめたか

重いコマンドは、どれも `flock /tmp/claude-heavy.lock systemd-run --user --scope -q -p MemoryMax=9G -p MemorySwapMax=0` で包み、流す前に空きを見た (available 19〜20 GB。Swap の used は 1.7 GB のまま動かない古い頁で、包みの `MemorySwapMax=0` で新たには使わない)。

- 足す前に、Python で同じ読み方を書いて、`core` と `chat` の 30 の本文の指紋が、どれもチャットの表の値と同じことを確かめた (B1 の後、`core` の写しは変わっていない。`bcd9fb2` の `.no_proxy()` は試験の本体に触れていない)。
- `cd apps/backend-rs && cargo test --workspace --locked --no-fail-fast`: 失敗 0。core 316 (前 310。番人 4・`converter` 2)・router 415・client 12・llm-wire 99・harness 186 (ignore 1)・contract 13・host-contract 3・image 7 + 7。
- `cargo clippy --workspace --all-targets --no-deps --locked -- -D warnings`: 警告 0。
- `scripts/check-pack-crates.sh`・`python3 -P scripts/check-doc-links.py`・`python3 -P scripts/check-code-doc-refs.py`・`python3 -m unittest discover -s scripts/tests` (24): 通る。
- **変異** (1 つずつ入れて core の試験を流し、元に戻して `touch` した。どれも落ちる):

  | 変異 | 落ちた試験 |
  | --- | --- |
  | M1 表の指紋の 1 字 (`scratch.rs` の `…98` → `…99`) | `the_tests_shared_with_the_chats_copies_keep_their_bodies` (「`c9dc415fe7875f98` であって `…99` でない」)・`the_chats_copies_are_this_crates` (チャットの表に無い行・こちらに無い行) |
  | M2 試験の名前を変える (`a_scratch_path_goes_when_dropped_unless_kept` → `…_dropped`) | 同じ 2 つ (「試験が無い」) |
  | M3 `a_converter_has_no_network` に `#[ignore]` | `the_tests_shared_with_the_chats_copies_keep_their_bodies` (「`#[test]#[ignore]` で止まっている」。指紋は同じ) |
  | M3b `only_public_addresses_are_public` に `#[cfg(target_os = "macos")]` | 同じ |
  | M4 `DEMUXERS` に `"concat"` | `the_declarations_shared_with_the_chats_copies_keep_their_text`・`the_chats_copies_are_this_crates` (「こちらは `519645f821e5db04`、チャットは `9c6d0db8621547d8`」)・既存の `the_list_leaves_out_the_demuxers_that_open_other_files` |
  | M5 `CONVERTER_UID_BASE` をチャットと同じ 3,100,000 に | `the_pool_is_not_the_chats` |
  | M5b 試験に書いたチャットの束を 3,200,000 に (チャットの定数と違う) | `the_pool_is_not_the_chats` (D1 までの読み取りの半分) |
  | M6 読み手 `test_body` の終わりの探し方を `"\n    }"` に (今のファイルでは指紋は変わらない) | `the_chats_copies_are_this_crates` (「`test_body` がチャットのものと違う」だけ。字句で比べる部分が要ることの確かめ) |
  | M7 `Workspace::open` から `O_NOFOLLOW` を外す | root で `a_link_to_the_converters_own_file_is_not_followed` (`unwrap_err` が `Ok("made")` を受けた)。既存の `the_workspace_is_read_without_following_links` は通った (穴の再現) |

- **root での確かめ (M7)**: 変異ありと変異なしの `cargo test -p ai-router-core --lib --no-run` の実行ファイルを、`ai-router-dev` (稼働中。サービスは止めず、設定は触らない) の `/root/copies-guard-test-20261108/` に置き、root で `--exact converter::tests::a_link_to_the_converters_own_file_is_not_followed converter::tests::the_workspace_is_read_without_following_links` を流した。変異なしは 2 つとも通り、`skipped` は 0 (変換の子は束の uid になった)。変異ありは上の表のとおり。置いたディレクトリと、試験が作った空の `/tmp/ai-convert-tests` は消した (`/run/ai-router/converter-uids` の 2 つはサービスのもので、触っていない)。`ai-router` のユニットは `active` のまま。
- root でない手元では、`a_link_to_the_converters_own_file_is_not_followed` は `skipped: not root, …` を言って通る。

## 残したこと・送ること

- **チャット側の同じ試験** (V1): 上の「チャット側に同じ試験を足す」。足すまで、チャットの `O_NOFOLLOW` を外しても root でどの試験も落ちない穴は残る。
- **D1 の後のチャットの側の属性**: AI-Router の側は自分の写しの属性を見るが、チャットの写しの属性を見るのは、同じ木で読める D1 まで。チャットの `base/src/guards.rs` にも同じ `kept_from_running` を足すと、D1 の後も両側が見る (V1 か D1 の前に、チャットの段で)。
- **指紋の外のもの** (B1 の V1 の (v) の残り): 試験の補助 (`closed_directory`・`tempfile`・`root` ほか) と、試験が使う `Workspace` などの本体は指紋の外。CI は root でないので、converter の試験の多くは中身を流さずに通る (`ai-router-dev` で root で流す)。
- **D1 のとき**: `the_chats_copies_are_this_crates` と、`the_pool_is_not_the_chats` の読み取りの半分は `skipped` になる。表と書いた数は残る。`guards::chat_base_in` が `chat/` の無いことを `None` と読むので、ファイルを消す必要は無い。D1 の後にチャットの写しを変えるときは、チャットのリポジトリの表と、このリポジトリの表を同じ PR の組で替える。
- **RAG-System の `rag-core` の proxy の穴**: RN12 の行に書いた (RAG-System のリポジトリで直す)。
- **コミットの作り方**: `repo-split-2026-11-02.md` には、ほかのセッションの書きかけ (SearXNG の行) があった。この段の変更だけを載せるため、HEAD の版にこの段の編集だけを当てたものを index に置いてコミットした (作業ツリーの書きかけはそのまま残る)。
