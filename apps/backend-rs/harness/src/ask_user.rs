//! `ask_user`: the model asks the user, and the turn waits for the answer
//! (chat-ask-user-2026-10-29.md).
//!
//! A call is a card of its own kind, registered as an approval card is
//! (`register_pending_operation`): it outlives a restart and goes with its
//! conversation. Nothing runs it — not full access, not "always allow"
//! (`settle_pending_result`), not `POST /ai/operations/execute`. The answer
//! comes on the follow-up turn (`operation_followup`, outcome `answered`),
//! is checked against the question the server kept, and reaches the model as
//! what the call returned. A message the user sends from the composer while
//! a question is open answers it too (outcome `skipped`): the model is told
//! the card went unanswered and reads the message.

use super::*;

pub const ASK_USER_TOOL: &str = "ask_user";
pub const MAX_QUESTIONS: usize = 3;
pub const MAX_OPTIONS: usize = 6;
pub const QUESTION_CHARS: usize = 300;
pub const HEADER_CHARS: usize = 20;
pub const LABEL_CHARS: usize = 100;
pub const DESCRIPTION_CHARS: usize = 200;
/// The longest free text an answer keeps.
pub const ANSWER_TEXT_CHARS: usize = 2_000;
/// The longest path a place keeps.
pub const PATH_CHARS: usize = 1_024;

/// One question, as the card shows it and the server keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
pub struct Question {
    pub question: String,
    /// A short heading for the card (`形式`, `保存先`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<String>"))]
    pub header: String,
    /// None: the free text is the answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<QuestionOption>>"))]
    pub options: Vec<QuestionOption>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub multi_select: bool,
    /// The answer is a place in storage, chosen from the folder tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<Pick>,
}

/// What a question that asks for a place takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Pick {
    Folder,
    File,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct QuestionOption {
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<String>"))]
    pub description: String,
}

/// How the user answered one question, as the client sends it: the options
/// chosen (their labels), what was typed, and the place chosen from the
/// folder tree.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct QuestionAnswer {
    #[serde(default)]
    pub selected: Vec<String>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub path: String,
}

pub fn ask_user_tool_definition() -> ToolDef {
    tool_def(
        ASK_USER_TOOL,
        "ユーザーに質問し、答えを待ちます。呼ぶとこのターンは止まり、ユーザーが画面のカードで選ぶか書いて答えると、その答えがこの呼び出しの結果として返ります。\
依頼の解釈で結果が変わる分かれ目があり、ツールで調べても決められないときだけ使います (同じ名前の候補が複数ある・保存先や形式の指定が無い・進め方が複数ある)。\
questions に 1〜3 個の問いを入れます。options は選択肢 (2〜6 個がよい) で、label が答えとして返ります。「その他」は入れないでください (自由に書く欄は画面が必ず付けます)。options を省くと自由記述だけの問いになります。\
保存先のフォルダや、既にある対象のファイルを選んでもらうときは、options の代わりに pick (folder か file) を付けます。ユーザーはフォルダの木から選び、その path が答えとして返ります。",
        object_schema(
            json!({
                "questions": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_QUESTIONS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "question": {"type": "string", "description": "問いの文 (疑問文で 1 文)"},
                            "header": {"type": "string", "description": "カードの短い見出し (例: 形式、保存先)"},
                            "options": {
                                "type": "array",
                                "maxItems": MAX_OPTIONS,
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "label": {"type": "string", "description": "選択肢 (答えとして返る短い語句)"},
                                        "description": {"type": "string", "description": "選択肢の補足 (違い・結果)"},
                                    },
                                    "required": ["label"],
                                },
                            },
                            "multi_select": {"type": "boolean", "description": "複数選べるとき true"},
                            "pick": {"type": "string", "enum": ["folder", "file"], "description": "folder=保存先などのフォルダ、file=既にあるファイルを選んでもらうとき。新しいファイルの名前には使わない。options は付けない"},
                        },
                        "required": ["question"],
                    },
                },
            }),
            &["questions"],
        ),
    )
}

/// The prompt's lines about `ask_user`.
pub const ASK_USER_GUIDE: &str = "ユーザーに選んでもらうことや聞くことがあるときは、最終回答の文に問いや選択肢を書かず、ask_user を呼んでください (画面で選べるカードになり、答えがツールの結果として返ります)。ask_user は、依頼の解釈で結果が変わる分かれ目があり、ツールで調べても決められないときだけ使ってください。場所や中身は、検索・一覧・読み取りのツールで調べ、調べれば分かることは聞かないでください。確認待ちになる操作の前に「実行してよいか」を聞かないでください (確認待ちのカードが聞きます)。パスワード・API キー・トークンなどの秘密は聞かないでください。保存先や対象を path で聞くときは、自由記述ではなく pick=folder (保存先のフォルダ) / pick=file (既にあるファイル) にしてください。新しく作るファイルの名前は聞かず、自分で決めてください。ask_user は返答の最後に 1 回だけ呼び、答えが返ったらそれに沿って続けてください。";

/// The card line's words: the first question, and how many more.
pub fn ask_user_call_detail(arguments: &Value) -> String {
    let questions = parse_questions(arguments).unwrap_or_default();
    match questions.split_first() {
        Some((first, [])) => trim_text(&first.question, 120),
        Some((first, rest)) => format!("{} (+{})", trim_text(&first.question, 120), rest.len()),
        None => String::new(),
    }
}

pub fn text_of<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| value.get(*key).and_then(Value::as_str)).map(str::trim).filter(|text| !text.is_empty())
}

/// Whether an option says "something else", which the card offers on its own:
/// the word alone, or with what to do after it (`その他（指定してください）`).
pub fn is_other(label: &str) -> bool {
    let label = label.trim().to_lowercase();
    ["その他", "そのほか", "others", "other", "something else"].iter().any(|word| {
        label.strip_prefix(word).is_some_and(|rest| {
            let rest = rest.trim_start();
            rest.is_empty() || rest.starts_with(['(', '（', ':', '：', '…', '.', '-', '・'])
        })
    })
}

/// A question's `pick`, in the words a small model may use.
pub fn pick_of(item: &Value) -> Option<Pick> {
    match text_of(item, &["pick", "pick_path"])?.to_lowercase().as_str() {
        "folder" | "directory" | "dir" => Some(Pick::Folder),
        "file" => Some(Pick::File),
        _ => None,
    }
}

/// The questions of a call, checked and trimmed. A small model's shapes are
/// taken too: one question at the top level, options as plain strings,
/// `multiSelect`.
pub fn parse_questions(arguments: &Value) -> Result<Vec<Question>, String> {
    let items = match arguments.get("questions") {
        Some(Value::Array(items)) => items.clone(),
        Some(Value::Object(_)) => vec![arguments["questions"].clone()],
        Some(_) => return Err("questions は問いの配列にしてください".to_string()),
        None if text_of(arguments, &["question"]).is_some() => vec![arguments.clone()],
        None => return Err("questions (問いの配列) が必要です".to_string()),
    };
    if items.is_empty() {
        return Err("questions に問いを 1 つ以上入れてください".to_string());
    }
    if items.len() > MAX_QUESTIONS {
        return Err(format!("一度に聞ける問いは {MAX_QUESTIONS} 個までです。大事なものに絞ってください"));
    }
    let mut questions = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let question = text_of(item, &["question", "text", "prompt"]).ok_or_else(|| format!("questions[{index}].question が空です"))?;
        let mut options: Vec<QuestionOption> = Vec::new();
        for option in item.get("options").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default() {
            let (label, description) = match option {
                Value::String(label) => (label.trim(), ""),
                other => (text_of(other, &["label", "value", "text"]).unwrap_or(""), text_of(other, &["description"]).unwrap_or("")),
            };
            let label = trim_text(label, LABEL_CHARS);
            if label.is_empty() || is_other(&label) || options.iter().any(|seen| seen.label == label) {
                continue;
            }
            options.push(QuestionOption { label, description: trim_text(description, DESCRIPTION_CHARS) });
        }
        if options.len() > MAX_OPTIONS {
            return Err(format!("questions[{index}] の選択肢は {MAX_OPTIONS} 個までです"));
        }
        let multi_select = ["multi_select", "multiSelect", "multiple"].iter().any(|key| item.get(*key).and_then(Value::as_bool) == Some(true));
        // A place is chosen from the tree, not from choices.
        let pick = pick_of(item);
        if pick.is_some() {
            options.clear();
        }
        questions.push(Question {
            question: trim_text(question, QUESTION_CHARS),
            header: trim_text(text_of(item, &["header", "title"]).unwrap_or(""), HEADER_CHARS),
            multi_select: multi_select && options.len() > 1,
            options,
            pick,
        });
    }
    Ok(questions)
}

/// What the loop guard compares: the questions' words.
pub fn question_key(question: &str) -> String {
    normalize_whitespace(question).to_lowercase()
}

/// The questions a turn's follow-up answered (or went past), and how: a call
/// that asks one of them again is refused.
#[derive(Debug, Clone, Default)]
pub struct AnsweredQuestions {
    pub keys: Vec<String>,
    pub answered: bool,
}

impl AnsweredQuestions {
    pub fn new(questions: &[Question], answered: bool) -> Self {
        Self { keys: questions.iter().map(|question| question_key(&question.question)).collect(), answered }
    }

    pub fn refusal(&self, questions: &[Question], language: language::Language) -> Option<ToolError> {
        if !questions.iter().any(|question| self.keys.contains(&question_key(&question.question))) {
            return None;
        }
        let en = language == language::Language::En;
        Some(ToolError::repeated(
            match (self.answered, en) {
                (true, false) => "この質問にはユーザーが直前に答えています (直前の ask_user の結果)。聞き直さず、答えに沿って続けてください。",
                (true, true) => "The user has just answered this question (the ask_user result above). Do not ask again; carry on as the answer says.",
                (false, false) => "ユーザーはこの質問のカードに答えず、次のメッセージを送っています。同じことを聞き直さず、メッセージに応じてください。",
                (false, true) => "The user went past this question's card and sent a message instead. Do not ask the same thing again; attend to the message.",
            }
            .to_string(),
        ))
    }
}

/// Asking right after a retryable failure: what the loop says instead, once
/// a turn (the prompt's rule against asking back after one).
pub fn asked_after_failure(language: language::Language) -> ToolError {
    ToolError::repeated(
        if language == language::Language::En {
            "The last tool error is retryable. Before asking the user, try what its error and hint suggest (other arguments, another tool); ask only if that does not settle it."
        } else {
            "直前の Tool error は retryable です。ユーザーに聞く前に、error と hint に沿って別の引数や別の Tool で解決を試してください。それでも決められないときだけ ask_user を使ってください。"
        }
        .to_string(),
    )
}

/// The call: its card, which stops the turn for the user.
pub fn ask_user_impl(call: &ToolCall, step: usize, ctx: &ChatSessionState) -> Result<ToolResult, ToolError> {
    let questions = parse_questions(&call.arguments)?;
    if let Some(refusal) = ctx.answered_questions.refusal(&questions, ctx.language) {
        return Err(refusal);
    }
    let summary = questions.first().map(|question| question.question.clone()).unwrap_or_default();
    let pending = pending_operation(ASK_USER_TOOL, json!({"questions": questions}), String::new(), String::new(), summary, "");
    Ok(ToolResult::pending(ASK_USER_TOOL, &call.id, step, "ユーザーの回答を待っています。".to_string(), pending))
}

/// Whether a pending operation is a question.
pub fn is_question(pending: &Value) -> bool {
    field_str(pending, "kind") == Some(ASK_USER_TOOL)
}

/// The questions a card holds.
pub fn questions_of(operation: &Value) -> Vec<Question> {
    operation
        .get("arguments")
        .and_then(|arguments| arguments.get("questions"))
        .and_then(|questions| serde_json::from_value(questions.clone()).ok())
        .unwrap_or_default()
}

/// Where a chosen place is, as the user sees it: its path, or why it is not
/// one the question takes.
/// Where a path a question's answer names is looked for: the caller's, which
/// knows its storage.
pub type Place<'a> = &'a dyn Fn(&str, Option<Pick>) -> Result<String, String>;

/// One answer as the model and the record get it: the labels the question
/// offered (one for a single choice), the text, cut, and the place chosen,
/// looked up again as the user (`place`). An answer to a question the server
/// no longer has keeps the labels as words, cut too.
pub fn checked_answer(question: Option<&Question>, answer: Option<&QuestionAnswer>, place: Place) -> Value {
    let answer = answer.cloned().unwrap_or_default();
    let mut selected: Vec<String> = Vec::new();
    for label in &answer.selected {
        let label = label.trim();
        let offered = match question {
            Some(question) => question.options.iter().any(|option| option.label == label),
            None => !label.is_empty(),
        };
        if offered && !selected.iter().any(|seen| seen == label) {
            selected.push(trim_text(label, LABEL_CHARS));
        }
    }
    if question.is_some_and(|question| !question.multi_select) {
        selected.truncate(1);
    }
    let text = trim_text(answer.text.trim(), ANSWER_TEXT_CHARS);
    let mut out = Map::new();
    if let Some(question) = question {
        out.insert("question".into(), Value::from(question.question.clone()));
    }
    let path = trim_text(answer.path.trim(), PATH_CHARS);
    let asks_for_place = question.is_none_or(|question| question.pick.is_some());
    if !path.is_empty() && asks_for_place {
        match place(&path, question.and_then(|question| question.pick)) {
            Ok(found) => {
                out.insert("path".into(), Value::from(found));
            }
            Err(error) => {
                out.insert("path".into(), Value::from(path));
                out.insert("path_error".into(), Value::from(error));
            }
        }
    }
    if selected.is_empty() && text.is_empty() && !out.contains_key("path") {
        out.insert("answered".into(), Value::Bool(false));
    } else {
        if !selected.is_empty() || question.is_some_and(|question| !question.options.is_empty()) {
            out.insert("selected".into(), json!(selected));
        }
        if !text.is_empty() {
            out.insert("text".into(), Value::from(text));
        }
    }
    Value::Object(out)
}

/// The answers, a row each, against the questions kept (or as sent when the
/// server has none).
pub fn checked_answers(questions: &[Question], answers: &[QuestionAnswer], place: Place) -> Vec<Value> {
    if questions.is_empty() {
        return answers.iter().take(MAX_QUESTIONS).map(|answer| checked_answer(None, Some(answer), place)).collect();
    }
    questions.iter().enumerate().map(|(index, question)| checked_answer(Some(question), answers.get(index), place)).collect()
}

/// The lines the follow-up's user message starts with: what the user chose
/// and wrote, under the heading of each question. They are the user's own
/// words, and they stay in the conversation for the turns after this one,
/// which get neither the call nor its result. The question itself is the
/// model's text and is not put in a user message (SD-70).
pub fn answer_note(questions: &[Question], answers: &[Value], language: language::Language) -> String {
    let en = language == language::Language::En;
    let mut lines = vec![if en { "[Answer to the question just asked]" } else { "[直前の質問への回答]" }.to_string()];
    for (index, answer) in answers.iter().enumerate() {
        let header = questions.get(index).map(|question| question.header.as_str()).filter(|header| !header.is_empty());
        let mut parts = field_str(answer, "path").map(str::to_string).into_iter().collect::<Vec<_>>();
        parts.extend(
            answer
                .get("selected")
                .and_then(Value::as_array)
                .map(|labels| labels.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>())
                .unwrap_or_default(),
        );
        if let Some(text) = field_str(answer, "text") {
            parts.push(text.to_string());
        }
        let said = if parts.is_empty() { (if en { "(no answer)" } else { "(回答なし)" }).to_string() } else { parts.join(" / ") };
        lines.push(match header {
            Some(header) => format!("{}. {header}: {said}", index + 1),
            None => format!("{}. {said}", index + 1),
        });
    }
    lines.join("\n")
}

/// The follow-up for a question's card: answered on it (`answered`), or
/// gone past with a message from the composer (`skipped`). `None` when the
/// turn answers no question of `uid`'s (a card of another kind is put back
/// as it was; a skipped question the server no longer has needs nothing).
pub fn question_followup(
    state: &ChatContext,
    uid: u32,
    request: &OperationFollowUpRequest,
    language: language::Language,
    place: Place,
) -> Option<OperationFollowup> {
    let answered = request.outcome == "answered";
    let operation_id = request.operation_id.trim();
    let taken = match take_pending_operation(state, operation_id, uid) {
        Ok(taken) if is_question(&taken.operation) => Some(taken),
        Ok(other) => {
            restore_pending_operation(state, other, uid);
            return None;
        }
        Err(_) => None,
    };
    if taken.is_none() && !answered {
        return None;
    }
    let questions = taken.as_ref().map(|taken| questions_of(&taken.operation)).unwrap_or_default();
    let en = language == language::Language::En;
    let mut records = Vec::new();
    let (result, note) = if answered {
        let answers = checked_answers(&questions, &request.answers, place);
        if let Some(taken) = &taken {
            records.push(CardRecord {
                session_id: taken.session_id.clone(),
                operation_id: operation_id.to_string(),
                answer: CardAnswer::Answered(Value::Array(answers.clone())),
            });
        }
        let note = answer_note(&questions, &answers, language);
        (json!({"answers": answers}), Some(note))
    } else {
        if let Some(taken) = &taken {
            records.push(CardRecord { session_id: taken.session_id.clone(), operation_id: operation_id.to_string(), answer: CardAnswer::Skipped });
        }
        let note = if en {
            "The user did not answer on the question's card and sent the next message instead."
        } else {
            "ユーザーは質問のカードで答えず、次のメッセージを送りました。"
        };
        (json!({"answered": false, "note": note}), None)
    };
    let system = match (answered, en) {
        (true, false) => "直前の質問 (ask_user) にユーザーが答えました。答えは直前の tool の結果にあります。答えに沿って前の依頼を続けてください。同じことを聞き直さないでください。",
        (true, true) => "The user answered the question just asked (ask_user); the answer is in the tool result just above. Carry on with the earlier request as the answer says, and do not ask the same thing again.",
        (false, false) => "直前の質問 (ask_user) にユーザーはカードで答えず、続けてメッセージを送りました。メッセージが質問への答えならそれに沿って前の依頼を続け、別の依頼ならそちらに応じてください。",
        (false, true) => "The user did not answer the question just asked (ask_user) on its card and sent the message below instead. If the message answers the question, carry on with the earlier request accordingly; if it asks for something else, attend to that.",
    }
    .to_string();
    let text = serde_json::to_string(&result).unwrap_or_else(|_| "{}".to_string());
    let id = call_id_of(operation_id);
    let arguments = if questions.is_empty() { json!({}) } else { json!({"questions": questions}) };
    let call = json!({
        "role": "assistant",
        "content": "",
        "tool_calls": [{
            "id": id,
            "type": "function",
            "function": {"name": ASK_USER_TOOL, "arguments": arguments},
        }],
    });
    let result = tool_message(ASK_USER_TOOL, &id, &text);
    Some(OperationFollowup {
        system,
        exchange: [call, result],
        text,
        reads: false,
        answer_note: note,
        answered_questions: AnsweredQuestions::new(&questions, answered),
        records,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::test_chat;

    #[test]
    fn a_small_models_shapes_are_taken_and_other_is_dropped() {
        let questions = parse_questions(&json!({
            "question": " どの形式にしますか？ ",
            "options": ["mp4", {"label": "webm", "description": "小さい"}, "mp4", "その他", ""],
            "multiSelect": true,
        }))
        .unwrap();
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].question, "どの形式にしますか？");
        assert_eq!(questions[0].options.iter().map(|option| option.label.as_str()).collect::<Vec<_>>(), ["mp4", "webm"]);
        assert_eq!(questions[0].options[1].description, "小さい");
        assert!(questions[0].multi_select);

        let one = parse_questions(&json!({"questions": [{"question": "保存先は？", "options": ["/a"], "multi_select": true}]})).unwrap();
        assert!(!one[0].multi_select, "one option is not a choice of several");
        let others = parse_questions(&json!({"question": "形式は？", "options": ["MP4", "その他（指定してください）", "Other (please specify)", "その他の形式"]})).unwrap();
        assert_eq!(others[0].options.iter().map(|option| option.label.as_str()).collect::<Vec<_>>(), ["MP4", "その他の形式"]);
        assert!(parse_questions(&json!({})).is_err());
        assert!(parse_questions(&json!({"questions": []})).is_err());
        assert!(parse_questions(&json!({"questions": [{"question": ""}]})).is_err());
        let four = json!({"questions": [{"question": "a"}, {"question": "b"}, {"question": "c"}, {"question": "d"}]});
        assert!(parse_questions(&four).is_err());
        let seven = json!({"questions": [{"question": "a", "options": ["1", "2", "3", "4", "5", "6", "7"]}]});
        assert!(parse_questions(&seven).is_err());
    }
    #[test]
    fn answers_keep_only_what_was_offered() {
        let questions = parse_questions(&json!({"questions": [
            {"question": "形式は？", "header": "形式", "options": ["mp4", "webm"]},
            {"question": "どれを含めますか？", "options": ["音声", "字幕", "章"], "multi_select": true},
            {"question": "ファイル名は？"},
        ]}))
        .unwrap();
        let nowhere = |_: &str, _: Option<Pick>| -> Result<String, String> { Err("no storage".into()) };
        let answers = checked_answers(
            &questions,
            &[
                QuestionAnswer { selected: vec!["webm".into(), "mp4".into(), "avi".into()], ..Default::default() },
                QuestionAnswer { selected: vec!["字幕".into(), "章".into(), "字幕".into()], text: " 英語も ".into(), ..Default::default() },
            ],
            &nowhere,
        );
        assert_eq!(answers[0], json!({"question": "形式は？", "selected": ["webm"]}), "a single choice keeps one");
        assert_eq!(answers[1], json!({"question": "どれを含めますか？", "selected": ["字幕", "章"], "text": "英語も"}));
        assert_eq!(answers[2], json!({"question": "ファイル名は？", "answered": false}));
        let note = answer_note(&questions, &answers, language::Language::Ja);
        assert_eq!(note, "[直前の質問への回答]\n1. 形式: webm\n2. 字幕 / 章 / 英語も\n3. (回答なし)");

        let long = "x".repeat(ANSWER_TEXT_CHARS + 50);
        let unknown = checked_answers(&[], &[QuestionAnswer { selected: vec!["  何でも ".into()], text: long, ..Default::default() }], &nowhere);
        assert_eq!(unknown[0]["selected"], json!(["何でも"]));
        assert_eq!(unknown[0]["text"].as_str().unwrap().chars().count(), ANSWER_TEXT_CHARS);
    }
    /// A message sent past an open question settles it as skipped and tells
    /// the model so; the follow-up of a card of another kind under the
    /// question's outcome puts the card back.
    #[test]
    fn a_message_sent_past_the_question_skips_it() {
        let state = test_chat().context;
        let call = ToolCall { id: "c".into(), name: ASK_USER_TOOL.into(), arguments: json!({"question": "保存先は？"}) };
        let card = ask_user_impl(&call, 1, &ChatSessionState::default()).unwrap().pending_operation.unwrap();
        register_pending_operation(&state, &card, 1000, None);
        let skipped = OperationFollowUpRequest { operation_id: field_str(&card, "operation_id").unwrap().into(), outcome: "skipped".into(), answers: vec![] };
        let followup = question_followup(&state, 1000, &skipped, language::Language::Ja, &|_, _| Err("no storage".to_string())).expect("a follow-up");
        assert!(followup.answer_note.is_none() && !followup.reads);
        assert!(followup.text.contains("\"answered\":false"), "{}", followup.text);
        assert!(followup.system.contains("メッセージ"), "{}", followup.system);
        assert!(question_followup(&state, 1000, &skipped, language::Language::Ja, &|_, _| Err("no storage".to_string())).is_none(), "taken once; nothing more to say");

        let edit = pending_operation("delete_file", json!({}), "/a.txt".into(), "a.txt".into(), "削除".into(), "");
        register_pending_operation(&state, &edit, 1000, None);
        let wrong = OperationFollowUpRequest { operation_id: field_str(&edit, "operation_id").unwrap().into(), outcome: "answered".into(), answers: vec![] };
        assert!(question_followup(&state, 1000, &wrong, language::Language::Ja, &|_, _| Err("no storage".to_string())).is_none());
        assert!(take_pending_operation(&state, &wrong.operation_id, 1000).is_ok(), "the card was put back");
    }
    /// No policy answers a question, and a task's child is not given one.
    #[tokio::test]
    async fn no_policy_answers_and_no_child_asks() {
        let state = test_chat().context;
        let call = ToolCall { id: "c".into(), name: ASK_USER_TOOL.into(), arguments: json!({"question": "保存先は？"}) };
        let result = ask_user_impl(&call, 1, &ChatSessionState::default()).unwrap();
        let everything = ApprovalPolicy { full_access: true, auto_kinds: [ASK_USER_TOOL.to_string()].into_iter().collect() };
        let (_, pending) = settle_pending_result(&state, 1000, &everything, None, result).await;
        assert!(pending.is_some_and(|pending| is_question(&pending)));
        for agent in ["explore", "general"] {
            assert!(!subagent_tools(&state, agent, &HostToolSet::default()).await.names().contains(&ASK_USER_TOOL.to_string()), "{agent}");
        }
    }
    #[test]
    fn the_same_question_is_not_asked_again() {
        let asked = parse_questions(&json!({"question": "形式は？", "options": ["mp4", "webm"]})).unwrap();
        let ctx = ChatSessionState { answered_questions: AnsweredQuestions::new(&asked, true), ..Default::default() };
        let call = ToolCall { id: "c".into(), name: ASK_USER_TOOL.into(), arguments: json!({"questions": [{"question": " 形式は？ "}]}) };
        let error = ask_user_impl(&call, 1, &ctx).unwrap_err();
        assert_eq!(error.kind, Failure::Repeated);
        assert!(error.contains("答えています"), "{error}");

        let other = ToolCall { arguments: json!({"questions": [{"question": "保存先は？"}]}), ..call };
        let card = ask_user_impl(&other, 1, &ctx).unwrap().pending_operation.expect("a card");
        assert!(is_question(&card));
        assert_eq!(card["arguments"]["questions"][0]["question"], "保存先は？");
        assert_eq!(card["preview"]["summary"], "保存先は？");
    }

    fn asks(id: &str, arguments: Value) -> Value {
        json!({"tool_calls": [{"index": 0, "id": id, "function": {"name": ASK_USER_TOOL, "arguments": arguments.to_string()}}]})
    }

    fn chat_on(base: &str) -> crate::testing::TestChat {
        let chat = crate::testing::test_chat_with_files();
        chat.settings.edit(|layer| layer.ai_endpoints = Some(rag_core::config::parse_ai_endpoints(&json!([{"service": "openai", "url": base, "group": "cloud", "model": "m", "id": "row"}]).to_string())));
        chat
    }

    /// chat-ask-user-2026-10-29.md: a question stops the turn even in full
    /// access, and its card waits; the answer comes back as the call's result,
    /// starts the user message the later turns read, and settles the card.
    /// Asked again, the same question is refused. (How the conversation's record
    /// keeps the card and the answer is the backend's, which its tests hold.)
    #[tokio::test]
    async fn a_question_waits_for_the_answer_and_the_answer_reaches_the_model() {
        use crate::testing::{drive, recording_model, Turn};
        let question = json!({"questions": [{"question": "どの形式にしますか？", "header": "形式", "options": ["mp4", "webm"]}]});
        let (base, seen) = recording_model(vec![asks("c1", question.clone()), asks("c2", question.clone()), json!({"content": "webm にします"})]).await;
        let chat = chat_on(&base);
        let state = chat.context.clone();
        let (events, _) = drive(&state, 1000, "row", Turn { text: "動画を変換して".into(), full_access: true, ..Default::default() }).await;
        let card = events.iter().find_map(|event| event.get("pending_operation").filter(|pending| is_question(pending))).expect("the question's card").clone();
        assert!(events.iter().all(|event| event.get("auto_approved").is_none()), "full access does not answer for the user");
        let operation_id = field_str(&card, "operation_id").unwrap().to_string();
        assert_eq!(seen.lock().unwrap().len(), 1, "the turn stopped at the question");

        let mut followup = Turn {
            text: "続けてください。".into(),
            followup: Some(OperationFollowUpRequest {
                operation_id: operation_id.clone(),
                outcome: "answered".into(),
                answers: vec![QuestionAnswer { selected: vec!["webm".into(), "avi".into()], ..Default::default() }],
            }),
            ..Default::default()
        };
        let (events, _) = drive(&state, 1000, "row", followup.clone()).await;
        let sent = seen.lock().unwrap()[1]["messages"].clone();
        let messages = sent.as_array().unwrap();
        let call = messages.iter().find(|message| message.get("tool_calls").is_some()).expect("the call");
        assert_eq!(call["tool_calls"][0]["function"]["name"], ASK_USER_TOOL);
        let result = messages.iter().find(|message| message["role"] == "tool").expect("the result");
        let answers: Value = serde_json::from_str(result["content"].as_str().unwrap()).unwrap();
        assert_eq!(answers, json!({"answers": [{"question": "どの形式にしますか？", "selected": ["webm"]}]}));
        let user = messages.last().unwrap();
        assert_eq!(user["role"], "user");
        assert!(user["content"].as_str().unwrap().starts_with("[直前の質問への回答]\n1. 形式: webm"), "{user}");
        let refused = events.iter().find(|event| event["type"] == "tool_error").expect("the same question again");
        assert!(refused["error"].as_str().unwrap().contains("答えています"), "{refused}");

        // Answered once: the card is gone, and a second answer is the user's
        // words without the question.
        followup.followup.as_mut().unwrap().answers = vec![QuestionAnswer { text: "やっぱり mp4".into(), ..Default::default() }];
        assert!(execute_pending_operation(&state, 1000, &card).await.is_err(), "a question is not run");
        let again = question_followup(&state, 1000, followup.followup.as_ref().unwrap(), language::Language::Ja, &|_, _| Err("no storage".to_string())).unwrap();
        assert_eq!(again.exchange[0]["tool_calls"][0]["function"]["arguments"], json!({}));
        assert!(again.text.contains("やっぱり mp4"), "{}", again.text);
    }

    /// A question right after a retryable failure is sent back once; asked
    /// again, it is the card.
    #[tokio::test]
    async fn a_question_right_after_a_retryable_failure_is_sent_back_once() {
        use crate::testing::{drive, files_hosts, recording_model, Turn};
        let question = json!({"question": "どのファイルですか？"});
        let (base, seen) = recording_model(vec![
            json!({"tool_calls": [{"index": 0, "id": "r1", "function": {"name": "read_file", "arguments": "{\"target\": \"/no-such-file.txt\"}"}}]}),
            asks("c1", question.clone()),
            asks("c2", question),
        ])
        .await;
        let chat = chat_on(&base);
        let (events, _) = drive(&chat.context, 1000, "row", Turn { text: "要約して".into(), hosts: files_hosts(), ..Default::default() }).await;
        let errors = events.iter().filter(|event| event["type"] == "tool_error").collect::<Vec<_>>();
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert_eq!(errors[0]["tool"], "read_file");
        assert_eq!(errors[0]["retryable"], true);
        assert_eq!(errors[1]["tool"], ASK_USER_TOOL);
        assert!(errors[1]["error"].as_str().unwrap().contains("retryable"), "{}", errors[1]);
        assert!(events.iter().any(|event| event.get("pending_operation").is_some_and(is_question)), "the second ask is the card");
        assert_eq!(seen.lock().unwrap().len(), 3);
    }
}
