//! What the loop knows of each tool by its name: the facts of a row
//! (`ToolSpec`: its class, the arguments that carry a body, the lines it adds
//! to the prompt, how its running call is told, what becomes of its sources).
//!
//! The harness's own tools are a table of its own (`Tool`). The tools of an
//! app that runs in the same process (the files', the media's) bring their
//! rows when the turn's set is made (`HostToolSet::with_own`), and a turn keeps
//! them in this index. A tool of an app that is only talked to has no row: the
//! loop knows of it what its `HostToolSpec` says.

use super::*;

/// The rows a turn knows, by tool name. Cheap to clone: one is made with the
/// turn's set, and kept by the turn's state.
#[derive(Clone, Default)]
pub struct ToolIndex {
    pub own: Arc<Vec<ToolSpec>>,
    /// The tools of the apps that are only talked to, which say what they
    /// change (`HostToolSpec::target_args`): the ledger of work left undone
    /// follows them by it.
    pub tracked: Arc<Vec<TrackedTool>>,
}

/// What a tool of an app says of what its calls change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedTool {
    pub name: String,
    pub target_args: Vec<String>,
    pub family: Option<String>,
}

impl ToolIndex {
    /// The index of the table and of `own`, the rows of the apps of the
    /// process, in the order they are offered.
    pub fn new(own: Vec<ToolSpec>) -> Self {
        Self { own: Arc::new(own), tracked: Arc::default() }
    }

    /// This index, following the tools of the apps that name what they change.
    pub fn with_tracked<'a>(mut self, specs: impl IntoIterator<Item = &'a HostToolSpec>) -> Self {
        let tracked = specs
            .into_iter()
            .filter(|spec| !spec.target_args.is_empty())
            .map(|spec| TrackedTool { name: spec.name.clone(), target_args: spec.target_args.clone(), family: spec.family.clone() })
            .collect();
        self.tracked = Arc::new(tracked);
        self
    }

    /// The tracked tool called `name`.
    pub fn tracked_tool(&self, name: &str) -> Option<&TrackedTool> {
        self.tracked.iter().find(|tool| tool.name == name)
    }

    /// The facts of the tool called `name`, wherever its row is.
    pub fn spec(&self, name: &str) -> Option<ToolSpec> {
        Tool::named(name).map(Tool::spec).or_else(|| self.own.iter().find(|spec| spec.name == name).cloned())
    }

    /// What a tool does with what the user can see (`ToolClass`).
    pub fn class(&self, name: &str) -> Option<ToolClass> {
        self.spec(name).map(|spec| spec.class)
    }

    /// Whether `name` is a tool of the harness or of an app of the process.
    pub fn is_builtin_name(&self, name: &str) -> bool {
        self.spec(name).is_some()
    }

    /// Every row, the apps' first, then the table's.
    pub fn specs(&self) -> Vec<ToolSpec> {
        self.own.iter().cloned().chain(Tool::ALL.iter().map(|tool| tool.spec())).collect()
    }

    /// The tools that ask first, for the prompt's sentence about cards.
    pub fn asking_first(&self) -> Vec<&'static str> {
        self.specs().into_iter().filter(|spec| spec.class.asks_first()).map(|spec| spec.name).collect()
    }

    /// Arguments that carry what a call writes rather than where
    /// (`ToolSpec::body`). A retry that only rewrites the body fails the same
    /// way, so the loop guard's signature leaves them out.
    pub fn body_arguments(&self, tool: &str) -> &'static [&'static str] {
        self.spec(tool).map_or(&[], |spec| spec.body)
    }
}

impl std::fmt::Debug for ToolIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.own.iter().map(|spec| spec.name)).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &'static str, class: ToolClass) -> ToolSpec {
        ToolSpec { name, ..Tool::TodoWrite.spec() }.with_class(class)
    }

    impl ToolSpec {
        fn with_class(mut self, class: ToolClass) -> Self {
            self.class = class;
            self
        }
    }

    /// The loop knows the table's tools without any app, and an app's by the
    /// rows its set was given; a name nobody offers has no row.
    #[test]
    fn a_row_is_the_tables_or_an_apps_and_otherwise_none() {
        let bare = ToolIndex::default();
        assert_eq!(bare.class("run_code"), Some(ToolClass::Code));
        assert!(bare.spec("look_up").is_none() && !bare.is_builtin_name("look_up"));
        let app = ToolIndex::new(vec![row("look_up", ToolClass::Read), row("change_it", ToolClass::EditText)]);
        assert_eq!(app.class("look_up"), Some(ToolClass::Read));
        assert!(app.is_builtin_name("change_it") && !app.is_builtin_name("nothing"));
        // The apps' rows come first, then the table's.
        let names = app.specs().into_iter().map(|spec| spec.name).collect::<Vec<_>>();
        assert_eq!(&names[..2], ["look_up", "change_it"]);
        assert!(names.contains(&"run_code"));
        // What asks first is read off the classes.
        assert!(app.asking_first().contains(&"change_it") && !app.asking_first().contains(&"look_up"));
    }
}
