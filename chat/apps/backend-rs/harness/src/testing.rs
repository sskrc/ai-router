//! A `ChatContext` of a test's own, with nothing of a server behind it: the
//! settings in memory, the cards and the conversation's files kept in maps, no
//! tools of an app, nothing of the user's storage, everything answering. The
//! harness's own tests run on it, and so can the tests of an app that want the
//! loop without its server.

use super::*;
use std::sync::Mutex;

/// The settings now, held in memory and changed by a test.
pub struct MemorySettings {
    layer: Mutex<TurnSettingsLayer>,
}

impl MemorySettings {
    pub fn new() -> Self {
        Self { layer: Mutex::new(TurnSettingsLayer::default()) }
    }

    /// Changes what is saved, as the admin saving the settings does.
    pub fn edit(&self, change: impl FnOnce(&mut TurnSettingsLayer)) {
        change(&mut self.layer.lock().unwrap());
    }
}

impl Default for MemorySettings {
    fn default() -> Self {
        Self::new()
    }
}

impl CurrentSettings for MemorySettings {
    fn current(&self) -> Arc<TurnSettings> {
        Arc::new(self.layer.lock().unwrap().resolve())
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
    /// Where the bytes are also kept as files, for the tools that read a path.
    dir: Mutex<Option<PathBuf>>,
}

impl Drop for MemoryFiles {
    fn drop(&mut self) {
        if let Some(dir) = self.dir.lock().unwrap().take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

impl MemoryFiles {
    /// The path the bytes filed under `id` are kept at, made when asked.
    fn place(&self, session_id: &str, id: &str) -> PathBuf {
        let mut dir = self.dir.lock().unwrap();
        let root = dir.get_or_insert_with(|| {
            let root = std::env::temp_dir().join(format!("ai-chat-memory-files-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&root).expect("a directory for the files");
            root
        });
        let folder = root.join(session_id);
        std::fs::create_dir_all(&folder).expect("a directory for the conversation");
        folder.join(id)
    }

    /// A file a tool made in the conversation `session_id`, for `uid`.
    pub fn make(&self, uid: u32, session_id: &str, id: &str, name: &str, mime: &str, bytes: &[u8]) {
        let row = FileRow { id: id.to_string(), name: name.to_string(), mime: mime.to_string(), kind: if mime.starts_with("image/") { "image" } else { "document" }.to_string(), size: bytes.len() as i64 };
        self.rows.lock().unwrap().push((session_id.to_string(), String::new(), uid, row, Maker::Assistant));
        self.bytes.lock().unwrap().insert((session_id.to_string(), id.to_string()), bytes.to_vec());
        let _ = std::fs::write(self.place(session_id, id), bytes);
    }

    /// A file the user attached to the conversation `session_id`.
    pub fn attach(&self, uid: u32, session_id: &str, id: &str, name: &str, mime: &str, bytes: &[u8]) {
        let _ = std::fs::write(self.place(session_id, id), bytes);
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

    fn path_of(&self, session_id: &str, id: &str) -> Option<PathBuf> {
        let path = self.place(session_id, id);
        path.is_file().then_some(path)
    }

    fn staged(&self, _: u32, _: &str) -> Option<StagedFile> {
        None
    }

    async fn write_bytes(&self, session_id: &str, id: &str, bytes: &[u8]) -> bool {
        self.bytes.lock().unwrap().insert((session_id.to_string(), id.to_string()), bytes.to_vec());
        let _ = std::fs::write(self.place(session_id, id), bytes);
        true
    }

    fn append(&self, message_id: &str, id: Option<&str>, kind: &str, name: &str, mime: &str, size: i64) -> Result<String, String> {
        let id = id.map(str::to_string).unwrap_or_else(|| Uuid::new_v4().to_string());
        let row = FileRow { id: id.clone(), name: name.to_string(), mime: mime.to_string(), kind: kind.to_string(), size };
        self.rows.lock().unwrap().push((message_id.to_string(), message_id.to_string(), 0, row, Maker::Assistant));
        Ok(id)
    }
}

/// The machine of a test: the deployment it says.
#[derive(Default)]
pub struct AllUp {
    pub deployment: FixedDeployment,
}

impl Reachability for AllUp {
    fn deployment(&self) -> &dyn Deployment {
        &self.deployment
    }
}

/// A row as a call reads it: `model` of `provider` at `url`, nothing else said.
pub fn wire_row(id: &str, provider: llm_wire::llm::LlmProvider, url: &str, model: &str) -> llm_wire::llm::LlmRow {
    llm_wire::llm::LlmRow {
        id: id.to_string(),
        provider,
        url: url.to_string(),
        api_key: None,
        model: model.to_string(),
        temperature: None,
        context_length: None,
        images: None,
        thinking: None,
        thinking_level: None,
        thinking_levels: Vec::new(),
        thinking_wire: None,
    }
}

/// The models of an external API's connection (`test`, or `connection`), from
/// the fields a test writes of each: `service` (`openai`, `anthropic`), `url`,
/// `model`, and as it likes `id` (its name, else the model; the row's key is
/// `test/<id>`), `connection`, `label`, `api_key`, `temperature`,
/// `context_length`, `images`, `thinking`, `thinking_level`, `thinking_levels`
/// and `confirm_reads` (else no).
pub fn rows_of(spec: Value) -> Vec<ModelRow> {
    spec.as_array()
        .expect("rows are an array")
        .iter()
        .map(|row| {
            let text = |key: &str| row.get(key).and_then(Value::as_str).map(str::to_string);
            fn parsed<T: serde::de::DeserializeOwned>(row: &Value, key: &str) -> Option<T> {
                row.get(key).cloned().map(|value| serde_json::from_value(value).expect("a value of the field"))
            }
            let model = text("model").expect("a row has a model");
            let provider = llm_wire::llm::LlmProvider::of(&text("service").expect("a row has a service")).expect("a family of the wire");
            let name = text("id").unwrap_or_else(|| model.clone());
            let mut wire = wire_row(&name, provider, &text("url").expect("a row has a url"), &model);
            wire.api_key = text("api_key");
            wire.temperature = row.get("temperature").and_then(Value::as_f64);
            wire.context_length = row.get("context_length").and_then(Value::as_u64);
            wire.images = row.get("images").and_then(Value::as_bool);
            wire.thinking = parsed(row, "thinking");
            wire.thinking_level = parsed(row, "thinking_level");
            wire.thinking_levels = ai_contract::thinking::offered_levels(parsed(row, "thinking_levels").unwrap_or_default());
            let connection = text("connection").unwrap_or_else(|| "test".to_string());
            let mut made = ModelRow::direct(&connection, &name, wire, row.get("confirm_reads").and_then(Value::as_bool).unwrap_or(false));
            if let Some(label) = text("label") {
                made.label = label;
            }
            made
        })
        .collect()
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

/// A converter that has no program: a picture (it starts as a PNG does) comes
/// back as a "JPEG" (the marks of one in front of its bytes), and what is not a
/// picture is refused, as the real converter refuses it.
pub struct FakeImages;

#[async_trait::async_trait]
impl ImageCopies for FakeImages {
    async fn copy_bytes(&self, bytes: Vec<u8>, _: &str) -> Result<ImageCopy, String> {
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || !bytes.windows(4).any(|window| window == b"IHDR") {
            return Err("not a picture".to_string());
        }
        let mut copy = vec![0xFF, 0xD8, 0xFF];
        copy.extend(bytes);
        Ok(ImageCopy { bytes: copy, mime: "image/jpeg" })
    }

    async fn copy_thumbnail(&self, bytes: Vec<u8>, _: &'static str) -> Result<ImageCopy, String> {
        Ok(ImageCopy { bytes, mime: "image/webp" })
    }
}

/// The loop's handles over nothing: what a test of the loop alone runs with.
/// The settings it changes, and the maps it reads back, are given too.
pub struct TestChat {
    pub context: ChatContext,
    pub liveness: Arc<AllUp>,
    pub settings: Arc<MemorySettings>,
    pub pending: Arc<MemoryPending>,
    pub files: Arc<MemoryFiles>,
}

pub fn test_chat() -> TestChat {
    let settings = Arc::new(MemorySettings::new());
    let pending = Arc::new(MemoryPending::default());
    let files = Arc::new(MemoryFiles::default());
    let liveness = Arc::new(AllUp::default());
    let context = ChatContext {
        chat: Default::default(),
        settings: settings.clone(),
        clients: ai_chat_base::http::Clients::new().unwrap(),
        llm_models: Default::default(),
        liveness: liveness.clone(),
        pending: pending.clone(),
        chat_files: files.clone(),
        own: Arc::new(NoApp),
        code_files: Arc::new(NoApp),
        images: Arc::new(NoApp),
        router_search: None,
    };
    TestChat { context, liveness, settings, pending, files }
}

/// The files' tools of an app of the process, made up for the loop's tests: the
/// reads answer at once, a write of `/` fails as writing a folder does, and
/// the app keeps nothing. What the loop knows of such an app is its rows
/// (`files_rows`: the class of each tool, what a call changes), as it knows
/// the rows of the router's own tools.
pub struct FakeFiles;

const FILE_READS: [&str; 5] = ["list_files", "search_files", "read_file", "grep_files", "search_rag"];

/// The rows of `FakeFiles`' tools, reads first. They are filed under
/// `builtin:media`, the provider of the server's own tools that read the files a
/// user has (`media_transcript`): the chat has no provider of an app's files
/// (G10 of chat-product-split-2026-11-07.md), and the loop's tests do not read it.
pub fn files_rows() -> Vec<ToolSpec> {
    const FILED_UNDER: ai_host_contract::tool_policy::ToolProvider = ai_host_contract::tool_policy::ToolProvider::Media;
    fn target_of(args: &Value) -> Option<String> {
        ["target", "path"].iter().find_map(|key| args.get(key).and_then(Value::as_str)).map(str::to_string)
    }
    let read = |name: &'static str, definition: fn(&Offer) -> ToolDef| row(name, FILED_UNDER, ToolClass::Read, Switch::ALWAYS, definition, Detail::Args(&[]), Sources::Dropped);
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
        rows.push(ToolSpec { target: Some(target_of), body: &["content", "replace"], ..row(name, FILED_UNDER, ToolClass::EditText, Switch::ALWAYS, definition, Detail::Args(&[]), Sources::Dropped) });
    }
    rows.push(ToolSpec { target: Some(target_of), ..row("delete_file", FILED_UNDER, ToolClass::ChangeFiles, Switch::ALWAYS, |_| tool_def("delete_file", "d", json!({"type": "object", "properties": {}})), Detail::Args(&[]), Sources::Dropped) });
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
                // A tool that writes a file's text says so, as an app of the files would.
                let drafts = spec.class == ToolClass::EditText;
                HostToolSpec { reads: !changes, approval: if changes { HostApproval::Always } else { HostApproval::None }, preview: changes, drafts, ..HostToolSpec::new(spec.name, "d", json!({"type": "object", "properties": {}})) }
            })
            .collect()
    }

    async fn call(&self, call: HostToolCall) -> HostToolOutcome {
        let target = call.arguments.get("target").and_then(Value::as_str).unwrap_or("");
        if call.name == "read_file" && target.contains("no-such") {
            return HostToolOutcome::failed(format!("{target} が見つかりません。"), true);
        }
        if FILE_READS.contains(&call.name.as_str()) {
            return HostToolOutcome::done(format!("{} の結果", call.name));
        }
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

    fn prompt(&self) -> AppPrompt {
        AppPrompt {
            filed_sound_hint: "文字にするなら media_transcript に {reference} を渡します。".to_string(),
            filed_image_hint: "画像の中身を見るには、上の chat:<id> を open_original_file に渡します。".to_string(),
            ..AppPrompt::default()
        }
    }

    async fn run_named(&self, _: &ChatContext, _: &HostTurn<'_>, call: &ToolCall, step: usize) -> Option<Result<ToolResult, ToolError>> {
        let target = call.arguments.get("target").and_then(Value::as_str).unwrap_or("");
        if call.name == "read_file" && target.contains("no-such") {
            return Some(Err(ToolError::from(format!("{target} が見つかりません。"))));
        }
        FILE_READS.contains(&call.name.as_str()).then(|| Ok(ToolResult::ok(&call.name, &call.id, step, format!("{} の結果", call.name))))
    }
}

/// `test_chat` whose pictures go through `FakeImages`.
pub fn test_chat_with_images() -> TestChat {
    let mut chat = test_chat();
    chat.context.images = Arc::new(FakeImages);
    chat.context.own = Arc::new(FilesApp);
    chat
}

/// `test_chat` with the app of `FakeFiles` as the app that runs the loop.
pub fn test_chat_with_files() -> TestChat {
    let mut chat = test_chat();
    chat.context.own = Arc::new(FilesApp);
    chat
}

/// A chat completions server that streams its replies in order, one a
/// request, and keeps the bodies it was sent (the harness's own tests; they
/// have axum).
#[cfg(test)]
pub async fn recording_model(replies: Vec<Value>) -> (String, Arc<Mutex<Vec<Value>>>) {
    use axum::routing::post;
    let replies = Arc::new(Mutex::new(std::collections::VecDeque::from(replies)));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    let app = axum::Router::new().route(
        "/v1/chat/completions",
        post(move |axum::Json(body): axum::Json<Value>| {
            let replies = replies.clone();
            let kept = kept.clone();
            async move {
                kept.lock().unwrap().push(body);
                let delta = replies.lock().unwrap().pop_front().unwrap_or_else(|| json!({"content": "(no more)"}));
                let body = format!("data: {}\n\ndata: [DONE]\n\n", json!({"choices": [{"delta": delta}]}));
                axum::response::Response::builder().header("Content-Type", "text/event-stream").body(axum::body::Body::from(body)).unwrap()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{address}/v1"), seen)
}

/// The AI-Router token the tests' rows of AI-Router carry.
#[cfg(test)]
pub const ROUTER_TOKEN: &str = "air_bound-to-the-chat";

/// A request the stand-in AI-Router was sent.
#[cfg(test)]
#[derive(Debug, Clone)]
pub struct Seen {
    pub path: String,
    pub headers: axum::http::HeaderMap,
    pub body: Value,
}

#[cfg(test)]
impl Seen {
    pub fn header(&self, name: &str) -> Option<String> {
        self.headers.get(name).and_then(|value| value.to_str().ok()).map(str::to_string)
    }
}

/// What the stand-in AI-Router answers.
#[cfg(test)]
#[derive(Default)]
struct Script {
    /// `X-AI-Row`.
    row: Option<String>,
    /// The waits told before the reply, when the request asks for them, and the
    /// time between two of them.
    waits: Vec<u64>,
    wait_every: Duration,
    /// How long it says nothing after its head, before anything else.
    silence: Duration,
    /// A thought and its signature before the text.
    think: Option<(String, String)>,
    /// A refusal: the status and the code.
    refuse: Option<(u16, String)>,
    /// An error event in place of the reply's end: its code.
    fail: Option<String>,
    /// What the step read, said at the end (`message_delta`).
    read: u64,
}

/// AI-Router's compatible API in Anthropic's form (`POST /v1/messages`), as the
/// harness's tests need it, in the form AI-Router writes it: it answers `はい`
/// (after a thought, when told to), tells the waits it is given to a request
/// that asks, says the row that answered, says what the step read in
/// `message_delta` (its `message_start` holds 0, as AI-Router's does for a row
/// that counts at the end), and keeps every request.
#[cfg(test)]
#[derive(Clone)]
pub struct FakeRouter {
    pub url: String,
    seen: Arc<Mutex<Vec<Seen>>>,
    script: Arc<Mutex<Script>>,
}

#[cfg(test)]
impl FakeRouter {
    pub async fn start() -> Self {
        use axum::routing::post;
        let (seen, script): (Arc<Mutex<Vec<Seen>>>, Arc<Mutex<Script>>) = (Arc::default(), Arc::new(Mutex::new(Script { read: 42, ..Default::default() })));
        let (kept, said) = (seen.clone(), script.clone());
        let app = axum::Router::new().route(
            "/v1/messages",
            post(move |headers: axum::http::HeaderMap, axum::Json(body): axum::Json<Value>| {
                let (kept, said) = (kept.clone(), said.clone());
                async move {
                    let stream = body["stream"] == true;
                    let asks_waits = headers.get("x-ai-wait-events").and_then(|value| value.to_str().ok()) == Some("1");
                    kept.lock().unwrap().push(Seen { path: "/v1/messages".to_string(), headers, body });
                    let script = said.lock().unwrap();
                    if let Some((status, code)) = &script.refuse {
                        let error = json!({"type": "error", "error": {"type": "api_error", "code": code, "message": format!("{code} at http://127.0.0.1:1/secret")}});
                        return axum::response::Response::builder().status(*status).header("content-type", "application/json").body(axum::body::Body::from(error.to_string())).unwrap();
                    }
                    let mut response = axum::response::Response::builder();
                    if let Some(row) = &script.row {
                        response = response.header("x-ai-row", row.as_str());
                    }
                    let mut blocks = Vec::new();
                    if let Some((thought, signature)) = &script.think {
                        blocks.push(json!({"type": "thinking", "thinking": thought, "signature": signature}));
                    }
                    blocks.push(json!({"type": "text", "text": "はい"}));
                    if !stream {
                        let message = json!({"type": "message", "role": "assistant", "content": blocks, "stop_reason": "end_turn", "usage": {"input_tokens": script.read, "output_tokens": 2}});
                        return response.header("content-type", "application/json").body(axum::body::Body::from(message.to_string())).unwrap();
                    }
                    let event = |name: &str, data: Value| format!("event: {name}\ndata: {data}\n\n");
                    // (the wait before the piece, the piece)
                    let mut chunks: Vec<(Duration, String)> = Vec::new();
                    if asks_waits && !script.waits.is_empty() {
                        for ahead in &script.waits {
                            chunks.push((script.wait_every, event("ai_router_wait", json!({"type": "ai_router_wait", "ahead": ahead, "done": false}))));
                        }
                        chunks.push((script.wait_every, event("ai_router_wait", json!({"type": "ai_router_wait", "ahead": 0, "done": true}))));
                    }
                    let mut text = event("message_start", json!({"type": "message_start", "message": {"usage": {"input_tokens": 0, "output_tokens": 1}}}));
                    for (index, block) in blocks.iter().enumerate() {
                        let kind = block["type"].as_str().unwrap();
                        text.push_str(&event("content_block_start", json!({"type": "content_block_start", "index": index, "content_block": {"type": kind}})));
                        if kind == "thinking" {
                            text.push_str(&event("content_block_delta", json!({"type": "content_block_delta", "index": index, "delta": {"type": "thinking_delta", "thinking": block["thinking"]}})));
                            text.push_str(&event("content_block_delta", json!({"type": "content_block_delta", "index": index, "delta": {"type": "signature_delta", "signature": block["signature"]}})));
                        } else {
                            text.push_str(&event("content_block_delta", json!({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": block["text"]}})));
                        }
                        text.push_str(&event("content_block_stop", json!({"type": "content_block_stop", "index": index})));
                    }
                    match &script.fail {
                        Some(code) => text.push_str(&event("error", json!({"type": "error", "error": {"type": "overloaded_error", "code": code, "message": format!("{code} at http://127.0.0.1:1/secret")}}))),
                        None => {
                            text.push_str(&event("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"input_tokens": script.read, "output_tokens": 2}})));
                            text.push_str(&event("message_stop", json!({"type": "message_stop"})));
                        }
                    }
                    chunks.push((script.silence, text));
                    let body = futures::stream::unfold(chunks.into_iter(), |mut chunks| async move {
                        let (wait, piece) = chunks.next()?;
                        tokio::time::sleep(wait).await;
                        Some((Ok::<_, std::convert::Infallible>(bytes::Bytes::from(piece)), chunks))
                    });
                    response.header("content-type", "text/event-stream").body(axum::body::Body::from_stream(body)).unwrap()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { url: format!("http://{address}"), seen, script }
    }

    /// An AI-Router nothing listens at.
    pub fn away() -> Self {
        Self { url: "http://127.0.0.1:9".to_string(), seen: Arc::default(), script: Arc::default() }
    }

    pub fn answer_with_row(&self, row: &str) {
        self.script.lock().unwrap().row = Some(row.to_string());
    }

    pub fn wait_first(&self, aheads: &[u64]) {
        self.script.lock().unwrap().waits = aheads.to_vec();
    }

    /// The waits come `every` apart.
    pub fn wait_every(&self, every: Duration) {
        self.script.lock().unwrap().wait_every = every;
    }

    /// After its head, it says nothing for `silence`.
    pub fn silent_for(&self, silence: Duration) {
        self.script.lock().unwrap().silence = silence;
    }

    /// The reply ends with an error event of `code`.
    pub fn fail_with(&self, code: &str) {
        self.script.lock().unwrap().fail = Some(code.to_string());
    }

    /// What every step read, as `message_delta` says it.
    pub fn read(&self, tokens: u64) {
        self.script.lock().unwrap().read = tokens;
    }

    pub fn think(&self, thought: &str, signature: &str) {
        self.script.lock().unwrap().think = Some((thought.to_string(), signature.to_string()));
    }

    pub fn refuse(&self, status: u16, code: &str) {
        self.script.lock().unwrap().refuse = Some((status, code.to_string()));
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    /// The rows of this AI-Router a turn may use, `(id, bundle, external)` each,
    /// for `end_user` in `class`, with `places` calls at once and the rows the
    /// token may name.
    pub fn rows(&self, specs: &[(&str, bool, bool)], end_user: Option<&str>, class: ai_contract::lease::LeaseClass, places: usize, named: &[&str]) -> Vec<ModelRow> {
        self.rows_waiting(specs, end_user, class, places, named, crate::router_call::ROUTER_IDLE)
    }

    /// [`Self::rows`], given up after `idle` without a byte.
    pub fn rows_waiting(&self, specs: &[(&str, bool, bool)], end_user: Option<&str>, class: ai_contract::lease::LeaseClass, places: usize, named: &[&str], idle: Duration) -> Vec<ModelRow> {
        let link = Arc::new(RouterLink {
            end_user: end_user.map(str::to_string),
            class,
            calls: Arc::new(tokio::sync::Semaphore::new(places)),
            named_rows: named.iter().map(|row| row.to_string()).collect(),
            idle,
        });
        specs
            .iter()
            .map(|(name, bundle, external)| {
                let id = ModelRow::key("router", name);
                let mut wire = wire_row(&id, llm_wire::llm::LlmProvider::Anthropic, &self.url, name);
                wire.api_key = Some(ROUTER_TOKEN.to_string());
                ModelRow { id, name: name.to_string(), label: name.to_string(), connection: "router".to_string(), wire, confirm_reads: true, external: *external, up: true, tools: None, bundle: *bundle, via: Via::Router(link.clone()) }
            })
            .collect()
    }
}

/// What a test says of one turn it drives (`drive`).
#[derive(Default, Clone)]
pub struct Turn {
    /// The app's tools of the turn.
    pub hosts: HostToolSet,
    /// What the user said.
    pub text: String,
    pub full_access: bool,
    /// What "always allow" remembers.
    pub auto_kinds: Vec<String>,
    /// The card this turn answers.
    pub followup: Option<OperationFollowUpRequest>,
    /// The conversation held a read before this turn.
    pub has_read: bool,
}

/// One turn of the loop, as a server drives it: the policy from what the user
/// allowed, the answered card's follow-up, the app's tools kept for the clicks
/// of their cards, the loop, and the closing events. The events the screen
/// was sent, and how the turn ended.
pub async fn drive(state: &ChatContext, uid: u32, row: &str, turn: Turn) -> (Vec<Value>, TurnOutcome) {
    let mut models = TurnModels::resolve(state, Some(row)).expect("the row is in the settings");
    // The turn that answers a card runs on the row the card named, when it can.
    if let Some(named) = turn.followup.as_ref().and_then(|followup| state.chat.operation_runs.operation(uid, &followup.operation_id)).as_ref().and_then(followup_row) {
        models.follow_on(state, named.as_deref());
    }
    let language = language::Language::Ja;
    let approval = ApprovalPolicy { full_access: turn.full_access, auto_kinds: turn.auto_kinds.iter().cloned().collect() };
    let followup = operation_followup(state, uid, turn.followup.as_ref(), &models, language, &|_, _| Err("no storage".to_string()));
    // A question's answers are what the user sent: they start the user message.
    let text = match followup.as_ref().and_then(|followup| followup.answer_note.as_deref()) {
        Some(note) => format!("{note}\n\n{}", turn.text),
        None => turn.text.clone(),
    };
    state.chat.hosts.keep(uid, &turn.hosts);
    let record = TurnRecord { session_id: "s1".to_string(), assistant_message_id: "m1".to_string() };
    let (tx, mut rx) = mpsc::channel(256);
    let outcome = run_turn(
        state,
        TurnInput {
            uid,
            language,
            models: &models,
            approval: &approval,
            hosts: turn.hosts.clone(),
            conversation: Some(&record),
            selected_parent_path: "/",
            selected_note: None,
            user_message: text,
            user_images: Vec::new(),
            has_read: turn.has_read || followup.as_ref().is_some_and(|followup| followup.reads),
            followup,
            previous: Vec::new(),
            window: None,
            instructions: None,
            files_note: None,
            note: RequestNote { session_id: Some("s1".to_string()), selected_file_uuid: None, text: turn.text },
        },
        &tx,
    )
    .await;
    send_closing_events(&tx, &outcome).await;
    drop(tx);
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() {
        events.push(event);
    }
    (events, outcome)
}

/// The click on a card the loop kept, as the server ran it: the card is taken
/// (once), run, kept for the follow-up turn, and put back when it failed.
pub async fn click_card(state: &ChatContext, uid: u32, operation_id: &str) -> Result<Value, String> {
    let stored = take_pending_operation(state, operation_id, uid)?;
    let result = execute_pending_operation_in(state, uid, &stored.operation, None).await;
    let run = match &result {
        Ok(outcome) => OperationRun::Executed {
            operation: stored.operation.clone(),
            context: outcome.get("context").and_then(Value::as_str).filter(|text| !text.trim().is_empty()).map(str::to_string).unwrap_or_else(|| serde_json::to_string(&outcome_for_model(outcome)).unwrap_or_else(|_| "{}".to_string())),
        },
        Err(error) => OperationRun::Failed { operation: stored.operation.clone(), error: shown_error(&error.message) },
    };
    state.chat.operation_runs.record(uid, operation_id, run);
    if result.is_err() {
        restore_pending_operation(state, stored, uid);
    }
    result.map_err(|error| shown_error(&error.message))
}

/// A server of MCP written in Python (stdlib only), started by the tests of the
/// MCP host and by the backend's tests of what a result files in a
/// conversation.
pub mod probe {
    use super::super::*;
    use ai_host_contract::tool_policy::ToolPolicy;

    /// A server written in Python (stdlib only). `<dir>/log` gets a line for
    /// each start (with its pid) and each request; `<dir>/delay` makes
    /// `tools/list` answer late; `die` ends the process without answering.
    pub const SERVER: &str = r#"
import sys, json, os, time, base64, struct, zlib, io, wave

d = sys.argv[1]

def log(line):
    with open(os.path.join(d, "log"), "a") as f:
        f.write(line + "\n")

log("start %d" % os.getpid())

def png():
    w = h = 8
    raw = b"".join(b"\x00" + bytes([200, 50, 50]) * w for _ in range(h))
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xffffffff)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")

def wav():
    out = io.BytesIO()
    w = wave.open(out, "wb")
    w.setnchannels(1); w.setsampwidth(2); w.setframerate(8000); w.writeframes(b"\x00\x00" * 800)
    w.close()
    return out.getvalue()

def b64(data):
    return base64.b64encode(data).decode()

def send(message):
    sys.stdout.write(json.dumps(message) + "\n")
    sys.stdout.flush()

SCHEMA = {"type": "object", "properties": {}}
TOOLS = [
    {"name": "echo", "description": "says echo", "inputSchema": SCHEMA},
    {"name": "snap", "description": "a picture and a sound", "inputSchema": SCHEMA, "annotations": {"readOnlyHint": True}},
    {"name": "broken", "description": "a picture that is not one", "inputSchema": SCHEMA},
    {"name": "die", "description": "ends the process", "inputSchema": SCHEMA},
    {"name": "flaky", "description": "ends the process the first time it is asked", "inputSchema": SCHEMA, "annotations": {"readOnlyHint": True}},
]

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    request = json.loads(line)
    method, rid = request.get("method"), request.get("id")
    if rid is None:
        continue
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {"protocolVersion": request["params"]["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "probe", "version": "1"}}})
    elif method == "ping":
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif method == "tools/list":
        log("list")
        delay = os.path.join(d, "delay")
        if os.path.exists(delay):
            time.sleep(float(open(delay).read()))
        send({"jsonrpc": "2.0", "id": rid, "result": {"tools": TOOLS}})
    elif method == "tools/call":
        name = request["params"]["name"]
        log("call:" + name)
        if name == "die":
            os._exit(1)
        if name == "flaky" and not os.path.exists(os.path.join(d, "flaked")):
            open(os.path.join(d, "flaked"), "w").close()
            os._exit(1)
        content = [{"type": "text", "text": name}]
        if name == "snap":
            content += [{"type": "image", "data": b64(png()), "mimeType": "image/png"}, {"type": "audio", "data": b64(wav()), "mimeType": "audio/wav"}]
        if name == "broken":
            content += [{"type": "image", "data": b64(b"not a picture at all"), "mimeType": "image/png"}]
        send({"jsonrpc": "2.0", "id": rid, "result": {"content": content}})
    else:
        send({"jsonrpc": "2.0", "id": rid, "error": {"code": -32601, "message": "no such method"}})
"#;

    /// A directory with the server and its log.
    pub struct Probe {
        pub dir: std::path::PathBuf,
    }

    impl Default for Probe {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Probe {
        pub fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("ai-chat-mcp-probe-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("server.py"), SERVER).unwrap();
            Self { dir }
        }

        /// The definitions of a server named `probe`; `ask` keeps the cards.
        pub fn config(&self, ask: bool) -> Value {
            self.named("probe", ask)
        }

        pub fn named(&self, name: &str, ask: bool) -> Value {
            json!({"mcpServers": {name: {
                "command": "python3",
                "args": [self.dir.join("server.py").to_string_lossy(), self.dir.to_string_lossy()],
                "requireApproval": ask,
            }}})
        }

        pub fn lines(&self) -> Vec<String> {
            std::fs::read_to_string(self.dir.join("log")).unwrap_or_default().lines().map(str::to_string).collect()
        }

        pub fn count(&self, prefix: &str) -> usize {
            self.lines().iter().filter(|line| line.starts_with(prefix)).count()
        }

        pub fn pids(&self) -> Vec<i32> {
            self.lines().iter().filter_map(|line| line.strip_prefix("start ")?.parse().ok()).collect()
        }
    }

    impl Drop for Probe {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    pub fn alive(pid: i32) -> bool {
        // SAFETY: signal 0 only asks whether the process exists.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    pub async fn call(host: &Arc<McpHost>, tool: &str) -> Result<ToolResult, ToolError> {
        host.call_tool(&ToolPolicy::default(), None, &format!("mcp__probe__{tool}"), json!({})).await
    }

}
