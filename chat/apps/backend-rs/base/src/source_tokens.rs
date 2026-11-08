//! The chat's Rust sources read as Rust's tokens, for the guards of the chat's
//! crates (the foundations', the harness's, the chat server's `guards.rs`): a
//! string or a comment names nothing, and a `use` group broken over lines, an
//! alias, a macro's body and a call with a space before its parentheses are read
//! as what they are. The one reader the guards share; for the tests only (the
//! feature `test-support`). It is the foundations' so that their own guards read
//! with it too (it was the harness's until the review of B1).

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// A word of a source as Rust reads it: a raw identifier (`r#tool_policy`) is
/// the word it escapes.
pub fn word(ident: &proc_macro2::Ident) -> String {
    let text = ident.to_string();
    text.strip_prefix("r#").map(str::to_string).unwrap_or(text)
}

pub fn is_punct(token: Option<&TokenTree>, c: char) -> bool {
    matches!(token, Some(TokenTree::Punct(punct)) if punct.as_char() == c)
}

pub fn ident_at(tokens: &[TokenTree], at: usize) -> Option<String> {
    match tokens.get(at) {
        Some(TokenTree::Ident(ident)) => Some(word(ident)),
        _ => None,
    }
}

/// The aliases a source's `use` and `extern crate` items make, each with what
/// it names: `(a, b)` for `a as b`, and for `a::{self as b}`. Read off the
/// source's Rust tokens, in a macro's body too. `Err`: the source is not Rust's
/// tokens.
pub fn alias_pairs(source: &str) -> Result<Vec<(String, String)>, String> {
    /// `in_use`: the stream is a `use` item's group; `prefix`: the path the group is under.
    fn walk(stream: TokenStream, in_use: bool, prefix: Option<String>, out: &mut Vec<(String, String)>) {
        let tokens: Vec<TokenTree> = stream.into_iter().collect();
        let mut in_item = in_use;
        for (at, token) in tokens.iter().enumerate() {
            match token {
                TokenTree::Ident(ident) => {
                    let named = word(ident);
                    if !in_item && (named == "use" || (named == "extern" && ident_at(&tokens, at + 1).as_deref() == Some("crate"))) {
                        in_item = true;
                    } else if in_item && ident_at(&tokens, at + 1).as_deref() == Some("as") {
                        let named = if named == "self" { prefix.clone() } else { Some(named) };
                        if let (Some(named), Some(alias)) = (named, ident_at(&tokens, at + 2)) {
                            out.push((named, alias));
                        }
                    }
                }
                TokenTree::Punct(punct) if punct.as_char() == ';' && !in_use => in_item = false,
                TokenTree::Group(group) if in_item && group.delimiter() == Delimiter::Brace => {
                    let prefix = (at >= 3 && is_punct(tokens.get(at - 1), ':') && is_punct(tokens.get(at - 2), ':')).then(|| ident_at(&tokens, at - 3)).flatten();
                    walk(group.stream(), true, prefix, out);
                }
                TokenTree::Group(group) => walk(group.stream(), false, None, out),
                _ => {}
            }
        }
    }
    let mut pairs = Vec::new();
    walk(TokenStream::from_str(source).map_err(|error| error.to_string())?, false, None, &mut pairs);
    Ok(pairs)
}

/// The names `start` go by once every alias of `pairs` is followed: an alias
/// of an alias is one too (`use ai_contract as c; use c as d;`).
pub fn followed(start: HashSet<String>, pairs: &[(String, String)]) -> HashSet<String> {
    let mut names = start;
    loop {
        let before = names.len();
        for (named, alias) in pairs {
            if names.contains(named) {
                names.insert(alias.clone());
            }
        }
        if names.len() == before {
            return names;
        }
    }
}

/// Whether `group` is the attribute `[cfg(test)]`.
fn is_cfg_test(token: Option<&TokenTree>) -> bool {
    matches!(token, Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Bracket && group.stream().to_string().split_whitespace().collect::<String>() == "cfg(test)")
}

/// Every place one of `words` stands in the production code of `source`, with
/// the function it stands in (`None`: outside every function, a `use` item's
/// too): a call, a path, an import, an alias's name, a method call. The name of
/// a function being defined (`fn verify`) is not one. What a `#[cfg(test)]` item
/// holds (`mod tests { … }`, `mod tests;`, a test's `fn`) is left out, and the
/// code after it is read. A closure is its function's; a function within a
/// function is its own. `Err`: the source is not Rust's tokens.
pub fn uses_of(source: &str, words: &[&str]) -> Result<Vec<(String, Option<String>)>, String> {
    scan(source, words, false)
}

/// Every call of a function or a method named one of `words` in the production
/// code of `source` (the name and its arguments right after it: `x.name(…)`,
/// `path::name(…)`, `name(…)`), with the function it stands in: not a path through
/// the name (`name::x`), a field, a type, a module or a macro of that name, nor a
/// function being defined. What [`uses_of`] leaves out, this leaves out too.
pub fn calls_of(source: &str, words: &[&str]) -> Result<Vec<(String, Option<String>)>, String> {
    scan(source, words, true)
}

fn scan(source: &str, words: &[&str], calls_only: bool) -> Result<Vec<(String, Option<String>)>, String> {
    fn walk(stream: TokenStream, within: Option<String>, words: &[&str], calls_only: bool, out: &mut Vec<(String, Option<String>)>) {
        let tokens: Vec<TokenTree> = stream.into_iter().collect();
        let mut pending: Option<String> = None;
        let mut at = 0;
        while at < tokens.len() {
            if is_punct(tokens.get(at), '#') && is_cfg_test(tokens.get(at + 1)) {
                // The item under the attribute: to its `;`, or to its body.
                at += 2;
                while at < tokens.len() {
                    match &tokens[at] {
                        TokenTree::Punct(punct) if punct.as_char() == ';' => break,
                        TokenTree::Group(group) if group.delimiter() == Delimiter::Brace => break,
                        _ => at += 1,
                    }
                }
                at += 1;
                continue;
            }
            match &tokens[at] {
                TokenTree::Ident(ident) if word(ident) == "fn" => {
                    if let Some(name) = ident_at(&tokens, at + 1) {
                        pending = Some(name);
                        at += 2;
                        continue;
                    }
                }
                TokenTree::Ident(ident) if words.contains(&word(ident).as_str()) => {
                    let called = matches!(tokens.get(at + 1), Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis);
                    if called || !calls_only {
                        out.push((word(ident), within.clone()));
                    }
                }
                TokenTree::Group(group) if group.delimiter() == Delimiter::Brace => walk(group.stream(), pending.take().or_else(|| within.clone()), words, calls_only, out),
                TokenTree::Group(group) => walk(group.stream(), within.clone(), words, calls_only, out),
                // A function without a body (a trait's) ends at its `;`.
                TokenTree::Punct(punct) if punct.as_char() == ';' => pending = None,
                _ => {}
            }
            at += 1;
        }
    }
    let mut found = Vec::new();
    walk(TokenStream::from_str(source).map_err(|error| error.to_string())?, None, words, calls_only, &mut found);
    Ok(found)
}

/// The production code of `source`, as its Rust tokens written out again: what a
/// `#[cfg(test)]` item holds (to its `;`, or to its body) is left out at every
/// depth, as [`uses_of`] leaves it out, and the code after it is kept. The
/// comments are gone (they are no tokens); the strings stay. For a guard that
/// reads the production code with the other readers here (`alias_pairs`, a
/// crate's paths). `Err`: the source is not Rust's tokens.
pub fn production(source: &str) -> Result<String, String> {
    fn keep(stream: TokenStream) -> TokenStream {
        let tokens: Vec<TokenTree> = stream.into_iter().collect();
        let mut out = Vec::new();
        let mut at = 0;
        while at < tokens.len() {
            if is_punct(tokens.get(at), '#') && is_cfg_test(tokens.get(at + 1)) {
                at += 2;
                while at < tokens.len() {
                    match &tokens[at] {
                        TokenTree::Punct(punct) if punct.as_char() == ';' => break,
                        TokenTree::Group(group) if group.delimiter() == Delimiter::Brace => break,
                        _ => at += 1,
                    }
                }
                at += 1;
                continue;
            }
            match &tokens[at] {
                TokenTree::Group(group) => {
                    let mut kept = proc_macro2::Group::new(group.delimiter(), keep(group.stream()));
                    kept.set_span(group.span());
                    out.push(TokenTree::Group(kept));
                }
                token => out.push(token.clone()),
            }
            at += 1;
        }
        out.into_iter().collect()
    }
    Ok(keep(TokenStream::from_str(source).map_err(|error| error.to_string())?).to_string())
}

/// The files of a crate's sources (`src` and below) that are tests only: the
/// file of a module declared `#[cfg(test)] mod name;` (`name.rs` or
/// `name/mod.rs` beside its parent's module), and every file under it.
pub fn test_only_files(sources: &[(PathBuf, String)]) -> HashSet<PathBuf> {
    let mut tests: Vec<PathBuf> = Vec::new();
    for (path, source) in sources {
        let Ok(stream) = TokenStream::from_str(source) else { continue };
        let tokens: Vec<TokenTree> = stream.into_iter().collect();
        // Where the modules this file declares live.
        let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        let parent = path.parent().unwrap_or(Path::new(""));
        let dir = if matches!(stem, "lib" | "main" | "mod") { parent.to_path_buf() } else { parent.join(stem) };
        for at in 0..tokens.len() {
            if !(is_punct(tokens.get(at), '#') && is_cfg_test(tokens.get(at + 1))) {
                continue;
            }
            // Past the attributes and the visibility, `mod name ;`.
            let mut next = at + 2;
            loop {
                if is_punct(tokens.get(next), '#') && matches!(tokens.get(next + 1), Some(TokenTree::Group(_))) {
                    next += 2;
                } else if ident_at(&tokens, next).as_deref() == Some("pub") {
                    next += if matches!(tokens.get(next + 1), Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis) { 2 } else { 1 };
                } else {
                    break;
                }
            }
            if let (Some("mod"), Some(name), true) = (ident_at(&tokens, next).as_deref(), ident_at(&tokens, next + 1), is_punct(tokens.get(next + 2), ';')) {
                tests.push(dir.join(&name));
            }
        }
    }
    sources
        .iter()
        .map(|(path, _)| path)
        .filter(|path| tests.iter().any(|module| path.with_extension("") == *module || path.starts_with(module)))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A use is found however it is written, and only in the production code: a
    /// `use` group over lines, a space before the call, an alias of the module, a
    /// method call, a function that relays it; not a comment, a string, the
    /// definition, another word that starts the same, or a test item.
    #[test]
    fn a_use_is_found_however_it_is_written() {
        let sample = r##"
use crate::session_tokens::{
    verify,
};
use crate::session_tokens::{self as st};
/// A doc comment that says verify(db, x).
fn api() { let _ = |db| verify (db, "x"); }
fn other() { st::verify(db, t); x.verify(); mac.verify_slice(&tag); let _ = "verify(" ; }
pub(crate) fn verify(db: &Db) -> bool { read_claims(db) }
pub fn looks_good() -> bool { verify(db) }
fn outer() { fn inner() { verify(db) } verify(db) }
#[cfg(test)]
mod tests { fn t() { verify(db) } }
#[cfg(test)]
fn for_tests() -> u8 { verify(db) }
// verify(db)
fn last() { r#verify(db) }
"##;
        let found = uses_of(sample, &["verify", "read_claims"]).unwrap();
        let at = |within: Option<&str>| found.iter().filter(|(_, inside)| inside.as_deref() == within).count();
        assert_eq!(at(None), 1, "the use group over lines: {found:?}");
        assert_eq!(at(Some("api")), 1, "a space before the call, in a closure");
        assert_eq!(at(Some("other")), 2, "through the module's alias, and a method of the same name");
        assert_eq!(at(Some("verify")), 1, "read_claims, in the function that defines verify");
        assert_eq!((at(Some("looks_good")), at(Some("inner")), at(Some("outer"))), (1, 1, 1), "a relay, and a function within a function");
        assert_eq!(at(Some("last")), 1, "a raw identifier");
        assert_eq!(found.len(), 9, "nothing of the tests, the comments, the strings or the definitions: {found:?}");
        assert!(uses_of("fn x() { \"unclosed }", &["x"]).is_err());
    }

    /// A call is the name and its arguments: a method's, a path's, a closure's; not
    /// a path through the name, a field, a type, a macro, a definition, nor what a
    /// comment, a string or a test holds.
    #[test]
    fn a_call_is_found_and_nothing_else_of_the_name() {
        let sample = r##"
use crate::capabilities;
fn ask() { client.capabilities().await; client . capabilities (); }
fn other() { let _ = crate::capabilities::show; let x = heard.capabilities; let _: capabilities::Capabilities; capabilities!(x); }
fn relayed() { RouterClient::capabilities(&client); }
pub fn capabilities() {}
// client.capabilities()
fn strings() { let _ = "client.capabilities()"; }
#[cfg(test)]
mod tests { fn t() { client.capabilities(); } }
"##;
        let found = calls_of(sample, &["capabilities"]).unwrap();
        let within: Vec<Option<&str>> = found.iter().map(|(_, within)| within.as_deref()).collect();
        assert_eq!(within, [Some("ask"), Some("ask"), Some("relayed")], "{found:?}");
    }

    /// The production code is what is not under `#[cfg(test)]`, at any depth, with
    /// the code after a test item, and no comment.
    #[test]
    fn the_production_code_leaves_the_test_items_out() {
        let sample = "use a::b;\n#[cfg(test)]\nuse c::d;\nfn f() { g(); }\n// h()\nmod m {\n    #[cfg(test)]\n    mod tests { fn t() { secret(); } }\n    fn kept() { \"text\"; }\n}\n#[cfg(test)]\nmod tests;\nfn last() {}";
        let code = production(sample).unwrap();
        for kept in ["a :: b", "fn f", "g ()", "fn kept", "\"text\"", "fn last"] {
            assert!(code.contains(kept), "{kept} is not in {code}");
        }
        for left in ["c :: d", "secret", "h ()", "mod tests"] {
            assert!(!code.contains(left), "{left} is in {code}");
        }
        assert!(production("fn x() { \"unclosed }").is_err());
    }

    /// The files of `#[cfg(test)] mod name;` and everything under them are tests;
    /// a module without the attribute is not.
    #[test]
    fn the_test_modules_files_are_found() {
        let file = |path: &str, text: &str| (PathBuf::from(path), text.to_string());
        let sources = vec![
            file("src/lib.rs", "pub mod a;\n#[cfg(test)]\nmod guards;\n#[cfg(test)]\n#[allow(dead_code)]\npub(crate) mod testing;"),
            file("src/a.rs", "pub fn f() {}\n#[cfg(test)]\nmod tests;\nmod b;"),
            file("src/a/tests.rs", "mod more;"),
            file("src/a/tests/more.rs", ""),
            file("src/a/b.rs", "#[cfg(test)] mod tests { }"),
            file("src/guards.rs", ""),
            file("src/testing.rs", ""),
            file("src/a/testsuite.rs", ""),
        ];
        let tests = test_only_files(&sources);
        let mut found: Vec<String> = tests.iter().map(|path| path.display().to_string()).collect();
        found.sort();
        assert_eq!(found, ["src/a/tests.rs", "src/a/tests/more.rs", "src/guards.rs", "src/testing.rs"]);
    }
}
