//! What a model was found to do when the admin tried it (model-checks-2026-11-25.md): whether it thinks, and
//! which way of telling it does turn its thoughts on and off, and which depths (Effort) change how much it thinks;
//! whether it reads an image; the window it runs in once loaded. Found by calling the model (`trial`), not by what its server says of it while it rests, kept in `router.db` (`model_checks`) by the kind, the
//! URL and the model, and read by every answer that says what a row offers and by the calls (`fill`).
//!
//! A row's own field wins; where the row leaves it empty, what was found when tried; where nothing was tried,
//! what the server says (`row_facts`). A key is not part of what is kept: what a model does is the model's.

pub mod trial;

use crate::db::Db;
use crate::error::Result;
use ai_router_core::thinking::{ThinkingLevel, ThinkingSupport, ThinkingWire};
use llm_wire::llm::{LlmProvider, LlmRow};
use rusqlite::params;
#[cfg(test)]
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// What a model is kept under: its kind, its server's URL without a slash at its end, and its name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key {
    pub service: String,
    pub url: String,
    pub model: String,
}

impl Key {
    pub fn new(provider: LlmProvider, url: &str, model: &str) -> Self {
        Self { service: provider.as_str().to_string(), url: url.trim().trim_end_matches('/').to_string(), model: model.trim().to_string() }
    }

    pub fn of(row: &LlmRow) -> Self {
        Self::new(row.provider, &row.url, &row.model)
    }
}

/// What one call of a try came back with, by what its reply began with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    /// It began with thoughts, apart from the answer (`reasoning_content`, a thinking block, Ollama's `thinking`).
    Thought,
    /// It began with thoughts written into the answer (`<think>`): the server does not part them, and the router
    /// does not either, so they reach the caller as the answer.
    InContent,
    /// It began with the answer.
    Plain,
    /// The server refused the way of telling it (an error that names thinking).
    Refused,
}

impl Reply {
    fn thinks(self) -> bool {
        matches!(self, Self::Thought | Self::InContent)
    }
}

/// One way of telling the model, tried on and off. `wire` is none for a family with one way (Ollama's `think`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireTry {
    pub wire: Option<ThinkingWire>,
    pub on: Reply,
    pub off: Reply,
    /// What a refusal said (the status line and the server's words, no key).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// What trying the model's thinking found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThinkingCheck {
    pub support: ThinkingSupport,
    /// The way that does it: for `toggle`, the first (in the family's order) that turns the thoughts on and off;
    /// none for `always` (no way stopped them), for `none`, and for a family with one way.
    pub wire: Option<ThinkingWire>,
    pub tries: Vec<WireTry>,
    /// Milliseconds since the epoch.
    pub checked_at: i64,
}

impl ThinkingCheck {
    /// What the tries say: the first way that turns the thoughts on and off is a switch; else one on which the
    /// model always thinks; else it does not think.
    pub fn from_tries(tries: Vec<WireTry>, checked_at: i64) -> Self {
        let toggles = tries.iter().find(|one| one.on.thinks() && one.off == Reply::Plain);
        let always = tries.iter().find(|one| one.on.thinks() && one.off != Reply::Refused);
        let (support, wire) = match (toggles, always) {
            (Some(one), _) => (ThinkingSupport::Toggle, one.wire),
            // No way stopped the thoughts: none is kept, so the way a call takes stays what the server shows or the
            // family's first (the way chosen picks the depths offered).
            (None, Some(_)) => (ThinkingSupport::Always, None),
            (None, None) => (ThinkingSupport::Unsupported, None),
        };
        Self { support, wire, tries, checked_at }
    }

    /// The model's thoughts come written into the answer on the way chosen: the server should part them
    /// (llama-server's `--reasoning-format`).
    pub fn in_content(&self) -> bool {
        self.tries.iter().any(|one| one.wire == self.wire && (one.on == Reply::InContent || one.off == Reply::InContent))
    }
}

/// What trying the model with an image found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImagesCheck {
    pub supported: bool,
    /// What the model answered to the image (cut short), or why it was refused.
    pub answer: String,
    pub checked_at: i64,
}

/// The window the model's server ran it in once it was loaded (a llama-server's slot, the model's own window
/// for a hosted API; for an Ollama, the `num_ctx` the router asks of it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextCheck {
    pub tokens: u64,
    pub checked_at: i64,
}

/// One depth, asked for: whether the server took it, and how much the model thought (the pieces of its thoughts
/// as they came, about a token each, up to the trial's cap).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelTry {
    pub level: ThinkingLevel,
    pub taken: bool,
    pub thinking: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The server listed the depth (sskrc/ai-router#20) and it was not asked for: `thinking` counts nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub declared: bool,
    /// The depth the server reads this one as, when an alias makes it another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_as: Option<ThinkingLevel>,
}

/// What trying the depths found, on the way of telling the model its thinking found (`wire`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffortCheck {
    pub wire: Option<ThinkingWire>,
    /// The depths a caller may choose: those the server took, when the depth changes how much the model thinks;
    /// none when it does not (the server ignores it), or the way carries none.
    pub levels: Vec<ThinkingLevel>,
    pub tries: Vec<LevelTry>,
    pub checked_at: i64,
}

/// How many pieces of thought a try of a depth counts before it stops: past the shallow budgets of an
/// OpenAI-compatible server (`--reasoning-effort-budget`, minimal 256 and low 1024 on the dev routers), short of a
/// long wait on a slow GPU. A server whose shallowest depth thinks past it (Strata's low is a budget under 2048)
/// is not told apart by it (`EffortCheck::capped`).
pub const EFFORT_CAP: u64 = 1500;

impl EffortCheck {
    /// The shallowest depth taken must make the model think less than this share of the deepest's for the depths
    /// to count as changing anything: what one question's thoughts vary by alone stays above it.
    const CHANGES_BELOW: f64 = 0.6;

    /// When the deepest thought up to [`EFFORT_CAP`] (it would have thought longer), the shallowest stopping at
    /// this share of the cap or less is a change too: Strata's low stopped at 1,039 under its budget while medium
    /// and high ran to the cap, on the dev server (model-checks-2026-11-25.md).
    const STOPPED_BELOW_CAP: f64 = 0.75;

    /// Whether every depth the server took thought up to [`EFFORT_CAP`]: then the tries cannot tell whether the
    /// depth changes anything (its budgets may all lie past the cap), and none is offered for it, as for one that
    /// does not change it.
    pub fn capped(&self) -> bool {
        let mut taken = self.tries.iter().filter(|one| one.taken).peekable();
        taken.peek().is_some() && taken.all(|one| one.thinking >= EFFORT_CAP)
    }

    /// What a server that lists the depths it takes says (`reasoning_efforts`, sskrc/ai-router#20), taken as it is:
    /// the depths it tells apart that the way carries (`sendable`), each listed depth with what it is read as.
    pub fn declared(wire: Option<ThinkingWire>, efforts: &llm_wire::model_list::ListedEfforts, sendable: &[ThinkingLevel], checked_at: i64) -> Self {
        let levels = efforts.distinct().into_iter().filter(|level| sendable.contains(level)).collect();
        let tries = efforts
            .taken()
            .into_iter()
            .map(|(level, read)| LevelTry { level, taken: true, thinking: 0, detail: None, declared: true, read_as: (read != level).then_some(read) })
            .collect();
        Self { wire, levels, tries, checked_at }
    }

    /// What the tries say: the depths the server took, when the shallowest of them thought clearly less than the
    /// deepest; else none.
    pub fn from_tries(wire: Option<ThinkingWire>, tries: Vec<LevelTry>, checked_at: i64) -> Self {
        let taken: Vec<&LevelTry> = tries.iter().filter(|one| one.taken).collect();
        let changes = match (taken.first(), taken.last()) {
            (Some(shallow), Some(deep)) if taken.len() >= 2 => {
                (shallow.thinking as f64) < Self::CHANGES_BELOW * deep.thinking as f64
                    || deep.thinking >= EFFORT_CAP && (shallow.thinking as f64) <= Self::STOPPED_BELOW_CAP * EFFORT_CAP as f64
            }
            _ => false,
        };
        let levels = if changes { taken.iter().map(|one| one.level).collect() } else { Vec::new() };
        Self { wire, levels, tries, checked_at }
    }
}

/// What was found of one model; each part when it was tried.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checked {
    pub thinking: Option<ThinkingCheck>,
    pub images: Option<ImagesCheck>,
    pub context: Option<ContextCheck>,
    pub effort: Option<EffortCheck>,
}

/// Every model tried, as `router.db` holds them; the router keeps a copy in memory (`Liveness::checks`).
#[derive(Debug, Clone, Default)]
pub struct Checks(HashMap<Key, Checked>);

impl Checks {
    /// What was found of the model a row calls.
    pub fn of(&self, row: &LlmRow) -> Option<&Checked> {
        self.0.get(&Key::of(row))
    }

    /// The row as its calls take it: the fields it leaves empty (how the model thinks and the way of telling it,
    /// the depths a caller may choose, images, the window) from what was found when the model was tried. What the row says wins. An Ollama's
    /// window is not filled: it is what the router asks of it (`num_ctx`), and a row that states one asks for it.
    pub fn fill(&self, row: LlmRow) -> LlmRow {
        self.fill_beside(row, None)
    }

    /// [`fill`](Self::fill), beside what the model's server says now (`facts`): the depths a server lists of the
    /// model (sskrc/ai-router#20) are its word as it stands, and come before the depths a trial kept, which may be
    /// of an earlier list. The row's own still win.
    pub fn fill_beside(&self, mut row: LlmRow, facts: Option<&llm_wire::llm::ModelFacts>) -> LlmRow {
        let Some(checked) = self.of(&row) else { return row };
        if let Some(thinking) = &checked.thinking {
            row.thinking = row.thinking.or(Some(thinking.support));
            if row.thinking_wire.is_none() && row.provider.thinking_wires().iter().any(|wire| Some(*wire) == thinking.wire) {
                row.thinking_wire = thinking.wire;
            }
        }
        if let Some(effort) = checked.effort.as_ref().filter(|_| facts.and_then(|facts| facts.efforts).is_none()) {
            if row.thinking_levels.is_empty() {
                row.thinking_levels = effort.levels.clone();
            }
        }
        if let Some(images) = &checked.images {
            row.images = row.images.or(Some(images.supported));
        }
        if let Some(context) = checked.context.filter(|_| row.provider != LlmProvider::Ollama) {
            row.context_length = row.context_length.or(Some(context.tokens));
        }
        row
    }

    #[cfg(test)]
    pub fn with(entries: impl IntoIterator<Item = (Key, Checked)>) -> Self {
        Self(entries.into_iter().collect())
    }
}

fn wire_text(wire: Option<ThinkingWire>) -> Option<String> {
    wire.and_then(|wire| serde_json::to_value(wire).ok()).and_then(|value: serde_json::Value| value.as_str().map(str::to_string))
}

fn parsed<T: serde::de::DeserializeOwned>(text: Option<String>) -> Option<T> {
    text.and_then(|text| serde_json::from_value(serde_json::Value::String(text)).ok())
}

/// Every model tried.
pub fn load(db: &Db) -> Result<Checks> {
    db.with(|conn| {
        let mut stmt = conn.prepare("SELECT service, url, model, thinking, thinking_wire, thinking_tries, thinking_at, images, images_answer, images_at, context_length, context_at, effort_wire, effort_levels, effort_tries, effort_at FROM model_checks")?;
        let rows = stmt.query_map([], |row| {
            let key = Key { service: row.get(0)?, url: row.get(1)?, model: row.get(2)? };
            let support: Option<ThinkingSupport> = parsed(row.get(3)?);
            let wire: Option<ThinkingWire> = parsed(row.get(4)?);
            let tries: Vec<WireTry> = row.get::<_, Option<String>>(5)?.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
            let thinking_at: Option<i64> = row.get(6)?;
            let images: Option<bool> = row.get(7)?;
            let answer: Option<String> = row.get(8)?;
            let images_at: Option<i64> = row.get(9)?;
            let tokens: Option<i64> = row.get(10)?;
            let context_at: Option<i64> = row.get(11)?;
            let context = tokens.zip(context_at).map(|(tokens, checked_at)| ContextCheck { tokens: tokens.max(0) as u64, checked_at });
            let effort_wire: Option<ThinkingWire> = parsed(row.get(12)?);
            let effort_levels: Vec<ThinkingLevel> = row.get::<_, Option<String>>(13)?.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
            let effort_tries: Vec<LevelTry> = row.get::<_, Option<String>>(14)?.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
            let effort = row.get::<_, Option<i64>>(15)?.map(|checked_at| EffortCheck { wire: effort_wire, levels: effort_levels, tries: effort_tries, checked_at });
            let thinking = support.zip(thinking_at).map(|(support, checked_at)| ThinkingCheck { support, wire, tries, checked_at });
            let images = images.zip(images_at).map(|(supported, checked_at)| ImagesCheck { supported, answer: answer.unwrap_or_default(), checked_at });
            Ok((key, Checked { thinking, images, context, effort }))
        })?;
        Ok(Checks(rows.collect::<rusqlite::Result<_>>()?))
    })
}

/// Keep what trying the model's thinking found, over what was found before; its images stay.
pub fn save_thinking(db: &Db, key: &Key, check: &ThinkingCheck) -> Result<()> {
    let support = serde_json::to_value(check.support).ok().and_then(|value| value.as_str().map(str::to_string));
    let tries = serde_json::to_string(&check.tries).unwrap_or_else(|_| "[]".to_string());
    db.with(|conn| {
        conn.execute(
            "INSERT INTO model_checks (service, url, model, thinking, thinking_wire, thinking_tries, thinking_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (service, url, model) DO UPDATE SET thinking = excluded.thinking, thinking_wire = excluded.thinking_wire, thinking_tries = excluded.thinking_tries, thinking_at = excluded.thinking_at",
            params![key.service, key.url, key.model, support, wire_text(check.wire), tries, check.checked_at],
        )?;
        Ok(())
    })
}

/// Keep what trying the model with an image found, over what was found before; its thinking stays.
pub fn save_images(db: &Db, key: &Key, check: &ImagesCheck) -> Result<()> {
    db.with(|conn| {
        conn.execute(
            "INSERT INTO model_checks (service, url, model, images, images_answer, images_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (service, url, model) DO UPDATE SET images = excluded.images, images_answer = excluded.images_answer, images_at = excluded.images_at",
            params![key.service, key.url, key.model, check.supported, check.answer, check.checked_at],
        )?;
        Ok(())
    })
}

/// Keep the window the model was found to run in, over what was found before.
pub fn save_context(db: &Db, key: &Key, check: &ContextCheck) -> Result<()> {
    db.with(|conn| {
        conn.execute(
            "INSERT INTO model_checks (service, url, model, context_length, context_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (service, url, model) DO UPDATE SET context_length = excluded.context_length, context_at = excluded.context_at",
            params![key.service, key.url, key.model, check.tokens as i64, check.checked_at],
        )?;
        Ok(())
    })
}

/// Keep what trying the depths found, over what was found before.
pub fn save_effort(db: &Db, key: &Key, check: &EffortCheck) -> Result<()> {
    let levels = serde_json::to_string(&check.levels).unwrap_or_else(|_| "[]".to_string());
    let tries = serde_json::to_string(&check.tries).unwrap_or_else(|_| "[]".to_string());
    db.with(|conn| {
        conn.execute(
            "INSERT INTO model_checks (service, url, model, effort_wire, effort_levels, effort_tries, effort_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (service, url, model) DO UPDATE SET effort_wire = excluded.effort_wire, effort_levels = excluded.effort_levels, effort_tries = excluded.effort_tries, effort_at = excluded.effort_at",
            params![key.service, key.url, key.model, wire_text(check.wire), levels, tries, check.checked_at],
        )?;
        Ok(())
    })
}

/// Whether anything was kept of the model (the tests').
#[cfg(test)]
pub fn kept(db: &Db, key: &Key) -> bool {
    db.with(|conn| Ok(conn.query_row("SELECT 1 FROM model_checks WHERE service = ?1 AND url = ?2 AND model = ?3", params![key.service, key.url, key.model], |_| Ok(())).optional()?.is_some())).unwrap()
}

/// What was found of a row's model, as the admin's table shows it beside the row (`status[].checked`).
pub fn checked_json(checked: &Checked) -> serde_json::Value {
    serde_json::json!({
        "thinking": checked.thinking.as_ref().map(|check| serde_json::json!({
            "support": check.support,
            "wire": check.wire,
            "in_content": check.in_content(),
            "tries": check.tries,
            "checked_at": check.checked_at,
        })),
        "images": checked.images.as_ref().map(|check| serde_json::json!({
            "supported": check.supported,
            "answer": check.answer,
            "checked_at": check.checked_at,
        })),
        "context": checked.context.map(|check| serde_json::json!({
            "tokens": check.tokens,
            "checked_at": check.checked_at,
        })),
        "effort": checked.effort.as_ref().map(|check| serde_json::json!({
            "wire": check.wire,
            "levels": check.levels,
            "capped": check.capped(),
            "tries": check.tries,
            "checked_at": check.checked_at,
        })),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ThinkingWire::{ChatTemplateKwargs, ReasoningEffort};

    fn tried(wire: Option<ThinkingWire>, on: Reply, off: Reply) -> WireTry {
        WireTry { wire, on, off, detail: None }
    }

    /// The first way that turns the thoughts on and off is the one; a model that thinks either way always
    /// thinks; one that never does does not.
    #[test]
    fn the_tries_say_how_the_model_thinks() {
        let check = ThinkingCheck::from_tries(vec![tried(Some(ReasoningEffort), Reply::Thought, Reply::Thought), tried(Some(ChatTemplateKwargs), Reply::Thought, Reply::Plain)], 1);
        assert_eq!((check.support, check.wire), (ThinkingSupport::Toggle, Some(ChatTemplateKwargs)));
        let always = ThinkingCheck::from_tries(vec![tried(Some(ReasoningEffort), Reply::Thought, Reply::Thought)], 1);
        assert_eq!((always.support, always.wire), (ThinkingSupport::Always, None), "no way that stops it is kept");
        let refused = ThinkingCheck::from_tries(vec![tried(Some(ReasoningEffort), Reply::Thought, Reply::Refused)], 1);
        assert_eq!(refused.support, ThinkingSupport::Unsupported, "a way the server refuses is no way");
        let never = ThinkingCheck::from_tries(vec![tried(None, Reply::Plain, Reply::Plain)], 1);
        assert_eq!((never.support, never.wire), (ThinkingSupport::Unsupported, None));
        let tags = ThinkingCheck::from_tries(vec![tried(Some(ChatTemplateKwargs), Reply::InContent, Reply::Plain)], 1);
        assert_eq!(tags.support, ThinkingSupport::Toggle);
        assert!(tags.in_content(), "thoughts in the answer are said");
    }

    fn level(level: ThinkingLevel, taken: bool, thinking: u64) -> LevelTry {
        LevelTry { level, taken, thinking, detail: None, declared: false, read_as: None }
    }

    /// The depths count when the shallowest taken thinks clearly less than the deepest; a server that ignores them
    /// (each thinks about the same) offers none, and a depth it refuses is not offered.
    #[test]
    fn the_depths_count_when_they_change_the_thinking() {
        use ThinkingLevel::{High, Low, Minimal, Xhigh};
        let budgets = EffortCheck::from_tries(Some(ReasoningEffort), vec![level(Minimal, true, 250), level(Low, true, 1000), level(High, true, 1500), level(Xhigh, false, 0)], 1);
        assert_eq!(budgets.levels, [Minimal, Low, High]);
        let ignored = EffortCheck::from_tries(Some(ReasoningEffort), vec![level(Minimal, true, 900), level(Low, true, 1100), level(High, true, 1000)], 1);
        assert!(ignored.levels.is_empty(), "about the same at every depth");
        assert!(EffortCheck::from_tries(None, vec![level(Low, true, 10)], 1).levels.is_empty(), "one depth changes nothing");
        assert!(!ignored.capped() && !budgets.capped());
        // The deepest ran to the cap and the shallowest stopped well short of it: a change (Strata on dev).
        use ThinkingLevel::Medium;
        let strata = EffortCheck::from_tries(None, vec![level(Low, true, 1039), level(Medium, true, 1501), level(High, true, 1502)], 1);
        assert_eq!(strata.levels, [Low, Medium, High]);
        let near = EffortCheck::from_tries(None, vec![level(Low, true, 1300), level(High, true, 1500)], 1);
        assert!(near.levels.is_empty(), "short of the cap by what thoughts vary by alone: no change");
        let capped = EffortCheck::from_tries(None, vec![level(Low, true, EFFORT_CAP + 1), level(High, true, EFFORT_CAP)], 1);
        assert!(capped.capped() && capped.levels.is_empty(), "every depth thought to the cap: not told apart");
    }

    /// What was found is kept by the model, each part over its own, and fills only what a row leaves empty.
    #[test]
    fn what_was_found_is_kept_and_fills_what_the_row_leaves_empty() {
        let db = Db::open_in_memory();
        let key = Key::new(LlmProvider::OpenAi, "http://127.0.0.1:8080/v1/", " qwen ");
        assert_eq!(key, Key::new(LlmProvider::OpenAi, "http://127.0.0.1:8080/v1", "qwen"));
        let thinking = ThinkingCheck::from_tries(vec![tried(Some(ChatTemplateKwargs), Reply::Thought, Reply::Plain)], 10);
        save_thinking(&db, &key, &thinking).unwrap();
        save_images(&db, &key, &ImagesCheck { supported: false, answer: "blue".into(), checked_at: 11 }).unwrap();
        save_images(&db, &key, &ImagesCheck { supported: true, answer: "red".into(), checked_at: 12 }).unwrap();
        save_context(&db, &key, &ContextCheck { tokens: 16384, checked_at: 13 }).unwrap();
        let effort = EffortCheck { wire: Some(ReasoningEffort), levels: vec![ThinkingLevel::Low, ThinkingLevel::High], tries: Vec::new(), checked_at: 14 };
        save_effort(&db, &key, &effort).unwrap();
        let checks = load(&db).unwrap();
        let row = LlmRow {
            id: "r".into(),
            provider: LlmProvider::OpenAi,
            url: "http://127.0.0.1:8080/v1".into(),
            api_key: Some("k".into()),
            model: "qwen".into(),
            temperature: None,
            context_length: None,
            images: None,
            thinking: None,
            thinking_level: None,
            thinking_levels: Vec::new(),
            thinking_wire: None,
        };
        let found = checks.of(&row).unwrap();
        assert_eq!(found.thinking.as_ref(), Some(&thinking), "the images' save left the thinking as it was");
        assert_eq!(found.images.as_ref().map(|images| (images.supported, images.answer.as_str())), Some((true, "red")));
        let filled = checks.fill(row.clone());
        assert_eq!((filled.thinking, filled.thinking_wire, filled.images, filled.context_length), (Some(ThinkingSupport::Toggle), Some(ChatTemplateKwargs), Some(true), Some(16384)));
        assert_eq!(checks.fill(LlmRow { context_length: Some(4096), ..row.clone() }).context_length, Some(4096), "the row's window wins");
        assert_eq!(filled.thinking_levels, [ThinkingLevel::Low, ThinkingLevel::High]);
        assert_eq!(checks.fill(LlmRow { thinking_levels: vec![ThinkingLevel::Medium], ..row.clone() }).thinking_levels, [ThinkingLevel::Medium], "the row's depths win");
        assert_eq!(checks.of(&row).unwrap().effort.as_ref(), Some(&effort));
        // A server that lists its depths now is read before the depths a trial kept (sskrc/ai-router#20).
        let lists = llm_wire::llm::ModelFacts { efforts: llm_wire::model_list::facts_of(&serde_json::json!({"id": "m", "reasoning_efforts": ["none", "low"]})).efforts, ..Default::default() };
        assert!(checks.fill_beside(row.clone(), Some(&lists)).thinking_levels.is_empty(), "left to the server's list");
        assert_eq!(checks.fill_beside(row.clone(), Some(&llm_wire::llm::ModelFacts::default())).thinking_levels, [ThinkingLevel::Low, ThinkingLevel::High], "a server that lists none");
        let written = checks.fill(LlmRow { thinking: Some(ThinkingSupport::Unsupported), images: Some(false), thinking_wire: Some(ReasoningEffort), ..row.clone() });
        assert_eq!((written.thinking, written.thinking_wire, written.images), (Some(ThinkingSupport::Unsupported), Some(ReasoningEffort), Some(false)), "the row's own wins");
        let other = checks.fill(LlmRow { model: "other".into(), ..row.clone() });
        assert_eq!((other.thinking, other.images), (None, None), "another model is not this one");
        assert!(kept(&db, &key));
        // An Ollama's window is what the router asks of it: what was found does not take its place.
        let ollama = Key::new(LlmProvider::Ollama, "http://127.0.0.1:11434", "m");
        save_context(&db, &ollama, &ContextCheck { tokens: 131072, checked_at: 1 }).unwrap();
        let ollama_row = LlmRow { provider: LlmProvider::Ollama, url: "http://127.0.0.1:11434".into(), model: "m".into(), ..row };
        assert_eq!(load(&db).unwrap().fill(ollama_row).context_length, None);
    }
}
