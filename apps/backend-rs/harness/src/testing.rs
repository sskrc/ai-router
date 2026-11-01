//! A `ChatContext` of a test's own, with nothing of a server behind it: the
//! settings in memory, the cards and the conversation's files kept in maps, no
//! tools of an app, nothing of the user's storage, everything answering. The
//! harness's own tests run on it, and so can the tests of an app that want the
//! loop without its server.

use super::*;
use rag_core::settings::{Environment, Settings, SettingsLayer};
use std::sync::Mutex;

/// The settings now, held in memory and changed by a test.
pub struct MemorySettings {
    environment: Environment,
    layer: Mutex<SettingsLayer>,
}

impl MemorySettings {
    pub fn new() -> Self {
        Self { environment: Environment::default(), layer: Mutex::new(SettingsLayer::default()) }
    }

    /// Changes what is saved, as the admin saving the settings does.
    pub fn edit(&self, change: impl FnOnce(&mut SettingsLayer)) {
        change(&mut self.layer.lock().unwrap());
    }
}

impl Default for MemorySettings {
    fn default() -> Self {
        Self::new()
    }
}

impl CurrentSettings for MemorySettings {
    fn current(&self) -> Arc<Settings> {
        Arc::new(self.environment.resolve(&self.layer.lock().unwrap()))
    }
}

/// A card kept: whose it is, the conversation it is tied to, and the card.
type KeptCard = (u32, Option<String>, Value);

/// The cards waiting for a click, in a map.
#[derive(Default)]
pub struct MemoryPending {
    cards: Mutex<HashMap<String, KeptCard>>,
}

impl PendingStore for MemoryPending {
    fn put(&self, operation_id: &str, owner_uid: u32, session_id: Option<&str>, operation: &Value, _: i64, _: i64) -> Result<(), String> {
        self.cards.lock().unwrap().insert(operation_id.to_string(), (owner_uid, session_id.map(str::to_string), operation.clone()));
        Ok(())
    }

    fn take(&self, operation_id: &str, owner_uid: u32, _: i64) -> Result<PendingTake, String> {
        let mut cards = self.cards.lock().unwrap();
        match cards.get(operation_id) {
            None => Ok(PendingTake::Missing),
            Some((owner, _, _)) if *owner != owner_uid => Ok(PendingTake::Forbidden),
            Some(_) => {
                let (_, session_id, operation) = cards.remove(operation_id).unwrap();
                Ok(PendingTake::Found { operation, session_id })
            }
        }
    }
}

/// A row of a conversation kept: the conversation, the message it is filed
/// under, whose it is, the row and who made it.
type KeptFile = (String, String, u32, FileRow, Maker);

/// The files of the conversations, in a map: the bytes and the rows a tool
/// made, by conversation.
#[derive(Default)]
pub struct MemoryFiles {
    lists: std::sync::atomic::AtomicUsize,
    rows: Mutex<Vec<KeptFile>>,
    bytes: Mutex<HashMap<(String, String), Vec<u8>>>,
}

impl MemoryFiles {
    /// A file the user attached to the conversation `session_id`.
    pub fn attach(&self, uid: u32, session_id: &str, id: &str, name: &str, mime: &str, bytes: &[u8]) {
        let row = FileRow { id: id.to_string(), name: name.to_string(), mime: mime.to_string(), kind: "document".to_string(), size: bytes.len() as i64 };
        self.rows.lock().unwrap().push((session_id.to_string(), String::new(), uid, row, Maker::User));
        self.bytes.lock().unwrap().insert((session_id.to_string(), id.to_string()), bytes.to_vec());
    }

    /// The bytes filed under `id` in the conversation.
    pub fn bytes_of(&self, session_id: &str, id: &str) -> Option<Vec<u8>> {
        self.bytes.lock().unwrap().get(&(session_id.to_string(), id.to_string())).cloned()
    }

    /// How many times the conversation's files were listed.
    pub fn lists(&self) -> usize {
        self.lists.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// How many rows tools filed.
    pub fn made(&self) -> usize {
        self.rows.lock().unwrap().iter().filter(|row| row.4 == Maker::Assistant).count()
    }
}

#[async_trait::async_trait]
impl ChatFiles for MemoryFiles {
    fn find(&self, uid: u32, id: &str) -> Result<Option<(String, FileRow)>, String> {
        Ok(self.rows.lock().unwrap().iter().find(|row| row.2 == uid && row.3.id == id).map(|row| (row.0.clone(), row.3.clone())))
    }

    fn list(&self, uid: u32, session_id: &str) -> Result<Vec<ListedFile>, String> {
        self.lists.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(self
            .rows
            .lock()
            .unwrap()
            .iter()
            .rev()
            .filter(|row| row.0 == session_id && row.2 == uid)
            .map(|row| ListedFile { row: row.3.clone(), made_by: row.4 })
            .collect())
    }

    fn path_of(&self, _: &str, _: &str) -> Option<PathBuf> {
        None
    }

    fn staged(&self, _: u32, _: &str) -> Option<StagedFile> {
        None
    }

    async fn write_bytes(&self, session_id: &str, id: &str, bytes: &[u8]) -> bool {
        self.bytes.lock().unwrap().insert((session_id.to_string(), id.to_string()), bytes.to_vec());
        true
    }

    fn append(&self, message_id: &str, id: Option<&str>, kind: &str, name: &str, mime: &str, size: i64) -> Result<String, String> {
        let id = id.map(str::to_string).unwrap_or_else(|| Uuid::new_v4().to_string());
        let row = FileRow { id: id.clone(), name: name.to_string(), mime: mime.to_string(), kind: kind.to_string(), size };
        self.rows.lock().unwrap().push((message_id.to_string(), message_id.to_string(), 0, row, Maker::Assistant));
        Ok(id)
    }
}

/// Every server answers.
#[derive(Default)]
pub struct AllUp {
    pub deployment: FixedDeployment,
}

impl rag_core::row_choice::RowLiveness for AllUp {
    fn answers(&self, _: &str, _: &str) -> bool {
        true
    }
}

impl Reachability for AllUp {
    fn deployment(&self) -> &dyn Deployment {
        &self.deployment
    }

    fn music_capabilities(&self, _: &str, _: &str) -> Option<rag_core::ai_service_client::music::MusicCapabilities> {
        None
    }
}

/// An app with no tools of its own, no storage and no converter.
pub struct NoApp;

#[async_trait::async_trait]
impl OwnHosts for NoApp {
    fn set_for(&self, _: &ChatContext, _: &HostTurn<'_>, callers: &HostToolSet) -> HostToolSet {
        callers.clone()
    }

    fn for_card(&self, _: &ChatContext, _: u32, _: &str) -> Option<Arc<dyn HostTools>> {
        None
    }

    fn index(&self) -> ToolIndex {
        ToolIndex::default()
    }

    async fn run_named(&self, _: &ChatContext, _: &HostTurn<'_>, _: &ToolCall, _: usize) -> Option<Result<ToolResult, ToolError>> {
        None
    }
}

#[async_trait::async_trait]
impl CodeFiles for NoApp {
    async fn open_input(&self, _: &ChatContext, _: u32, target: &str) -> Result<CodeInput, String> {
        Err(format!("{target} は読めません (この呼び手には保存先がありません)"))
    }

    async fn check_save(&self, _: &ChatContext, _: u32, _: &str, _: &[String]) -> Result<(), String> {
        Err("この呼び手には保存先がありません".to_string())
    }

    async fn save(&self, _: &ChatContext, _: u32, _: &str, _: &[Value]) -> Result<Vec<Value>, String> {
        Err("この呼び手には保存先がありません".to_string())
    }
}

#[async_trait::async_trait]
impl ImageCopies for NoApp {
    async fn copy_bytes(&self, bytes: Vec<u8>, _: &str) -> Result<ImageCopy, String> {
        Ok(ImageCopy { bytes, mime: "image/jpeg" })
    }

    async fn copy_thumbnail(&self, bytes: Vec<u8>, _: &'static str) -> Result<ImageCopy, String> {
        Ok(ImageCopy { bytes, mime: "image/webp" })
    }
}

/// The loop's handles over nothing: what a test of the loop alone runs with.
/// The settings it changes, and the maps it reads back, are given too.
pub struct TestChat {
    pub context: ChatContext,
    pub settings: Arc<MemorySettings>,
    pub pending: Arc<MemoryPending>,
    pub files: Arc<MemoryFiles>,
}

pub fn test_chat() -> TestChat {
    let settings = Arc::new(MemorySettings::new());
    let pending = Arc::new(MemoryPending::default());
    let files = Arc::new(MemoryFiles::default());
    let context = ChatContext {
        chat: Default::default(),
        settings: settings.clone(),
        clients: rag_core::http::Clients::new(None).unwrap(),
        llm_models: Default::default(),
        llm_slots: Default::default(),
        row_choice: Default::default(),
        liveness: Arc::new(AllUp::default()),
        pending: pending.clone(),
        chat_files: files.clone(),
        own: Arc::new(NoApp),
        code_files: Arc::new(NoApp),
        images: Arc::new(NoApp),
    };
    TestChat { context, settings, pending, files }
}

/// The files' tools of an app of the process, made up for the loop's tests: the
/// reads answer at once, a write of `/` fails as writing a folder does, and
/// the app keeps nothing. What the loop knows of such an app is its rows
/// (`files_rows`: the class of each tool, what a call changes), as it knows
/// the rows of the router's own tools.
pub struct FakeFiles;

const FILE_READS: [&str; 5] = ["list_files", "search_files", "read_file", "grep_files", "search_rag"];

/// The rows of `FakeFiles`' tools, reads first.
pub fn files_rows() -> Vec<ToolSpec> {
    use rag_core::tool_policy::ToolProvider as P;
    fn target_of(args: &Value) -> Option<String> {
        ["target", "path"].iter().find_map(|key| args.get(key).and_then(Value::as_str)).map(str::to_string)
    }
    let read = |name: &'static str, definition: fn(&Offer) -> ToolDef| row(name, P::Files, ToolClass::Read, Switch::ALWAYS, definition, Detail::Args(&[]), Sources::Dropped);
    let mut rows = vec![
        read("list_files", |_| tool_def("list_files", "d", json!({"type": "object", "properties": {}}))),
        read("search_files", |_| tool_def("search_files", "d", json!({"type": "object", "properties": {}}))),
        read("read_file", |_| tool_def("read_file", "d", json!({"type": "object", "properties": {}}))),
        read("grep_files", |_| tool_def("grep_files", "d", json!({"type": "object", "properties": {}}))),
        read("search_rag", |_| tool_def("search_rag", "d", json!({"type": "object", "properties": {}}))),
    ];
    for name in ["write_file", "edit_file_replace", "edit_file_lines"] {
        let definition: fn(&Offer) -> ToolDef = match name {
            "write_file" => |_| tool_def("write_file", "d", json!({"type": "object", "properties": {}})),
            "edit_file_replace" => |_| tool_def("edit_file_replace", "d", json!({"type": "object", "properties": {}})),
            _ => |_| tool_def("edit_file_lines", "d", json!({"type": "object", "properties": {}})),
        };
        rows.push(ToolSpec { target: Some(target_of), body: &["content", "replace"], ..row(name, P::Files, ToolClass::EditText, Switch::ALWAYS, definition, Detail::Args(&[]), Sources::Dropped) });
    }
    rows.push(ToolSpec { target: Some(target_of), ..row("delete_file", P::Files, ToolClass::ChangeFiles, Switch::ALWAYS, |_| tool_def("delete_file", "d", json!({"type": "object", "properties": {}})), Detail::Args(&[]), Sources::Dropped) });
    rows
}

#[async_trait::async_trait]
impl HostTools for FakeFiles {
    fn id(&self) -> &str {
        "fs"
    }

    fn in_process(&self) -> bool {
        true
    }

    fn tools(&self) -> Vec<HostToolSpec> {
        files_rows()
            .iter()
            .map(|spec| {
                let changes = spec.class.asks_first();
                HostToolSpec { reads: !changes, approval: if changes { HostApproval::Always } else { HostApproval::None }, preview: changes, ..HostToolSpec::new(spec.name, "d", json!({"type": "object", "properties": {}})) }
            })
            .collect()
    }

    async fn call(&self, call: HostToolCall) -> HostToolOutcome {
        if FILE_READS.contains(&call.name.as_str()) {
            return HostToolOutcome::done(format!("{} の結果", call.name));
        }
        let target = call.arguments.get("target").and_then(Value::as_str).unwrap_or("");
        if target.trim_matches('/').is_empty() {
            return HostToolOutcome::failed(format!("{target} はフォルダです。"), true);
        }
        HostToolOutcome::done("ok")
    }
}

/// A set of tools with `FakeFiles` as the app of the process.
pub fn files_hosts() -> HostToolSet {
    HostToolSet::default().with_own(Arc::new(FakeFiles), files_rows()).expect("the files' tools have names of their own")
}

/// An app of the process whose tools are `FakeFiles`': the one that runs the
/// cards of its tools after their click.
pub struct FilesApp;

#[async_trait::async_trait]
impl OwnHosts for FilesApp {
    fn set_for(&self, _: &ChatContext, _: &HostTurn<'_>, callers: &HostToolSet) -> HostToolSet {
        callers.with_own(Arc::new(FakeFiles), files_rows()).unwrap_or_else(|_| callers.clone())
    }

    fn for_card(&self, _: &ChatContext, _: u32, id: &str) -> Option<Arc<dyn HostTools>> {
        (id == "fs").then(|| Arc::new(FakeFiles) as Arc<dyn HostTools>)
    }

    fn index(&self) -> ToolIndex {
        ToolIndex::new(files_rows())
    }

    async fn run_named(&self, _: &ChatContext, _: &HostTurn<'_>, call: &ToolCall, step: usize) -> Option<Result<ToolResult, ToolError>> {
        FILE_READS.contains(&call.name.as_str()).then(|| Ok(ToolResult::ok(&call.name, &call.id, step, format!("{} の結果", call.name))))
    }
}

/// `test_chat` with the app of `FakeFiles` as the app that runs the loop.
pub fn test_chat_with_files() -> TestChat {
    let mut chat = test_chat();
    chat.context.own = Arc::new(FilesApp);
    chat
}
