//! The tools a turn can call, a set that grows during the turn
//! (chat-features-2026-10-22.md K).
//!
//! Every definition and every guide line in the prompt costs a small model
//! its window, and most turns use a few reading and writing tools. The core
//! is given in full; the rest (`ToolSpec::defer`, and every MCP tool) is
//! named with one line in the system prompt, and its definition is loaded
//! when the model asks for it with `tool_search`, or calls it by name. A
//! loaded definition goes at the end of the list, so the definitions sent
//! before it keep their order, and a server's prompt cache, which matches from
//! the front, still holds up to them (llama-server). The set only grows: on
//! Anthropic a thinking block's signature holds only under the tools it was
//! made with, and the turn's replies from before a load go back without their
//! thoughts (`anthropic_compat::bind_blocks`). The set lives for the turn: the
//! next turn starts from the core again.
//!
//! The conversation, a task's child and the tests take the same set (the
//! conversation's and a child's are built once each, `for_turn`).

use super::*;

pub const TOOL_SEARCH_TOOL: &str = "tool_search";

/// Definitions one search loads at most.
pub const SEARCH_LIMIT: usize = 5;
/// The one line a deferred tool gets in the prompt.
pub const SUMMARY_CHARS: usize = 90;

#[derive(Debug, Clone, Default)]
pub struct ToolSet {
    /// What the model can call now: the core in the table's order, then
    /// what it loaded, in the order it did.
    pub loaded: Vec<ToolDef>,
    /// `loaded` as the request's `tools`.
    pub schema: Vec<Value>,
    /// Offered, not loaded yet.
    pub deferred: Vec<ToolDef>,
    /// What the loop knows of the tools by name (the lines a tool adds to the
    /// prompt when it is loaded).
    pub index: ToolIndex,
    /// What the app says of itself in the prompt.
    pub app: AppPrompt,
}

/// Whether an offered tool starts out deferred: an app's by its own say, a
/// built-in by its row, an MCP tool always (the servers' tools are the ones
/// that pile up).
pub fn starts_deferred(index: &ToolIndex, def: &ToolDef) -> bool {
    def.defer.unwrap_or_else(|| index.spec(&def.name).is_none_or(|spec| spec.defer))
}

impl ToolSet {
    /// The same, and the tools of the app that calls the chat after them.
    pub async fn for_turn_with(state: &ChatContext, models: Option<&TurnModels>, hosts: &HostToolSet) -> Self {
        let index = hosts.index();
        let mut offered = build_tool_definitions(state, models, &index).await;
        offered.extend(hosts.definitions());
        let mut set = Self::from_offered(offered, index);
        set.app = state.own.prompt();
        set
    }

    pub fn from_offered(offered: Vec<ToolDef>, index: ToolIndex) -> Self {
        let (deferred, mut loaded): (Vec<_>, Vec<_>) = offered.into_iter().partition(|def| starts_deferred(&index, def));
        // Nothing to load: no search for it.
        if deferred.is_empty() {
            loaded.retain(|def| def.name != TOOL_SEARCH_TOOL);
        }
        let schema = native_tool_schema(&loaded);
        Self { loaded, schema, deferred, index, app: AppPrompt::default() }
    }

    /// The tools `keep` keeps, loaded or not (a child's share of them).
    /// `tool_search` stays while something is left to load.
    pub fn retain(self, keep: impl Fn(&ToolDef) -> bool) -> Self {
        let offered = self.loaded.into_iter().chain(self.deferred).filter(|def| def.name == TOOL_SEARCH_TOOL || keep(def));
        let mut set = Self::from_offered(offered.collect(), self.index);
        set.app = self.app;
        set
    }

    pub fn loaded(&self) -> &[ToolDef] {
        &self.loaded
    }

    pub fn schema(&self) -> &[Value] {
        &self.schema
    }

    pub fn names(&self) -> Vec<String> {
        self.loaded.iter().map(|def| def.name.clone()).collect()
    }

    /// The deferred tools, as the system prompt names them: one line each,
    /// with how to load them. Empty when none is left.
    pub fn index_lines(&self) -> String {
        if self.deferred.is_empty() {
            return String::new();
        }
        let mut lines = format!(
            "- 次のツールは定義を省いています。使うときは {TOOL_SEARCH_TOOL} で読み込んでから呼んでください (名前で呼ぶと、その場で読み込まれ、次の呼び出しから使えます):\n"
        );
        for def in &self.deferred {
            lines.push_str(&format!("  - {}: {}\n", def.name, summary(&def.description)));
        }
        lines
    }

    /// Load `name` if it is waiting: its definition goes at the end.
    pub fn load(&mut self, name: &str) -> Option<&ToolDef> {
        let at = self.deferred.iter().position(|def| def.name == name)?;
        let def = self.deferred.remove(at);
        self.schema.extend(native_tool_schema(std::slice::from_ref(&def)));
        self.loaded.push(def);
        self.loaded.last()
    }

    /// Load the tools an assistant message already calls (the card answered
    /// before this turn): the request carries the call, so it carries the
    /// tool.
    pub fn load_called(&mut self, message: &Value) {
        for call in message.get("tool_calls").and_then(Value::as_array).into_iter().flatten() {
            if let Some(name) = call.pointer("/function/name").and_then(Value::as_str) {
                self.load(name);
            }
        }
    }

    /// Whether a call of `name` may run now. The model may name a tool it
    /// was not given (one a switch turned off, an old alias): that is an
    /// error it reads, not a call that runs (AR-61). A deferred tool named straight
    /// away is loaded, and the model is told to call again with its
    /// definition in hand (the arguments it guessed may not fit).
    pub fn check(&mut self, name: &str) -> Result<(), ToolError> {
        if self.loaded.iter().any(|def| def.name == name) {
            return Ok(());
        }
        if self.load(name).is_some() {
            return Err(ToolError::from(format!(
                "{name} の定義を読み込みました。このターンの次の呼び出しから使えます。定義の引数に合わせて、もう一度呼んでください。"
            )));
        }
        let mut message = format!("{name} は使えません。使える tools: {}", self.names().join(", "));
        if !self.deferred.is_empty() {
            let waiting = self.deferred.iter().map(|def| def.name.as_str()).collect::<Vec<_>>();
            message.push_str(&format!("。{TOOL_SEARCH_TOOL} で読み込めるツール: {}", waiting.join(", ")));
        }
        Err(ToolError::final_error(message))
    }

    /// `tool_search`: load what `query` names or describes, and say what
    /// each loaded tool is for (its guide lines come here, not in the
    /// system prompt, which stays as the turn began).
    pub fn search(&mut self, call: &ToolCall, step: usize) -> ToolResult {
        let query = field_str_any(&call.arguments, &["query", "name", "names"]).unwrap_or_default().to_string();
        let found = self.matches(&query);
        let already = query_words(&query)
            .into_iter()
            .filter(|word| self.loaded.iter().any(|def| def.name.eq_ignore_ascii_case(word)))
            .collect::<Vec<_>>();
        let mut lines = Vec::new();
        let mut names = Vec::new();
        let index = self.index.clone();
        for name in found {
            let Some(def) = self.load(&name) else { continue };
            lines.push(format!("- {}: {}", def.name, def.description));
            if let Some(spec) = index.spec(&def.name) {
                lines.extend(tool_guide_lines(&spec, &self.app).into_iter().map(|line| format!("  - {line}")));
            }
            names.push(name);
        }
        let content = if names.is_empty() {
            let waiting = self.deferred.iter().map(|def| def.name.as_str()).collect::<Vec<_>>();
            let mut text = format!("「{query}」に当てはまる、まだ読み込んでいないツールはありません。");
            if !already.is_empty() {
                text.push_str(&format!(" {} は既に使えます。", already.join(", ")));
            }
            if !waiting.is_empty() {
                text.push_str(&format!(" 読み込めるツール: {}", waiting.join(", ")));
            }
            text
        } else {
            format!("次のツールを読み込みました。このターンの次の呼び出しから使えます。\n{}", lines.join("\n"))
        };
        let mut result = ToolResult::ok(&call.name, &call.id, step, content);
        result.raw = Some(json!({"loaded": names}));
        result
    }

    /// The deferred tools `query` asks for, best first: the ones it names,
    /// else the ones whose name and description share its words, else (a
    /// phrase with no spaces, as Japanese is written) its two-letter pieces.
    pub fn matches(&self, query: &str) -> Vec<String> {
        let words = query_words(query);
        let named = self
            .deferred
            .iter()
            .filter(|def| words.iter().any(|word| def.name.eq_ignore_ascii_case(word)))
            .map(|def| def.name.clone())
            .collect::<Vec<_>>();
        if !named.is_empty() {
            return named;
        }
        let haystack = |def: &ToolDef| format!("{} {}", def.name, def.description).to_lowercase();
        let mut scored = self
            .deferred
            .iter()
            .enumerate()
            .map(|(at, def)| {
                let text = haystack(def);
                let by_words = words.iter().filter(|word| text.contains(word.as_str())).count() * 10;
                let by_pieces = pieces(query).iter().filter(|piece| text.contains(piece.as_str())).count();
                (by_words + by_pieces, at, def.name.clone())
            })
            .filter(|(score, _, _)| *score >= 2)
            .collect::<Vec<_>>();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        scored.into_iter().take(SEARCH_LIMIT).map(|(_, _, name)| name).collect()
    }
}

pub fn query_words(query: &str) -> Vec<String> {
    query
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '、' | '・' | '/'))
        .map(|word| word.trim().to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

/// The query's two-letter pieces that say something: a piece of kana only
/// (の・する・ます) is in every description.
pub fn pieces(query: &str) -> Vec<String> {
    let chars = query.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect::<Vec<_>>();
    let kana = |c: &char| ('\u{3040}'..='\u{309f}').contains(c);
    let mut out = chars
        .windows(2)
        .filter(|pair| !pair.iter().all(kana))
        .map(|pair| pair.iter().collect::<String>())
        .collect::<Vec<_>>();
    out.sort();
    out.dedup();
    out
}

/// A description's first sentence, cut to one line.
pub fn summary(description: &str) -> String {
    let first = description
        .split_inclusive(['。', '\n'])
        .next()
        .unwrap_or(description)
        .trim()
        .trim_end_matches('\n');
    trim_text(first, SUMMARY_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An app's tool says whether it starts deferred (`HostToolSpec::defer`), as
    /// the app's tools do when the turn is made.
    fn def(name: &str, description: &str) -> ToolDef {
        let deferred = name == "yt_dlp_download" || name.starts_with("mcp__");
        ToolDef { name: name.to_string(), description: description.to_string(), parameters: json!({"type": "object", "properties": {}}), defer: Some(deferred) }
    }

    fn call(name: &str, arguments: Value) -> ToolCall {
        ToolCall { id: "c1".to_string(), name: name.to_string(), arguments }
    }

    /// read_file is the core, yt_dlp_download is deferred, `mcp__s__t` is an
    /// MCP tool (deferred), and tool_search comes with them.
    fn set() -> ToolSet {
        ToolSet::from_offered(vec![
            def("read_file", "ファイルを読みます。"),
            def("yt_dlp_download", "yt-dlp で動画をダウンロードする確認待ち操作を作成します。"),
            def(TOOL_SEARCH_TOOL, "ツールの定義を読み込みます。"),
            def("mcp__s__issue", "GitHub の issue を作ります。"),
        ], ToolIndex::default())
    }

    #[test]
    fn the_core_is_loaded_and_the_rest_is_named() {
        let tools = set();
        assert_eq!(tools.names(), ["read_file", TOOL_SEARCH_TOOL]);
        let index = tools.index_lines();
        assert!(index.contains("  - yt_dlp_download: yt-dlp で動画をダウンロードする確認待ち操作を作成します。"), "{index}");
        assert!(index.contains("  - mcp__s__issue: GitHub の issue を作ります。"), "{index}");
        // Nothing deferred: no search either.
        let core = ToolSet::from_offered(vec![def("read_file", "x"), def(TOOL_SEARCH_TOOL, "y")], ToolIndex::default());
        assert_eq!(core.names(), ["read_file"]);
        assert_eq!(core.index_lines(), "");
    }

    /// A deferred tool called by name is loaded and the model is told to
    /// call again; one not offered at all is a final error that names what
    /// can be loaded.
    #[test]
    fn calling_a_deferred_tool_loads_it_and_asks_again() {
        let mut tools = set();
        let error = tools.check("yt_dlp_download").unwrap_err();
        assert_eq!(error.kind, Failure::Retryable, "{error}");
        assert!(error.contains("読み込みました"), "{error}");
        assert!(tools.check("yt_dlp_download").is_ok());
        let missing = tools.check("delete_everything").unwrap_err();
        assert_eq!(missing.kind, Failure::Final);
        assert!(missing.contains("delete_everything") && missing.contains("read_file") && missing.contains("mcp__s__issue"), "{missing}");
    }

    /// Loading puts the definition at the end: what was sent before keeps
    /// its place, so a cache matching from the front still holds.
    #[test]
    fn loading_appends_without_moving_the_rest() {
        let mut tools = set();
        let before = tools.schema().to_vec();
        let result = tools.search(&call(TOOL_SEARCH_TOOL, json!({"query": "動画をダウンロードしたい"})), 1);
        assert!(result.content.contains("yt_dlp_download"), "{}", result.content);
        assert_eq!(&tools.schema()[..before.len()], &before[..]);
        assert_eq!(tools.names().last().map(String::as_str), Some("yt_dlp_download"));
        assert!(!tools.index_lines().contains("yt_dlp_download"));
    }

    #[test]
    fn a_search_finds_by_name_and_by_words() {
        let mut tools = set();
        let by_name = tools.search(&call(TOOL_SEARCH_TOOL, json!({"query": "mcp__s__issue"})), 1);
        assert_eq!(by_name.raw.as_ref().unwrap()["loaded"], json!(["mcp__s__issue"]));
        let none = tools.search(&call(TOOL_SEARCH_TOOL, json!({"query": "天気"})), 2);
        assert!(none.content.contains("ありません") && none.content.contains("yt_dlp_download"), "{}", none.content);
        let again = tools.search(&call(TOOL_SEARCH_TOOL, json!({"query": "read_file"})), 3);
        assert!(again.content.contains("read_file は既に使えます"), "{}", again.content);
    }

    /// The card answered before the turn calls its tool: the turn loads it.
    #[test]
    fn a_call_in_the_request_loads_its_tool() {
        let mut tools = set();
        tools.load_called(&json!({"role": "assistant", "tool_calls": [{"id": "x", "function": {"name": "yt_dlp_download", "arguments": {}}}]}));
        assert!(tools.check("yt_dlp_download").is_ok());
    }

    /// A child keeps its share; the search stays only while there is
    /// something left to load.
    #[test]
    fn a_child_keeps_its_share() {
        let reads = set().retain(|def| def.name == "read_file");
        assert_eq!(reads.names(), ["read_file"]);
        assert_eq!(reads.index_lines(), "");
        let with_mcp = set().retain(|def| def.name != "yt_dlp_download");
        assert_eq!(with_mcp.names(), ["read_file", TOOL_SEARCH_TOOL]);
        assert!(with_mcp.index_lines().contains("mcp__s__issue"));
    }
}
