//! The turn's loop: what the model is asked, what the tools do and what goes
//! to the screen, from the turns before this one to the end of the answer.
//!
//! The loop keeps no conversation. It is given the earlier turns (`previous`)
//! and what the server read for it (the user's instructions, whether the
//! conversation had read something, the apps' tools), reaches the cards and
//! the conversation's files through `ports`, and gives back what happened
//! (`TurnOutcome`): how it ended, the answer, the trace the screen draws with
//! it, and the messages the turn adds to what the model reads next time
//! (`transcript_append`, ai-router-2026-11-01.md §7). Writing the turn into
//! its conversation is the driver's (`turn_driver.rs`); a guard
//! (`loop_boundary`) keeps the loop's sources from naming the server's
//! handles, so that it can move to a crate of its own (B5).
//!
//! The events go out as they happen, on `tx`. The closing ones (`metadata`,
//! `done`) do not: what is between the answer and them (a title the model
//! gives the conversation) is the driver's, and they follow it.


use super::*;

/// The conversation a turn runs in, as the loop needs to know it: whose
/// files these are, and the assistant's message the files it makes go under.
#[derive(Debug, Clone)]
pub struct TurnRecord {
    pub session_id: String,
    pub assistant_message_id: String,
}

/// A message of the turns before this one, as the server kept it.
#[derive(Debug, Clone)]
pub struct Prior {
    /// `user`, `assistant` or `system`.
    pub role: &'static str,
    pub content: String,
}

/// What the server tells a log of the request, which the loop cannot know.
#[derive(Debug, Clone, Default)]
pub struct RequestNote {
    pub session_id: Option<String>,
    pub selected_file_uuid: Option<String>,
    /// What the user typed, with the white space made even.
    pub text: String,
}

/// What the loop is given.
pub struct TurnInput<'a> {
    pub uid: u32,
    pub language: language::Language,
    /// The rows of the turn (resolved once).
    pub models: &'a TurnModels,
    pub approval: &'a ApprovalPolicy,
    /// The apps' tools, the files' among them.
    pub hosts: HostToolSet,
    /// The conversation the files go to; none when the turn is written
    /// nowhere.
    pub conversation: Option<&'a TurnRecord>,
    /// The folder the screen has open: what a tool that names no folder
    /// takes.
    pub selected_parent_path: &'a str,
    /// The line that tells the model of the file selected.
    pub selected_note: Option<String>,
    /// The user's message as the model reads it: the attachments are in it.
    pub user_message: String,
    /// The card this turn answers, and what the model is told of it.
    pub followup: Option<OperationFollowup>,
    /// The turns before this one, oldest first: all the server read, which
    /// the loop fits to the window.
    pub previous: Vec<Prior>,
    /// The window the last step of the conversation had, when it is known.
    pub window: Option<u64>,
    /// The user's own instructions to the model.
    pub instructions: Option<String>,
    /// The note of the files the conversation held before this turn, by id:
    /// its own message ahead of this turn's.
    pub files_note: Option<String>,
    /// The conversation holds what a tool read before this turn: an
    /// attachment, a card's result, or a flag it had (SC-51).
    pub has_read: bool,
    pub note: RequestNote,
}

/// How the turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEnd {
    /// The model answered, or the steps ran out (the answer says so).
    Answered,
    /// The user stopped it (or the session it ran for ended).
    Stopped,
    /// A call made a card the policy does not run now: the turn stops for the
    /// user's click, and the answer goes on after it.
    WaitingApproval,
    /// The model could not be asked. The answer is the error, as the row
    /// holds it.
    Failed,
}

/// What came of the turn.
pub struct TurnOutcome {
    pub end: TurnEnd,
    /// The answer as the conversation keeps it: the text of the steps that
    /// were the answer, or the error of a failed turn.
    pub final_reply: String,
    pub thinking: String,
    /// What the screen draws with the answer: the trace, the sources, the
    /// files shown, the checklist, the window's count, and what the turn
    /// read.
    pub ctx: ChatSessionState,
    /// The messages this turn adds to what the model reads next time, in the
    /// order it read them: the answered card's call and result and the
    /// sentence after them, the user's message, then what the steps added
    /// (the model's calls and thoughts, the tools' results, the answer).
    pub transcript_append: Vec<Value>,
}

/// The messages a turn adds: the answered card's, the user's, and what the
/// steps pushed after the user's.
pub fn append_of(followup: Option<&OperationFollowup>, user_message: &str, added: &[Value]) -> Vec<Value> {
    let mut append = Vec::new();
    if let Some(followup) = followup {
        let [call, result] = followup.exchange.clone();
        append.extend([call, result, json!({"role": "system", "content": followup.system})]);
    }
    append.push(json!({"role": "user", "content": user_message}));
    append.extend_from_slice(added);
    append
}

/// One turn.
pub async fn run_turn(state: &ChatContext, input: TurnInput<'_>, tx: &mpsc::Sender<Value>) -> TurnOutcome {
    let TurnInput {
        uid,
        language,
        models,
        approval,
        hosts,
        conversation,
        selected_parent_path,
        selected_note,
        user_message,
        followup,
        previous,
        window,
        instructions,
        files_note,
        has_read,
        note,
    } = input;
    // The core, with the rest named; the answered card's tool is loaded,
    // since the request carries its call (`ToolSet`).
    let mut tools = ToolSet::for_turn_with(state, Some(models), &hosts).await;
    if let Some(followup) = followup.as_ref() {
        tools.load_called(&followup.exchange[0]);
    }
    let tool_schema = tools.schema().to_vec();
    let tools_enabled = !tool_schema.is_empty();
    let mut messages = Vec::new();
    let system_content = if tools_enabled {
        system_prompt(&tools, language, approval, instructions.as_deref())
    } else {
        direct_system_prompt(language, instructions.as_deref())
    };
    // What this turn sends no matter what: the history gets what the window
    // has left after it.
    let fixed_tokens = estimate_tokens(&system_content)
        + estimate_tokens(&serde_json::to_string(&tool_schema).unwrap_or_default())
        + estimate_tokens(&user_message)
        + followup.as_ref().map_or(0, |followup| estimate_tokens(&followup.text));
    let history = fit_previous(previous, window, fixed_tokens, conversation.map(|conversation| conversation.session_id.as_str()));
    let normalized_history_count = history.len();
    messages.push(json!({
        "role": "system",
        "content": system_content,
    }));
    messages.extend(history);
    if let Some(followup) = followup.as_ref() {
        followup.splice_into(&mut messages);
    }
    // The files the conversation held before this turn, by id: its own
    // message ahead of this turn's, and not kept in the history, so the
    // earlier messages are not rewritten (a thinking signature binds to
    // them). It is the same all through the turn.
    if let Some(note) = &files_note {
        messages.push(json!({"role": "user", "content": note}));
    }
    if let Some(note) = &selected_note {
        messages.push(json!({"role": "user", "content": note}));
    }
    messages.push(json!({"role": "user", "content": user_message}));
    // What the steps add starts after the user's message.
    let added_from = messages.len();
    let ctx = ChatSessionState {
        mode: if tools_enabled {
            "native_tools".to_string()
        } else {
            "direct_no_tool".to_string()
        },
        language,
        // An attachment, or an earlier turn that read something, is in the
        // window already (SC-51).
        confirm_reads: models.row().confirm_reads,
        tools: hosts.index(),
        has_read,
        answered_questions: followup.as_ref().map(|followup| followup.answered_questions.clone()).unwrap_or_default(),
        ..Default::default()
    };
    let max_agent_steps = agent_max_steps();
    log_chat_trace(
        &state.chat.trace,
        "chat_request",
        || json!({
            "mode": ctx.mode,
            "session_id": note.session_id.clone(),
            "normalized_history_count": normalized_history_count,
            "message_count": messages.len(),
            "tools_enabled": tools_enabled,
            "tools_count": tool_schema.len(),
            "tool_names": tools.names(),
            "permission_mode": approval.mode_label(),
            "auto_approve_kinds": approval.auto_kinds.iter().cloned().collect::<Vec<_>>(),
            "selected_file_uuid": note.selected_file_uuid.clone(),
            "text": note.text.clone(),
            "effective_prompt": user_message.clone(),
            "initial_messages": messages.clone(),
        }),
    )
    .await;

    // The steps (`AgentLoop`, the same as a task's child's).
    let mut agent = AgentLoop::new(
        state,
        uid,
        models,
        approval,
        conversation,
        selected_parent_path,
        tools,
        tx,
        AgentRole::Conversation,
        max_agent_steps,
        messages,
        ctx,
    )
    .with_hosts(hosts);
    let mut final_reply = String::new();
    let mut stopped = false;
    let mut step = 1usize;
    while max_agent_steps == 0 || step <= max_agent_steps {
        match agent.step(step).await {
            StepEnd::Next => step += 1,
            // Already on screen: its `draft_token`s are the answer.
            StepEnd::Answer(answer) => {
                final_reply = answer;
                break;
            }
            StepEnd::Stopped(written) => {
                if let Some(written) = written {
                    final_reply = written;
                }
                stopped = true;
                break;
            }
            StepEnd::Failed(error) => {
                // What streamed before the failure is not kept: the row
                // holds the error alone.
                take_back_draft(tx, &mut agent.ctx, step, "", None).await;
                let message = format!("(エラー: {})", shown_error(&error));
                let _ = tx.send(json_event("token", [("content", Value::String(message.clone()))])).await;
                let transcript_append = append_of(followup.as_ref(), &user_message, &agent.messages[added_from..]);
                return TurnOutcome { end: TurnEnd::Failed, final_reply: message, thinking: agent.thinking, ctx: agent.ctx, transcript_append };
            }
            StepEnd::Pending { mut result, mut pending } => {
                let ctx = &mut agent.ctx;
                // The row this turn runs on: a card of outside data goes
                // back to it only (SE-33).
                stamp_card_row(&mut pending, &models.row().id);
                // 承認時はサーバー側に登録した内容だけを実行する
                register_pending_operation(state, &pending, uid, conversation.map(|conversation| conversation.session_id.as_str()));
                // What the screen and the trace hold of a request's card has
                // its secret headers hidden; the server runs the whole one.
                let pending = pending_for_screen(&pending);
                ctx.pending_operations.push(pending.clone());
                result.pending_operation = Some(pending);
                let event = result.clone().into_event();
                ctx.tool_trace.push(event.clone());
                let _ = tx.send(event).await;
                ctx.final_answer = final_reply.clone();
                // The turn is over even though the answer is not: the
                // conversation holds the card the user has to click, and
                // the continuation appends to this row.
                let transcript_append = append_of(followup.as_ref(), &user_message, &agent.messages[added_from..]);
                return TurnOutcome { end: TurnEnd::WaitingApproval, final_reply, thinking: agent.thinking, ctx: agent.ctx, transcript_append };
            }
        }
    }
    let transcript_append = append_of(followup.as_ref(), &user_message, &agent.messages[added_from..]);
    let thinking = std::mem::take(&mut agent.thinking);
    let mut ctx = std::mem::take(&mut agent.ctx);
    drop(agent);

    if !stopped && max_agent_steps > 0 && step > max_agent_steps && final_reply.trim().is_empty() {
        final_reply = "最大ステップ数に到達しました。現在の Tool 実行結果から判断できる範囲で処理を停止しました。".to_string();
        let _ = tx
            .send(json_event(
                "token",
                [("content", Value::String(final_reply.clone()))],
            ))
            .await;
    }
    ctx.final_answer = final_reply.clone();
    TurnOutcome { end: if stopped { TurnEnd::Stopped } else { TurnEnd::Answered }, final_reply, thinking, ctx, transcript_append }
}

/// The turn's closing events: what the answer cites and shows, and how full
/// the context is, then the end of the stream. A failed turn has no metadata.
pub async fn send_closing_events(tx: &mpsc::Sender<Value>, outcome: &TurnOutcome) {
    if outcome.end == TurnEnd::Failed {
        let _ = tx.send(json!({"type":"done"})).await;
    } else {
        send_metadata_and_done(tx, &outcome.ctx).await;
    }
}

/// A token count that errs high: UTF-8 bytes over three. A Japanese
/// character is three bytes and rarely less than one token; English runs
/// about four characters to a token, so this over-counts it by a third. Over
/// is the safe side — an under-count overflows the window.
pub fn estimate_tokens(text: &str) -> usize {
    text.len().div_ceil(3)
}

/// The share of the window the prompt may fill before the turn starts. The
/// rest is for what the turn itself adds: tool results, then the answer.
pub const HISTORY_WINDOW_SHARE: f64 = 0.5;

/// Tokens the history may take, or `None` when the window is unknown (the
/// first turn of a conversation, or a hosted API that does not say).
///
/// The fixed part — system prompt, tool definitions, this message — was
/// measured at 7,541 tokens of a 32,768 window on 2026-09-28, and it grows
/// with every tool added; a fixed count of past messages cannot know that.
pub fn history_budget(window: Option<u64>, fixed_tokens: usize) -> Option<usize> {
    let window = window.filter(|window| *window > 0)? as f64;
    Some(((window * HISTORY_WINDOW_SHARE) as usize).saturating_sub(fixed_tokens))
}

/// The newest entries that fit `budget`, oldest first, starting on a user
/// message so the model does not read an answer to a question it never saw.
pub fn fit_history(entries: Vec<Prior>, budget: Option<usize>) -> Vec<Prior> {
    let Some(budget) = budget else {
        return entries;
    };
    let mut kept = Vec::new();
    let mut used = 0usize;
    for entry in entries.into_iter().rev() {
        let cost = estimate_tokens(&entry.content);
        if used + cost > budget {
            break;
        }
        used += cost;
        kept.push(entry);
    }
    kept.reverse();
    while kept.first().is_some_and(|entry| entry.role == "assistant") {
        kept.remove(0);
    }
    kept
}

/// The turns before this one, as prompt messages: of what the server read,
/// the newest that fit what the window has left once `fixed_tokens` are in
/// (see [`history_budget`]).
pub fn fit_previous(previous: Vec<Prior>, window: Option<u64>, fixed_tokens: usize, session_id: Option<&str>) -> Vec<Value> {
    let read = previous.len();
    let budget = history_budget(window, fixed_tokens);
    let kept = fit_history(previous, budget);
    if kept.len() < read {
        tracing::debug!(session_id, read, kept = kept.len(), ?window, fixed_tokens, ?budget, "AI chat: history trimmed to the window");
    }
    kept.into_iter().map(|entry| json!({"role": entry.role, "content": entry.content})).collect()
}
