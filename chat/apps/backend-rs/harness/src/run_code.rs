//! The `run_code` tool: model-written Python in a throwaway container
//! (chat-code-execution-2026-09-24.md).
//!
//! The isolation itself is the sandbox broker's (`code_sandbox`, which asks it).
//! What lives here is the part that has to know about this system: which files
//! the user is allowed to hand in, where the pictures that come back are kept,
//! and the fact that nothing the container produced may reach storage without
//! the user saying so. Whether the tool is offered at all is the machine's
//! (`TurnSettings::code_sandbox_enabled`: the operator's switch, and the broker
//! saying a run can start).

use super::*;
use crate::code_sandbox::{
    queue_wait, run_python, safe_file_name, sandbox_gate,
    SandboxInput, SandboxLimits, SandboxRun,
};

/// The argument keys the handler takes input files from. The schema declares
/// only the first, and the model's arguments are not checked against it, so
/// the other two arrive too. Whatever decides if a call reads the user's
/// storage (the read card, the conversation's read flag) has to look at the
/// same keys (security-review-fixes-2026-10-12.md SE-34).
pub const RUN_CODE_INPUT_KEYS: [&str; 3] = ["input_files", "inputs", "files"];

/// The paths a `run_code` call asks to have copied into the sandbox.
pub fn run_code_input_paths(arguments: &Value) -> Vec<String> {
    RUN_CODE_INPUT_KEYS
        .iter()
        .flat_map(|key| parse_string_list(arguments.get(*key)))
        .collect()
}

/// Whether a `run_code` call names an input file under any of the keys. It
/// reads the values as widely as any read tool's target (a nested list, an
/// object with a `path`), so a shape the handler might one day accept is
/// already a read here.
pub fn run_code_reads_inputs(arguments: &Value) -> bool {
    RUN_CODE_INPUT_KEYS
        .iter()
        .any(|key| !parse_source_values(arguments.get(*key)).is_empty())
}

/// Reading a file for the sandbox is a read like any other: it goes through
/// the same resolution and the same ACL check as `read_file`, and the
/// container gets a copy rather than a path.
pub async fn collect_inputs(
    state: &ChatContext,
    uid: u32,
    session: Option<&str>,
    targets: &[String],
    limits: &SandboxLimits,
) -> Result<(Vec<SandboxInput>, Vec<String>), String> {
    let mut inputs = Vec::new();
    let mut notes = Vec::new();
    let mut total: u64 = 0;

    for target in targets {
        let target = target.trim();
        if target.is_empty() {
            continue;
        }
        // A file of the conversation is read through its one door
        // (`chat_files`); a path of the storage as `read_file` reads it.
        // `_held` keeps the descriptor of a mount's file open until its
        // bytes are read.
        let (display_name, size, _held, path);
        if let Some(id) = super::chat_lookup::reference_id(target) {
            let file = super::chat_lookup::resolve(state, uid, session, id).map_err(|error| error.message)?;
            (display_name, size, _held, path) = (file.name, file.size, None, file.path);
        } else {
            let input = state.code_files.open_input(state, uid, target).await?;
            (display_name, size, _held, path) = (input.name, input.size, input.held, input.path);
        }
        // The budget is checked before the read, and the read cannot exceed
        // it: `input_files` may name any visible file, videos included.
        let over_budget = || {
            format!(
                "input_files の合計が上限 ({} bytes) を超えました",
                limits.max_input_bytes
            )
        };
        let remaining = limits.max_input_bytes.saturating_sub(total);
        if size > remaining {
            return Err(over_budget());
        }
        let bytes = read_capped(&path, remaining)
            .await
            .map_err(|error| format!("{target} を読めません: {error}"))?;
        total = total.saturating_add(bytes.len() as u64);
        // The note below is what the model opens, so it has to say the name
        // that is actually there. Two things can move it: the runner's own
        // sanitising, and a collision with a file of the same name from
        // another directory, which would otherwise land on top of the first.
        let name = safe_file_name(&display_name)
            .ok_or_else(|| format!("{display_name} はサンドボックスに渡せない名前です"))?;
        let name = unique_name(&name, &inputs);
        notes.push(format!("{} ({} bytes)", name, bytes.len()));
        inputs.push(SandboxInput { name, bytes });
    }

    Ok((inputs, notes))
}

/// `name`, or `name-2` / `name-3` ... if the run already has one, or if it is the
/// code's own file (`__main__.py`, which the broker refuses as an input's name),
/// within the longest name the broker takes (`MAX_NAME_BYTES`): the stem is cut
/// (at a character's end) to make room, and the extension stays. An extension of
/// more than 16 bytes is taken as part of the stem.
pub fn unique_name(name: &str, taken: &[SandboxInput]) -> String {
    use ai_chat_sandbox_broker::wire::{ENTRYPOINT, MAX_NAME_BYTES};
    let used = |candidate: &str| candidate == ENTRYPOINT || taken.iter().any(|input| input.name == candidate);
    if !used(name) {
        return name.to_string();
    }
    let path = FsPath::new(name);
    let ext = path.extension().and_then(|ext| ext.to_str()).filter(|ext| !ext.is_empty() && ext.len() <= 16);
    let stem = match ext {
        Some(ext) => &name[..name.len() - ext.len() - 1],
        None => name,
    };
    let with = |suffix: &str| {
        let tail = match ext {
            Some(ext) => format!("{suffix}.{ext}"),
            None => suffix.to_string(),
        };
        let mut room = MAX_NAME_BYTES.saturating_sub(tail.len());
        while room > 0 && !stem.is_char_boundary(room.min(stem.len())) {
            room -= 1;
        }
        format!("{}{tail}", &stem[..room.min(stem.len())])
    };
    for index in 2..100 {
        let candidate = with(&format!("-{index}"));
        if !used(&candidate) {
            return candidate;
        }
    }
    with(&format!("-{}", Uuid::new_v4().simple()))
}

/// What the model reads back. The exit status comes first because that is
/// what decides whether it should try again.
pub fn model_report(run: &SandboxRun, input_notes: &[String], figures_shown: bool) -> String {
    let mut lines = Vec::new();
    if run.timed_out {
        lines.push("結果: 時間切れで打ち切りました。処理を軽くするか、対象を絞ってください。".to_string());
    } else if run.succeeded() {
        lines.push(format!("結果: 正常終了 ({} ms)", run.duration_ms));
    } else {
        lines.push(format!(
            "結果: 異常終了 (exit={}) — 下の stderr を読んで直してください",
            run.exit_code
                .map(|code| code.to_string())
                .unwrap_or_else(|| "不明".to_string())
        ));
    }
    if !input_notes.is_empty() {
        lines.push(format!("渡したファイル: {}", input_notes.join(", ")));
    }
    if !run.stdout.trim().is_empty() {
        lines.push(format!("stdout:\n{}", run.stdout.trim_end()));
    }
    if !run.stderr.trim().is_empty() {
        lines.push(format!("stderr:\n{}", run.stderr.trim_end()));
    }
    if run.stdout.trim().is_empty() && run.stderr.trim().is_empty() && run.succeeded() {
        lines.push("stdout は空でした。数値を答えに使うなら print してください。".to_string());
    }
    if !run.outputs.is_empty() {
        let names = run
            .outputs
            .iter()
            .map(|output| output.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        // Only claim the user can see them when they were actually filed.
        // Telling the model a picture is on screen when it is not makes it
        // answer "as you can see in the chart above" about nothing.
        let shown = if figures_shown {
            " (画像はそのままユーザーの画面に出ています)"
        } else {
            ""
        };
        lines.push(format!("作業ディレクトリに残ったファイル: {names}{shown}"));
    }
    if run.dropped_outputs > 0 {
        lines.push(format!(
            "注記: 上限を超えたため {} 件の出力を捨てました",
            run.dropped_outputs
        ));
    }
    lines.join("\n")
}

/// Park what the run produced in the conversation's attachment store.
///
/// The bytes cannot ride in the trace: a JSON column over `MAX_JSON_CHARS`
/// is dropped whole on the way into SQLite, so one chart would take the
/// turn's whole trace with it. Filing them as attachments also gives the
/// save path (below) somewhere to copy from without holding megabytes in
/// the pending-operation store.
pub async fn store_outputs(
    state: &ChatContext,
    turn: Option<&TurnRecord>,
    run: &SandboxRun,
) -> Vec<Value> {
    let Some(turn) = turn else {
        return Vec::new();
    };
    let mut stored = Vec::new();
    for output in &run.outputs {
        let kind = if output.is_inline_image() {
            "image"
        } else if output.mime.starts_with("text/") || output.mime == "application/json" {
            "text"
        } else {
            "document"
        };
        let attachment_id = match state.chat_files.append(
            &turn.assistant_message_id,
            None,
            kind,
            &output.name,
            &output.mime,
            output.bytes.len() as i64,
        ) {
            Ok(id) => id,
            Err(error) => {
                tracing::warn!(%error, "run_code: recording an output failed");
                continue;
            }
        };
        if !state.chat_files.write_bytes(&turn.session_id, &attachment_id, &output.bytes).await {
            tracing::warn!(attachment_id, "run_code: output bytes went nowhere");
            continue;
        }
        stored.push(json!({
            "id": attachment_id,
            "name": output.name,
            "mime": output.mime,
            "size": output.bytes.len(),
            "kind": kind,
        }));
    }
    stored
}

/// The confirmation card for writing results into the user's storage.
///
/// Nothing is written here. The bytes are already in the attachment store,
/// so the operation carries ids, and the copy happens in
/// `execute_code_sandbox_save` once the user (or their standing permission)
/// says yes -- the same road every other file-changing tool takes.
pub async fn build_save_operation(
    state: &ChatContext,
    uid: u32,
    args: &Value,
    selected_parent_path: &str,
    stored: &[Value],
) -> Result<Value, String> {
    if stored.is_empty() {
        return Err(
            "保存できる成果物がありません。作業ディレクトリに新しいファイルを書いてください (例: plt.savefig('chart.png'))。渡した入力ファイルと同じ名前のものは成果物として扱わないので、変更したものを返すときは別名で保存してください"
                .to_string(),
        );
    }
    let requested = field_str_any(args, &["output_parent_path", "parent_path", "output_path"])
        .unwrap_or("")
        .trim()
        .to_string();
    let parent_path = if requested.is_empty() {
        if selected_parent_path.trim().is_empty() {
            "/".to_string()
        } else {
            selected_parent_path.to_string()
        }
    } else {
        requested
    };

    let file_names = stored.iter().filter_map(|file| file.get("name").and_then(Value::as_str).map(str::to_string)).collect::<Vec<_>>();
    state.code_files.check_save(state, uid, &parent_path, &file_names).await?;

    let names = stored
        .iter()
        .filter_map(|file| file.get("name").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join(", ");
    let summary = format!("{parent_path} に {} 件保存します: {names}", stored.len());
    let mut pending = pending_operation(
        "code_sandbox_save",
        json!({
            "parent_path": parent_path,
            "files": stored,
        }),
        parent_path.clone(),
        names,
        summary,
        "コード実行の成果物をファイルとして書き込みます。",
    );
    set_pending_expected_absent(&mut pending, true);
    Ok(pending)
}

/// The approved half of `code_sandbox_save`.
///
/// Ownership is re-checked here rather than trusted from the operation:
/// `get_attachment` only returns a row whose conversation belongs to this
/// uid, so an operation replayed with someone else's ids finds nothing.
pub async fn execute_code_sandbox_save(
    state: &ChatContext,
    uid: u32,
    operation: &Value,
) -> Result<Value, String> {
    if !state.liveness.deployment().sandbox().save_enabled {
        return Err("成果物のファイル保存は無効です".to_string());
    }
    let args = operation
        .get("arguments")
        .ok_or_else(|| "arguments is required".to_string())?;
    let parent_path = field_str(args, "parent_path").unwrap_or("/").to_string();
    let files = args
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| "files is required".to_string())?;

    let uploaded = state.code_files.save(state, uid, &parent_path, files).await?;

    let context = format!("{} に {} 件保存しました", parent_path, uploaded.len());
    Ok(json!({
        "status": "ok",
        "context": context,
        "uploaded_count": uploaded.len(),
        "uploaded": uploaded,
    }))
}

/// The copies of a run's inline figures that the model may be shown, as
/// base64, and how many figures could not be given. At most the bytes the
/// other direct image inputs allow, in all of a run's figures.
pub async fn figure_copies_for_model(state: &ChatContext, outputs: &[crate::code_sandbox::SandboxOutput]) -> (Vec<String>, usize) {
    let mut images = Vec::new();
    let mut skipped = 0usize;
    for output in outputs.iter().filter(|output| output.is_inline_image()) {
        match state.images.copy_bytes(output.bytes.clone(), &output.mime).await {
            Ok(copy) if copy.bytes.len() <= state.chat.deployment.direct_image_max_bytes() => {
                images.push(BASE64_STANDARD.encode(&copy.bytes));
            }
            Ok(_) => skipped += 1,
            Err(error) => {
                tracing::warn!(name = %output.name, %error, "run_code: a figure was not given to the model");
                skipped += 1;
            }
        }
    }
    (images, skipped)
}

pub async fn run_code_impl(
    state: &ChatContext,
    uid: u32,
    call: &ToolCall,
    step: usize,
    selected_parent_path: &str,
    models: &TurnModels,
    turn: Option<&TurnRecord>,
) -> Result<ToolResult, String> {
    if !state.settings.current().code_sandbox_enabled {
        return Err("コード実行は管理者が無効にしています".to_string());
    }

    let code = field_str_any(&call.arguments, &["code", "source", "script", "python"])
        .unwrap_or("")
        .trim()
        .to_string();
    if code.is_empty() {
        return Err("code is required".to_string());
    }

    let sandbox = state.chat.deployment.sandbox();
    let limits = sandbox.limits.clone();
    // The wait for a slot comes before the inputs are read, so that runs in
    // the queue hold no copies of files (security-review-2026-10-06.md SR-27).
    let slot = sandbox_gate(sandbox.concurrent, sandbox.concurrent_per_user, sandbox.concurrent_per_group).acquire_in(state.own.sandbox_group(uid), uid, queue_wait(&limits)).await?;

    let targets = run_code_input_paths(&call.arguments);
    let (inputs, input_notes) = collect_inputs(state, uid, turn.map(|turn| turn.session_id.as_str()), &targets, &limits).await?;

    // Asking to save where saving is switched off is not a reason to refuse
    // the calculation: the chart in the conversation is most of the value.
    // Run it, then say why the file did not land.
    let save_requested = as_bool(call.arguments.get("save_outputs")).unwrap_or(false);
    let save_blocked = (save_requested && !sandbox.save_enabled).then_some(
        "このインスタンスでは成果物をファイルとして保存できません (管理者設定)。結果は会話の中にだけ残ります",
    );

    let run = run_python(&code, &inputs, &limits, slot).await?;
    let stored = store_outputs(state, turn, &run).await;
    let figures = stored
        .iter()
        .filter(|file| {
            file.get("kind")
                .and_then(Value::as_str)
                .map(|kind| kind == "image")
                .unwrap_or(false)
        })
        .cloned()
        .collect::<Vec<_>>();

    let mut result = ToolResult::ok(
        &call.name,
        &call.id,
        step,
        model_report(&run, &input_notes, !figures.is_empty()),
    );
    result.summary = Some(if run.timed_out {
        "時間切れ".to_string()
    } else if run.succeeded() {
        format!("正常終了 ({} ms)", run.duration_ms)
    } else {
        "異常終了".to_string()
    });
    if !run.succeeded() {
        // Not an error result: a traceback is exactly what the model needs
        // to write the next attempt, and an error result would push it into
        // the "same tool failed twice" cutoff instead.
        result.detail = Some("コードの実行に失敗しました".to_string());
    }
    result.duration_ms = Some(run.duration_ms);
    result.file_count = Some(run.outputs.len());

    // A vision model can look at its own chart and notice the axis is wrong.
    //
    // What it is shown is a copy a converter decoded and encoded again, as for
    // every other image the model is given (image_copy.rs). The figure's own
    // bytes are whatever the model's code wrote to the file, a name ending
    // `.png` or not, and went to the model's server as they were
    // (security-review-2026-10-10.md SD-22). One that does not convert is
    // left on the screen only.
    if !figures.is_empty()
        && state.chat.deployment.direct_image_input()
        && turn_takes_images(state, models).await
    {
        let (images, skipped) = figure_copies_for_model(state, &run.outputs).await;
        result.llm_images = images;
        if skipped > 0 {
            result.content = format!(
                "{}\n図のうち {skipped} 枚は、モデルに見せられる形に変換できなかったので、画面にだけ出しています。",
                result.content
            );
        }
    }

    result.raw = Some(json!({
        "exit_code": run.exit_code,
        "timed_out": run.timed_out,
        "outputs": run
            .outputs
            .iter()
            .map(|output| json!({"name": output.name, "mime": output.mime, "size": output.bytes.len()}))
            .collect::<Vec<_>>(),
        "dropped_outputs": run.dropped_outputs,
    }));
    // The trace is a JSON column with a size cap, and a column over it is
    // dropped whole. A long generated script must not be what costs the
    // turn its trace, so the panel gets a readable prefix.
    let mut ran = CodePayload { code: trim_text(&code, 8_000), figures, save_to_app: None };

    // Only now, and only when asked: the run is over, the bytes are parked,
    // and writing them into the user's tree is a separate decision they
    // confirm (chat-code-execution-2026-09-24.md).
    //
    // A problem on the save side is reported *inside* the result, never
    // instead of it. Returning `Err` here threw away a run that had already
    // happened -- its stdout, its traceback, its chart -- and handed the
    // model a bare "cannot save", which it answered by running the same code
    // again. The run is the result; the save is a request about it.
    if let Some(reason) = save_blocked {
        result.content = format!("{}\n{reason}", result.content);
        ran.save_to_app = Some(false);
    } else if save_requested && run.succeeded() {
        match build_save_operation(state, uid, &call.arguments, selected_parent_path, &stored).await
        {
            Ok(pending) => {
                result.pending_operation = Some(pending);
                ran.save_to_app = Some(true);
            }
            Err(error) => {
                result.content =
                    format!("{}\nファイルへの保存はできませんでした: {error}", result.content);
                ran.save_to_app = Some(false);
            }
        }
    }
    result.payload = ToolPayload::Code(ran);

    Ok(result)
}

#[cfg(test)]
mod figure_tests {
    use super::*;
    use crate::code_sandbox::SandboxOutput;
    use crate::testing::test_chat_with_images;

    fn output(name: &str, mime: &str, bytes: Vec<u8>) -> SandboxOutput {
        SandboxOutput { name: name.to_string(), mime: mime.to_string(), bytes }
    }

    /// SD-22: a figure the model's own code wrote is not handed on as it
    /// is. What is not an image, whatever its name and type say, is left
    /// on the screen; what is one goes as the converter's JPEG, not as the
    /// bytes the sandbox wrote. An SVG is not a figure for the model. (The
    /// converter is made up here: it takes what starts as a PNG with a header.)
    #[tokio::test]
    async fn the_model_is_shown_a_converted_copy_of_a_figure() {
        let chat = test_chat_with_images();
        let fake = output("chart.png", "image/png", b"\x89PNG\r\n\x1a\nnot really a picture".to_vec());
        let svg = output("chart.svg", "image/svg+xml", b"<svg/>".to_vec());
        let text = output("note.txt", "text/plain", b"hello".to_vec());
        let (images, skipped) = figure_copies_for_model(&chat.context, &[fake, svg, text]).await;
        assert!(images.is_empty(), "{images:?}");
        assert_eq!(skipped, 1);

        let png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR a picture".to_vec();
        let (images, skipped) = figure_copies_for_model(&chat.context, &[output("chart.png", "image/png", png.clone())]).await;
        assert_eq!(skipped, 0);
        let copy = BASE64_STANDARD.decode(&images[0]).unwrap();
        assert!(copy.starts_with(&[0xff, 0xd8]), "a JPEG the converter wrote");
        assert_ne!(copy, png);
    }
}

#[cfg(test)]
mod name_tests {
    use super::*;
    use ai_chat_sandbox_broker::wire::{plain_name, MAX_NAME_BYTES};

    fn input(name: &str) -> SandboxInput {
        SandboxInput { name: name.to_string(), bytes: Vec::new() }
    }

    /// An input named as the code's own file, or as one already there, gets
    /// another name the broker takes: within its longest, its extension kept, cut
    /// at a character's end.
    #[test]
    fn an_inputs_name_is_one_the_broker_takes() {
        assert_eq!(unique_name("__main__.py", &[]), "__main__-2.py");
        assert_eq!(unique_name("売上.csv", &[input("売上.csv")]), "売上-2.csv");
        assert_eq!(unique_name("売上.csv", &[input("売上.csv"), input("売上-2.csv")]), "売上-3.csv");
        assert_eq!(unique_name("README", &[input("README")]), "README-2");
        assert_eq!(unique_name("data.json", &[input("other.json")]), "data.json");
        let long = format!("{}.csv", "あ".repeat(41));
        assert_eq!(long.len(), 127);
        let renamed = unique_name(&long, &[input(&long)]);
        assert!(renamed.len() <= MAX_NAME_BYTES && renamed.ends_with("-2.csv"), "{renamed} ({} bytes)", renamed.len());
        assert!(plain_name(&renamed), "{renamed}");
        let odd = format!("x.{}", "e".repeat(40));
        let renamed = unique_name(&odd, &[input(&odd)]);
        assert!(renamed.ends_with("-2") && plain_name(&renamed), "{renamed}");
        let mut taken: Vec<SandboxInput> = vec![input("a.txt")];
        taken.extend((2..100).map(|index| input(&format!("a-{index}.txt"))));
        let last = unique_name("a.txt", &taken);
        assert!(last.starts_with("a-") && last.ends_with(".txt") && plain_name(&last) && !taken.iter().any(|input| input.name == last), "{last}");
    }
}

#[cfg(test)]
mod chat_file_tests {
    use super::*;
    use crate::testing::test_chat;

    const USER: u32 = 2000;

    /// A file of the conversation is an input to the code as a path of the
    /// storage is: copied into the sandbox's directory under its name. Only
    /// the conversation's own: another conversation's, another user's and a
    /// call outside any conversation are refused.
    #[tokio::test]
    async fn a_file_of_the_conversation_is_an_input_of_the_code() {
        let chat = test_chat();
        let state = chat.context.clone();
        chat.files.attach(USER, "s1", "sent", "売上.csv", "text/csv", b"a,b\n1,2\n");
        chat.files.make(USER, "s1", "made", "chart.png", "image/png", b"png");
        chat.files.attach(USER, "s2", "other", "other.csv", "text/csv", b"x");
        let limits = Deployment::sandbox(&FixedDeployment::default()).limits;
        let session = Some("s1");
        let (inputs, notes) = collect_inputs(&state, USER, session, &[reference("sent"), reference("made")], &limits).await.unwrap();
        assert_eq!(inputs.iter().map(|input| input.name.as_str()).collect::<Vec<_>>(), ["売上.csv", "chart.png"]);
        assert_eq!(inputs[0].bytes, b"a,b\n1,2\n");
        assert_eq!(notes.len(), 2);
        let error = collect_inputs(&state, USER, session, &[reference("other")], &limits).await.err().expect("refused");
        assert!(error.contains("この会話のファイルではありません"), "{error}");
        assert!(collect_inputs(&state, 3000, session, &[reference("sent")], &limits).await.is_err(), "another user's");
        assert!(collect_inputs(&state, USER, None, &[reference("sent")], &limits).await.is_err(), "no conversation");
    }
}
