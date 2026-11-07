//! Bundles of LLM rows: rows the admin declared to be the same model, shown
//! under one name (ai-router-2026-11-01.md section 6).
//!
//! A bundle is `{id, label, members}`: the members are rows of the endpoint
//! table, and the id is a name the chat, the assignments and the AI-Router's
//! callers use where a row's id goes. It is not a way to get "the best
//! answer" or to mix models: the admin says the members are one model on
//! several machines (or accounts), and the choice below only decides which
//! machine takes a turn. That is why this does not bring back what
//! ai-chat-default-single-2026-10-26.md took away: there the screen showed
//! one model and a different one answered; here the screen shows the bundle
//! and the row that answered is recorded on the message.
//!
//! - **Which row.** At the start of a turn, from the members whose server was
//!   not found down: the row of the turn before, if its slots are free;
//!   otherwise the row `row_choice` prefers among those whose slots are free
//!   (the least work on its group, then the order of the members). The turn
//!   stays on that row. A task's child chooses its own row as it does today
//!   (`ai_chat::subagent::pick_subagent_row`), and a bundle's name is not
//!   one it takes.
//! - **What it can do.** A bundle offers what every member does
//!   ([`least`]): images only if all take them, tool calls
//!   only if all make them, the depths all offer, the shortest window.
//! - **Thinking across rows.** A thought of an Anthropic row is bound to
//!   the row that made it; when a conversation goes on under another row,
//!   it is left out (`anthropic_compat::bind_blocks`).

use crate::config::{find_llm_model, default_chat_model, AiEndpoint, LlmModel};
use crate::llm_slots::LlmSlots;
use crate::row_choice::{RowChoice, RowLiveness, RowUse};
use crate::settings::{Invalid, SettingError};
use crate::thinking::ThinkingSupport;
use llm_wire::llm::Abilities;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Rows declared to be one model, under one name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(any(test, feature = "test-support"), derive(ts_rs::TS), ts(optional_fields))]
#[serde(deny_unknown_fields)]
pub struct ModelBundle {
    /// What names the bundle where a row's id goes. Not the id of any row,
    /// nor of another bundle ([`check_model_bundles`]).
    pub id: String,
    /// The name the model menu shows. Absent = the id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The ids of the rows of the endpoint table that serve it, in the order
    /// they are tried: each an LLM row with a model.
    pub members: Vec<String>,
}

impl ModelBundle {
    /// What the model menu shows.
    pub fn display_label(&self) -> &str {
        self.label.as_deref().map(str::trim).filter(|label| !label.is_empty()).unwrap_or(&self.id)
    }

    /// The members that are LLM rows of `models`, in the bundle's order. A
    /// member the table has since lost is left out.
    pub fn rows<'a>(&self, models: &'a [LlmModel]) -> Vec<&'a LlmModel> {
        self.members.iter().filter_map(|id| find_llm_model(models, id)).collect()
    }
}

/// The bundles as the backend reads them, whichever source gave them: ids,
/// labels and member ids trimmed, a repeated member dropped. A blank id or
/// an empty list is [`check_model_bundles`]'s to name.
pub fn normalize_model_bundles(bundles: Vec<ModelBundle>) -> Vec<ModelBundle> {
    bundles
        .into_iter()
        .map(|bundle| {
            let mut members: Vec<String> = Vec::new();
            for id in bundle.members.iter().map(|id| id.trim().to_string()).filter(|id| !id.is_empty()) {
                if !members.contains(&id) {
                    members.push(id);
                }
            }
            ModelBundle {
                id: bundle.id.trim().to_string(),
                label: bundle.label.map(|label| label.trim().to_string()).filter(|label| !label.is_empty()),
                members,
            }
        })
        .collect()
}

/// What is wrong with the bundles of a table sent to be saved: each needs an
/// id that no row and no other bundle has, and members that are LLM rows of
/// `rows` with a model.
pub fn check_model_bundles(bundles: &[ModelBundle], rows: &[AiEndpoint], errors: &mut Vec<SettingError>) {
    let row_ids: Vec<&str> = rows.iter().filter_map(|row| row.id.as_deref()).collect();
    for (index, bundle) in bundles.iter().enumerate() {
        let field = |part: &str| format!("ai_model_bundles.{index}.{part}");
        if bundle.id.trim().is_empty() {
            errors.push(SettingError::new(field("id"), Invalid::Required));
        } else if row_ids.contains(&bundle.id.as_str()) || bundles[..index].iter().any(|earlier| earlier.id == bundle.id) {
            errors.push(SettingError::new(field("id"), Invalid::IdTaken));
        }
        if bundle.members.is_empty() {
            errors.push(SettingError::new(field("members"), Invalid::Required));
        }
        for (at, member) in bundle.members.iter().enumerate() {
            let llm_row = rows.iter().any(|row| row.id.as_deref() == Some(member.as_str()) && row.is_llm() && row.model.as_deref().is_some_and(|model| !model.trim().is_empty()));
            if !llm_row {
                errors.push(SettingError::new(field(&format!("members.{at}")), Invalid::NotAnLlmRow));
            }
        }
    }
}

/// What a turn is asked to run on: a row, or a bundle of rows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChatTarget<'a> {
    Row(&'a LlmModel),
    Bundle(&'a ModelBundle),
}

/// The model of a turn: the one `model_id` names (a row, or a bundle that
/// has a row left), else the default bundle when the assignments name one,
/// else the default row. `None` only when the table has no LLM row with a
/// model.
pub fn chat_target<'a>(
    models: &'a [LlmModel],
    bundles: &'a [ModelBundle],
    default_bundle: Option<&str>,
    model_id: Option<&str>,
) -> Option<ChatTarget<'a>> {
    let usable = |id: &str| bundles.iter().find(|bundle| bundle.id == id && !bundle.rows(models).is_empty());
    if let Some(id) = model_id.map(str::trim).filter(|id| !id.is_empty()) {
        if let Some(row) = find_llm_model(models, id) {
            return Some(ChatTarget::Row(row));
        }
        if let Some(bundle) = usable(id) {
            return Some(ChatTarget::Bundle(bundle));
        }
    }
    if let Some(bundle) = default_bundle.and_then(usable) {
        return Some(ChatTarget::Bundle(bundle));
    }
    default_chat_model(models).map(ChatTarget::Row)
}

/// The member of `members` that takes a turn, and the use of its group the
/// turn holds while it runs (`row_choice`). `previous` is the row that
/// answered the turn before: it keeps the conversation while its server is
/// up and a slot is free. `None` only for no members.
pub fn choose_member<'a, L: RowLiveness + ?Sized>(
    choice: &Arc<RowChoice>,
    slots: &LlmSlots,
    liveness: &L,
    members: &[&'a LlmModel],
    previous: Option<&str>,
) -> Option<(&'a LlmModel, RowUse)> {
    if let Some(row) = previous.and_then(|id| members.iter().find(|row| row.id == id)) {
        if liveness.answers(row.provider.as_str(), &row.url) && slots.is_free(row) {
            return Some((row, choice.use_row(row)));
        }
    }
    let (at, used) = choice.pick_index_unless(liveness, members, |row| !slots.is_free(row))?;
    Some((members[at], used))
}

/// What every one of `of` (a bundle's rows, each as `LlmClient::abilities_of`
/// reads it) offers: images only if all take them (one that does not, or is
/// not known to, leaves it not offered or not known), tool calls the same
/// way, the switch only if all have it (`Toggle`, else `Always`, else
/// `Unsupported`), the depths all offer, the shortest window (not known when
/// one is not). `None` for no rows.
pub fn least(of: impl IntoIterator<Item = Abilities>) -> Option<Abilities> {
    let all_of = |a: Option<bool>, b: Option<bool>| match (a, b) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    };
    let mut all = of.into_iter();
    let first = all.next()?;
    Some(all.fold(first, |least, next| Abilities {
        window: least.window.zip(next.window).map(|(a, b)| a.min(b)),
        images: all_of(least.images, next.images),
        thinking: match (least.thinking, next.thinking) {
            (Some(a), Some(b)) => Some(if rank(a) <= rank(b) { a } else { b }),
            _ => None,
        },
        thinking_levels: least.thinking_levels.into_iter().filter(|level| next.thinking_levels.contains(level)).collect(),
        tools: all_of(least.tools, next.tools),
    }))
}

/// How much of the user's control over thinking a row gives: none, then
/// only the depth, then the depth and the switch.
fn rank(support: ThinkingSupport) -> u8 {
    match support {
        ThinkingSupport::Unsupported => 0,
        ThinkingSupport::Always => 1,
        ThinkingSupport::Toggle => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::thinking::ThinkingLevel;
    use crate::config::{llm_models, parse_ai_endpoints};

    fn spec(id: &str, group: &str, extra: serde_json::Value) -> serde_json::Value {
        let mut row = serde_json::json!({"service": "ollama", "url": format!("http://127.0.0.1:{}", 11000 + id.len()), "group": group, "model": "gemma", "id": id});
        row.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap_or_default());
        row
    }

    fn table(rows: Vec<serde_json::Value>) -> Vec<AiEndpoint> {
        parse_ai_endpoints(&serde_json::Value::Array(rows).to_string())
    }

    fn bundle(id: &str, members: &[&str]) -> ModelBundle {
        ModelBundle { id: id.to_string(), label: None, members: members.iter().map(|id| id.to_string()).collect() }
    }

    /// What the register says of each server: the urls it found down.
    struct Down(Vec<String>);

    impl RowLiveness for Down {
        fn answers(&self, _service: &str, url: &str) -> bool {
            !self.0.iter().any(|down| down == url)
        }
    }

    fn up() -> Down {
        Down(Vec::new())
    }

    fn errors_of(bundles: &[ModelBundle], rows: &[AiEndpoint]) -> Vec<(String, Invalid)> {
        let mut errors = Vec::new();
        check_model_bundles(bundles, rows, &mut errors);
        errors.into_iter().map(|error| (error.field, error.invalid)).collect()
    }

    /// A bundle's id is a name of its own, and its members are LLM rows with
    /// a model.
    #[test]
    fn a_bundle_is_checked_for_its_name_and_its_members() {
        let rows = table(vec![
            spec("a", "bundle-a", serde_json::json!({})),
            spec("b", "bundle-b", serde_json::json!({})),
            serde_json::json!({"service": "whisper", "url": "http://127.0.0.1:8604", "group": "bundle-a", "id": "w"}),
            serde_json::json!({"service": "ollama", "url": "http://127.0.0.1:11434", "group": "bundle-a", "id": "nomodel"}),
        ]);
        assert_eq!(errors_of(&[bundle("pair", &["a", "b"])], &rows), []);
        assert_eq!(errors_of(&[], &rows), []);

        assert_eq!(
            errors_of(&[bundle("pair", &["a"]), bundle("pair", &["b"])], &rows),
            [("ai_model_bundles.1.id".to_string(), Invalid::IdTaken)],
            "another bundle has the id"
        );
        assert_eq!(errors_of(&[bundle("a", &["b"])], &rows), [("ai_model_bundles.0.id".to_string(), Invalid::IdTaken)], "a row has the id");
        assert_eq!(errors_of(&[bundle(" ", &["a"])], &rows), [("ai_model_bundles.0.id".to_string(), Invalid::Required)]);
        assert_eq!(errors_of(&[bundle("none", &[])], &rows), [("ai_model_bundles.0.members".to_string(), Invalid::Required)]);
        assert_eq!(
            errors_of(&[bundle("mixed", &["a", "w", "missing", "nomodel"])], &rows),
            [
                ("ai_model_bundles.0.members.1".to_string(), Invalid::NotAnLlmRow),
                ("ai_model_bundles.0.members.2".to_string(), Invalid::NotAnLlmRow),
                ("ai_model_bundles.0.members.3".to_string(), Invalid::NotAnLlmRow),
            ],
            "a service that is not an LLM, a row the table lacks, a row with no model"
        );
    }

    #[test]
    fn a_bundle_is_read_trimmed_and_without_repeats() {
        let read = normalize_model_bundles(vec![ModelBundle {
            id: " pair ".to_string(),
            label: Some("  ".to_string()),
            members: vec![" a".to_string(), "b ".to_string(), "a".to_string(), " ".to_string()],
        }]);
        assert_eq!(read, [bundle("pair", &["a", "b"])]);
        let labelled = normalize_model_bundles(vec![ModelBundle { label: Some(" Gemma ".to_string()), ..bundle("pair", &["a"]) }]);
        assert_eq!(labelled[0].display_label(), "Gemma");
        assert_eq!(bundle("pair", &["a"]).display_label(), "pair");
        assert!(serde_json::from_str::<ModelBundle>(r#"{"id": "x", "members": [], "weight": 2}"#).is_err(), "no field the bundle does not have");
    }

    /// The members are the table's LLM rows in the bundle's order; one the
    /// table lost is left out.
    #[test]
    fn a_bundle_lists_the_rows_it_still_has() {
        let models = llm_models(&table(vec![spec("a", "bundle-a", serde_json::json!({})), spec("b", "bundle-b", serde_json::json!({}))]), &Default::default());
        let ids = |rows: Vec<&LlmModel>| rows.into_iter().map(|row| row.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(bundle("p", &["b", "gone", "a"]).rows(&models)), ["b", "a"]);
    }

    /// A model id names a row or a bundle; one the table lacks, or a bundle
    /// with no row left, falls to the default (the assignments' bundle, else
    /// the default row).
    #[test]
    fn a_turns_model_is_a_row_or_a_bundle() {
        let models = llm_models(&table(vec![spec("a", "bundle-a", serde_json::json!({})), spec("b", "bundle-b", serde_json::json!({}))]), &Default::default());
        let bundles = vec![bundle("pair", &["a", "b"]), bundle("empty", &["gone"])];
        let named = |default: Option<&str>, id: Option<&str>| match chat_target(&models, &bundles, default, id) {
            Some(ChatTarget::Row(row)) => format!("row {}", row.id),
            Some(ChatTarget::Bundle(bundle)) => format!("bundle {}", bundle.id),
            None => "none".to_string(),
        };
        assert_eq!(named(None, Some("b")), "row b");
        assert_eq!(named(None, Some(" pair ")), "bundle pair");
        assert_eq!(named(None, None), "row a", "the default row");
        assert_eq!(named(None, Some("nothing")), "row a");
        assert_eq!(named(None, Some("empty")), "row a", "a bundle with no row left");
        assert_eq!(named(Some("pair"), None), "bundle pair", "the assignments' bundle");
        assert_eq!(named(Some("pair"), Some("b")), "row b", "a row named wins");
        assert_eq!(named(Some("empty"), None), "row a");
        assert_eq!(named(Some("pair"), Some("empty")), "bundle pair");
        assert!(chat_target(&[], &bundles, None, Some("pair")).is_none());
    }

    fn pair() -> (Vec<LlmModel>, Arc<RowChoice>, LlmSlots) {
        let models = llm_models(
            &table(vec![
                spec("a", "bundle-gpu-a", serde_json::json!({})),
                spec("bb", "bundle-gpu-b", serde_json::json!({})),
                spec("ccc", "bundle-gpu-c", serde_json::json!({})),
            ]),
            &Default::default(),
        );
        (models, Arc::new(RowChoice::default()), LlmSlots::default())
    }

    fn picked(chosen: Option<(&LlmModel, RowUse)>) -> String {
        chosen.map(|(row, _)| row.id.clone()).unwrap_or_default()
    }

    /// The row of the turn before keeps the conversation while it is up and
    /// has a slot free; a slot held, or a server down, moves it to a row
    /// that can take the turn.
    #[tokio::test]
    async fn the_row_of_the_turn_before_keeps_the_conversation_while_it_can() {
        let (models, choice, slots) = pair();
        let members: Vec<&LlmModel> = models.iter().collect();
        let choose = |down: &Down, previous: Option<&str>| picked(choose_member(&choice, &slots, down, &members, previous));

        assert_eq!(choose(&up(), None), "a", "nothing before: the first");
        assert_eq!(choose(&up(), Some("bb")), "bb", "the row of the turn before, though it is not the first");
        assert_eq!(choose(&up(), Some("gone")), "a", "a row the bundle no longer has");

        let held = slots.acquire(&models[1], "u", std::time::Duration::from_secs(5)).await.unwrap();
        assert_eq!(choose(&up(), Some("bb")), "a", "its slot is held: another row takes the turn");
        drop(held);
        assert_eq!(choose(&up(), Some("bb")), "bb");

        let down = Down(vec![models[1].url.clone()]);
        assert_eq!(choose(&down, Some("bb")), "a", "its server is down");
    }

    /// With no row before, a row whose slot is held is last, a row down is
    /// avoided, and a bundle with every row down still gives one (the call
    /// then says why it failed).
    #[tokio::test]
    async fn a_busy_row_and_a_row_that_is_down_are_avoided() {
        let (models, choice, slots) = pair();
        let members: Vec<&LlmModel> = models.iter().collect();
        let choose = |down: &Down| picked(choose_member(&choice, &slots, down, &members, None));

        let first = slots.acquire(&models[0], "u", std::time::Duration::from_secs(5)).await.unwrap();
        assert_eq!(choose(&up()), "bb", "the first is busy");
        let second = slots.acquire(&models[1], "u", std::time::Duration::from_secs(5)).await.unwrap();
        assert_eq!(choose(&up()), "ccc");
        let third = slots.acquire(&models[2], "u", std::time::Duration::from_secs(5)).await.unwrap();
        assert_eq!(choose(&up()), "a", "all busy: the first, whose call will wait for its slot");
        drop((first, second, third));

        assert_eq!(choose(&Down(vec![models[0].url.clone()])), "bb", "the first is down");
        assert_eq!(choose(&Down(models.iter().map(|row| row.url.clone()).collect())), "a", "every row down: one still comes back");
        assert!(choose_member(&choice, &slots, &up(), &[], None).is_none());
    }

    /// A turn holds the use of its row's group while it runs, so the next
    /// turn goes to a group with less work.
    #[test]
    fn a_turn_counts_on_the_group_of_its_row() {
        let (models, choice, slots) = pair();
        let members: Vec<&LlmModel> = models.iter().collect();
        let first = choose_member(&choice, &slots, &up(), &members, None).unwrap();
        assert_eq!(first.0.id, "a");
        assert_eq!(picked(choose_member(&choice, &slots, &up(), &members, None)), "bb", "the first's group has a turn running");
        drop(first);
        assert_eq!(picked(choose_member(&choice, &slots, &up(), &members, None)), "a");
    }

    fn offers(images: Option<bool>, thinking: Option<ThinkingSupport>, levels: &[ThinkingLevel], context: Option<u64>) -> Abilities {
        Abilities { window: context, images, thinking, thinking_levels: levels.to_vec(), tools: None }
    }

    /// A bundle offers what every member does: images only if all take
    /// them, the depths all offer, the shortest window, the least control
    /// of thinking; what one does not say, the bundle does not promise.
    #[test]
    fn a_bundle_offers_the_least_of_its_members() {
        use ThinkingLevel::{High, Low, Medium};
        use ThinkingSupport::{Always, Toggle, Unsupported};
        let least_of = |rows: Vec<Abilities>| least(rows).unwrap();

        let both = least_of(vec![
            offers(Some(true), Some(Toggle), &[Low, Medium, High], Some(32_768)),
            offers(Some(true), Some(Toggle), &[Medium, High], Some(8_192)),
        ]);
        assert_eq!(both, offers(Some(true), Some(Toggle), &[Medium, High], Some(8_192)));

        assert_eq!(least_of(vec![offers(Some(true), None, &[], None), offers(Some(false), None, &[], None)]).images, Some(false));
        assert_eq!(least_of(vec![offers(Some(true), None, &[], None), offers(None, None, &[], None)]).images, None, "one not asked yet");
        assert_eq!(least_of(vec![offers(None, None, &[], None), offers(Some(false), None, &[], None)]).images, Some(false));

        let thinks = |a, b| least_of(vec![offers(None, a, &[], None), offers(None, b, &[], None)]).thinking;
        assert_eq!(thinks(Some(Toggle), Some(Always)), Some(Always), "one cannot be switched off");
        assert_eq!(thinks(Some(Always), Some(Unsupported)), Some(Unsupported));
        assert_eq!(thinks(Some(Toggle), Some(Toggle)), Some(Toggle));
        assert_eq!(thinks(Some(Toggle), None), None);

        let calls = |a, b| least_of(vec![Abilities { tools: a, ..Abilities::default() }, Abilities { tools: b, ..Abilities::default() }]).tools;
        assert_eq!(calls(Some(true), Some(true)), Some(true));
        assert_eq!(calls(Some(true), Some(false)), Some(false), "one that calls none");
        assert_eq!(calls(None, Some(false)), Some(false));
        assert_eq!(calls(Some(true), None), None, "one whose server does not say");

        assert_eq!(least_of(vec![offers(None, None, &[], Some(4096)), offers(None, None, &[], None)]).window, None, "a window not known");
        assert_eq!(least_of(vec![offers(None, None, &[], Some(4096))]), offers(None, None, &[], Some(4096)), "one member: its own");
        assert!(least(Vec::new()).is_none());
    }
}
