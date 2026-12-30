//! The devws page: one small HTTP server for the machine, on 127.0.0.1, that
//! shows every team (and later the workspaces). It has no key: it answers
//! only connections the user's own processes opened (their browser, or
//! their sshd forwarding a port), which Linux tells in /proc/net/tcp. Other
//! accounts on the machine reach 127.0.0.1 too, and are turned away.

use crate::home::Home;
use crate::http::{Request, Response, escape, read_request, write_response};
use crate::task::Task;
use anyhow::{Context, Result, bail};
use std::io::BufReader;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 13100;

/// The page's port: `DEVAGENTICS_WEB_PORT`, else 13100.
pub fn port() -> u16 {
    std::env::var("DEVAGENTICS_WEB_PORT")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(DEFAULT_PORT)
}

pub fn address() -> String {
    format!("http://127.0.0.1:{}", port())
}

/// A team's page.
pub fn team_url(task_id: &str) -> String {
    format!("{}/team/{task_id}/", address())
}

/// Where the user answers a step's images, one by one.
pub fn review_url(task_id: &str, step: &str) -> String {
    format!("{}review/{step}", team_url(task_id))
}

/// A set of previews, one image at a time.
pub fn previews_url(task_id: &str, set: &str) -> String {
    format!("{}previews/{set}", team_url(task_id))
}

/// `devagentics web`: serves until stopped. One per machine: a second one
/// finds the port taken and says so.
pub fn run(home: &Home) -> Result<()> {
    let port = port();
    let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
        .with_context(|| format!("127.0.0.1:{port} is taken: the devws page already runs, or another program uses the port"))?;
    eprintln!("devws page: {}", address());
    hand_over_when_reinstalled();
    for stream in listener.incoming().flatten() {
        let home = home.clone();
        std::thread::spawn(move || {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
            let _ = handle(&home, port, stream);
        });
    }
    Ok(())
}

/// The page runs for days: once a reinstall replaces this binary, it starts
/// the new one in its place (same process, so the port is free for it), and
/// never serves a page that cannot read what newer agents wrote.
fn hand_over_when_reinstalled() {
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_secs(3));
            let Some(binary) = std::env::current_exe()
                .ok()
                .and_then(|running| crate::executable::replacement(&running))
            else {
                continue;
            };
            use std::os::unix::process::CommandExt;
            let error = std::process::Command::new(&binary).arg("web").exec();
            eprintln!("devws page: could not start {}: {error}", binary.display());
        }
    });
}

/// Starts the page on its own, outside this process, unless something
/// already answers on its port. A board calls it: the page outlives it.
pub fn start_in_background(home: &Home) -> Result<()> {
    let port = port();
    if TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        Duration::from_millis(300),
    )
    .is_ok()
    {
        return Ok(());
    }
    use std::os::unix::process::CommandExt;
    let log = std::fs::File::create(home.root().join("web.log"))?;
    let mut process = std::process::Command::new(crate::executable::own()?);
    process
        .arg("web")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(log);
    // Its own session: closing the board's pane does not close it.
    unsafe {
        process.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    process.spawn().context("starting the devws page")?;
    Ok(())
}

fn handle(home: &Home, port: u16, stream: TcpStream) -> Result<()> {
    let response = if is_users_own(&stream, port) {
        let mut reader = BufReader::new(stream.try_clone()?);
        match read_request(&mut reader) {
            Ok(request) => respond(home, &crate::devws::CommandDevws::from_env(), &request),
            Err(error) => Response::page(400, escape(&format!("{error:#}"))),
        }
    } else {
        Response::page(
            403,
            "This page belongs to another user of this machine.".to_string(),
        )
    };
    write_response(stream, &response)
}

/// Whether the process that opened this connection runs as this user.
fn is_users_own(stream: &TcpStream, port: u16) -> bool {
    let Ok(SocketAddr::V4(peer)) = stream.peer_addr() else {
        return false;
    };
    let uid = unsafe { libc::getuid() };
    if cfg!(target_os = "macos") {
        return users_client_on_macos(peer, port, uid);
    }
    let table = std::fs::read_to_string("/proc/net/tcp").unwrap_or_default();
    owner(&table, peer, port) == Some(uid)
}

/// macOS has no /proc/net/tcp: lsof lists the TCP connections of `uid`'s
/// processes, and a user's lsof cannot see another user's, so a connection
/// it does not list is refused.
fn users_client_on_macos(peer: SocketAddrV4, port: u16, uid: u32) -> bool {
    let Ok(output) = std::process::Command::new("/usr/sbin/lsof")
        .args([
            "-nP",
            "-a",
            "-u",
            &uid.to_string(),
            &format!("-iTCP@{}:{}", peer.ip(), peer.port()),
            "-sTCP:ESTABLISHED",
            "-Fn",
        ])
        .output()
    else {
        return false;
    };
    lists_client(&String::from_utf8_lossy(&output.stdout), peer, port)
}

/// Whether lsof's `-Fn` listing holds the client end of the connection from
/// `peer` to the page: not the page's own end of it, which is this user's too.
pub fn lists_client(listing: &str, peer: SocketAddrV4, port: u16) -> bool {
    let client = format!("n{peer}->{}:{port}", Ipv4Addr::LOCALHOST);
    listing.lines().any(|line| line == client)
}

/// The owner (uid) of the connection from `peer` to 127.0.0.1:`port`, as
/// /proc/net/tcp lists it: the line whose local end is `peer` and whose
/// remote end is the page.
pub fn owner(table: &str, peer: SocketAddrV4, port: u16) -> Option<u32> {
    let local = format!("{}:{:04X}", hex_address(*peer.ip()), peer.port());
    let remote = format!("{}:{port:04X}", hex_address(Ipv4Addr::LOCALHOST));
    table.lines().skip(1).find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        (fields.get(1) == Some(&local.as_str()) && fields.get(2) == Some(&remote.as_str()))
            .then(|| fields.get(7)?.parse().ok())
            .flatten()
    })
}

/// An address as /proc/net/tcp writes it: its four bytes, last first, in hex.
fn hex_address(address: Ipv4Addr) -> String {
    let [a, b, c, d] = address.octets();
    format!("{d:02X}{c:02X}{b:02X}{a:02X}")
}

/// The answer to one request: the teams at `/`, a team under
/// `/team/<task>/`.
pub fn respond(home: &Home, devws: &dyn crate::devws::Devws, request: &Request) -> Response {
    let route = request.route().to_string();
    let parts: Vec<&str> = route.trim_start_matches('/').split('/').collect();
    match (request.method.as_str(), parts.as_slice()) {
        ("GET", [""]) => match teams_page(home, devws) {
            Ok(page) => Response::page(200, page),
            Err(error) => Response::page(400, escape(&format!("{error:#}"))),
        },
        ("GET", ["team.js"]) => Response::script(crate::web_team::TEAM_SCRIPT),
        ("GET", ["review.js"]) => Response::script(crate::web_team::REVIEW_SCRIPT),
        ("GET", ["previews.js"]) => Response::script(crate::web_previews::PREVIEWS_SCRIPT),
        (_, ["team", id]) => Response::back_to(format!("/team/{id}/")),
        (_, ["team", id, rest @ ..]) => match team(home, id) {
            Ok(task) => crate::web_team::respond(home, devws, &task, rest, request),
            Err(_) => Response::not_found(),
        },
        _ => Response::not_found(),
    }
}

/// A team by its id: only one this home lists, so no path leaves it.
fn team(home: &Home, id: &str) -> Result<Task> {
    if !home.task_ids()?.iter().any(|known| known == id) {
        bail!("no team {id}");
    }
    Task::open(home, id)
}

/// One team's card on the teams page; a team whose state cannot be read is
/// shown with why, never left out.
fn team_card(home: &Home, id: &str) -> String {
    let link = format!("/team/{}/", escape(id));
    let state = Task::open(home, id).and_then(|task| task.state());
    let state = match state {
        Ok(state) => state,
        Err(error) => {
            return format!(
                "<a class=\"card team-card\" href=\"{link}\"><h3>{}</h3><p>Its state could not be read: {}</p><span class=\"pill bad\">unreadable</span></a>",
                escape(id),
                escape(&format!("{error:#}"))
            );
        }
    };
    let waiting: usize = crate::references::waiting(&state)
        .iter()
        .map(|set| set.items.len())
        .sum();
    let pill = if waiting > 0 {
        format!(
            "<span class=\"pill warn\">{} to approve</span>",
            crate::references::images(waiting)
        )
    } else {
        "<span class=\"pill good\">nothing waits for you</span>".to_string()
    };
    let live = crate::web_team::agents(state.agents.iter().filter(|agent| agent.live).count());
    format!(
        "<a class=\"card team-card\" href=\"{link}\"><h3>{name}</h3><p>leader on {leader} · {live}</p>{pill}</a>",
        name = escape(id),
        leader = escape(state.leader_agent.as_deref().unwrap_or("nothing yet")),
    )
}

/// Whether the team's workspace is open: old tasks and benchmarks are not.
pub fn workspace_is_open(
    devws: &dyn crate::devws::Devws,
    config: &crate::task::TaskConfig,
) -> bool {
    devws
        .pane_with_role(&config.workspace, "agent")
        .is_ok_and(|pane| pane.is_some())
}

/// The teams: the ones whose workspace runs first, then the others (old
/// tasks, benchmarks), quieter.
fn teams_page(home: &Home, devws: &dyn crate::devws::Devws) -> Result<String> {
    let (mut running, mut stopped) = (String::new(), String::new());
    for id in home.task_ids()? {
        let runs = Task::open(home, &id)
            .and_then(|task| task.config())
            .is_ok_and(|config| workspace_is_open(devws, &config));
        let card = team_card(home, &id);
        if runs {
            running.push_str(&card);
        } else {
            stopped.push_str(&card);
        }
    }
    if running.is_empty() {
        running = "<div class=\"card empty\">No team is running.</div>".to_string();
    }
    let others = if stopped.is_empty() {
        String::new()
    } else {
        format!(
            "<section class=\"section quiet\"><div class=\"section-head\"><h2>Not running</h2></div><p class=\"section-note\">Teams whose workspace is closed: old tasks and benchmarks.</p><div class=\"teams\">{stopped}</div></section>"
        )
    };
    Ok(crate::web_design::page(
        "devws",
        &[("Teams", None)],
        &format!(
            "<main class=\"page\"><div class=\"page-head\"><h1>Teams</h1><p>Every devAgentics team on this machine.</p></div><section class=\"section\"><div class=\"section-head\"><h2>Running</h2></div><div class=\"teams\">{running}</div></section>{others}</main>"
        ),
        None,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:332C 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1001        0 1 1 0\n   1: 0100007F:A3D2 0100007F:332C 01 00000000:00000000 00:00000000 00000000  1005        0 2 1 0\n   2: 0100007F:B000 0100007F:332C 01 00000000:00000000 00:00000000 00000000  1001        0 3 1 0\n";

    #[test]
    fn a_connection_is_answered_only_for_its_owner() {
        // 13100 is 0x332C.
        let other = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0xA3D2);
        let mine = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0xB000);
        assert_eq!(owner(TABLE, other, 13100), Some(1005));
        assert_eq!(owner(TABLE, mine, 13100), Some(1001));
        assert_eq!(
            owner(TABLE, SocketAddrV4::new(Ipv4Addr::LOCALHOST, 1), 13100),
            None,
            "an unknown connection has no owner, and is refused"
        );
        assert_eq!(hex_address(Ipv4Addr::LOCALHOST), "0100007F");
    }

    #[test]
    fn on_macos_a_connection_is_the_users_when_lsof_shows_their_client_end() {
        let client = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 51234);
        let listing = "p812\nf23\nn127.0.0.1:51234->127.0.0.1:13100\np900\nf7\nn127.0.0.1:13100->127.0.0.1:51234\n";
        assert!(lists_client(listing, client, 13100));
        assert!(
            !lists_client(
                "p900\nf7\nn127.0.0.1:13100->127.0.0.1:51234\n",
                client,
                13100
            ),
            "the page's own end is not the client's"
        );
        assert!(
            !lists_client("", client, 13100),
            "another user's process is not listed: refused"
        );
        assert!(!lists_client(
            "n127.0.0.1:51234->127.0.0.1:13101\n",
            client,
            13100
        ));
    }

    #[test]
    fn a_real_connection_from_this_user_is_its_own() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let _client = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let (server_side, _) = listener.accept().unwrap();
        assert!(is_users_own(&server_side, port));
    }

    #[test]
    fn the_teams_are_listed_and_an_unknown_team_is_not_served() {
        let dir = tempfile::TempDir::new().unwrap();
        let home = Home::at(dir.path().to_path_buf());
        let config: crate::task::TaskConfig =
            toml::from_str("id = \"t\"\nbranch = \"feat/x\"\nworkspace = \"dev-a\"\n").unwrap();
        Task::create(&home, &config).unwrap();
        let get = |path: &str| Request {
            method: "GET".into(),
            path: path.into(),
            content_type: String::new(),
            body: Vec::new(),
        };
        let devws = crate::devws::fake::FakeDevws::new(dir.path());
        let page = String::from_utf8(respond(&home, &devws, &get("/")).body).unwrap();
        assert!(page.contains("href=\"/team/t/\""), "{page}");
        assert!(
            page.find("Not running").unwrap() < page.find("href=\"/team/t/\"").unwrap(),
            "a team without its workspace is under Not running"
        );
        devws.set_role("dev-a", "agent", "%1");
        let page = String::from_utf8(respond(&home, &devws, &get("/")).body).unwrap();
        assert!(!page.contains("Not running"), "its workspace runs: {page}");
        assert_eq!(respond(&home, &devws, &get("/team/nope/")).status, 404);
        assert_eq!(respond(&home, &devws, &get("/team/../etc/")).status, 404);
        assert_eq!(respond(&home, &devws, &get("/team/t")).status, 303);
        assert_eq!(respond(&home, &devws, &get("/team/t/")).status, 200);
        std::fs::write(home.task_dir("t").join("state.json"), "{ broken").unwrap();
        let page = String::from_utf8(respond(&home, &devws, &get("/")).body).unwrap();
        assert!(
            page.contains("could not be read"),
            "an unreadable team is shown: {page}"
        );
        assert_eq!(
            review_url("t", "G9"),
            format!("{}/team/t/review/G9", address())
        );
    }
}
