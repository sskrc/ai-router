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
}

impl ToolIndex {
    /// The index of the table and of `own`, the rows of the apps of the
    /// process, in the order they are offered.
    pub fn new(own: Vec<ToolSpec>) -> Self {
        Self { own: Arc::new(own) }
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
        assert!(bare.spec("read_file").is_none() && !bare.is_builtin_name("read_file"));
        let app = ToolIndex::new(vec![row("read_file", ToolClass::Read), row("edit_file", ToolClass::EditText)]);
        assert_eq!(app.class("read_file"), Some(ToolClass::Read));
        assert!(app.is_builtin_name("edit_file") && !app.is_builtin_name("nothing"));
        // The apps' rows come first, then the table's.
        let names = app.specs().into_iter().map(|spec| spec.name).collect::<Vec<_>>();
        assert_eq!(&names[..2], ["read_file", "edit_file"]);
        assert!(names.contains(&"run_code"));
        // What asks first is read off the classes.
        assert!(app.asking_first().contains(&"edit_file") && !app.asking_first().contains(&"read_file"));
    }
}
