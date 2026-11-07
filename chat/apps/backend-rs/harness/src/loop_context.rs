//! What the loop runs with: the handles it is given (`ChatContext`), what it
//! keeps between calls (`ChatState`), and the traits by which the app that runs
//! it lends it what is the app's: the app's own tools (`OwnHosts`), the user's
//! storage for `run_code` (`CodeFiles`) and the conversion of a picture
//! (`ImageCopies`). Nothing here names a store, the tree or the pools: the
//! server makes them (`context.rs`, `server_ports.rs`) and the loop does not
//! know whose they are.

use super::*;

/// The loop's state, made once with the handles. A test makes its own.
pub struct ChatState {
    /// The cards that were run, for the turn that answers them (SC-56).
    pub operation_runs: Arc<OperationRuns>,
    /// The trace file, open while tracing is on.
    pub trace: TraceLog,
    /// The MCP servers as discovered.
    pub mcp: Arc<McpHost>,
    /// The apps that gave a turn tools, which run the cards of those tools
    /// when they are approved.
    pub hosts: HostRegistry,
    /// What the machine says: the web search, the MCP servers, the sandbox, the
    /// limits (`Deployment`).
    pub deployment: Arc<dyn Deployment>,
}

impl ChatState {
    /// The state of a loop on the machine `deployment` describes. The MCP
    /// connections are new; `with_mcp` shares some.
    pub fn new(deployment: Arc<dyn Deployment>) -> Self {
        Self { operation_runs: Arc::default(), trace: TraceLog::new(deployment.clone()), mcp: Arc::new(McpHost::new(deployment.clone())), hosts: HostRegistry::default(), deployment }
    }

    /// The same, over MCP connections that already exist (a router shares them
    /// between its turns).
    pub fn with_mcp(deployment: Arc<dyn Deployment>, mcp: Arc<McpHost>) -> Self {
        Self { mcp, ..Self::new(deployment) }
    }
}

impl Default for ChatState {
    fn default() -> Self {
        Self::new(Arc::new(FixedDeployment::default()))
    }
}

/// What the loop is given. Cloned where a turn moves to a task of its own.
#[derive(Clone)]
pub struct ChatContext {
    pub chat: Arc<ChatState>,
    pub settings: Arc<dyn CurrentSettings>,
    pub clients: ai_router_core::http::Clients,
    /// What the servers of the external APIs said of their models (`ChatCatalog`).
    pub llm_models: Arc<ChatCatalog>,
    /// What the machine offers the turn's tools (`Reachability`).
    pub liveness: Arc<dyn Reachability>,
    /// The cards waiting for a click (`PendingStore`).
    pub pending: Arc<dyn PendingStore>,
    /// The files of the conversations (`ChatFiles`).
    pub chat_files: Arc<dyn ChatFiles>,
    /// The app's own tools (`OwnHosts`).
    pub own: Arc<dyn OwnHosts>,
    /// The user's storage, for `run_code` (`CodeFiles`).
    pub code_files: Arc<dyn CodeFiles>,
    /// The copy of a picture a model is shown (`ImageCopies`).
    pub images: Arc<dyn ImageCopies>,
    /// AI-Router's web search for the turn's AI-Router token (`RouterSearch`):
    /// none where the app calls no AI-Router for it. Asked only when AI-Router
    /// said the token may use it (`search_way`).
    pub router_search: Option<Arc<dyn RouterSearch>>,
}

/// What the app that runs the loop says of itself in the prompt: who the
/// assistant is, and the rules that are the app's (how a file is named, what
/// the app's tools take). The harness's own lines say nothing of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPrompt {
    /// The first sentence: who the assistant is.
    pub identity: String,
    /// Lines (without their dash) put among the rules of the tools.
    pub rules: Vec<String>,
    /// Lines (without their dash) put with the warnings about untrusted data.
    pub cautions: Vec<String>,
    /// Lines (without their dash) put in the prompt of a task's child.
    pub child_rules: Vec<String>,
    /// Words that stand for the app's own in a tool's guide lines (`{name}` is
    /// replaced by the text), as the list of models of a conversion.
    pub substitutions: Vec<(String, String)>,
    /// What a model is told of the app's own check before a change under full
    /// access: how it finds out what it is about to change (ends with `、`).
    pub check_before_change: String,
    /// What a model is told of a sound an MCP server's result filed in the
    /// conversation, to say what can be done with it (`{reference}` is its name).
    pub filed_sound_hint: String,
    /// The same, for a picture.
    pub filed_image_hint: String,
    /// The `User-Agent` of the model's own HTTP requests.
    pub user_agent: String,
}

impl Default for AppPrompt {
    fn default() -> Self {
        Self {
            identity: "あなたはツールを使えるアシスタントです。".to_string(),
            rules: Vec::new(),
            cautions: Vec::new(),
            child_rules: Vec::new(),
            substitutions: Vec::new(),
            check_before_change: "削除・上書き・移動の前に、読むツールで対象を確かめ、".to_string(),
            filed_sound_hint: String::new(),
            filed_image_hint: String::new(),
            user_agent: "ai-chat/1".to_string(),
        }
    }
}

/// The turn an app's own tools are made for: who it is for, the rows it runs
/// on, the message its files go under, the language, the folder the screen has
/// open, and where a running tool tells its progress (a task's child has none).
pub struct HostTurn<'a> {
    pub uid: u32,
    pub models: &'a TurnModels,
    pub turn: Option<&'a TurnRecord>,
    pub language: language::Language,
    pub selected_parent_path: &'a str,
    pub progress: Option<mpsc::Sender<Value>>,
}

/// The tools of the app that runs the loop, which run in its process, in its
/// own name (the files of RAG-System, the media tools). The loop holds them as
/// it holds the tools of an app it only talks to, and asks this for what a
/// connection cannot say: the app built for the click on a card, and a call of
/// a tool by its name with no loop around it.
#[async_trait::async_trait]
pub trait OwnHosts: Send + Sync {
    /// The set of a turn: the app's own tools, then `callers`' (those of the
    /// app that calls the chat).
    fn set_for(&self, state: &ChatContext, turn: &HostTurn<'_>, callers: &HostToolSet) -> HostToolSet;

    /// The app that runs the cards of `id` for `uid`, built for the click.
    fn for_card(&self, state: &ChatContext, uid: u32, id: &str) -> Option<Arc<dyn HostTools>>;

    /// The rows of the app's own tools (`ToolIndex`), for what runs with no
    /// turn around it.
    fn index(&self) -> ToolIndex;

    /// The group `uid` belongs to for the cap on the runs of the model's code (`run_code`): the users
    /// of one group share a cap of their own, so a caller that names a new user for each run does not
    /// get past it. The users of the app of this server are not grouped.
    fn sandbox_group(&self, _uid: u32) -> Option<u32> {
        None
    }

    /// What the app says of itself in the prompt.
    fn prompt(&self) -> AppPrompt {
        AppPrompt::default()
    }

    /// A call of one of the app's own tools by its name, run as the loop runs
    /// it. `None` when `call` names none of them.
    async fn run_named(&self, state: &ChatContext, turn: &HostTurn<'_>, call: &ToolCall, step: usize) -> Option<Result<ToolResult, ToolError>>;
}

/// A file of the user's storage the sandbox is given a copy of.
pub struct CodeInput {
    pub name: String,
    pub size: u64,
    /// Where the bytes lie, as the storage's backend opened it.
    pub path: PathBuf,
    /// What keeps the file open until its bytes are read.
    pub held: Option<Box<dyn std::any::Any + Send + Sync>>,
}

/// What `run_code` asks of the user's storage: a file read as `read_file`
/// reads it (the same resolution, the same access check), and the save of what
/// a run made into a folder. The sandbox itself is the harness's.
#[async_trait::async_trait]
pub trait CodeFiles: Send + Sync {
    /// The file `target` of the storage, for `uid`.
    async fn open_input(&self, state: &ChatContext, uid: u32, target: &str) -> Result<CodeInput, String>;

    /// Whether `uid` may save files named `names` into the folder
    /// `parent_path`, and that none of them is there already.
    async fn check_save(&self, state: &ChatContext, uid: u32, parent_path: &str, names: &[String]) -> Result<(), String>;

    /// Saves the conversation's files `files` (rows of what `run_code` kept:
    /// `id`, `name`) into the folder, as `uid`. The rows of what was saved.
    async fn save(&self, state: &ChatContext, uid: u32, parent_path: &str, files: &[Value]) -> Result<Vec<Value>, String>;
}

/// The conversion of a picture into what a model is shown: decoded and
/// encoded again by a converter, never as it was stored (SC-25).
#[async_trait::async_trait]
pub trait ImageCopies: Send + Sync {
    /// A copy of the image `bytes` of type `mime`.
    async fn copy_bytes(&self, bytes: Vec<u8>, mime: &str) -> Result<ImageCopy, String>;

    /// A small copy of a picture fetched from the web as WebP; `coder` is what
    /// its bytes are (`sniffed_coder`).
    async fn copy_thumbnail(&self, bytes: Vec<u8>, coder: &'static str) -> Result<ImageCopy, String>;
}
