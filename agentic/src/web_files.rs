//! A file committed on the task branch, on the devws page: Markdown
//! formatted, other text with its line numbers, and its download. The user
//! checking a slice from a browser reads what the slice names without the
//! project's files at hand. What may be read is the leader's rule
//! (`code_access::committed_file`): never secrets, data or protected paths.
use crate::code_access::{Committed, committed_file};
use crate::http::{PAGE_POLICY, Request, Response, encode, escape, form_fields};
use crate::task::Task;
use pulldown_cmark::{CowStr, Event, Options, Parser, Tag};

/// `GET file?path=…` (the formatted page) and `GET file?path=…&download=1`
/// (the bytes); None for every other route.
pub fn respond(task: &Task, base: &str, rest: &[&str], request: &Request) -> Option<Response> {
    if request.method != "GET" || rest != ["file"] {
        return None;
    }
    let query = request
        .path
        .split_once('?')
        .map(|(_, query)| form_fields(query.as_bytes()))
        .unwrap_or_default();
    let Some(path) = query.get("path") else {
        return Some(Response::page(400, "which file: ?path=".into()));
    };
    let committed = match committed_file(task, path) {
        Ok(committed) => committed,
        Err(error) => return Some(Response::page(404, escape(&format!("{error:#}")))),
    };
    if query.contains_key("download") {
        return Some(Response {
            status: 200,
            content_type: "application/octet-stream",
            policy: PAGE_POLICY,
            location: None,
            download: Some(path.rsplit('/').next().unwrap_or(path).to_string()),
            body: committed.bytes,
        });
    }
    Some(Response::page(200, page(task, base, path, &committed)))
}

/// The link to a file's page, from the team page or from another file.
pub fn link(base: &str, path: &str) -> String {
    format!("{base}file?path={}", encode(path))
}

fn page(task: &Task, base: &str, path: &str, committed: &Committed) -> String {
    let id = task.config().map(|config| config.id).unwrap_or_default();
    let text = String::from_utf8_lossy(&committed.bytes);
    let content = if committed.bytes.contains(&0) {
        "<p class=\"muted\">A binary file: download it to open it.</p>".to_string()
    } else if path.ends_with(".md") || path.ends_with(".markdown") {
        format!(
            "<article class=\"prose\">{}</article>",
            markdown(base, path, &text)
        )
    } else {
        numbered(&text)
    };
    let body = format!(
        "<main class=\"page\"><div class=\"page-head file-head\"><div><h1 class=\"mono\">{path}</h1>\
         <p>On {branch} at {commit} · {repo}</p></div>\
         <a class=\"button\" href=\"{download}&amp;download=1\">Download</a></div>\
         <div class=\"card file\">{content}</div></main>",
        path = escape(path),
        branch = escape(&committed.branch),
        commit = escape(&committed.commit),
        repo = escape(&committed.repo),
        download = escape(&link(base, path)),
    );
    crate::web_design::page(
        &format!("{path} · devws"),
        &[("Teams", Some("/")), (&id, Some(base)), (path, None)],
        &body,
        None,
    )
}

/// Markdown as HTML. HTML written in the file is shown as text, never run;
/// a relative link opens that file's page here, and a relative image (it
/// has no address on this page) becomes a link to its file.
fn markdown(base: &str, path: &str, text: &str) -> String {
    let folder = path
        .rsplit_once('/')
        .map(|(folder, _)| folder)
        .unwrap_or("");
    let here = |destination: CowStr<'_>| -> CowStr<'static> {
        match relative(folder, &destination) {
            Some(target) => link(base, &target).into(),
            None => destination.into_string().into(),
        }
    };
    let events = Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH).map(
        |event| match event {
            Event::Html(html) | Event::InlineHtml(html) => Event::Text(html),
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => Event::Start(Tag::Link {
                link_type,
                dest_url: here(dest_url),
                title,
                id,
            }),
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                title,
                id,
            }) => Event::Start(Tag::Link {
                link_type,
                dest_url: here(dest_url),
                title,
                id,
            }),
            Event::End(pulldown_cmark::TagEnd::Image) => Event::End(pulldown_cmark::TagEnd::Link),
            other => other,
        },
    );
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, events);
    html
}

/// `destination` from a file in `folder`, as a path in the repo: None for an
/// address elsewhere (a scheme, `/`, `#`) or one that leaves the repo.
fn relative(folder: &str, destination: &str) -> Option<String> {
    let destination = destination.split(['#', '?']).next().unwrap_or("");
    if destination.is_empty() || destination.starts_with('/') || destination.contains(':') {
        return None;
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in destination.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn numbered(text: &str) -> String {
    let lines: String = text
        .lines()
        .enumerate()
        .map(|(index, line)| {
            format!(
                "<tr><td class=\"line\">{}</td><td>{}</td></tr>",
                index + 1,
                escape(line)
            )
        })
        .collect();
    format!("<table class=\"code\">{lines}</table>")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::tests::commit_file;
    use tempfile::TempDir;

    fn get(task: &Task, path: &str) -> Response {
        let request = Request {
            method: "GET".into(),
            path: format!("/team/t/{path}"),
            content_type: String::new(),
            body: Vec::new(),
        };
        respond(task, "/team/t/", &["file"], &request).unwrap()
    }

    #[test]
    fn a_committed_guide_reads_formatted_and_downloads_as_it_is() {
        let dir = TempDir::new().unwrap();
        let (_home, _devws, task, repo) = crate::board::tests::started(&dir);
        let guide = "# Install\n\n| Key | Value |\n| --- | --- |\n| APP_ENV | production |\n\nSee [the index](00-index.md) and [the site](https://example.com).\n\n<script>alert(1)</script>\n\n```\nphp artisan migrate\n```\n";
        commit_file(repo.path(), "docs/11-install.md", guide, "guide");
        commit_file(repo.path(), ".env", "SECRET=1\n", "env");

        let page = get(&task, "file?path=docs/11-install.md");
        assert_eq!(page.status, 200);
        let html = String::from_utf8(page.body).unwrap();
        assert!(html.contains("<h1>Install</h1>"), "{html}");
        assert!(html.contains("<td>APP_ENV</td>"), "a table: {html}");
        assert!(html.contains("<code>php artisan migrate"), "{html}");
        assert!(
            html.contains("href=\"/team/t/file?path=docs%2F00-index.md\""),
            "a relative link opens its file here: {html}"
        );
        assert!(html.contains("href=\"https://example.com\""));
        assert!(
            !html.contains("<script>alert") && html.contains("&lt;script&gt;alert(1)"),
            "HTML in the file is text"
        );
        assert!(html.contains("download=1"), "it offers the download");

        let download = get(&task, "file?path=docs/11-install.md&download=1");
        assert_eq!(download.download.as_deref(), Some("11-install.md"));
        assert_eq!(download.body, guide.as_bytes());

        assert_eq!(get(&task, "file?path=.env").status, 404);
        assert_eq!(get(&task, "file?path=.env&download=1").status, 404);
        assert_eq!(get(&task, "file").status, 400);
    }

    #[test]
    fn other_text_shows_its_line_numbers() {
        let dir = TempDir::new().unwrap();
        let (_home, _devws, task, repo) = crate::board::tests::started(&dir);
        commit_file(
            repo.path(),
            "deploy/app.plist",
            "<plist>\n<dict/>\n",
            "plist",
        );

        let html = String::from_utf8(get(&task, "file?path=deploy/app.plist").body).unwrap();
        assert!(
            html.contains("<td class=\"line\">2</td><td>&lt;dict/&gt;</td>"),
            "{html}"
        );
    }

    #[test]
    fn a_relative_address_stays_in_the_repo() {
        assert_eq!(
            relative("docs", "00-index.md").as_deref(),
            Some("docs/00-index.md")
        );
        assert_eq!(
            relative("docs", "../README.md#top").as_deref(),
            Some("README.md")
        );
        assert_eq!(relative("", "./a/b.md").as_deref(), Some("a/b.md"));
        assert_eq!(relative("docs", "../../x.md"), None);
        assert_eq!(relative("docs", "https://example.com"), None);
        assert_eq!(relative("docs", "#section"), None);
        assert_eq!(relative("docs", "/abs.md"), None);
    }
}
