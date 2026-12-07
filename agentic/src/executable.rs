//! The path to this devagentics binary, for the commands it hands to others.
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};

/// What Linux appends to a running binary's /proc path once its file was
/// replaced, as `cargo install` does.
const DELETED: &str = " (deleted)";

/// The binary to start for a worker server, panel or leader. A long-running
/// panel outlives a reinstall: the replacement is used, never the removed
/// path, which no child could start (a Codex turn then ran without its worker
/// tools, silently).
pub fn own() -> Result<PathBuf> {
    usable(&std::env::current_exe()?)
}

/// The binary that replaced this running one, when a reinstall did: a
/// long-running server hands its work to it so it never serves old code.
pub fn replacement(running: &Path) -> Option<PathBuf> {
    replacement_since(running, *started(running))
}

/// Call first thing: the identity of the binary this process started from,
/// before any reinstall can replace it.
pub fn remember_start() {
    if let Ok(running) = std::env::current_exe() {
        started(&running);
    }
}

fn started(running: &Path) -> &'static Option<Identity> {
    static STARTED: std::sync::OnceLock<Option<Identity>> = std::sync::OnceLock::new();
    STARTED.get_or_init(|| identity(&installed(running)))
}

/// Which file a path is: a reinstall puts another one there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Identity {
    device: u64,
    inode: u64,
    size: u64,
    modified: (i64, i64),
}

fn identity(path: &Path) -> Option<Identity> {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::metadata(path).ok()?;
    Some(Identity {
        device: metadata.dev(),
        inode: metadata.ino(),
        size: metadata.size(),
        modified: (metadata.mtime(), metadata.mtime_nsec()),
    })
}

/// Linux marks the running binary's path " (deleted)" once it is replaced;
/// macOS keeps the path, so a reinstall shows only as another file there
/// than the one this process `started` from.
fn replacement_since(running: &Path, started: Option<Identity>) -> Option<PathBuf> {
    let path = installed(running);
    let now = identity(&path)?;
    let replaced = path != running || started.is_some_and(|started| started != now);
    replaced.then_some(path)
}

fn usable(running: &Path) -> Result<PathBuf> {
    let path = installed(running);
    if !path.exists() {
        bail!(
            "devagentics at {} was removed; reinstall it or restart the task",
            path.display()
        );
    }
    Ok(path)
}

fn installed(running: &Path) -> PathBuf {
    let text = running.to_string_lossy();
    match text.strip_suffix(DELETED) {
        Some(original) => PathBuf::from(original),
        None => running.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replaced_binary_resolves_to_its_replacement() {
        let folder = tempfile::tempdir().unwrap();
        let binary = folder.path().join("devagentics");
        std::fs::write(&binary, "").unwrap();
        let running = PathBuf::from(format!("{}{DELETED}", binary.display()));
        assert_eq!(usable(&running).unwrap(), binary);
    }

    #[test]
    fn only_a_replaced_binary_with_its_replacement_hands_over() {
        let folder = tempfile::tempdir().unwrap();
        let binary = folder.path().join("devagentics");
        let replaced = PathBuf::from(format!("{}{DELETED}", binary.display()));
        assert_eq!(replacement(&replaced), None, "nothing installed yet");
        std::fs::write(&binary, "").unwrap();
        assert_eq!(replacement(&replaced), Some(binary.clone()));
        assert_eq!(replacement(&binary), None, "the running one is current");
    }

    #[test]
    fn a_binary_replaced_at_the_same_path_hands_over() {
        // macOS keeps the running binary's path: a reinstall shows only as
        // another file there.
        let folder = tempfile::tempdir().unwrap();
        let binary = folder.path().join("devagentics");
        std::fs::write(&binary, "old").unwrap();
        let started = identity(&binary);
        assert_eq!(
            replacement_since(&binary, started),
            None,
            "still the one it started from"
        );

        let new = folder.path().join("devagentics.new");
        std::fs::write(&new, "new build").unwrap();
        std::fs::rename(&new, &binary).unwrap();
        assert_eq!(replacement_since(&binary, started), Some(binary.clone()));
    }

    #[test]
    fn without_a_known_start_nothing_hands_over() {
        let folder = tempfile::tempdir().unwrap();
        let binary = folder.path().join("devagentics");
        std::fs::write(&binary, "").unwrap();
        assert_eq!(replacement_since(&binary, None), None);
    }

    #[test]
    fn a_present_binary_is_used_as_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let binary = folder.path().join("devagentics");
        std::fs::write(&binary, "").unwrap();
        assert_eq!(usable(&binary).unwrap(), binary);
    }

    #[test]
    fn a_removed_binary_fails_with_what_to_do() {
        let folder = tempfile::tempdir().unwrap();
        let running = PathBuf::from(format!(
            "{}{DELETED}",
            folder.path().join("devagentics").display()
        ));
        let error = usable(&running).unwrap_err().to_string();
        assert!(
            error.contains("was removed; reinstall it or restart the task"),
            "{error}"
        );
    }
}
