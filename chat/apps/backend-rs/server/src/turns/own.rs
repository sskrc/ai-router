//! What the chat server lends the harness of its own: the tools that run in
//! this process, the lines it says to the model, and the things the harness
//! asks of "the app" that the server has no use for (a folder to save into).
//!
//! The server's own tools are the media and generation tools that call
//! AI-Router's services (`media_transcript`, `generate_image`, ...), ffmpeg's
//! and yt-dlp's (`media`, `ytdlp`). They are built-in tools of the four steps of
//! section 3 of chat-product-split-2026-11-07.md: a turn's `builtin` may name them
//! (`settings::known_tools`), and one is offered only when its row's switch
//! (`router_offers` for the service it calls), what the machine has for it, and
//! the turn's policy let it (`ToolSpec::refusal`, `media::ChatMedia::refusal`).

use ai_harness::*;
use llm_wire::llm::ToolCall;
use serde_json::Value;
use std::sync::Arc;

/// The server's own tools, for one turn.
#[derive(Clone, Default)]
pub struct ChatOwn {
    /// The tools the server runs itself (`media::ChatMedia`); none: no own tools.
    pub tools: Option<Arc<dyn HostTools>>,
    /// The rows of the own tools, by tool name (`ToolIndex`).
    pub specs: Vec<ToolSpec>,
    /// The rules the caller gave the turn, put among the server's own.
    pub rules: Option<AppRules>,
    /// The number of the turn's token among the holders (`Users`): the runs of the model's code of
    /// all its end users are counted together (`[harness.sandbox] concurrent_per_token`).
    pub group: Option<u32>,
}

impl ChatOwn {
    /// The turn's set: the server's own tools and the caller's. The rows the loop
    /// is given are the offered tools' alone: the prompt names what asks first by
    /// them, and a tool the turn is not offered is no tool of it.
    pub fn build(&self, callers: &HostToolSet) -> Result<HostToolSet, HostToolError> {
        match &self.tools {
            Some(own) => {
                let offered: Vec<String> = own.tools().into_iter().map(|spec| spec.name).collect();
                callers.with_own(own.clone(), self.specs.iter().filter(|spec| offered.iter().any(|name| name == spec.name)).cloned().collect())
            }
            None => Ok(callers.clone()),
        }
    }
}

/// The server's own lines with the caller's rules among them: the caller's
/// come after the server's, in the rules, never in the user's instructions.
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

/// What the server says of itself in the prompt: who the assistant is is the
/// harness's default; the rule is how the chat's files are named.
pub fn app_prompt() -> AppPrompt {
    AppPrompt {
        rules: vec!["ユーザーのファイルは chat:<id> で名指されます。ツールには path の代わりに chat:<id> を渡せます。".to_string()],
        user_agent: "ai-chat/1".to_string(),
        ..AppPrompt::default()
    }
}

#[async_trait::async_trait]
impl OwnHosts for ChatOwn {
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

    async fn run_named(&self, state: &ChatContext, turn: &HostTurn<'_>, call: &ToolCall, step: usize) -> Option<Result<ToolResult, ToolError>> {
        let own = self.tools.as_ref()?;
        if !self.specs.iter().any(|spec| spec.name == call.name) {
            return None;
        }
        let asked = HostToolCall { call_id: call.id.clone(), name: call.name.clone(), arguments: call.arguments.clone(), phase: HostPhase::Execute, operation_ref: None };
        Some(match own.call(asked).await {
            HostToolOutcome::Done { content, summary, sources, images, data, files } => {
                let mut result = done(call, step, content, summary, sources, images, data, files);
                hand_over_files(state, turn.uid, &mut result);
                Ok(result)
            }
            HostToolOutcome::Failed { message, retryable, .. } => Err(failure(message, retryable)),
            HostToolOutcome::Preview { .. } => Err(ToolError::final_error(format!("{} には確認のカードがありません", call.name))),
        })
    }
}

/// The server has no storage of the user's for `run_code` to read or save to:
/// the files are the chat's, which `chat:<id>` names.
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

/// The copy of a picture a model is shown (SC-25) is made by a child that reads
/// pictures, never from the bytes as they were sent. The chat server has no
/// such child yet (its installer brings one, I1), so a picture is not shown: a
/// picture a caller gives a turn stays a file the tools read (`run::pictures_for_the_model`).
pub struct NoPictures;

const NO_CHILD: &str = "このチャットサーバーには、画像を読む子がありません";

#[async_trait::async_trait]
impl ImageCopies for NoPictures {
    async fn copy_bytes(&self, _bytes: Vec<u8>, _mime: &str) -> Result<ImageCopy, String> {
        Err(NO_CHILD.to_string())
    }

    async fn copy_thumbnail(&self, _bytes: Vec<u8>, _coder: &'static str) -> Result<ImageCopy, String> {
        Err(NO_CHILD.to_string())
    }
}
