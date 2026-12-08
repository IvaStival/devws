//! What each managed worker turn used, kept beside the worker's turns
//! (`workers/<agent>/usage.jsonl`), one line per turn.
//!
//! Before it, a worker's usage was read back from its raw turns, which rotate
//! and lose older turns, and was only kept when its pane said so on stop,
//! which managed workers never did. A worker on several steps was counted in
//! no step at all. The ledger names the order or review each turn served, so
//! its usage goes to the right step.

use crate::state::State;
use crate::task::Task;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// One turn's usage.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub at: u64,
    /// The order the turn's message was about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
    /// The review the worker had pending: a reviewer's messages name no order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
    pub program: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub input: u64,
    /// Read from and written to the cache.
    pub cache: u64,
    pub output: u64,
}

impl Entry {
    pub fn tokens(&self) -> u64 {
        self.input + self.cache + self.output
    }

    /// Fills the token counts from a provider's turn usage; an unknown
    /// count is 0.
    pub fn with_usage(self, usage: &crate::telemetry::TokenUsage) -> Self {
        let count = |value: Option<u64>| value.unwrap_or(0);
        Self {
            input: count(usage.uncached_input),
            cache: count(usage.cache_read) + count(usage.cache_write),
            output: count(usage.output),
            ..self
        }
    }
}

pub fn path(task: &Task, agent: &str) -> PathBuf {
    task.dir().join("workers").join(agent).join("usage.jsonl")
}

pub fn append(task: &Task, agent: &str, entry: &Entry) -> Result<()> {
    use std::io::Write;
    let path = path(task, agent);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("opening {}", path.display()))?;
    writeln!(file, "{}", serde_json::to_string(entry)?)
        .with_context(|| format!("writing {}", path.display()))
}

/// An agent's turns, oldest first; none when it has no ledger. A line that
/// does not read (cut short by a crash) is left out.
pub fn read(task: &Task, agent: &str) -> Vec<Entry> {
    std::fs::read_to_string(path(task, agent))
        .map(|text| {
            text.lines()
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// The step a turn served: its order's, or its review's order's.
pub fn step_of<'a>(state: &'a State, entry: &Entry) -> Option<&'a str> {
    let order = match (&entry.order, &entry.review) {
        (Some(order), _) => order.as_str(),
        (None, Some(review)) => state
            .reviews
            .iter()
            .find(|found| &found.id == review)?
            .order
            .as_str(),
        (None, None) => return None,
    };
    state
        .orders
        .iter()
        .find(|found| found.id == order)
        .map(|found| found.step.as_str())
}

/// Tokens by step from every agent's ledger; turns that served no step are
/// under `None`.
pub fn tokens_by_step<'a>(
    state: &'a State,
    ledgers: &'a BTreeMap<String, Vec<Entry>>,
) -> BTreeMap<Option<&'a str>, u64> {
    let mut tokens = BTreeMap::new();
    for entry in ledgers.values().flatten() {
        *tokens.entry(step_of(state, entry)).or_default() += entry.tokens();
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reviews::Review;

    fn entry(order: Option<&str>, review: Option<&str>, input: u64) -> Entry {
        Entry {
            at: 1,
            order: order.map(str::to_string),
            review: review.map(str::to_string),
            program: "claude".into(),
            model: Some("sonnet".into()),
            input,
            cache: 10,
            output: 5,
        }
    }

    fn state() -> State {
        let mut state = State::default();
        for (id, step) in [("o1", "s1"), ("o2", "s2")] {
            state.orders.push(
                serde_json::from_value(serde_json::json!({
                    "id": id, "step": step, "agent": "executor-1", "text": "",
                    "allowed": [], "forbidden": [], "check": null, "base": "",
                    "status": "closed", "delivered": true
                }))
                .unwrap(),
            );
        }
        state.reviews.push(Review {
            id: "r3".into(),
            order: "o2".into(),
            ..Review::default()
        });
        state
    }

    #[test]
    fn a_finished_turn_appends_its_usage_to_the_ledger() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let usage = crate::telemetry::TokenUsage {
            uncached_input: Some(100),
            cache_read: Some(1000),
            cache_write: Some(20),
            output: Some(30),
            reasoning: None,
        };

        append(
            &task,
            "executor-1",
            &entry(Some("o1"), None, 0).with_usage(&usage),
        )
        .unwrap();
        append(&task, "executor-1", &entry(Some("o2"), None, 7)).unwrap();

        let ledger = read(&task, "executor-1");
        assert_eq!(ledger.len(), 2);
        assert_eq!(
            (ledger[0].input, ledger[0].cache, ledger[0].output),
            (100, 1020, 30)
        );
        assert_eq!(ledger[1].tokens(), 22);
        assert!(read(&task, "nobody").is_empty());
    }

    #[test]
    fn ledger_lines_are_attributed_to_their_steps() {
        let state = state();
        let ledgers = BTreeMap::from([
            (
                "executor-1".to_string(),
                vec![entry(Some("o1"), None, 100), entry(Some("o2"), None, 200)],
            ),
            (
                "code-reviewer-1".to_string(),
                vec![entry(None, Some("r3"), 50), entry(None, None, 1)],
            ),
        ]);

        let tokens = tokens_by_step(&state, &ledgers);

        assert_eq!(tokens[&Some("s1")], 115);
        assert_eq!(
            tokens[&Some("s2")],
            215 + 65,
            "the review counts for its step"
        );
        assert_eq!(tokens[&None], 16, "a turn with no order or review");
    }
}
