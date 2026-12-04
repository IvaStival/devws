//! The team's own words, explained for the user: what the leader writes to
//! them ends with the meaning of each one it used. The user follows the
//! product, not the team's workings, and a decision they cannot read is one
//! they cannot make.

/// A word of the team's (any of its spellings) and what it means, for
/// someone who has not seen the code.
const WORDS: &[(&[&str], &str, &str)] = &[
    (
        &["work seat", "seat", "seats"],
        "work seat",
        "one worker's own copy of the code, where its changes wait until they are accepted",
    ),
    (
        &["lane", "lanes"],
        "lane",
        "one area of the app (front end, back end, docs) with its own copy of the code and its own workers",
    ),
    (
        &["item", "items", "step", "steps"],
        "item / step",
        "one piece of work in the plan, with a short name such as B3",
    ),
    (
        &["baseline"],
        "baseline",
        "the plan you approved: the goal, the decisions and every piece of work",
    ),
    (
        &["revision"],
        "revision",
        "a change to the plan you approved",
    ),
    (
        &["merge check", "candidate check", "candidate"],
        "merge check",
        "devAgentics joins a piece of work with everything already accepted and runs the tests on the result, before anyone reviews it",
    ),
    (
        &["review", "reviews", "reviewer", "reviewers"],
        "review",
        "a second agent reads the work and approves it or asks for changes",
    ),
    (
        &["accept", "accepted", "accepting", "acceptance"],
        "accept",
        "the work joins the team's branch for good",
    ),
    (
        &["milestone", "milestones"],
        "milestone",
        "a group of pieces of work checked together as one thing you can use",
    ),
    (
        &["order", "orders"],
        "order",
        "a task the leader gives one worker",
    ),
    (
        &["fixture", "fixtures"],
        "fixture",
        "sample data the tests run on",
    ),
    (
        &["suite", "test suite"],
        "test suite",
        "all the automated tests of one part of the app",
    ),
    (
        &["red", "green"],
        "red / green",
        "tests failing / tests passing",
    ),
    (
        &["acceptance test", "acceptance tests"],
        "acceptance test",
        "a test written from the plan before the work, which the finished work must pass",
    ),
    (
        &["schema", "schemas"],
        "schema",
        "the description of the shape of some data, which both sides of the app must follow",
    ),
    (
        &["contract", "interface"],
        "contract",
        "what one part of the app promises another: the data it sends and how",
    ),
    (
        &["lint", "typecheck", "type check"],
        "lint / type check",
        "automatic checks of the code's style and of its types, run with the tests",
    ),
];

/// The team's words `text` uses, each with its meaning, in the order above.
pub fn used_in(text: &str) -> Vec<(&'static str, &'static str)> {
    let lower = text.to_lowercase();
    WORDS
        .iter()
        .filter(|(spellings, _, _)| spellings.iter().any(|word| contains_word(&lower, word)))
        .map(|(_, name, meaning)| (*name, *meaning))
        .collect()
}

/// Whether `word` stands in `text` as a word of its own, not inside another
/// ("red" in "required" does not count).
fn contains_word(text: &str, word: &str) -> bool {
    let is_letter = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(is_letter) && !after.is_some_and(is_letter)
    })
}

/// The "Words used here" block for `text`, or nothing when it uses none.
pub fn block(text: &str) -> String {
    let words = used_in(text);
    if words.is_empty() {
        return String::new();
    }
    let mut block = "Words used here:".to_string();
    for (word, meaning) in words {
        block.push_str(&format!("\n- {word}: {meaning}"));
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_team_word_used_is_explained_once() {
        let words: Vec<&str> = used_in(
            "Each seat's full test run needs both halves. The front suite stays red until a seat passes its merge check.",
        )
        .into_iter()
        .map(|(word, _)| word)
        .collect();
        assert_eq!(
            words,
            ["work seat", "merge check", "test suite", "red / green"]
        );
    }

    #[test]
    fn a_word_inside_another_is_not_one() {
        assert!(used_in("It is required and ordered; the layout is fine.").is_empty());
        assert_eq!(block("Nothing of the team's here."), "");
        assert!(block("Two items wait.").starts_with("Words used here:\n- item / step: "));
    }
}
