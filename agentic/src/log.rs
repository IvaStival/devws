use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Start,
    Order,
    Report,
    Check,
    Review,
    Plan,
    Approve,
    Spawn,
    Stop,
    Pause,
    Repo,
    Delivered,
    Lost,
    Escalate,
    Pr,
    Question,
    Answer,
    /// The leader's program: chosen at start, or handed over to its fallback.
    Leader,
    /// A note saved in the team's memory (ai-memory).
    Memory,
    /// The team neared or reached the task's budget.
    Budget,
    /// A move the leader router made for the leader (router.rs).
    Route,
    /// Skills offered to an order, or a skill an agent read (skills.rs).
    Skill,
    /// Linked teams: a link made or undone, a message between their leaders.
    Team,
    /// What the leader told the user (`tell_user`): its summary at the end of
    /// a turn; the Telegram service sends it to the user's phone.
    User,
}

/// One line of `log.jsonl`: what happened in the team, written by devAgentics
/// only.
#[derive(Debug, Serialize, Deserialize)]
pub struct Entry {
    pub at: u64,
    pub kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    pub text: String,
}

/// Seconds since the epoch, as the log stamps its entries.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

impl Entry {
    pub fn new(kind: Kind, agent: Option<&str>, step: Option<&str>, text: &str) -> Self {
        Self {
            at: now(),
            kind,
            agent: agent.map(str::to_string),
            step: step.map(str::to_string),
            text: text.to_string(),
        }
    }
}
