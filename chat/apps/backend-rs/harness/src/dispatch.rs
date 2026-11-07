//! The tools the loop runs itself, and the cards it runs: a call by its name
//! (`dispatch_tool`), and a card after its click (`execute_pending_operation_in`).
//! The tools of the app that runs the loop are the app's own: asked through
//! `OwnHosts`.

use super::*;

pub async fn dispatch_tool(
    state: &ChatContext,
    uid: u32,
    call: &ToolCall,
    step: usize,
    selected_parent_path: &str,
    // The rows the turn runs with: what a tool that shows the model a
    // picture asks whether its row takes images.
    models: &TurnModels,
    // `run_code` files its pictures under the turn's assistant message, so
    // they survive a reload instead of living in the event stream.
    turn: Option<&TurnRecord>,
    // What a vision model is asked for in a tool's image descriptions.
    language: super::language::Language,
) -> Result<ToolResult, ToolError> {
    let settings = state.settings.current();
    let Some(tool) = Tool::named(&call.name) else {
        if call.name.starts_with("mcp__") {
            // The pictures and sounds of the result go under the turn's message,
            // and a picture is shown to the model when its row takes them.
            let file_to = turn.map(FileTo::of_turn);
            let sink = McpSink { state, file_to: file_to.as_ref(), models: Some(models) };
            let mut result = state.chat.mcp.call_tool(&settings.ai_tool_policy, Some(&sink), &call.name, call.arguments.clone()).await?;
            result.tool = call.name.clone();
            result.call_id = call.id.clone();
            result.step = step;
            return Ok(result);
        }
        // A tool of the app's own (the files, the media): run as the loop runs it.
        let host_turn = HostTurn { uid, models, turn, language, selected_parent_path, progress: None };
        if let Some(result) = state.own.run_named(state, &host_turn, call, step).await {
            return result;
        }
        return Err(ToolError::final_error(format!("Unknown tool: {}", call.name)));
    };
    // The switch of the tool's row and the policy, now: a tool the admin took
    // out while the turn ran does not run (the dispatch used to look again in
    // some arms).
    let delegable = delegable_rows(models.rows(), Some(&models.steps_row()));
    if let Some(refused) = tool.refusal(&Offer::new(&settings, &state.liveness, &delegable)) {
        return Err(refused);
    }
    // The conversation the call runs in: where a `chat:<id>` is looked for.
    match tool {
        Tool::RunCode => Ok(run_code_impl(state, uid, call, step, selected_parent_path, models, turn).await?),
        Tool::WebSearch => Ok(run_web_search(state, &call.arguments, &call.id, step, turn).await?),
        Tool::HttpRequest => Ok(run_http_request(state, &call.arguments, &call.id, step).await?),
        Tool::CreateSimulation => create_simulation_impl(state, call, step, turn).await,
        // The turn's own tools run in its loop (`AgentLoop`).
        Tool::TodoWrite | Tool::AskUser | Tool::Task | Tool::SearchTools => Err(ToolError::final_error(format!("{} is the conversation's own tool", tool.name()))),
    }
}

pub async fn execute_mcp_operation(state: &ChatContext, operation: &Value, file_to: Option<&FileTo>) -> Result<Value, ToolError> {
    // No models: what the card ran is told to the model after the click, and
    // a picture in it is the model's to open (`open_original_file`).
    let sink = McpSink { state, file_to, models: None };
    state.chat.mcp.execute_operation(&state.settings.current().ai_tool_policy, operation.clone(), Some(&sink)).await
}

#[cfg(any(test, feature = "test-support"))]
pub async fn execute_pending_operation(
    state: &ChatContext,
    uid: u32,
    operation: &Value,
) -> Result<Value, ToolError> {
    execute_pending_operation_in(state, uid, operation, None).await
}

/// [`execute_pending_operation`] for a card that knows its message: what it
/// makes in the conversation (an MCP result's pictures and sounds) goes under
/// `file_to`.
pub async fn execute_pending_operation_in(
    state: &ChatContext,
    uid: u32,
    operation: &Value,
    file_to: Option<&FileTo>,
) -> Result<Value, ToolError> {
    // A card of an app that runs in this process: its click is the app's. Its
    // tools may run long (a download, a job): a stop of the turn drops the run,
    // as it drops an app's that is only talked to.
    if operation.get(HOST_CALL_FIELD).is_some() {
        return unless_turn_stopped(execute_own_operation(state, uid, operation)).await;
    }
    let kind = field_str(operation, "kind").ok_or_else(|| "kind is required".to_string())?;
    if let Some(tool) = Tool::named(kind) {
        // A card made before the admin took its tool out does not run after
        // (SR-4, SE-78): the switch of the tool's row, at the click as at the
        // card.
        let settings = state.settings.current();
        if let Some(refused) = tool.refusal(&Offer::new(&settings, &state.liveness, &[])) {
            return Err(refused);
        }
        return match tool {
            Tool::WebSearch => unless_turn_stopped(async { Ok(execute_web_search_operation(state, operation).await?) }).await,
            Tool::HttpRequest => unless_turn_stopped(async { Ok(execute_http_request_operation(state, operation).await?) }).await,
            // The tools whose calls are not cards.
            Tool::RunCode
            | Tool::TodoWrite
            | Tool::AskUser
            | Tool::Task
            | Tool::SearchTools
            | Tool::CreateSimulation => Err(ToolError::final_error(format!("unsupported operation kind: {kind}"))),
        };
    }
    match kind {
        "mcp_call" => unless_turn_stopped(execute_mcp_operation(state, operation, file_to)).await,
        HOST_TOOL_KIND => unless_turn_stopped(execute_host_operation(state, uid, operation)).await,
        // A read the click let through runs as any tool does: dropped at a stop.
        READ_TOOL_KIND => unless_turn_stopped(execute_read_tool_operation(state, uid, operation)).await,
        TASK_DELEGATE_KIND => Ok(execute_task_delegate_operation(state, uid, operation).await?),
        "code_sandbox_save" => Ok(execute_code_sandbox_save(state, uid, operation).await?),
        _ => Err(ToolError::final_error(format!("unsupported operation kind: {kind}"))),
    }
}
