//! Validated slices: the plan is worked in small slices the user checks
//! (wrong small, wrong cheap). The plan side is `execution::Slice` on a
//! milestone; this module holds the task's switch and, from the next phases,
//! each slice's start choice, grilling and the user's verdicts.
use crate::log::Kind;
use crate::state::LEADER;
use crate::task::Task;
use anyhow::Result;

/// The user turns validated slices on or off for this task. On, every
/// milestone with work to do must be a slice (`execution::unsliced`), so an
/// existing task opts in by planning its remaining work as slices.
pub fn set_enabled(task: &Task, on: bool) -> Result<()> {
    task.transaction(|tx| {
        tx.state.validated_slices = on;
        let what = if on {
            "the user works this task in validated slices"
        } else {
            "the user turned validated slices off for this task"
        };
        tx.state.say(
            LEADER,
            if on {
                "Validated slices are on: plan the remaining work as slices (guide topic slices): at most 3 items each, ending in a check card the user does in five minutes, or internal. The next plan revision must give every open milestone its slice.".to_string()
            } else {
                "Validated slices are off: milestones work as before.".to_string()
            },
        );
        tx.log(Kind::Plan, None, None, what);
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_turns_slices_on_and_the_leader_is_told_to_plan_them() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        set_enabled(&task, true).unwrap();
        let state = task.state().unwrap();
        assert!(state.validated_slices);
        assert!(state.queue.iter().any(|message| message.to == LEADER
            && message.text.contains("plan the remaining work as slices")));
        set_enabled(&task, false).unwrap();
        assert!(!task.state().unwrap().validated_slices);
    }
}
