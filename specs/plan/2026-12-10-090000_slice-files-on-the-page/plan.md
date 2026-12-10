# The slice dialog opens the files it names: formatted in the browser, or downloaded

**Status:** Built. Checked on the live INSTALL slice: its dialog links docs/11-install.md, README.md and docs/00-index.md; the guide reads formatted; the download is named 11-install.md; .env is refused. Deviations:
- `web_needs::section` takes the slice files by card id (`SliceFiles`), computed on the team page, so `needs_you` stays free of git.
- `http::Response` gained `download` (the Content-Disposition file name) and `http::encode` for the link's query.
- A relative image in a Markdown file becomes a link to that file's page: the page has no address for its bytes.

## Context

A slice to check tells the user what to read. INSTALL's card says:

> **Open** docs/11-install.md on the task branch, plus the new link in README.md and the row in docs/00-index.md.

The user checks slices on the devws page, often from a machine without the project's files (the page reached over an SSH-forwarded port). The page shows the card's text, but the files it names can't be opened from there. The leader already reads committed files safely: `code_access::read_file` with `resolve` (the task branch's commit) and `readable` (never secrets, data, dependencies or protected paths; with a runner, only its source and `.md` docs).

## In plain words

1. **The files a card names become links.** In a slice dialog, every path in Open, Do, Expect or the other lists (`docs/11-install.md`, `README.md`, `docs/00-index.md`) that exists on the task branch, and that the leader may read, is a link. A "Files" row at the top of the dialog lists them too:
   ```
   FILES   docs/11-install.md  ·  README.md  ·  docs/00-index.md
   ```
   A path that doesn't exist, or that the rules keep out (`.env`, `storage/…`), stays plain text.
2. **A click opens the file on its own page, in a new tab, formatted:**
   - headings, lists, tables, code blocks and links in the page's dark style, for Markdown;
   - for any other text file, its lines with numbers, in monospace.

   On top: its path, "on feat/system-observer at 3f2a9c1", and a **Download** button.
3. **Download** saves the file as it is in the branch (`11-install.md`).
4. **It's read from the task branch, not your working folder,** so you see exactly what the team committed for you to check.

## Approach

- `code_access.rs`:
  - `pub fn committed_file(task, path) -> Result<Committed>`: the file's bytes at the task branch, with its repo, branch and short commit, reusing `resolve` and `readable`. It tries each of the task's repos, and refuses folders, links, submodules and files over 2 MB.
  - `pub fn committed_paths(task, texts) -> Vec<String>`: the path-like words in the texts (`[\w./-]+\.\w+`, without trailing punctuation) that `committed_file` would serve.
- Markdown to HTML: a new dependency, **`pulldown-cmark`** (the standard CommonMark parser; no default features). Raw HTML in the file is shown as text, not run, and the page's content security policy still blocks scripts.
- New `web_files.rs` (routes under the team page):
  - `GET /team/<task>/file?path=docs/11-install.md`: the formatted page (`web_design::page`; Markdown through pulldown-cmark, other text as numbered lines; binary files offer only the download).
  - `GET /team/<task>/file?path=…&download=1`: the raw bytes, with `Content-Disposition: attachment`.
  - A refused path is a 404 that says why (the same words the leader gets).
- `web_slices.rs`: `dialog_body` takes the card's files and links each mention (`target="_blank"`), plus the "Files" row.
- `web_design.rs`: `.prose` styles for the formatted file (headings, tables, code, links) and the file page's header.
- Docs: the new routes in `BOARD_AND_WEB.md`.

## Tests first

- `committed_file` serves a committed `docs/guide.md` at the task branch; it refuses `.env`, `../x`, a folder, and a path missing on the branch, each with its reason.
- `committed_paths` finds `docs/11-install.md`, `README.md` and `docs/00-index.md` in INSTALL's Open text, and not `composer` or `APP_KEY`.
- the page: a slice card naming `docs/guide.md` links it in its dialog; `GET …/file?path=docs/guide.md` shows a heading and a table as HTML, with raw `<script>` escaped; `&download=1` returns the bytes with an attachment header; `.env` gives 404.

## Verification

`cargo test`, `scripts/check.sh`, install; on the live page, open INSTALL, click `docs/11-install.md`, check the formatting, and download it.
