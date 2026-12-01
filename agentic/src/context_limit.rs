//! Compacting early: a task can have its agents compact their conversation
//! once it fills a share of the model's context (`devagentics task
//! compact-at`), so every turn reads a smaller context. Claude takes the
//! share itself; Codex takes a number of tokens, the share of the model's
//! window. OpenCode and Antigravity have no such setting and keep their own.

use crate::providers::Kind;
use anyhow::{Result, ensure};
use serde_json::Value;

/// The window Codex gives a model it does not list: the smallest of its
/// models, so the share never comes out larger than asked.
const CODEX_DEFAULT_WINDOW: u64 = 272_000;

/// The share the user may pick: below 10% a turn's own reads would not fit;
/// above 90% the programs compact by themselves anyway.
pub const LOWEST: u8 = 10;
pub const HIGHEST: u8 = 90;

/// `off`, or a share between LOWEST and HIGHEST, with or without `%`.
pub fn parse(text: &str) -> Result<Option<u8>> {
    if text.eq_ignore_ascii_case("off") {
        return Ok(None);
    }
    let percent: u8 = text
        .trim_end_matches('%')
        .parse()
        .map_err(|_| anyhow::anyhow!("give a share of the context, like 50, or off"))?;
    ensure!(
        (LOWEST..=HIGHEST).contains(&percent),
        "the share must be between {LOWEST}% and {HIGHEST}%"
    );
    Ok(Some(percent))
}

/// The flags that make `kind` compact at `percent` of the model's context;
/// none when no share is set or the program has no such setting.
pub fn flags(kind: Kind, percent: Option<u8>, model: Option<&str>) -> Vec<String> {
    let Some(percent) = percent else {
        return Vec::new();
    };
    match kind {
        Kind::Claude => claude_flags(percent),
        Kind::Codex => codex_flags(percent, codex_window(model, codex_models().as_ref())),
        Kind::Opencode | Kind::Antigravity => Vec::new(),
    }
}

/// Puts `flags` just before the last argument, the prompt, where the
/// managed turns and reviewed leaders keep it.
pub fn before_prompt(arguments: &mut Vec<String>, flags: Vec<String>) {
    let position = arguments.len().saturating_sub(1);
    arguments.splice(position..position, flags);
}

/// Through `--settings`, which Claude reads even with every settings file
/// turned off (`--setting-sources ""`, checked against Claude Code 2.1.333).
fn claude_flags(percent: u8) -> Vec<String> {
    let settings =
        serde_json::json!({"env": {"CLAUDE_AUTOCOMPACT_PCT_OVERRIDE": percent.to_string()}});
    vec!["--settings".into(), settings.to_string()]
}

fn codex_flags(percent: u8, window: u64) -> Vec<String> {
    vec![
        "-c".into(),
        format!(
            "model_auto_compact_token_limit={}",
            window * u64::from(percent) / 100
        ),
    ]
}

/// The model's window, from the list Codex keeps of its models.
fn codex_window(model: Option<&str>, models: Option<&Value>) -> u64 {
    model
        .zip(models)
        .and_then(|(model, models)| {
            models["models"]
                .as_array()?
                .iter()
                .find(|entry| entry["slug"] == model)?["context_window"]
                .as_u64()
        })
        .unwrap_or(CODEX_DEFAULT_WINDOW)
}

fn codex_models() -> Option<Value> {
    let home = std::env::var_os("CODEX_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".codex"))
        })?;
    serde_json::from_slice(&std::fs::read(home.join("models_cache.json")).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_share_is_a_percent_or_off() {
        assert_eq!(parse("50").unwrap(), Some(50));
        assert_eq!(parse("35%").unwrap(), Some(35));
        assert_eq!(parse("OFF").unwrap(), None);
        assert!(parse("5").is_err());
        assert!(parse("95").is_err());
        assert!(parse("half").is_err());
    }

    #[test]
    fn claude_gets_the_share_and_codex_the_tokens() {
        assert_eq!(
            flags(Kind::Claude, Some(50), None),
            [
                "--settings",
                r#"{"env":{"CLAUDE_AUTOCOMPACT_PCT_OVERRIDE":"50"}}"#
            ]
        );
        assert_eq!(
            codex_flags(50, 500_000),
            ["-c", "model_auto_compact_token_limit=250000"]
        );
        assert!(flags(Kind::Claude, None, None).is_empty());
        assert!(flags(Kind::Opencode, Some(50), None).is_empty());
    }

    #[test]
    fn a_codex_window_comes_from_its_model_list() {
        let models = serde_json::json!({"models": [
            {"slug": "gpt-6.2-sol", "context_window": 500_000},
            {"slug": "gpt-6-luna", "context_window": 272_000},
        ]});
        assert_eq!(codex_window(Some("gpt-6.2-sol"), Some(&models)), 500_000);
        assert_eq!(
            codex_window(Some("unknown"), Some(&models)),
            CODEX_DEFAULT_WINDOW
        );
        assert_eq!(codex_window(None, Some(&models)), CODEX_DEFAULT_WINDOW);
        assert_eq!(
            codex_window(Some("gpt-6.2-sol"), None),
            CODEX_DEFAULT_WINDOW
        );
    }

    #[test]
    fn the_flags_go_before_the_prompt() {
        let mut arguments = vec!["exec".to_string(), "the prompt".into()];
        before_prompt(&mut arguments, vec!["-c".into(), "x=1".into()]);
        assert_eq!(arguments, ["exec", "-c", "x=1", "the prompt"]);
    }
}
