//! A whole task, through the real binary: a stub `devws` (panes and states in
//! files), a real git repo with a real origin, a stub `gh`.

use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::TempDir;

struct World {
    dir: TempDir,
    repo: TempDir,
    origin: TempDir,
}

#[test]
fn opted_in_leader_cli_matches_mcp_and_stays_in_its_worktree() {
    let world = World::new();
    let repo = world.repo.path();
    let start = || {
        world.ok(None, &["task", "start", repo.to_str().unwrap()], "");
    };
    start();
    let read = |folder: &Path, arguments: &[&str]| {
        world
            .command(None)
            .current_dir(folder)
            .args(arguments)
            .output()
            .unwrap()
    };
    let progress = ["leader-read", "feat-x", "progress"];
    assert!(!read(repo, &progress).status.success());
    world.ok(None, &["task", "codex-team", "feat-x", "on"], "");
    world.ok(None, &["task", "leader-cli", "feat-x", "on"], "");
    let args_file = world.ok(
        None,
        &["task", "start", repo.to_str().unwrap(), "--leader", "codex"],
        "",
    );
    let args = fs::read_to_string(args_file.lines().nth(2).unwrap()).unwrap();
    assert!(args.contains(" leader-read feat-x progress`"));
    assert!(args.contains(" leader-read feat-x inbox`"));
    assert!(args.contains("\0read-only\0"));
    assert!(args.contains("--leader-cli-catalog"));
    let catalog = |arguments: &[&str]| {
        let response: Value = serde_json::from_str(&world.ok(
            None,
            arguments,
            "{\"id\":1,\"method\":\"tools/list\"}\n",
        ))
        .unwrap();
        response["result"]["tools"].as_array().unwrap().clone()
    };
    let full = catalog(&["mcp", "feat-x"]);
    let pilot_args = ["mcp", "feat-x", "--leader-cli-catalog"];
    let pilot = catalog(&pilot_args);
    assert_eq!(pilot.len(), full.len());
    for (narrow, regular) in pilot.iter().zip(&full) {
        if regular["name"] == "task_status" {
            assert_eq!(narrow["name"], "task_status");
            assert_eq!(narrow["inputSchema"]["properties"], json!({}));
            assert!(regular["inputSchema"]["properties"]["view"].is_object());
        } else if regular["name"] == "application_workflow" {
            assert!(
                narrow["description"]
                    .as_str()
                    .unwrap()
                    .contains("combined read")
            );
            assert!(
                narrow["description"]
                    .as_str()
                    .unwrap()
                    .contains("inbox_ack")
            );
            assert_eq!(narrow["inputSchema"], regular["inputSchema"]);
        } else {
            assert_eq!(narrow, regular);
        }
    }
    assert!(serde_json::to_vec(&pilot).unwrap().len() < serde_json::to_vec(&full).unwrap().len());

    let state_path = world.path("home/tasks/feat-x/state.json");
    let mut state: Value = serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
    state["orders"] = json!([{
        "id": "o1", "step": "implementation", "agent": "executor-1",
        "text": "Implement the change", "allowed": [], "forbidden": [],
        "check": null, "base": "fixture-base", "status": "closed"
    }]);
    state["queue"] = json!([
        {"id": 20, "to": "leader", "text": "Review is ready", "order": null},
        {"id": 21, "to": "executor-1", "text": "Worker-only order", "order": null}
    ]);
    fs::write(&state_path, serde_json::to_vec(&state).unwrap()).unwrap();
    let before = fs::read(&state_path).unwrap();
    let order = ["leader-read", "feat-x", "order", "o1"];
    for (arguments, input) in [
        (progress.as_slice(), json!({"view": "progress"})),
        (order.as_slice(), json!({"view": "order", "order": "o1"})),
    ] {
        let result = read(repo, arguments);
        assert!(result.status.success(), "{:?}", result.stderr);
        let mcp = world.leader("feat-x", &[("task_status", input)]);
        assert!(!mcp[0].0, "{}", mcp[0].1);
        assert_eq!(
            serde_json::from_slice::<Value>(&result.stdout).unwrap(),
            serde_json::from_str::<Value>(&mcp[0].1).unwrap()
        );
    }
    let guide = read(repo, &["leader-read", "feat-x", "guide", "accounts"]);
    assert!(guide.status.success(), "{:?}", guide.stderr);
    let mcp = world.leader(
        "feat-x",
        &[(
            "application_workflow",
            json!({"action": "guide", "input": {"topic": "accounts"}}),
        )],
    );
    assert!(!mcp[0].0, "{}", mcp[0].1);
    assert_eq!(
        serde_json::from_slice::<Value>(&guide.stdout).unwrap(),
        serde_json::from_str::<Value>(&mcp[0].1).unwrap()
    );
    assert_eq!(before, fs::read(&state_path).unwrap());
    let inbox = ["leader-read", "feat-x", "inbox"];
    let result = read(repo, &inbox);
    assert!(result.status.success(), "{:?}", result.stderr);
    let direct: Value = serde_json::from_slice(&result.stdout).unwrap();
    let mcp = world.leader(
        "feat-x",
        &[("application_workflow", json!({"action":"leader_inbox"}))],
    );
    assert!(!mcp[0].0, "{}", mcp[0].1);
    assert_eq!(direct, serde_json::from_str::<Value>(&mcp[0].1).unwrap());
    assert_eq!(direct["messages"].as_array().unwrap().len(), 1);
    assert_eq!(direct["messages"][0]["id"], 20);
    assert_eq!(before, fs::read(&state_path).unwrap());
    let acknowledgment = world.leader(
        "feat-x",
        &[(
            "application_workflow",
            json!({"action":"inbox_ack","input":{"ids":[20]}}),
        )],
    );
    assert!(!acknowledgment[0].0, "{}", acknowledgment[0].1);
    let after: Value = serde_json::from_slice(&read(repo, &inbox).stdout).unwrap();
    assert_eq!(after["messages"], json!([]));
    let state: Value = serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
    assert_eq!(state["queue"].as_array().unwrap().len(), 1);
    assert_eq!(state["queue"][0]["id"], 21);
    assert!(!read(world.dir.path(), &progress).status.success());
    assert!(
        !read(repo, &["leader-read", "feat-x", "order", "missing"])
            .status
            .success()
    );
    assert!(
        !read(repo, &["leader-read", "../feat-x", "progress"])
            .status
            .success()
    );
    world.ok(None, &["task", "leader-cli", "feat-x", "off"], "");
    assert_eq!(catalog(&pilot_args), full);
    let result = read(repo, &progress);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("CLI_DISABLED"));
}

#[test]
fn a_claude_leader_with_leader_reads_on_may_run_only_its_read_command() {
    let world = World::new();
    let repo = world.repo.path();
    let start = || {
        let printed = world.ok(None, &["task", "start", repo.to_str().unwrap()], "");
        fs::read_to_string(printed.lines().nth(2).unwrap()).unwrap()
    };
    let off = start();
    assert!(
        off.contains("\0--tools\0\0"),
        "no shell while reads are off"
    );
    assert!(off.contains("\0--allowedTools\0mcp__devagentics\0"));
    assert!(!off.contains("leader-read"));
    world.ok(None, &["task", "leader-cli", "feat-x", "on"], "");
    let on = start();
    assert!(on.contains("\0--tools\0Bash\0"));
    assert!(on.contains("\0--permission-mode\0dontAsk\0"));
    let allowed = on
        .split('\0')
        .skip_while(|argument| *argument != "--allowedTools")
        .nth(1)
        .unwrap();
    let rule = allowed.strip_prefix("mcp__devagentics,Bash(").unwrap();
    let prefix = rule.strip_suffix(":*)").unwrap();
    assert!(prefix.ends_with(" leader-read feat-x"), "{allowed}");
    assert!(
        on.contains(&format!("`{prefix} progress`")),
        "the prompt's command is the one the rule allows"
    );
    let config: Value = serde_json::from_str(
        &fs::read_to_string(world.path("home").join("tasks/feat-x/mcp.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        config["mcpServers"]["devagentics"]["args"],
        json!(["mcp", "feat-x", "--leader-cli-catalog"])
    );
    let progress = world
        .command(None)
        .current_dir(repo)
        .args(["leader-read", "feat-x", "progress"])
        .output()
        .unwrap();
    assert!(progress.status.success(), "{:?}", progress.stderr);
}

#[test]
fn leader_reads_stay_on_mcp_when_claudes_version_was_not_checked() {
    let world = World::new();
    let repo = world.repo.path();
    world.ok(None, &["task", "start", repo.to_str().unwrap()], "");
    world.ok(None, &["task", "leader-cli", "feat-x", "on"], "");
    fs::write(world.path("claude-version"), "2.2.0 (Claude Code)\n").unwrap();
    let printed = world.ok(None, &["task", "start", repo.to_str().unwrap()], "");
    let args = fs::read_to_string(printed.lines().nth(2).unwrap()).unwrap();
    assert!(args.contains("\0--tools\0\0"), "no shell");
    assert!(!args.contains("leader-read"));
    let config = fs::read_to_string(world.path("home/tasks/feat-x/mcp.json")).unwrap();
    assert!(
        !config.contains("--leader-cli-catalog"),
        "the whole catalog"
    );
    let log = fs::read_to_string(world.path("home/tasks/feat-x/log.jsonl")).unwrap();
    assert!(
        log.contains("leader reads stay on MCP: claude 2.2.0 (Claude Code) is not a version"),
        "{log}"
    );
}

#[test]
fn the_user_turns_risk_routing_off_for_a_control_run_and_on_again() {
    let world = World::new();
    world.ok(
        None,
        &["task", "start", world.repo.path().to_str().unwrap()],
        "",
    );
    let config = || fs::read_to_string(world.path("home/tasks/feat-x/task.toml")).unwrap();
    assert!(!config().contains("routing = \"off\""));
    world.ok(None, &["task", "routing", "feat-x", "off"], "");
    assert!(config().contains("routing = \"off\""), "{}", config());
    world.ok(None, &["task", "routing", "feat-x", "on"], "");
    assert!(config().contains("routing = \"on\""), "{}", config());
}

#[test]
fn an_archived_task_leaves_the_list_and_its_branch_can_start_again() {
    let world = World::new();
    let start = ["task", "start", world.repo.path().to_str().unwrap()];
    world.ok(None, &start, "");

    let printed = world.ok(None, &["task", "archive", "feat-x"], "");

    assert!(printed.contains("archive/feat-x"), "{printed}");
    assert!(world.path("home/archive/feat-x/task.toml").is_file());
    assert!(!world.ok(None, &["task", "list"], "").contains("feat-x"));
    let started = world.ok(None, &start, "");
    assert!(started.starts_with("feat-x"), "the id is free: {started}");
}

fn git(dir: &Path, arguments: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(arguments)
        .status()
        .unwrap();
    assert!(status.success(), "git {arguments:?}");
}

fn script(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

impl World {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let repo = TempDir::new().unwrap();
        let origin = TempDir::new().unwrap();
        for sub in ["bin", "home", "state", "sent", "home/roles"] {
            fs::create_dir_all(dir.path().join(sub)).unwrap();
        }
        for name in ["planner", "executor"] {
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("roles/samples/{name}.md")),
                dir.path().join(format!("home/roles/{name}.md")),
            )
            .unwrap();
        }
        let bin = dir.path().join("bin");
        script(
            &bin.join("devws"),
            r#"#!/bin/sh
DIR="$DEVAGENTICS_TEST_DIR"
echo "$*" >> "$DIR/devws.calls"
case "$1 $2" in
  "agent kind") case "$3" in codex) echo codex ;; *) echo claude ;; esac ;;
  "agent accounts") printf 'claude claude\ncodex codex\n' ;;
  "agent spawn") n=$(cat "$DIR/pane.counter" 2>/dev/null || echo 6); n=$((n+1)); echo $n > "$DIR/pane.counter"; echo "%$n" ;;
  "agent state") shift 2; for pane in "$@"; do cat "$DIR/state/$pane" 2>/dev/null || echo idle; done ;;
  "agent send") cat >> "$DIR/sent/$3"; echo >> "$DIR/sent/$3" ;;
  "agent limits") if [ -f "$DIR/limits/$3" ]; then cat "$DIR/limits/$3"; else echo "- -"; fi ;;
  "agent usage") shift 2; for pane in "$@"; do [ "$pane" = "%7" ] && echo "1200 300 4000 0.5 0" || echo -; done ;;
  "agent interrupt") echo done > "$DIR/state/$3" ;;
  "agent mark"|"agent stop") ;;
  *) echo "unexpected: $*" >&2; exit 2 ;;
esac
"#,
        );
        // The leader programs' versions: the ones leader reads were checked
        // on, unless a test writes `claude-version`.
        script(
            &bin.join("claude"),
            "#!/bin/sh\ncat \"$DEVAGENTICS_TEST_DIR/claude-version\" 2>/dev/null || echo '2.1.331 (Claude Code)'\n",
        );
        script(
            &bin.join("tmux"),
            "#!/bin/sh\ncase \"$1\" in list-panes) echo '%1 agent' ;; esac\n",
        );
        script(
            &bin.join("gh"),
            &format!(
                r#"#!/bin/sh
case "$1 $2" in
  "pr view") [ -f "{dir}/pr" ] && echo "https://github.com/acme/app/pull/1" || exit 1 ;;
  "pr create") touch "{dir}/pr"; echo "https://github.com/acme/app/pull/1" ;;
esac
"#,
                dir = dir.path().display()
            ),
        );

        git(origin.path(), &["init", "-q", "--bare", "-b", "main"]);
        git(repo.path(), &["init", "-q", "-b", "main"]);
        // Its own identity, for the commits devagentics makes there (the team
        // history): a machine with no global one could not commit it.
        git(repo.path(), &["config", "user.name", "t"]);
        git(repo.path(), &["config", "user.email", "t@t"]);
        fs::write(repo.path().join("README.md"), "hello\n").unwrap();
        git(repo.path(), &["add", "-A"]);
        git(repo.path(), &["commit", "-q", "-m", "first"]);
        git(
            repo.path(),
            &[
                "remote",
                "add",
                "origin",
                &origin.path().display().to_string(),
            ],
        );
        git(repo.path(), &["checkout", "-q", "-b", "feat/x"]);
        World { dir, repo, origin }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn command(&self, pane: Option<&str>) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_devagentics"));
        command
            .env("DEVAGENTICS_HOME", self.path("home"))
            .env("DEVAGENTICS_DEVWS", self.path("bin/devws"))
            .env("DEVAGENTICS_TMUX", self.path("bin/tmux"))
            .env("DEVAGENTICS_GH", self.path("bin/gh"))
            .env("DEVAGENTICS_PROGRAM_CLAUDE", self.path("bin/claude"))
            .env("DEVAGENTICS_TEST_DIR", self.dir.path())
            // How busy the machine running the tests is decides nothing.
            .env("DEVAGENTICS_HOST_CHECK", "off")
            .env_remove("TMUX_PANE");
        if let Some(pane) = pane {
            command.env("TMUX_PANE", pane);
        }
        command
    }

    /// Runs `devagentics`: whether it succeeded, its output, its error output.
    fn run(&self, pane: Option<&str>, arguments: &[&str], stdin: &str) -> (bool, String, String) {
        let mut child = self
            .command(pane)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    }

    fn ok(&self, pane: Option<&str>, arguments: &[&str], stdin: &str) -> String {
        let mut explicit = arguments.to_vec();
        let order_id;
        if arguments.first() == Some(&"report") && !arguments.contains(&"--order") {
            let pane = pane.unwrap();
            self.set_state(pane, "done");
            self.ok(None, &["watch", "feat-x", "--once"], "");
            let state: Value = serde_json::from_str(
                &fs::read_to_string(self.path("home/tasks/feat-x/state.json")).unwrap(),
            )
            .unwrap();
            let agent = state["agents"]
                .as_array()
                .unwrap()
                .iter()
                .find(|agent| agent["pane"] == pane)
                .unwrap();
            order_id = state["orders"]
                .as_array()
                .unwrap()
                .iter()
                .find(|order| order["agent"] == agent["id"] && order["status"] == "open")
                .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string();
            explicit.extend(["--order", &order_id]);
        }
        let (success, stdout, stderr) = self.run(pane, &explicit, stdin);
        assert!(success, "devagentics {arguments:?} failed: {stderr}");
        stdout
    }

    /// The leader's side: tool calls over a session on standard input, as the
    /// leader's program makes them. Tests explicitly approve gated calls.
    fn leader(&self, task: &str, calls: &[(&str, Value)]) -> Vec<(bool, String)> {
        calls
            .iter()
            .map(|(name, arguments)| {
                let mut result =
                    self.leader_session(task, &[(*name, arguments.clone())])[0].clone();
                if !result.0 && result.1.contains("No action was taken") {
                    let request = result
                        .1
                        .split("Request ")
                        .nth(1)
                        .and_then(|tail| tail.split('.').next())
                        .expect("permission response names its request ID")
                        .to_string();
                    let authorization = self.leader_session(
                        task,
                        &[(
                            "authorize_action",
                            json!({"request":request,"approved":true}),
                        )],
                    );
                    assert!(!authorization[0].0, "{}", authorization[0].1);
                    let mut retry = arguments.clone();
                    retry["approval_id"] = json!(request);
                    result = self.leader_session(task, &[(*name, retry)])[0].clone();
                }
                result
            })
            .collect()
    }

    fn leader_session(&self, task: &str, calls: &[(&str, Value)]) -> Vec<(bool, String)> {
        let mut requests = vec![
            json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2024-11-05" } }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        ];
        for (number, (name, arguments)) in calls.iter().enumerate() {
            requests.push(json!({ "jsonrpc": "2.0", "id": number + 1, "method": "tools/call", "params": { "name": name, "arguments": arguments } }));
        }
        let input = requests
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        let stdout = self.ok(None, &["mcp", task], &input);
        let responses: Vec<Value> = stdout
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(responses.len(), calls.len() + 1, "{stdout}");
        responses[1..]
            .iter()
            .map(|response| {
                (
                    response["result"]["isError"].as_bool().unwrap(),
                    response["result"]["content"][0]["text"]
                        .as_str()
                        .unwrap()
                        .to_string(),
                )
            })
            .collect()
    }

    fn set_state(&self, pane: &str, state: &str) {
        fs::write(self.path("state").join(pane), state).unwrap();
    }

    /// An approved task whose senior, planner-1 in %7, has an accepted
    /// execution plan for step p1: the factory floor may be ordered.
    fn planned(&self) {
        self.ok(
            None,
            &[
                "task",
                "start",
                "--legacy",
                &self.repo.path().display().to_string(),
            ],
            "",
        );
        self.leader("feat-x", &[("spawn_agent", json!({ "role": "planner" }))]);
        self.ok(Some("%7"), &["plan", "write"], "1. go\n");
        self.ok(None, &["task", "approve", "feat-x"], "");
        self.leader(
            "feat-x",
            &[(
                "send_order",
                json!({ "agent": "planner-1", "step": "p1", "title": "Plan", "text": "plan it", "check": "true" }),
            )],
        );
        self.ok(Some("%7"), &["plan", "write"], "1. do it\n");
        self.ok(Some("%7"), &["report", "done", "planned"], "");
        let accepted = self.leader("feat-x", &[("accept_step", json!({ "step": "p1" }))]);
        assert!(!accepted[0].0, "{accepted:?}");
    }

    fn sent(&self, pane: &str) -> String {
        fs::read_to_string(self.path("sent").join(pane)).unwrap_or_default()
    }

    fn devws_calls(&self) -> String {
        fs::read_to_string(self.path("devws.calls")).unwrap_or_default()
    }

    fn commit(&self, file: &str, text: &str) {
        let path = self.repo.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        git(self.repo.path(), &["add", "-A"]);
        git(self.repo.path(), &["commit", "-q", "-m", file]);
    }
}

#[test]
fn a_whole_task_from_the_plan_to_the_pull_request() {
    let world = World::new();

    // `devws agentic` starts the task and gets the leader's arguments.
    let started = world.ok(
        None,
        &[
            "task",
            "start",
            "--legacy",
            &world.repo.path().display().to_string(),
        ],
        "",
    );
    let lines: Vec<_> = started.lines().collect();
    assert_eq!(&lines[..2], ["feat-x", "claude"], "{started}");
    let leader_arguments = fs::read(lines[2]).unwrap();
    assert!(String::from_utf8_lossy(&leader_arguments).contains("--mcp-config"));

    // The leader has a planner write the plan.
    let spawned = world.leader("feat-x", &[("spawn_agent", json!({ "role": "planner" }))]);
    let (failed, text) = &spawned[0];
    assert!(
        !failed && text.contains("Started planner-1") && text.contains("pane %7"),
        "{text}"
    );
    let stored = world.ok(Some("%7"), &["plan", "write"], "1. s1: add src/a.rs\n");
    assert!(stored.contains("the user, who approves it"), "{stored}");

    // Writers wait for the user.
    let refusal = world.leader("feat-x", &[("spawn_agent", json!({ "role": "executor" }))]);
    let (refused, reason) = &refusal[0];
    assert!(*refused && reason.contains("not approved"), "{reason}");
    let approval = world.leader("feat-x", &[("approve_plan", json!({}))]);
    assert!(
        !approval[0].0 && approval[0].1.contains("approved"),
        "{approval:?}"
    );

    // The senior plans the execution; the CTO reads and accepts that plan.
    let results = world.leader(
        "feat-x",
        &[(
            "send_order",
            json!({ "agent": "planner-1", "step": "p1", "title": "Plan a.rs", "text": "Plan the execution of s1", "check": "true" }),
        )],
    );
    assert!(!results[0].0, "{results:?}");
    world.set_state("%7", "done");
    world.ok(None, &["watch", "feat-x", "--once"], "");
    let order = world.sent("%7");
    assert!(order.contains("You change no files"), "{order}");
    let stored = world.ok(Some("%7"), &["plan", "write"], "1. create src/a.rs\n");
    assert!(stored.contains("Execution plan of step p1"), "{stored}");
    world.ok(Some("%7"), &["report", "done", "plan written"], "");
    let results = world.leader(
        "feat-x",
        &[
            ("read_plan", json!({ "step": "p1" })),
            ("spawn_agent", json!({ "role": "executor" })),
            ("send_order", json!({ "agent": "executor-1", "step": "s1", "title": "Add a.rs", "text": "Create src/a.rs", "allowed": ["src/**"], "check": "test -f src/a.rs", "plan": "p1" })),
            ("accept_step", json!({ "step": "p1" })),
            ("send_order", json!({ "agent": "executor-1", "step": "s1", "title": "Add a.rs", "text": "Create src/a.rs", "allowed": ["src/**"], "check": "test -f src/a.rs", "plan": "p1" })),
        ],
    );
    assert_eq!(results[0], (false, "1. create src/a.rs\n".to_string()));
    assert!(!results[1].0, "{results:?}");
    assert!(
        results[2].0 && results[2].1.contains("not accepted yet"),
        "the floor waits for the CTO to accept the plan: {results:?}"
    );
    assert!(!results[3].0 && !results[4].0, "{results:?}");

    // The order waits while the executor starts up, and goes in once it answers.
    world.ok(None, &["watch", "feat-x", "--once"], "");
    assert_eq!(
        world.sent("%8"),
        "",
        "an order was typed into an agent still starting"
    );
    world.set_state("%8", "done");
    world.ok(None, &["watch", "feat-x", "--once"], "");
    let order = world.sent("%8");
    assert!(
        order.contains("ORDER o")
            && order.contains("Create src/a.rs")
            && order.contains("devagentics report done"),
        "{order}"
    );

    // It reads the plan, asks the senior, and gets the answer typed in.
    assert_eq!(
        world.ok(Some("%8"), &["plan", "show", "p1"], ""),
        "1. create src/a.rs\n"
    );
    let asked = world.ok(Some("%8"), &["ask", "Public or private?"], "");
    assert!(asked.contains("Asked planner-1"), "{asked}");
    world.set_state("%7", "done");
    world.ok(None, &["watch", "feat-x", "--once"], "");
    let question = world.sent("%7");
    assert!(
        question.contains("QUESTION q") && question.contains("Public or private?"),
        "{question}"
    );
    let id = question
        .split_whitespace()
        .find(|word| word.starts_with('q') && word[1..].chars().all(|c| c.is_ascii_digit()))
        .unwrap()
        .to_string();
    world.ok(Some("%7"), &["answer", &id, "public"], "");
    world.ok(None, &["watch", "feat-x", "--once"], "");
    assert!(
        world.sent("%8").contains("ANSWER to"),
        "{}",
        world.sent("%8")
    );

    // It does the work and reports; devAgentics checks.
    world.commit("src/a.rs", "pub fn a() {}\n");
    let answer = world.ok(Some("%8"), &["report", "done", "added src/a.rs"], "");
    assert!(answer.contains("review"), "{answer}");

    // The leader is told once it has finished its turn.
    world.set_state("%1", "done");
    world.ok(None, &["watch", "feat-x", "--once"], "");
    let told = world.sent("%1");
    for wanted in [
        "executor-1 reports step s1 done.",
        "Tree: clean",
        "rules kept; 1 changed",
        "Check: passed",
    ] {
        assert!(
            told.contains(wanted),
            "the leader is not told '{wanted}': {told}"
        );
    }

    // It accepts the step and opens the pull request.
    let results = world.leader(
        "feat-x",
        &[
            ("accept_step", json!({ "step": "s1" })),
            ("open_prs", json!({})),
        ],
    );
    assert!(results.iter().all(|(failed, _)| !failed), "{results:?}");
    assert!(
        results[1].1.contains("https://github.com/acme/app/pull/1"),
        "{}",
        results[1].1
    );
    let branches = Command::new("git")
        .arg("-C")
        .arg(world.origin.path())
        .args(["branch", "--list", "feat/x"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&branches.stdout).contains("feat/x"),
        "the branch was not pushed"
    );

    // The status and the list agree.
    let status: Value =
        serde_json::from_str(&world.ok(None, &["task", "status", "feat-x"], "")).unwrap();
    assert_eq!(status["steps"][0]["status"], "accepted");
    assert_eq!(status["steps"][1]["status"], "accepted");
    assert_eq!(status["execution_plans"][0]["author"], "planner-1");
    assert_eq!(status["task"]["approved"], true);
    let list = world.ok(None, &["task", "list"], "");
    assert!(
        list.contains("feat-x") && list.contains("2 of 2 steps accepted"),
        "{list}"
    );

    let log = fs::read_to_string(world.path("home/tasks/feat-x/log.jsonl")).unwrap();
    for kind in [
        "start",
        "spawn",
        "plan",
        "approve",
        "order",
        "delivered",
        "report",
        "check",
        "review",
        "question",
        "answer",
        "pr",
    ] {
        assert!(
            log.contains(&format!("\"kind\":\"{kind}\"")),
            "the log has no {kind}: {log}"
        );
    }
}

#[test]
fn exhausted_claude_uses_codex_in_the_same_lane_without_extra_approval() {
    let world = World::new();
    world.planned();
    fs::create_dir_all(world.path("limits")).unwrap();
    fs::write(world.path("limits/claude"), "100 100\n").unwrap();
    let calls = world.leader_session("feat-x", &[
        ("add_lane", json!({"name":"backend","files":["src/**"]})),
        ("spawn_agent", json!({"role":"executor","lane":"backend"})),
        ("send_order", json!({"agent":"executor-1","step":"s1","title":"Implement","text":"Build src/a.rs","plan":"p1","spec":"work","check":"true"})),
    ]);
    for (failed, text) in &calls {
        assert!(!failed, "{text}");
        assert!(!text.contains("No action was taken"), "{text}");
    }
    let status: Value =
        serde_json::from_str(&world.ok(None, &["task", "status", "feat-x"], "")).unwrap();
    let worker = status["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|agent| agent["id"] == "executor-1")
        .unwrap();
    assert_eq!(worker["agent"], "codex");
    assert_eq!(worker["lane"], "backend");
    assert_eq!(
        worker["selected_program"]["model"], "gpt-6-luna",
        "the floor's Codex is Luna"
    );
    assert_eq!(status["pending_permissions"], 0);
    let pane = worker["pane"].as_str().unwrap();
    world.set_state(pane, "done");
    world.ok(None, &["watch", "feat-x", "--once"], "");
    assert!(world.sent(pane).contains("Build src/a.rs"));
    let stopped = world.leader_session("feat-x", &[("stop_agent", json!({"agent":"executor-1"}))]);
    assert!(
        !stopped[0].0 && stopped[0].1.contains("stopped"),
        "{stopped:?}"
    );
    let replacement = world.leader_session(
        "feat-x",
        &[("spawn_agent", json!({"role":"executor","lane":"backend"}))],
    );
    assert!(
        !replacement[0].0 && replacement[0].1.contains("Started executor-2"),
        "{replacement:?}"
    );
    let switched = world.ok(None, &["task", "publish", "feat-x", "off"], "");
    assert!(switched.contains("Publishing is off"), "{switched}");
    let external = world.leader_session("feat-x", &[("open_prs", json!({}))]);
    assert!(
        !external[0].0 && external[0].1.contains("No action was taken"),
        "{external:?}"
    );
}

#[test]
fn a_rule_broken_in_the_work_fails_the_step_and_the_leader_hears_it() {
    let world = World::new();
    world.planned();
    world.leader(
        "feat-x",
        &[
            ("spawn_agent", json!({ "role": "executor" })),
            ("send_order", json!({ "agent": "executor-1", "step": "s1", "title": "T", "text": "x", "forbidden": ["src/secret/"], "check": "true", "plan": "p1" })),
        ],
    );
    world.commit("src/secret/key.rs", "x\n");

    let answer = world.ok(Some("%8"), &["report", "done", "did it"], "");
    assert!(answer.contains("problems"), "{answer}");
    world.set_state("%1", "done");
    world.ok(None, &["watch", "feat-x", "--once"], "");
    assert!(
        world
            .sent("%1")
            .contains("FORBIDDEN changed: src/secret/key.rs"),
        "{}",
        world.sent("%1")
    );

    let results = world.leader("feat-x", &[("accept_step", json!({ "step": "s1" }))]);
    assert!(
        results[0].0 && results[0].1.contains("not waiting for a review"),
        "{results:?}"
    );
    // What is accepted is published; the failed step keeps it a draft.
    let results = world.leader("feat-x", &[("open_prs", json!({}))]);
    assert!(
        !results[0].0 && results[0].1.ends_with("/pull/1 (draft)"),
        "{results:?}"
    );
}

#[test]
fn after_a_restart_the_leader_hears_of_the_lost_panel_and_resume_starts_it_again() {
    let world = World::new();
    world.ok(
        None,
        &[
            "task",
            "start",
            "--legacy",
            &world.repo.path().display().to_string(),
        ],
        "",
    );
    world.leader("feat-x", &[("spawn_agent", json!({ "role": "planner" }))]);

    world.set_state("%7", "gone");
    world.set_state("%1", "done");
    world.ok(None, &["watch", "feat-x", "--once"], "");
    assert!(
        world.sent("%1").contains("planner-1's panel is gone"),
        "{}",
        world.sent("%1")
    );

    let resumed = world.ok(None, &["task", "resume", "feat-x"], "");
    assert!(resumed.contains("Started again: planner-1"), "{resumed}");
    assert_eq!(world.devws_calls().matches("agent spawn").count(), 2);
    let status: Value =
        serde_json::from_str(&world.ok(None, &["task", "status", "feat-x"], "")).unwrap();
    assert_eq!(status["agents"][0]["pane"], "%8");
    assert_eq!(status["agents"][0]["lost"], false);
}

#[test]
fn the_commands_say_what_is_wrong() {
    let world = World::new();
    let (ok, _, error) = world.run(None, &["report", "done", "x", "--order", "missing"], "");
    assert!(!ok && error.contains("no TMUX_PANE"), "{error}");
    let (ok, _, error) = world.run(
        Some("%99"),
        &["report", "done", "x", "--order", "missing"],
        "",
    );
    assert!(!ok && error.contains("not the pane of an agent"), "{error}");
    let (ok, _, error) = world.run(None, &["task", "approve", "nothing"], "");
    assert!(!ok && error.contains("no task named nothing"), "{error}");

    world.ok(
        None,
        &[
            "task",
            "start",
            "--legacy",
            &world.repo.path().display().to_string(),
        ],
        "",
    );
    let (ok, _, error) = world.run(None, &["task", "approve", "feat-x"], "");
    assert!(!ok && error.contains("no plan to approve"), "{error}");

    let roles = world.ok(None, &["role", "list"], "");
    for role in ["executor", "leader", "planner"] {
        assert!(roles.contains(role), "{roles}");
    }
    assert!(
        world
            .ok(None, &["task", "pause", "feat-x"], "")
            .contains("Paused")
    );
    let list = world.ok(None, &["task", "list"], "");
    assert!(list.contains("paused"), "{list}");
}

#[test]
fn board_views_prioritize_work_and_keep_usage_separate() {
    let world = World::new();
    world.ok(
        None,
        &[
            "task",
            "start",
            "--legacy",
            &world.repo.path().display().to_string(),
        ],
        "",
    );
    let roles = world.path("home").join("roles");
    fs::create_dir_all(&roles).unwrap();
    fs::write(
        roles.join("tester.md"),
        "+++\nagent = \"claude\"\ndescription = \"Runs the tests\"\n+++\nTest it.\n",
    )
    .unwrap();
    world.leader("feat-x", &[("spawn_agent", json!({ "role": "planner" }))]);
    world.set_state("%7", "working");

    let board = world.ok(None, &["board", "feat-x", "--once", "--width", "90"], "");
    for expected in [
        "feat-x · feat/x",
        "[overview]",
        "claude · high",
        "CTO",
        "SENIORS · 1",
        "1  planner-1",
        "⠋ working",
        "PROGRESS",
    ] {
        assert!(
            board.contains(expected),
            "missing '{expected}' in:\n{board}"
        );
    }
    assert!(
        !board.contains("cache 4k"),
        "overview should not list token history"
    );
    assert!(
        !board.contains("tester"),
        "inactive roles belong in the secondary catalog"
    );
    let usage = world.ok(None, &["board", "feat-x", "--once", "--view", "usage"], "");
    assert!(usage.contains("planner  in 1k"), "{usage}");
    assert!(usage.contains("cache 4k"), "{usage}");
    for view in ["agents", "steps", "activity"] {
        let text = world.ok(
            None,
            &[
                "board", "feat-x", "--once", "--view", view, "--width", "38", "--height", "8",
            ],
            "",
        );
        assert!(text.contains(&format!("[{view}]")), "{text}");
    }
}

#[test]
fn amended_interrupted_order_resumes_and_reuses_isolated_check_evidence() {
    let world = World::new();
    world.planned();
    let status: Value =
        serde_json::from_str(&world.ok(None, &["task", "status", "feat-x"], "")).unwrap();
    let repo = status["repos"][0]["name"].as_str().unwrap();
    let configuration = json!({
        "environments": {"postgres": {"values": {"DB_CONNECTION": "pgsql", "PGHOST": "fixture"}}, "sqlite": {}},
        "checks": {
            "postgres": {"command": "test \"$DB_CONNECTION\" = pgsql && test \"$PGHOST\" = fixture", "environment": "postgres"},
            "sqlite": {"command": "test -z \"${PGHOST+x}${DB_CONNECTION+x}\" && printf '%s' '{\"tests\":1,\"failures\":0,\"required_skipped\":0}' > \"$DEVAGENTICS_RESULT\"", "environment": "sqlite", "test_evidence": true}
        },
        "selected": ["postgres", "sqlite"]
    });
    let results = world.leader("feat-x", &[
        ("configure_checks", json!({"repo": repo, "configuration": configuration})),
        ("spawn_agent", json!({"role":"executor"})),
        ("send_order", json!({"agent":"executor-1","step":"s1","title":"Implement","text":"Create source and regression test","allowed":["src/**"],"plan":"p1"}))
    ]);
    assert!(results.iter().all(|result| !result.0), "{results:?}");
    world.set_state("%8", "done");
    world.ok(None, &["watch", "feat-x", "--once"], "");
    let state_path = world.path("home/tasks/feat-x/state.json");
    let state: Value = serde_json::from_str(&fs::read_to_string(&state_path).unwrap()).unwrap();
    let order = state["orders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|order| order["step"] == "s1")
        .unwrap();
    let id = order["id"].as_str().unwrap();
    let base = order["base"].clone();
    let changed = world.leader("feat-x", &[("amend_order", json!({"order":id,"allowed":["tests/regression.rs"],"reason":"approved regression coverage"}))]);
    assert!(!changed[0].0, "{changed:?}");
    world.ok(None, &["watch", "feat-x", "--once"], "");
    world.set_state("%8", "working");
    world.ok(None, &["task", "pause", "feat-x", "--interrupt"], "");
    assert!(world.devws_calls().contains("agent interrupt %8"));
    world.ok(None, &["task", "resume", "feat-x"], "");
    world.ok(None, &["watch", "feat-x", "--once"], "");
    world.commit("src/a.rs", "source\n");
    world.commit("tests/regression.rs", "regression\n");
    let output = world
        .command(Some("%8"))
        .env("PGHOST", "parent-leak")
        .env("DB_CONNECTION", "parent-leak")
        .args(["check", "run", "--order", id])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let first: Value = serde_json::from_slice(&output.stdout).unwrap();
    world.ok(
        Some("%8"),
        &["report", "done", "--order", id, "implemented and tested"],
        "",
    );
    let state: Value = serde_json::from_str(&fs::read_to_string(&state_path).unwrap()).unwrap();
    assert_eq!(state["check_evidence"][id]["run"], first["run"]);
    assert_eq!(
        state["orders"].as_array().unwrap().last().unwrap()["base"],
        base
    );
    assert_eq!(
        state["steps"].as_array().unwrap().last().unwrap()["status"],
        "reported"
    );
    let reviewed = world.leader("feat-x", &[("accept_step", json!({"step":"s1"}))]);
    assert!(!reviewed[0].0, "{reviewed:?}");
    let missing = world.run(Some("%8"), &["report", "done", "missing identity"], "");
    assert!(!missing.0 && missing.2.contains("--order"));
}

#[test]
fn reviewed_tasks_preserve_the_boundary_without_changing_existing_teams() {
    let world = World::new();
    world.ok(
        None,
        &["task", "start", &world.repo.path().display().to_string()],
        "",
    );
    let output = world.ok(None, &["workflow", "feat-x", "status"], "");
    let status: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(status["workflow"], "reviewed");
    assert_eq!(status["runner"]["available"], false);
    let started =
        world.leader_session("feat-x", &[("spawn_agent", json!({"role":"backend-data"}))]);
    assert!(started[0].0 && started[0].1.contains("runner"));
    let config = fs::read(world.path("home/tasks/feat-x/task.toml")).unwrap();
    let adoption = world.run(None, &["workflow", "feat-x", "adopt"], "");
    assert!(!adoption.0);
    assert_eq!(
        fs::read(world.path("home/tasks/feat-x/task.toml")).unwrap(),
        config
    );
    // Reopening with a legacy flag cannot downgrade an existing reviewed task.
    world.ok(
        None,
        &[
            "task",
            "start",
            "--legacy",
            &world.repo.path().display().to_string(),
        ],
        "",
    );
    let output = world.ok(None, &["workflow", "feat-x", "status"], "");
    assert_eq!(
        serde_json::from_str::<Value>(&output).unwrap()["workflow"],
        "reviewed"
    );
    let pane_calls = fs::read_to_string(world.path("devws.calls")).unwrap_or_default();
    assert!(!pane_calls.contains("agent spawn"));
}

#[test]
fn a_finished_run_is_measured_and_compared() {
    let world = World::new();
    world.ok(
        None,
        &[
            "task",
            "start",
            "--legacy",
            &world.repo.path().display().to_string(),
        ],
        "",
    );

    let report = world.ok(None, &["bench", "report", "feat-x"], "");
    assert!(report.starts_with("feat-x"), "{report}");
    assert!(
        report.contains("first pass") && report.contains("0 of 0"),
        "{report}"
    );

    let json: Value =
        serde_json::from_str(&world.ok(None, &["bench", "report", "feat-x", "--json"], ""))
            .unwrap();
    assert_eq!(json["workflow"], "legacy");
    assert_eq!(json["accepted"], 0);

    let table = world.ok(None, &["bench", "compare", "feat-x", "feat-x"], "");
    assert!(
        table.lines().any(|line| line.contains("corrective orders")),
        "{table}"
    );
    let (succeeded, _, error) = world.run(None, &["bench", "report", "nope"], "");
    assert!(!succeeded, "an unknown task is an error: {error}");
}
