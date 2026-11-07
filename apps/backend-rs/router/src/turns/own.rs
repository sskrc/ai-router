//! What the router lends the harness of its own: the tools that run in this
//! process, the lines it says to the model, and the things the harness asks of
//! "the app" that a router has no use for (a folder to save into).
//!
//! RAG-System's own tools are the files and the media; the router's are the
//! media of the files kept for the token (`media`). The harness holds them as it
//! holds the caller's tools.

use ai_harness::*;
use ai_router_core::llm::ToolCall;
use serde_json::Value;
use std::sync::Arc;

/// The router's own tools, for one turn.
#[derive(Clone, Default)]
pub struct RouterOwn {
    /// The files and the token's rights to the services, which the router's
    /// own tools work with; none: no own tools.
    pub tools: Option<Arc<dyn HostTools>>,
    /// The rows of the own tools, by tool name (`ToolIndex`).
    pub specs: Vec<ToolSpec>,
    /// The rules the caller gave the turn, put among the router's own.
    pub rules: Option<AppRules>,
    /// The number of the turn's token among the holders (`Users`): the runs of the model's code of
    /// all its end users are counted together (`[harness.sandbox] concurrent_per_token`).
    pub group: Option<u32>,
}

impl RouterOwn {
    /// The turn's set: the router's own tools and the caller's.
    pub fn build(&self, callers: &HostToolSet) -> Result<HostToolSet, HostToolError> {
        match &self.tools {
            Some(own) => callers.with_own(own.clone(), self.specs.clone()),
            None => Ok(callers.clone()),
        }
    }

    /// The providers of the own tools by name, for what the request names.
    pub fn providers(&self) -> Vec<(String, String)> {
        self.specs.iter().map(|spec| (spec.name.to_string(), spec.provider.key().to_string())).collect()
    }
}

/// The router's own lines with the caller's rules among them: the caller's
/// come after the router's, in the rules, never in the user's instructions.
pub fn app_prompt_with(rules: Option<&AppRules>) -> AppPrompt {
    let mut prompt = app_prompt();
    let Some(rules) = rules else { return prompt };
    if let Some(identity) = rules.identity.as_deref().map(str::trim).filter(|identity| !identity.is_empty()) {
        prompt.identity = identity.to_string();
    }
    prompt.rules.extend(rules.rules.iter().cloned());
    prompt.cautions.extend(rules.cautions.iter().cloned());
    prompt.child_rules.extend(rules.child_rules.iter().cloned());
    prompt
}

/// What the router says of itself in the prompt: who the assistant is is the
/// harness's default; the rule is how the files kept for the token are named.
pub fn app_prompt() -> AppPrompt {
    AppPrompt {
        rules: vec!["ユーザーのファイルは chat:<id> で名指されます。ツールには path の代わりに chat:<id> を渡せます。".to_string()],
        user_agent: "ai-router/1".to_string(),
        ..AppPrompt::default()
    }
}

#[async_trait::async_trait]
impl OwnHosts for RouterOwn {
    fn set_for(&self, _state: &ChatContext, _turn: &HostTurn<'_>, callers: &HostToolSet) -> HostToolSet {
        self.build(callers).unwrap_or_else(|_| callers.clone())
    }

    fn for_card(&self, _state: &ChatContext, _uid: u32, id: &str) -> Option<Arc<dyn HostTools>> {
        self.tools.clone().filter(|own| own.id() == id)
    }

    fn index(&self) -> ToolIndex {
        ToolIndex::new(self.specs.clone())
    }

    fn sandbox_group(&self, _uid: u32) -> Option<u32> {
        self.group
    }

    fn prompt(&self) -> AppPrompt {
        app_prompt_with(self.rules.as_ref())
    }

    async fn run_named(&self, _state: &ChatContext, _turn: &HostTurn<'_>, call: &ToolCall, step: usize) -> Option<Result<ToolResult, ToolError>> {
        let own = self.tools.as_ref()?;
        if !self.specs.iter().any(|spec| spec.name == call.name) {
            return None;
        }
        let asked = HostToolCall { call_id: call.id.clone(), name: call.name.clone(), arguments: call.arguments.clone(), phase: HostPhase::Execute, operation_ref: None };
        Some(match own.call(asked).await {
            HostToolOutcome::Done { content, summary, sources, images, data } => Ok(done(call, step, content, summary, sources, images, data)),
            HostToolOutcome::Failed { message, retryable, .. } => Err(failure(message, retryable)),
            HostToolOutcome::Preview { .. } => Err(ToolError::final_error(format!("{} には確認のカードがありません", call.name))),
        })
    }
}

/// The router has no storage of the user's for `run_code` to read or save to:
/// the files are the ones kept for the token, which `chat:<id>` names.
pub struct NoStorage;

#[async_trait::async_trait]
impl CodeFiles for NoStorage {
    async fn open_input(&self, _: &ChatContext, _: u32, target: &str) -> Result<CodeInput, String> {
        Err(format!("{target} は読めません。ファイルは chat:<id> で指してください"))
    }

    async fn check_save(&self, _: &ChatContext, _: u32, _: &str, _: &[String]) -> Result<(), String> {
        Err("保存先のフォルダはありません。作ったファイルは会話のファイルとして返ります".to_string())
    }

    async fn save(&self, _: &ChatContext, _: u32, _: &str, _: &[Value]) -> Result<Vec<Value>, String> {
        Err("保存先のフォルダはありません。作ったファイルは会話のファイルとして返ります".to_string())
    }
}

/// The copy of a picture a model is shown (SC-25): made by the router's child
/// that reads pictures (`ai_router_image`), never the bytes as they were sent.
/// Without the child there is none, and a picture is not shown.
pub struct RouterPictures {
    pub pictures: Option<(crate::upscale::Upscaler, crate::files::FileStore)>,
}

/// The most a copy may be: a JPEG of the longest edge a model is shown is far
/// smaller.
const COPY_MAX_BYTES: u64 = 16 << 20;

impl RouterPictures {
    async fn make(&self, bytes: Vec<u8>, edge: u32) -> Result<ImageCopy, String> {
        let Some((upscaler, store)) = &self.pictures else {
            return Err("この AI-Router には、画像を読む子 (ai_router_image) がありません".to_string());
        };
        let (source, dest) = (store.temp_path().map_err(|_| "仮置きの場所がありません".to_string())?, store.temp_path().map_err(|_| "仮置きの場所がありません".to_string())?);
        let outcome = async {
            tokio::fs::write(&source, &bytes).await.map_err(|error| error.to_string())?;
            upscaler.copy(&source, edge, &dest, COPY_MAX_BYTES).await.map_err(|_| "画像を読めませんでした".to_string())?;
            tokio::fs::read(&dest).await.map_err(|error| error.to_string())
        }
        .await;
        let _ = tokio::fs::remove_file(&source).await;
        let _ = tokio::fs::remove_file(&dest).await;
        outcome.map(|bytes| ImageCopy { bytes, mime: "image/jpeg" })
    }
}

#[async_trait::async_trait]
impl ImageCopies for RouterPictures {
    async fn copy_bytes(&self, bytes: Vec<u8>, _mime: &str) -> Result<ImageCopy, String> {
        self.make(bytes, MAX_EDGE).await
    }

    async fn copy_thumbnail(&self, bytes: Vec<u8>, _coder: &'static str) -> Result<ImageCopy, String> {
        self.make(bytes, THUMBNAIL_EDGE).await
    }
}
