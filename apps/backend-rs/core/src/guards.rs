//! What this crate shares, word for word, with the copies of its foundations
//! in the chat's (`ai-chat-base`, `chat/apps/backend-rs/base/src`, B1 of
//! chat-product-split-2026-11-07.md): the tests that hold the capped read, the
//! scratch path, the egress proxy and the converters, and the declarations of
//! ffmpeg's input guard and the converters' seccomp filter
//! (repo-split-2026-11-02.md, "ずれの恐れがある写し";
//! ai-router-copies-guard-2026-11-08.md).
//!
//! The chat's `base/src/guards.rs` holds its copies to a table of
//! fingerprints, and this file holds this crate's to the same table, read the
//! same way: `test_body`, `declaration` and `fingerprint` are the chat's, line
//! for line. A change on this side fails here; it is carried to the chat's
//! copy, then both tables take the new fingerprint. Once the chat's tree is a
//! repository of its own (D1), neither side can read the other's files, and
//! the tables are what both keep.
//!
//! A fingerprint reads a test from its `fn` on, so it does not see the test
//! kept from running by an attribute (`#[ignore]`, a `#[cfg]`, no `#[test]`)
//! on it or on its module. The tests here look at those too.
//!
//! While the chat's tree is in this repository (until D1), the tests here read
//! its copies as well: the same bodies and declarations, the same table, the
//! same readers, and its tests run. Once it is gone, they say `skipped`, and
//! the fingerprints hold alone.

use std::path::{Path, PathBuf};

use crate::source_scan::{classify, Class};

/// The body of the test `name` in `text`, as it is compared: from `fn name(` to
/// the end of the test (its closing brace at the indentation of a test of a
/// `mod tests`), each line trimmed, the blank ones left out.
fn test_body(text: &str, name: &str) -> Option<String> {
    let start = text.find(&format!("fn {name}("))?;
    let end = start + text[start..].find("\n    }\n")?;
    Some(text[start..end].lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n"))
}

/// The first 16 hexadecimal digits of the SHA-256 of `body`.
fn fingerprint(body: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(body.as_bytes()).iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

/// The declaration `name` in `text` (a `const` or a `fn`), as it is compared:
/// from `const <name>:` or `fn <name>(` (what is before it, `pub` and the
/// attributes, is not) to its end (its own line when that ends with `;`, else
/// the first line that is `];` or `}` at the indentation it starts at), each line
/// trimmed, the blank ones and the comment lines left out.
fn declaration(text: &str, name: &str) -> Option<String> {
    let start = text.find(&format!("const {name}:")).or_else(|| text.find(&format!("fn {name}(")))?;
    let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let indent: String = text[line_start..].chars().take_while(|c| *c == ' ').collect();
    let lines: Vec<&str> = text[start..].split('\n').collect();
    let mut kept = vec![lines[0]];
    if !lines[0].trim_end().ends_with(';') {
        for line in lines[1..].iter().copied() {
            kept.push(line);
            if line.trim_end() == format!("{indent}];") || line.trim_end() == format!("{indent}}}") {
                break;
            }
        }
    }
    Some(kept.into_iter().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with("//")).collect::<Vec<_>>().join("\n"))
}

/// The tests this crate shares with the chat's foundations: (the file, in
/// `core/src/` here and in the chat's `base/src/`, the test, its fingerprint).
/// The chat's `base/src/guards.rs` has the same rows. The capped read's test is
/// the same in this repository's other copies too (the client's `body.rs`, the
/// LLM wire's `http.rs`; `http.rs` holds those to this one).
const SHARED_TESTS: &[(&str, &str, &str)] = &[
    // The capped read of a reply.
    ("http.rs", "a_capped_read_keeps_to_its_limit_and_says_so", "c619f309e62390a7"),
    ("http.rs", "a_body_is_read_only_up_to_its_limit", "d4a5f09ee94cbfa9"),
    ("scratch.rs", "a_scratch_path_goes_when_dropped_unless_kept", "c9dc415fe7875f98"),
    // The proxy a model's own request and yt-dlp go through.
    ("egress_proxy.rs", "only_public_addresses_are_public", "efa66353621484a8"),
    ("egress_proxy.rs", "the_public_policy_refuses_what_is_not_the_public_web", "2f12624b3b4ad065"),
    ("egress_proxy.rs", "an_allowed_destination_is_carried", "6b8511dad8e2586e"),
    ("egress_proxy.rs", "a_redirect_to_a_refused_destination_does_not_get_through", "68e663a4a35ce6b0"),
    ("egress_proxy.rs", "dropping_the_proxy_stops_it", "2db43df1d703d7f6"),
    // What a converter is held to.
    ("converter.rs", "a_converter_uid_is_claimed_against_other_processes", "c7ddb8f99c8813d7"),
    ("converter.rs", "a_converter_has_no_network", "3f1a67735384f026"),
    ("converter.rs", "each_workspace_runs_as_a_uid_of_its_own", "eeda19630535357a"),
    ("converter.rs", "without_the_converter_user_nothing_starts", "9c721f4a61e40824"),
    ("converter.rs", "a_converter_starts_with_an_emptied_environment", "abff8c118207d822"),
    ("converter.rs", "only_the_descriptors_handed_over_reach_the_converter", "48a4c38f7366ee28"),
    ("converter.rs", "the_data_directory_is_out_of_the_converters_reach", "72eaa464cf969945"),
    ("converter.rs", "the_workspace_is_read_without_following_links", "b43ddee45390519f"),
    ("converter.rs", "the_workspace_is_removed_when_done", "3302295e2d27eb04"),
    ("converter.rs", "the_workspace_is_the_converters_alone", "ce01958219cc0eed"),
    ("converter.rs", "an_output_file_is_made_anew", "730722932418554e"),
    ("converter.rs", "what_a_converter_leaves_in_tmp_goes_with_its_workspace", "21de63d12255fecb"),
    ("converter.rs", "what_a_converter_leaves_in_ipc_goes_with_it", "6f33df4b77ce100e"),
    ("converter.rs", "a_converter_cannot_make_a_user_namespace", "5347cc0ea7bda1be"),
    ("converter.rs", "the_filter_is_a_program_the_kernel_takes", "c6bc7332328cd749"),
    ("converter_sandbox.rs", "a_world_writable_directory_is_found_wherever_the_search_reaches", "e4eb41a99c2042d8"),
];

/// The declarations this crate shares with the chat's foundations: (the file,
/// the declaration, its fingerprint). The demuxers ffmpeg may pick and the
/// ones left out (the concat list that reads another file is refused by
/// these), the arguments that open an input, the system calls a converter is
/// refused and the program that refuses them.
const SHARED_DECLARATIONS: &[(&str, &str, &str)] = &[
    ("ffmpeg.rs", "DEMUXERS", "9c6d0db8621547d8"),
    ("ffmpeg.rs", "LEFT_OUT", "ac636d7c8212ebb5"),
    ("ffmpeg.rs", "fd_input_args", "87201777931d2d78"),
    ("converter_sandbox.rs", "DENIED", "15915a574e721180"),
    ("converter_sandbox.rs", "NO_USER_NAMESPACE", "8b76eba1d90346fe"),
    ("converter_sandbox.rs", "program", "257be03d6c4ae7bb"),
];

/// What a failure here asks for.
const CARRY: &str = "see the copy's row in repo-split-2026-11-02.md (\"ずれの恐れがある写し\"), make the same change in the chat's \
     chat/apps/backend-rs/base/src/<file> (the code and the test), then replace the fingerprint here and in the chat's base/src/guards.rs";

/// The text of `file` in this crate's `src/`.
fn core_source(file: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{} cannot be read: {error}", path.display()))
}

/// The chat's foundations under `repository`: `Ok(None)` when the chat's tree
/// is not there (a repository of its own since D1), an error when the tree is
/// there and its foundations are not where they are read (they moved, and the
/// tests here would read nothing).
fn chat_base_in(repository: &Path) -> Result<Option<PathBuf>, String> {
    let chat = repository.join("chat");
    if !chat.is_dir() {
        return Ok(None);
    }
    let base = chat.join("apps/backend-rs/base/src");
    if !base.is_dir() {
        return Err(format!("{} is not there, though the chat's tree is: change where the tests read the chat's foundations", base.display()));
    }
    Ok(Some(base))
}

/// The chat's foundations (`chat/apps/backend-rs/base/src`) while the chat's
/// tree is in this repository; `None`, said as `skipped`, once it is not.
pub(crate) fn chat_base() -> Option<PathBuf> {
    let found = chat_base_in(&Path::new(crate::source_scan::BACKEND_DIR).join("../..")).unwrap_or_else(|error| panic!("{error}"));
    if found.is_none() {
        crate::converter::skipped("the chat's tree is not in this repository (D1): its copies are held to the fingerprints alone");
    }
    found
}

/// The text of `file` in the chat's foundations ([`chat_base`]).
pub(crate) fn chat_base_source(file: &str) -> Option<String> {
    let path = chat_base()?.join(file);
    Some(std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{} cannot be read: {error}", path.display())))
}

/// `text` with its literals and comments blanked, each byte in its place.
fn code_of(text: &str) -> String {
    text.bytes()
        .zip(classify(text))
        .map(|(byte, class)| match class {
            Class::Code if byte.is_ascii() => byte as char,
            Class::Code => '_',
            Class::Literal | Class::Comment => ' ',
        })
        .collect()
}

/// The attributes above the line that starts at `line` in `code` (its
/// literals and comments blanked): the lines back to the end of the item
/// before it (a line that ends with `;`, `{` or `}`), as one text without
/// spaces.
fn attributes_above(code: &str, line: usize) -> String {
    let mut kept = Vec::new();
    for above in code[..line].lines().rev() {
        let above = above.trim();
        if above.ends_with(';') || above.ends_with('{') || above.ends_with('}') {
            break;
        }
        kept.push(above);
    }
    kept.reverse();
    kept.concat().split_whitespace().collect()
}

/// Why the test `name` in `text` would not run, though its body may be the
/// one kept: it is not a `#[test]` (or `#[tokio::test]`) of a module at the
/// file's top, or an `#[ignore]` or a `#[cfg]` is on it, or a `#[cfg]` other
/// than `#[cfg(test)]` is on its module. Empty when it runs.
fn kept_from_running(text: &str, name: &str) -> Vec<String> {
    let Some(at) = text.find(&format!("fn {name}(")) else { return vec!["is not there".to_string()] };
    let code = code_of(text);
    if !code[at..].starts_with("fn ") {
        return vec!["is first named in a comment or a literal".to_string()];
    }
    let line_start = |at: usize| code[..at].rfind('\n').map_or(0, |found| found + 1);
    // The outermost item the test is in, by the code's braces.
    let (mut depth, mut opened) = (0usize, None);
    for (i, byte) in code[..at].bytes().enumerate() {
        match byte {
            b'{' => {
                if depth == 0 {
                    opened = Some(i);
                }
                depth += 1;
            }
            b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    let mut found = Vec::new();
    match opened.filter(|_| depth == 1) {
        Some(brace) => {
            let module = line_start(brace);
            let header = code[module..brace].trim();
            if !["mod ", "pub mod ", "pub(crate) mod "].iter().any(|start| header.starts_with(start)) {
                found.push(format!("is not in a module of tests but in `{header}`"));
            }
            let attributes = attributes_above(&code, module).replacen("#[cfg(test)]", "", 1);
            if attributes.contains("#[cfg") || attributes.contains("#[ignore") {
                found.push(format!("is in a module kept to `{attributes}`"));
            }
        }
        None => found.push(format!("is not a test of a module at the file's top (it is {depth} deep)")),
    }
    let line = line_start(at);
    let attributes = format!("{}{}", attributes_above(&code, line), code[line..at].split_whitespace().collect::<String>());
    if !attributes.contains("#[test]") && !attributes.contains("#[tokio::test") {
        found.push(format!("is not a test (`{attributes}`)"));
    }
    // `#[cfg_attr(…, ignore)]` is a `#[cfg` too.
    if attributes.contains("#[cfg") || attributes.contains("#[ignore") {
        found.push(format!("is kept from running by `{attributes}`"));
    }
    found
}

/// What is wrong with the test `name` in `text` (the file `file`) as a copy
/// kept with the chat's: not there, not read whole, not the body of the
/// fingerprint `expected`, or kept from running.
fn test_findings(file: &str, text: &str, name: &str, expected: &str) -> Vec<String> {
    let Some(body) = test_body(text, name) else { return vec![format!("{file}: has no test {name}")] };
    if body.lines().count() < 3 {
        return vec![format!("{file}: {name} was not read whole:\n{body}")];
    }
    let mut found = Vec::new();
    let print = fingerprint(&body);
    if print != expected {
        found.push(format!("{file}: {name} is {print}, not {expected}"));
    }
    found.extend(kept_from_running(text, name).into_iter().map(|why| format!("{file}: {name} {why}")));
    found
}

/// What is wrong with the declaration `name` in `text` (the file `file`) as a
/// copy kept with the chat's: not there, or not the text of the fingerprint
/// `expected`.
fn declaration_findings(file: &str, text: &str, name: &str, expected: &str) -> Vec<String> {
    match declaration(text, name) {
        None => vec![format!("{file}: has no {name}")],
        Some(body) => {
            let print = fingerprint(&body);
            if print == expected {
                Vec::new()
            } else {
                vec![format!("{file}: {name} is {print}, not {expected}")]
            }
        }
    }
}

/// This crate's copies of the tests it shares with the chat's foundations
/// keep the bodies of the table, and run. When this fails, a test changed
/// here (carry the change to the chat's copy, then the fingerprint to both
/// tables: [`CARRY`]), or it no longer runs (let it run: the chat's copy
/// still holds what it holds).
#[test]
fn the_tests_shared_with_the_chats_copies_keep_their_bodies() {
    let mut found = Vec::new();
    for (file, test, expected) in SHARED_TESTS {
        found.extend(test_findings(file, &core_source(file), test, expected));
    }
    assert!(
        found.is_empty(),
        "a test kept the same as the chat's foundations' changed here, or no longer runs. A body changed: {CARRY}. \
         A test kept from running: let it run (a fingerprint does not see an attribute):\n{}",
        found.join("\n")
    );
    // The reading: a sample's body ends at its closing brace, its lines trimmed.
    let sample = "mod tests {\n    #[test]\n    fn a_sample() {\n        let a = 1;\n\n        assert_eq!(a, 1);\n    }\n\n    fn next() {}\n}\n";
    assert_eq!(test_body(sample, "a_sample").as_deref(), Some("fn a_sample() {\nlet a = 1;\nassert_eq!(a, 1);"));
    assert_eq!(fingerprint(""), "e3b0c44298fc1c14");
}

/// This crate's declarations of ffmpeg's input guard and the converters'
/// seccomp filter keep the text of the table: a demuxer allowed on one side
/// and not the other, or a call refused on one side only, fails here or in the
/// chat's. When this fails, carry the change ([`CARRY`]).
#[test]
fn the_declarations_shared_with_the_chats_copies_keep_their_text() {
    let mut found = Vec::new();
    for (file, name, expected) in SHARED_DECLARATIONS {
        found.extend(declaration_findings(file, &core_source(file), name, expected));
    }
    assert!(found.is_empty(), "a declaration the chat's foundations keep the same changed here: {CARRY}:\n{}", found.join("\n"));
    // The reading: a list to its `];`, a function to its `}`, a line to its `;`; comments are not text.
    let sample = "/// doc\npub const A: &[&str] = &[\n    // why\n    \"a\", \"b\",\n];\nconst B: u8 = 1;\n    fn c(x: u8) -> u8 {\n        x\n    }\nfn d() {}\n";
    assert_eq!(declaration(sample, "A").as_deref(), Some("const A: &[&str] = &[\n\"a\", \"b\",\n];"));
    assert_eq!(declaration(sample, "B").as_deref(), Some("const B: u8 = 1;"));
    assert_eq!(declaration(sample, "c").as_deref(), Some("fn c(x: u8) -> u8 {\nx\n}"));
}

/// While the chat's tree is in this repository (until D1), its copies are read
/// too: each shared test and declaration is this crate's, word for word (the
/// lines trimmed, the blank ones and, in a declaration, the comments left
/// out); its copies of the tests run; its table is this file's; and its
/// readers are this file's, so both sides read a body the same way. After D1
/// this says `skipped`, and the tables hold alone.
#[test]
fn the_chats_copies_are_this_crates() {
    let Some(base) = chat_base() else { return };
    let chat = |file: &str| {
        let path = base.join(file);
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("the chat's {} cannot be read: {error}", path.display()))
    };
    let mut found = Vec::new();
    for (file, test, _) in SHARED_TESTS {
        let theirs = chat(file);
        match (test_body(&core_source(file), test), test_body(&theirs, test)) {
            (Some(ours), Some(copy)) if ours == copy => {}
            (Some(ours), Some(copy)) => found.push(format!("{file}: {test} is {} here and {} in the chat's", fingerprint(&ours), fingerprint(&copy))),
            (_, None) => found.push(format!("the chat's {file}: has no test {test}")),
            (None, _) => found.push(format!("{file}: has no test {test}")),
        }
        found.extend(kept_from_running(&theirs, test).into_iter().map(|why| format!("the chat's {file}: {test} {why}")));
    }
    for (file, name, _) in SHARED_DECLARATIONS {
        match (declaration(&core_source(file), name), declaration(&chat(file), name)) {
            (Some(ours), Some(copy)) if ours == copy => {}
            (Some(ours), Some(copy)) => found.push(format!("{file}: {name} is {} here and {} in the chat's", fingerprint(&ours), fingerprint(&copy))),
            (_, None) => found.push(format!("the chat's {file}: has no {name}")),
            (None, _) => found.push(format!("{file}: has no {name}")),
        }
    }
    // The chat's table: every (file, name, fingerprint) row of its guards.
    let guards = chat("guards.rs");
    let row = regex::Regex::new(r#"\("([a-z_]+\.rs)", "([A-Za-z_]+)", "([0-9a-f]{16})"\)"#).unwrap();
    let mut theirs: Vec<String> = row.captures_iter(&guards).map(|found| format!("{} {} {}", &found[1], &found[2], &found[3])).collect();
    let mut ours: Vec<String> = SHARED_TESTS.iter().chain(SHARED_DECLARATIONS).map(|(file, name, print)| format!("{file} {name} {print}")).collect();
    theirs.sort();
    ours.sort();
    for only in ours.iter().filter(|row| !theirs.contains(row)) {
        found.push(format!("the chat's base/src/guards.rs has no row {only}"));
    }
    for only in theirs.iter().filter(|row| !ours.contains(row)) {
        found.push(format!("this file has no row {only} of the chat's base/src/guards.rs"));
    }
    // The readers.
    let here = core_source("guards.rs");
    for reader in ["test_body", "declaration", "fingerprint"] {
        let ours = declaration(&here, reader);
        if ours.is_none() || ours != declaration(&guards, reader) {
            found.push(format!("{reader} is not the chat's base/src/guards.rs's: the two sides read a copy differently"));
        }
    }
    assert!(
        found.is_empty(),
        "the chat's foundations and this crate differ (a copy, a table or a reader): {CARRY}. A reader is changed in both \
         guards at once, and a test kept from running is let run:\n{}",
        found.join("\n")
    );
}

/// The readers find what they look for: a test changed, gone or kept from
/// running, a declaration changed or gone, and the chat's tree gone or moved;
/// and they let a test pass in every form it may take.
#[test]
fn the_guards_find_what_they_look_for() {
    let module = |test: &str| format!("pub fn f() {{}}\n\n#[cfg(test)]\nmod tests {{\n    use super::*;\n\n{test}\n    fn next() {{}}\n}}\n");
    let kept = "    /// Says why; and what {\n    #[test]\n    fn a_sample() {\n        let a = \"}\";\n\n        assert_eq!(a, \"}\");\n    }\n";
    let expected = fingerprint(&test_body(&module(kept), "a_sample").unwrap());
    let runs = [
        module(kept),
        module(&kept.replace("#[test]\n    fn", "#[tokio::test]\n    async fn")),
        module(&kept.replace("#[test]", "#[tokio::test(flavor = \"multi_thread\")]\n    #[allow(clippy::bool_assert_comparison)]").replace("    fn a_", "    async fn a_")),
        module(kept).replace("#[cfg(test)]\nmod tests", "#[cfg(test)]\n#[allow(dead_code)]\nmod tests"),
        format!("// fn a_sample is below\n{}", module(kept)),
    ];
    for text in &runs {
        assert_eq!(test_findings("x.rs", text, "a_sample", &expected), Vec::<String>::new(), "{text}");
    }
    // The body changed, one digit of the table's fingerprint changed, the test gone.
    let flipped = format!("{}{}", &expected[..15], if expected.ends_with('0') { '1' } else { '0' });
    let changed = [
        (module(&kept.replace("assert_eq!(a, \"}\");", "assert_eq!(a, \"}\");\n        assert!(a.is_empty());")), expected.clone()),
        (module(kept), flipped),
        (module(&kept.replace("a_sample", "another")), expected.clone()),
    ];
    for (text, print) in &changed {
        assert!(!test_findings("x.rs", text, "a_sample", print).is_empty(), "{text}");
    }
    // Kept from running: the body and its fingerprint are the same.
    let kept_out = [
        kept.replace("#[test]", "#[test]\n    #[ignore]"),
        kept.replace("#[test]", "#[ignore = \"slow\"]\n    #[test]"),
        kept.replace("    /// Says", "    #[ignore]\n\n    /// Says"),
        kept.replace("#[test]", "#[test]\n    #[cfg(target_os = \"macos\")]"),
        kept.replace("#[test]", "#[test]\n    #[cfg_attr(\n        not(feature = \"slow\"),\n        ignore\n    )]"),
        kept.replace("    #[test]\n    fn", "    #[ignore] #[test] fn"),
        kept.replace("    #[test]\n", ""),
    ];
    for test in &kept_out {
        let text = module(test);
        assert_eq!(fingerprint(&test_body(&text, "a_sample").unwrap()), expected, "{text}");
        assert!(!test_findings("x.rs", &text, "a_sample", &expected).is_empty(), "{text}");
    }
    for text in [
        module(kept).replace("#[cfg(test)]\nmod tests", "#[cfg(all(test, feature = \"slow\"))]\nmod tests"),
        module(kept).replace("#[cfg(test)]\nmod tests", "#[cfg(test)]\n#[cfg(feature = \"slow\")]\nmod tests"),
        module(kept).replace("#[cfg(test)]\nmod tests", "#[cfg(test)]\nimpl Tests"),
        module(&format!("    #[cfg(feature = \"slow\")]\n    mod inner {{\n{}    }}\n", kept.replace("\n    ", "\n        ").replacen("    ", "        ", 1))),
    ] {
        assert!(!kept_from_running(&text, "a_sample").is_empty(), "{text}");
    }
    assert!(!kept_from_running(&format!("// fn a_sample() is below\n{}", module(kept)), "a_sample").is_empty(), "named in a comment first");
    // A declaration: a demuxer added, the list gone; a comment is not its text.
    let demuxers = "pub const DEMUXERS: &[&str] = &[\n    // why\n    \"mov\", \"mp4\",\n];\n";
    let expected = fingerprint(&declaration(demuxers, "DEMUXERS").unwrap());
    assert_eq!(declaration_findings("x.rs", demuxers, "DEMUXERS", &expected), Vec::<String>::new());
    assert_eq!(declaration_findings("x.rs", &demuxers.replace("// why", "// why, said otherwise"), "DEMUXERS", &expected), Vec::<String>::new());
    assert!(!declaration_findings("x.rs", &demuxers.replace("\"mp4\",", "\"mp4\", \"concat\","), "DEMUXERS", &expected).is_empty());
    assert!(!declaration_findings("x.rs", &demuxers.replace("DEMUXERS", "INPUTS"), "DEMUXERS", &expected).is_empty());
    // The chat's tree: gone is `None`, there without its foundations is an error.
    let repository = crate::scratch::ScratchPath::directory_in(&std::env::temp_dir(), "ai-router-chat-tree").unwrap();
    assert_eq!(chat_base_in(repository.path()), Ok(None));
    std::fs::create_dir_all(repository.path().join("chat/apps")).unwrap();
    assert!(chat_base_in(repository.path()).is_err());
    std::fs::create_dir_all(repository.path().join("chat/apps/backend-rs/base/src")).unwrap();
    assert_eq!(chat_base_in(repository.path()), Ok(Some(repository.path().join("chat/apps/backend-rs/base/src"))));
}
