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

// The conversation a turn runs in, as the loop needs to know it, is the contract's
// (the backend files into it too); the path stays.
pub use ai_host_contract::chat_files::TurnRecord;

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
    /// Pictures the model is shown with the user's message (base64 of the copies
    /// the app made, `ImageCopies`): this turn's only, never in what the turn
    /// hands back to be kept (`transcript_append` keeps the words).
    pub user_images: Vec<String>,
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
    run_turn_over(state, input, None, tx).await
}

/// One turn over `earlier`: the messages of the turns before it kept whole (the
/// model's calls and thoughts with their signatures, the tools' results), as a
/// caller that keeps the conversation gives them back from the
/// `transcript_append` of each turn (ai-router-2026-11-01.md section 7). They
/// take the place of `input.previous`, which is text only; the window is kept
/// the same way (`fit_messages`).
pub async fn run_turn_over(state: &ChatContext, input: TurnInput<'_>, earlier: Option<Vec<Value>>, tx: &mpsc::Sender<Value>) -> TurnOutcome {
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
        user_images,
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
        direct_system_prompt(&state.own.prompt(), language, instructions.as_deref())
    };
    // What this turn sends no matter what: the history gets what the window
    // has left after it.
    let fixed_tokens = estimate_tokens(&system_content)
        + estimate_tokens(&serde_json::to_string(&tool_schema).unwrap_or_default())
        + estimate_tokens(&user_message)
        + followup.as_ref().map_or(0, |followup| estimate_tokens(&followup.text));
    let session = conversation.map(|conversation| conversation.session_id.as_str());
    let history = match earlier {
        Some(earlier) => fit_messages(earlier, window, fixed_tokens, session),
        None => fit_previous(previous, window, fixed_tokens, session),
    };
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
    if user_images.is_empty() {
        messages.push(json!({"role": "user", "content": user_message}));
    } else {
        messages.push(json!({"role": "user", "content": user_message, "images": user_images}));
    }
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
    let max_agent_steps = state.chat.deployment.agent_max_steps();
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
                let _ = tx.send(LoopEvent::Token { content: message.clone() }.into_value()).await;
                let transcript_append = append_of(followup.as_ref(), &user_message, &agent.messages[added_from..]);
                return TurnOutcome { end: TurnEnd::Failed, final_reply: message, thinking: agent.thinking, ctx: agent.ctx, transcript_append };
            }
            StepEnd::Pending { mut result, mut pending } => {
                let ctx = &mut agent.ctx;
                // The row this turn runs on, as a card names it: a card of
                // outside data goes back to it only (SE-33).
                stamp_card_row(&mut pending, &models.served());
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
        let _ = tx.send(LoopEvent::Token { content: final_reply.clone() }.into_value()).await;
    }
    ctx.final_answer = final_reply.clone();
    TurnOutcome { end: if stopped { TurnEnd::Stopped } else { TurnEnd::Answered }, final_reply, thinking, ctx, transcript_append }
}

/// The turn's closing events: what the answer cites and shows, and how full
/// the context is, then the end of the stream. A failed turn has no metadata.
pub async fn send_closing_events(tx: &mpsc::Sender<Value>, outcome: &TurnOutcome) {
    if outcome.end == TurnEnd::Failed {
        let _ = tx.send(LoopEvent::Done.into_value()).await;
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

/// What a whole message costs the window: its text, and the calls it makes.
fn message_cost(message: &Value) -> usize {
    let text = message.get("content").map(|content| content.as_str().map(str::to_string).unwrap_or_else(|| content.to_string())).unwrap_or_default();
    let calls = message.get("tool_calls").map(|calls| calls.to_string()).unwrap_or_default();
    estimate_tokens(&text) + estimate_tokens(&calls)
}

/// [`fit_previous`] for messages kept whole: the newest that fit what the
/// window has left, starting on a user message, so that no result is left
/// without the call it answers and no answer without its question.
pub fn fit_messages(earlier: Vec<Value>, window: Option<u64>, fixed_tokens: usize, session_id: Option<&str>) -> Vec<Value> {
    let read = earlier.len();
    let Some(budget) = history_budget(window, fixed_tokens) else {
        return earlier;
    };
    let mut kept = Vec::new();
    let mut used = 0usize;
    for message in earlier.into_iter().rev() {
        let cost = message_cost(&message);
        if used + cost > budget {
            break;
        }
        used += cost;
        kept.push(message);
    }
    kept.reverse();
    while kept.first().is_some_and(|message| message.get("role").and_then(Value::as_str) != Some("user")) {
        kept.remove(0);
    }
    if kept.len() < read {
        tracing::debug!(session_id, read, kept = kept.len(), ?window, fixed_tokens, budget, "AI chat: earlier messages trimmed to the window");
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;
    use std::collections::VecDeque;

    /// A chat completions server that streams its replies in order, one a
    /// request, and keeps the bodies it was sent.
    async fn recording_model(replies: Vec<Value>) -> (String, Arc<std::sync::Mutex<Vec<Value>>>) {
        use axum::routing::post;
        let replies = Arc::new(std::sync::Mutex::new(VecDeque::from(replies)));
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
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

    /// The loop's handles over nothing, with one chat row: `base`.
    fn state_on(base: &str) -> TestChat {
        let chat = test_chat();
        chat.settings.edit(|layer| {
            layer.llm_rows = Some(crate::testing::rows_of(json!([{"service": "openai", "url": base, "group": "cloud", "model": "m", "id": "row"}])));
        });
        chat
    }

    fn input<'a>(models: &'a TurnModels, approval: &'a ApprovalPolicy, previous: Vec<Prior>, message: &str) -> TurnInput<'a> {
        TurnInput {
            uid: 1000,
            language: Default::default(),
            models,
            approval,
            hosts: HostToolSet::default(),
            conversation: None,
            selected_parent_path: "/",
            selected_note: None,
            user_message: message.to_string(),
            user_images: Vec::new(),
            followup: None,
            previous,
            window: None,
            instructions: None,
            files_note: None,
            has_read: false,
            note: RequestNote::default(),
        }
    }

    async fn events_of(rx: &mut mpsc::Receiver<Value>) -> Vec<Value> {
        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        events
    }

    fn roles(messages: &[Value]) -> Vec<&str> {
        messages.iter().filter_map(|message| message["role"].as_str()).collect()
    }

    /// An app with one tool that reads.
    struct Notes;

    #[async_trait::async_trait]
    impl HostTools for Notes {
        fn id(&self) -> &str {
            "notes"
        }

        fn tools(&self) -> Vec<HostToolSpec> {
            vec![HostToolSpec { reads: true, ..HostToolSpec::new("find_note", "メモを探します。", json!({"type": "object"})) }]
        }

        async fn call(&self, _: HostToolCall) -> HostToolOutcome {
            HostToolOutcome::Done { content: "メモ: 買い物リスト".into(), summary: None, sources: Vec::new(), images: Vec::new(), data: None, files: Vec::new() }
        }
    }

    fn call_of(id: &str, name: &str, arguments: Value) -> Value {
        json!({"tool_calls": [{"index": 0, "id": id, "function": {"name": name, "arguments": arguments.to_string()}}]})
    }

    /// The loop answers from the turns it is given, and keeps nothing of the
    /// conversation: no conversation exists in the store when it is done, and
    /// the closing events are left to the caller.
    #[tokio::test]
    async fn the_loop_answers_from_the_turns_it_is_given_and_writes_nothing() {
        let (base, seen) = recording_model(vec![json!({"content": "はい"})]).await;
        let chat = state_on(&base);
        let state = &chat.context;
        let models = TurnModels::resolve(state, Some("row")).unwrap();
        let approval = ApprovalPolicy::default();
        let previous = vec![Prior { role: "user", content: "前の質問".into() }, Prior { role: "assistant", content: "前の答え".into() }];
        let (tx, mut rx) = mpsc::channel(256);

        let outcome = run_turn(state, input(&models, &approval, previous, "次の質問"), &tx).await;

        assert_eq!((outcome.end, outcome.final_reply.as_str()), (TurnEnd::Answered, "はい"));
        let sent = seen.lock().unwrap()[0]["messages"].clone();
        let texts: Vec<&str> = sent.as_array().unwrap().iter().filter_map(|message| message["content"].as_str()).collect();
        assert!(texts.contains(&"前の質問") && texts.contains(&"前の答え"), "{texts:?}");
        assert_eq!(texts.last(), Some(&"次の質問"));
        assert_eq!(
            outcome.transcript_append,
            vec![json!({"role": "user", "content": "次の質問"}), json!({"role": "assistant", "content": "はい"})],
            "what the turn adds: the user's message and the answer"
        );
        let events = events_of(&mut rx).await;
        assert!(events.iter().any(|event| event["type"] == "draft_token" || event["type"] == "token"), "the answer streams");
        assert!(events.iter().all(|event| event["type"] != "done" && event["type"] != "metadata"), "the caller closes the stream");
    }

    /// What a tool turn adds holds the model's call, the tool's result and the
    /// answer, in the order the model read them (§7 of the plan: the caller
    /// keeps them for the next turn).
    #[tokio::test]
    async fn a_tool_turn_adds_the_call_the_result_and_the_answer() {
        let (base, _) = recording_model(vec![call_of("c1", "find_note", json!({})), json!({"content": "買い物リストでした"})]).await;
        let chat = state_on(&base);
        let state = &chat.context;
        let models = TurnModels::resolve(state, Some("row")).unwrap();
        let approval = ApprovalPolicy::default();
        let (tx, _rx) = mpsc::channel(256);
        let mut given = input(&models, &approval, Vec::new(), "メモを探して");
        given.hosts = HostToolSet::new(vec![Arc::new(Notes)]).unwrap();

        let outcome = run_turn(state, given, &tx).await;

        assert_eq!(outcome.end, TurnEnd::Answered);
        assert_eq!(roles(&outcome.transcript_append), ["user", "assistant", "tool", "assistant"]);
        assert_eq!(outcome.transcript_append[1]["tool_calls"][0]["function"]["name"], "find_note");
        assert!(outcome.transcript_append[2]["content"].as_str().unwrap().contains("メモ: 買い物リスト"));
        assert_eq!(outcome.transcript_append[3]["content"], "買い物リストでした");
        assert!(outcome.ctx.has_read, "a read tool's result is a read");
    }

    /// A card that stops the turn is put through the card store the loop is
    /// given, tied to the conversation the loop is told, and the turn ends
    /// waiting for the click.
    #[tokio::test]
    async fn a_card_goes_through_the_pending_store_the_loop_is_given() {
        let question = json!({"questions": [{"question": "どの形式にしますか？", "header": "形式", "options": ["mp4", "webm"]}]});
        let (base, seen) = recording_model(vec![call_of("c1", ASK_USER_TOOL, question)]).await;
        let chat = state_on(&base);
        let state = &chat.context;
        let models = TurnModels::resolve(state, Some("row")).unwrap();
        let approval = ApprovalPolicy::default();
        let (tx, mut rx) = mpsc::channel(256);
        let conversation = TurnRecord { session_id: "s1".into(), assistant_message_id: "m1".into() };
        let mut given = input(&models, &approval, Vec::new(), "動画を変換して");
        given.conversation = Some(&conversation);

        let outcome = run_turn(state, given, &tx).await;

        assert_eq!(outcome.end, TurnEnd::WaitingApproval);
        assert_eq!(seen.lock().unwrap().len(), 1, "the turn stopped at the card");
        let events = events_of(&mut rx).await;
        let card = events.iter().find_map(|event| event.get("pending_operation").filter(|card| !card.is_null())).expect("the card on the stream");
        let id = field_str(card, "operation_id").unwrap();
        assert_eq!(outcome.ctx.pending_operations.len(), 1);
        match chat.pending.take(id, 1000, 3600).unwrap() {
            PendingTake::Found { session_id, .. } => assert_eq!(session_id.as_deref(), Some("s1"), "the card is tied to the conversation the loop was told"),
            other => panic!("the card went through the store the loop is given: {other:?}"),
        }
        assert!(matches!(chat.pending.take(id, 1000, 3600).unwrap(), PendingTake::Missing), "taking a card takes it out");
    }

    /// The note of the conversation's files, which the driver made of the files
    /// store, is a message of its own ahead of the user's: the loop reads no
    /// files store for it.
    #[tokio::test]
    async fn the_note_of_the_files_the_loop_is_given_reaches_the_model() {
        let (base, seen) = recording_model(vec![json!({"content": "はい"})]).await;
        let chat = state_on(&base);
        let state = &chat.context;
        let models = TurnModels::resolve(state, Some("row")).unwrap();
        let approval = ApprovalPolicy::default();
        let (tx, _rx) = mpsc::channel(256);
        let conversation = TurnRecord { session_id: "s1".into(), assistant_message_id: "m1".into() };
        let mut given = input(&models, &approval, Vec::new(), "続きです");
        given.conversation = Some(&conversation);
        given.files_note = Some("この会話のファイル: chat:f1 memo.txt".to_string());

        run_turn(state, given, &tx).await;

        assert_eq!(chat.files.lists(), 0, "the loop lists no files itself");
        let sent = seen.lock().unwrap()[0]["messages"].to_string();
        assert!(sent.contains("chat:f1") && sent.contains("memo.txt"), "{sent}");
    }

    /// A model that cannot be asked fails the turn: the error is the answer,
    /// and nothing of it is closed (the caller says `done`).
    #[tokio::test]
    async fn a_model_that_cannot_be_asked_fails_the_turn() {
        let chat = state_on("http://127.0.0.1:9/v1");
        let state = &chat.context;
        let models = TurnModels::resolve(state, Some("row")).unwrap();
        let approval = ApprovalPolicy::default();
        let (tx, mut rx) = mpsc::channel(256);

        let outcome = run_turn(state, input(&models, &approval, Vec::new(), "こんにちは"), &tx).await;

        assert_eq!(outcome.end, TurnEnd::Failed);
        assert!(outcome.final_reply.starts_with("(エラー:"), "{}", outcome.final_reply);
        let events = events_of(&mut rx).await;
        assert!(events.iter().any(|event| event["type"] == "token" && event["content"] == outcome.final_reply.as_str()));
        assert!(events.iter().all(|event| event["type"] != "done"));
    }

    fn entry(role: &'static str, text: &str) -> Prior {
        Prior { role, content: text.to_string() }
    }

    #[test]
    fn the_history_keeps_the_newest_turns_that_fit_and_starts_on_a_question() {
        let entries = vec![
            entry("user", &"あ".repeat(100)),      // 100 tokens
            entry("assistant", &"い".repeat(100)), // 100
            entry("user", &"う".repeat(100)),      // 100
            entry("assistant", &"え".repeat(100)), // 100
        ];
        // Room for three: the oldest question goes, and the answer to it
        // would open the history, so it goes too.
        let kept = fit_history(entries.clone(), Some(320));
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].role, "user");
        assert!(kept[0].content.starts_with('う'));
        // Unknown window: everything that was read.
        assert_eq!(fit_history(entries.clone(), None).len(), 4);
        // No room at all.
        assert!(fit_history(entries, Some(10)).is_empty());
    }

    #[test]
    fn messages_kept_whole_are_cut_at_a_question_and_never_inside_a_call() {
        let call = json!({"role": "assistant", "content": "", "tool_calls": [{"id": "c", "function": {"name": "f", "arguments": "{}"}}]});
        let result = json!({"role": "tool", "tool_call_id": "c", "content": "ok"});
        let earlier = vec![
            json!({"role": "user", "content": "あ".repeat(60)}),
            call.clone(),
            result.clone(),
            json!({"role": "assistant", "content": "い".repeat(60)}),
            json!({"role": "user", "content": "う".repeat(30)}),
            json!({"role": "assistant", "content": "え".repeat(30)}),
        ];
        // Room for the last two turns' messages and the tail of the first: the
        // result is left out, so the call before it is too.
        let kept = fit_messages(earlier.clone(), Some(300), 40, None);
        assert_eq!(kept.iter().filter_map(|message| message["role"].as_str()).collect::<Vec<_>>(), ["user", "assistant"]);
        assert_eq!(fit_messages(earlier.clone(), None, 0, None).len(), 6);
        assert!(fit_messages(earlier, Some(100), 40, None).is_empty());
    }

    #[test]
    fn the_budget_is_half_the_window_less_the_fixed_part() {
        assert_eq!(history_budget(Some(32_768), 7_541), Some(16_384 - 7_541));
        assert_eq!(history_budget(Some(8_192), 7_541), Some(0));
        assert_eq!(history_budget(None, 100), None);
        assert_eq!(history_budget(Some(0), 100), None);
        // Japanese is three bytes a character: about a token each.
        assert_eq!(estimate_tokens("こんにちは"), 5);
        assert_eq!(estimate_tokens("hello world!"), 4);
    }
}
