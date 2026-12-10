//! The devws page's look: one dark stylesheet for every page, and the frame around each page (its top bar and title). The pages say
//! what to show; this says how it looks.

use crate::http::escape;

/// The stylesheet. Tokens first, then the parts: the top
/// bar, sections and cards, pills, Needs you and its dialogs, the user's
/// thumbnails and viewer, the team table, the image grid, the drop zone, the
/// history, and the review carousel.
pub const STYLE: &str = r#"
/* Layout: a top bar, then one column of sections; the review is a full-height
   stage with its toolbar above and the answer panel below. */
:root {
  /* One dark theme, as the user prefers. */
  --bg: #0e1115; --surface: #161a20; --surface-2: #1c2128; --border: #2a3039;
  --text: #e7eaef; --muted: #9aa3b0; --faint: #6f7884;
  --accent: #7a9dff; --accent-text: #0b1020; --accent-soft: #1d2740;
  --good: #4cc38a; --good-soft: #12291e; --bad: #ff8270; --bad-soft: #351611;
  --warn: #f2b84f; --warn-soft: #2c2210; --warn-line: #6b5121;
  --stage: #07090c; --shadow: 0 1px 2px rgba(0,0,0,.4);
  --sans: "Inter", "SF Pro Text", -apple-system, "Segoe UI", system-ui, sans-serif;
  --mono: ui-monospace, "SF Mono", "JetBrains Mono", "Cascadia Code", Menlo, monospace;
  color-scheme: dark;
}
*, *::before, *::after { box-sizing: border-box; }
[hidden] { display: none !important; }
html, body { margin: 0; }
body { font: 14px/1.55 var(--sans); color: var(--text); background: var(--bg); -webkit-font-smoothing: antialiased; }
a { color: var(--accent); text-decoration: none; }
a:hover { text-decoration: underline; }
:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; border-radius: 4px; }
.mono { font-family: var(--mono); font-size: 12.5px; }
.muted { color: var(--muted); }

/* Top bar */
.topbar { position: sticky; top: 0; z-index: 5; display: flex; align-items: center; gap: 14px; height: 52px; padding: 0 24px; background: var(--surface); border-bottom: 1px solid var(--border); }
.brand { display: flex; align-items: center; gap: 9px; font-weight: 650; color: var(--text); letter-spacing: -.01em; }
.brand:hover { text-decoration: none; }
.mark { display: grid; place-items: center; width: 24px; height: 24px; border-radius: 6px; background: var(--text); color: var(--bg); font: 700 13px/1 var(--mono); }
.crumbs { display: flex; align-items: center; gap: 8px; color: var(--muted); }
.crumbs span::before { content: "/"; margin-right: 8px; color: var(--faint); }
.crumbs strong { color: var(--text); font-weight: 600; }
.topbar .live { margin-left: auto; display: flex; align-items: center; gap: 7px; color: var(--muted); font-size: 12.5px; }
.live i { width: 7px; height: 7px; border-radius: 50%; background: var(--good); box-shadow: 0 0 0 3px var(--good-soft); }

/* Page and sections */
.page { max-width: 1120px; margin: 0 auto; padding: 28px 24px 72px; }
.page-head h1 { margin: 0; font-size: 22px; font-weight: 650; letter-spacing: -.015em; }
.page-head p { margin: 4px 0 0; color: var(--muted); }
.section { margin-top: 32px; }
.section-head { display: flex; align-items: baseline; gap: 10px; margin-bottom: 12px; }
.section-head h2 { margin: 0; font-size: 15px; font-weight: 650; letter-spacing: -.005em; }
.section-head .count { color: var(--muted); font-size: 13px; }
.section-head p { margin: 0 0 0 auto; color: var(--muted); font-size: 13px; }
.card { background: var(--surface); border: 1px solid var(--border); border-radius: 12px; box-shadow: var(--shadow); }
.banner { padding: 12px 16px; border-radius: 10px; margin-top: 20px; border: 1px solid; }
.banner.good { background: var(--good-soft); border-color: transparent; color: var(--good); }
.banner.bad { background: var(--bad-soft); border-color: transparent; color: var(--bad); }

/* Buttons */
.button { display: inline-flex; align-items: center; gap: 8px; height: 36px; padding: 0 16px; border-radius: 8px; border: 1px solid transparent; background: var(--accent); color: var(--accent-text); font: 600 14px var(--sans); cursor: pointer; text-decoration: none; }
.button:hover { filter: brightness(1.06); text-decoration: none; }
.button:disabled { opacity: .45; cursor: default; filter: none; }
.button.ghost { background: transparent; color: var(--text); border-color: var(--border); }
.link-button { background: none; border: 0; padding: 0; font: inherit; font-size: 12.5px; color: var(--muted); cursor: pointer; }
.link-button:hover { color: var(--bad); }

/* Pills */
.pill { display: inline-flex; align-items: center; gap: 6px; height: 22px; padding: 0 9px; border-radius: 999px; font-size: 12px; font-weight: 550; white-space: nowrap; background: var(--surface-2); color: var(--muted); }
.pill::before { content: ""; width: 6px; height: 6px; border-radius: 50%; background: currentColor; opacity: .9; }
.pill.good { background: var(--good-soft); color: var(--good); }
.pill.warn { background: var(--warn-soft); color: var(--warn); }
.pill.bad { background: var(--bad-soft); color: var(--bad); }
.tag { display: inline-block; padding: 1px 7px; border-radius: 5px; background: var(--surface-2); color: var(--muted); font-size: 11px; font-weight: 600; letter-spacing: .04em; text-transform: uppercase; }

/* Rows of thumbnails: a preview set, images to approve */
.thumbs { display: flex; gap: 10px; margin-top: 16px; overflow-x: auto; padding-bottom: 2px; }
.thumbs img { height: 104px; border-radius: 8px; border: 1px solid var(--border); background: var(--stage); }

/* Needs you: one row per thing waiting; a row opens its dialog */
.needs { list-style: none; margin: 0; padding: 0; }
.needs li + li { border-top: 1px solid var(--border); }
.need { width: 100%; display: grid; grid-template-columns: 96px 1fr auto auto; align-items: center; gap: 12px; padding: 12px 16px; border: 0; background: none; color: var(--text); font: inherit; text-align: left; cursor: pointer; }
.need:hover { background: var(--surface-2); }
.needs li:first-child .need { border-radius: 12px 12px 0 0; }
.needs li:last-child .need { border-radius: 0 0 12px 12px; }
.needs li:only-child .need { border-radius: 12px; }
.need-title { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 550; }
.need .meta { color: var(--muted); font-size: 12.5px; white-space: nowrap; }
.need .chevron { color: var(--faint); font-size: 18px; line-height: 1; }
.kind { justify-self: start; display: inline-block; padding: 2px 8px; border-radius: 6px; font-size: 11px; font-weight: 650; letter-spacing: .04em; text-transform: uppercase; background: var(--surface-2); color: var(--muted); }
.kind.slice { background: var(--accent-soft); color: var(--accent); }
.kind.images { background: var(--good-soft); color: var(--good); }
.kind.question, .kind.approval { background: var(--warn-soft); color: var(--warn); }
.kind.permission { background: var(--bad-soft); color: var(--bad); }

/* Dialogs: a sheet over the page, its title on top, scrolling inside */
dialog.sheet { width: min(720px, calc(100vw - 32px)); max-height: calc(100vh - 64px); padding: 0; border: 1px solid var(--border); border-radius: 14px; background: var(--surface); color: var(--text); box-shadow: 0 24px 80px rgba(0,0,0,.6); }
dialog.sheet[open] { display: flex; flex-direction: column; }
dialog.sheet::backdrop { background: rgba(5,7,10,.72); }
.sheet header { display: flex; align-items: center; gap: 10px; padding: 14px 18px; border-bottom: 1px solid var(--border); }
.sheet header h3 { flex: 1; min-width: 0; margin: 0; font-size: 15px; font-weight: 650; }
.sheet .close { flex: none; width: 30px; height: 30px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-2); color: var(--muted); font: 14px var(--sans); cursor: pointer; }
.sheet .close:hover { color: var(--text); }
.sheet-body { min-height: 0; overflow: auto; padding: 16px 18px 18px; scrollbar-color: var(--border) transparent; }
.sheet-body h4 { margin: 18px 0 6px; font-size: 11.5px; font-weight: 650; letter-spacing: .04em; text-transform: uppercase; color: var(--faint); }
.sheet-body h4:first-child { margin-top: 0; }
.sheet-body ul { margin: 0; padding-left: 20px; }
.sheet-body li { margin: 3px 0; }
.sheet-body p { margin: 0 0 8px; }
.sheet .lead { color: var(--muted); }
.quote { margin: 0; padding: 10px 12px; border-radius: 8px; background: var(--surface-2); white-space: pre-wrap; overflow-wrap: anywhere; }
.facts { display: grid; grid-template-columns: max-content 1fr; gap: 6px 16px; margin: 0 0 8px; }
.facts dt { color: var(--muted); }
.facts dd { margin: 0; min-width: 0; }
.sheet form label { display: block; margin: 18px 0 6px; font-weight: 600; }
.sheet textarea { width: 100%; min-height: 104px; resize: vertical; }
.actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; margin-top: 12px; }
.button.danger { background: var(--bad); color: var(--surface); }

/* The user's images: small thumbnails, one viewer */
.thumbs-small { display: flex; flex-wrap: wrap; gap: 8px; }
.thumb { width: 96px; height: 96px; padding: 0; border: 1px solid var(--border); border-radius: 8px; overflow: hidden; background: var(--stage); cursor: zoom-in; }
.thumb:hover { border-color: var(--accent); }
.thumb img { width: 100%; height: 100%; object-fit: cover; object-position: top; display: block; }
dialog.viewer { width: min(1100px, calc(100vw - 32px)); }
.viewer-stage { min-height: 0; display: flex; align-items: center; gap: 12px; padding: 14px 18px; background: var(--stage); }
.viewer-stage img { flex: 1; min-width: 0; max-height: calc(100vh - 230px); object-fit: contain; border-radius: 6px; }
.viewer-foot { display: flex; align-items: flex-start; gap: 16px; padding: 12px 18px 16px; }
.viewer-foot p { flex: 1; margin: 0; white-space: pre-wrap; }
.viewer-foot form { flex: none; }

/* A committed file: Markdown formatted, other text with line numbers */
.file-head { display: flex; align-items: flex-end; justify-content: space-between; gap: 16px; margin-bottom: 20px; }
.file-head h1.mono { font-size: 18px; overflow-wrap: anywhere; }
.card.file { padding: 24px 28px; overflow-x: auto; }
.prose { max-width: 860px; line-height: 1.65; }
.prose h1, .prose h2, .prose h3, .prose h4 { margin: 1.6em 0 .5em; line-height: 1.25; letter-spacing: -.01em; }
.prose h1 { font-size: 24px; } .prose h2 { font-size: 19px; padding-bottom: 6px; border-bottom: 1px solid var(--border); } .prose h3 { font-size: 16px; }
.prose > :first-child { margin-top: 0; }
.prose p, .prose ul, .prose ol, .prose table, .prose pre, .prose blockquote { margin: 0 0 1em; }
.prose li { margin: 3px 0; }
.prose a { color: var(--accent); }
.prose code { font-family: var(--mono); font-size: .9em; padding: 1px 5px; border-radius: 5px; background: var(--surface-2); }
.prose pre { padding: 12px 14px; border-radius: 8px; background: var(--stage); overflow-x: auto; }
.prose pre code { padding: 0; background: none; }
.prose table { border-collapse: collapse; display: block; overflow-x: auto; }
.prose th, .prose td { padding: 6px 12px; border: 1px solid var(--border); text-align: left; vertical-align: top; }
.prose th { background: var(--surface-2); }
.prose blockquote { padding-left: 14px; border-left: 3px solid var(--border); color: var(--muted); }
table.code { border-collapse: collapse; font: 12.5px/1.6 var(--mono); }
table.code td { padding: 0 12px 0 0; white-space: pre; vertical-align: top; }
table.code td.line { color: var(--faint); text-align: right; user-select: none; }
.sheet .files a { color: var(--accent); }
.sheet-body li a { color: var(--accent); }

/* The team */
.table { width: 100%; border-collapse: separate; border-spacing: 0; }
.table th { text-align: left; padding: 10px 16px; font-size: 11.5px; font-weight: 600; letter-spacing: .04em; text-transform: uppercase; color: var(--faint); border-bottom: 1px solid var(--border); }
.table td { padding: 12px 16px; border-bottom: 1px solid var(--border); vertical-align: middle; }
.table tr:last-child td { border-bottom: 0; }
.table tr:hover td { background: var(--surface-2); }
.table td:first-child { width: 96px; }
.who strong { font-weight: 600; }
.who .muted { margin-left: 6px; }

/* Images, theirs and the user's */
.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(210px, 1fr)); gap: 14px; }
.tile { overflow: hidden; margin: 0; display: flex; flex-direction: column; }
.tile a.shot { display: block; aspect-ratio: 4 / 3; background: var(--stage); }
.tile a.shot img { width: 100%; height: 100%; object-fit: cover; object-position: top; display: block; }
.tile figcaption { padding: 10px 12px 12px; display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
.tile figcaption .row { display: flex; align-items: center; gap: 8px; }
.tile figcaption .row form { margin-left: auto; }
.tile .comment { color: var(--muted); font-style: italic; }
.drop { margin-top: 14px; padding: 26px; border: 1.5px dashed var(--border); border-radius: 12px; text-align: center; color: var(--muted); background: var(--surface); cursor: pointer; transition: border-color .15s, background .15s; }
.drop:hover, .drop.over { border-color: var(--accent); background: var(--accent-soft); color: var(--text); }
.drop strong { display: block; color: var(--text); font-weight: 600; margin-bottom: 2px; }
.pick { color: var(--accent); cursor: pointer; text-decoration: underline; }
.chosen { display: flex; flex-direction: column; gap: 8px; margin: 12px 0; }
.chosen div { display: flex; align-items: center; gap: 12px; padding: 8px; background: var(--surface); border: 1px solid var(--border); border-radius: 10px; }
.chosen img { height: 48px; width: 64px; object-fit: cover; border-radius: 6px; }
.chosen span { min-width: 0; max-width: 220px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--muted); font-size: 13px; }
input[type=text], .chosen input, textarea { font: inherit; color: var(--text); background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: 8px 10px; }
.chosen input { flex: 1; }
input:focus, textarea:focus { outline: none; border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
.upload-actions { display: flex; justify-content: flex-end; }

/* History */
.history { list-style: none; margin: 0; padding: 0; }
.history li { display: flex; align-items: center; gap: 12px; padding: 12px 16px; border-bottom: 1px solid var(--border); }
.history li:last-child { border-bottom: 0; }
.history a { font-weight: 600; }
.history .meta { color: var(--muted); font-size: 13px; }
.history .pill { margin-left: auto; }
.empty { padding: 18px 16px; color: var(--muted); }

/* Teams */
.teams { display: grid; grid-template-columns: repeat(auto-fill, minmax(300px, 1fr)); gap: 14px; }
.team-card { display: block; padding: 18px; color: var(--text); }
.team-card:hover { text-decoration: none; border-color: var(--accent); }
.team-card h3 { margin: 0 0 4px; font-size: 15px; font-weight: 650; }
.team-card p { margin: 0 0 12px; color: var(--muted); font-size: 13px; }
.quiet .team-card { opacity: .6; }
.quiet .team-card:hover { opacity: 1; }

/* Review: a full-height stage, a toolbar above, the answer below */
.review { height: 100vh; display: grid; grid-template-rows: auto auto 1fr; background: var(--stage); }
.toolbar { display: flex; align-items: center; gap: 16px; height: 52px; padding: 0 20px; background: #12161c; color: #e7eaef; border-bottom: 1px solid #232a33; }
.toolbar a { color: #aebfe8; }
.toolbar .title { font-weight: 650; }
.toolbar .where { color: #98a1ae; font-size: 13px; }
.dots { display: flex; gap: 7px; margin-left: 8px; }
.dots button { width: 10px; height: 10px; padding: 0; border-radius: 50%; border: 1.5px solid #6b7480; background: transparent; cursor: pointer; }
.dots button.done { background: #4cc38a; border-color: #4cc38a; }
.dots button.here { box-shadow: 0 0 0 3px rgba(122,157,255,.55); border-color: #e7eaef; }
.dots button:last-child { border-radius: 3px; }
.toolbar .nav { margin-left: auto; display: flex; gap: 8px; align-items: center; }
.arrow { width: 34px; height: 32px; border-radius: 8px; border: 1px solid #2d3540; background: #1a2028; color: #e7eaef; font: 600 15px var(--sans); cursor: pointer; }
.arrow:hover { background: #222a34; }
.explain { margin: 0; padding: 9px 20px; background: #1b1710; color: #f2d79b; font-size: 13px; border-bottom: 1px solid #3a2f17; }
form.slides { min-height: 0; display: flex; }
.slide { flex: 1; min-height: 0; display: grid; grid-template-rows: 1fr auto; }
.stage { min-height: 0; display: flex; align-items: center; justify-content: center; padding: 20px; }
.stage img { max-width: 100%; max-height: 100%; object-fit: contain; border-radius: 6px; box-shadow: 0 10px 40px rgba(0,0,0,.5); cursor: zoom-in; }
.stage iframe { width: 100%; height: 100%; border: 0; border-radius: 6px; background: #fff; }
.answer { display: grid; grid-template-columns: minmax(220px, 1fr) auto minmax(280px, 1.4fr); gap: 20px; align-items: start; padding: 16px 20px; background: var(--surface); border-top: 1px solid var(--border); }
.answer .note { margin: 0; }
.answer .note .mono { color: var(--accent); margin-right: 6px; }
.choice { display: flex; gap: 8px; }
.choice label { display: flex; align-items: center; gap: 8px; height: 40px; padding: 0 18px; border-radius: 9px; border: 1.5px solid var(--border); background: var(--surface); font-weight: 600; cursor: pointer; user-select: none; }
.choice input { accent-color: currentColor; margin: 0; }
.choice label:hover { border-color: var(--faint); }
.choice label:has(input[value=approved]:checked) { border-color: var(--good); background: var(--good-soft); color: var(--good); }
.choice label:has(input[value=rejected]:checked) { border-color: var(--bad); background: var(--bad-soft); color: var(--bad); }
.answer textarea { width: 100%; min-height: 64px; resize: vertical; }
.attach { margin-top: 6px; font-size: 12.5px; color: var(--muted); }
.attach .chosen-one { color: var(--text); font-weight: 600; }
.slide.over .stage { outline: 2px dashed var(--accent); outline-offset: -10px; }
.summary { overflow: auto; display: block; padding: 32px 20px; }
.summary .card { max-width: 760px; margin: 0 auto; padding: 24px; }
.summary h2 { margin: 0 0 4px; font-size: 18px; }
.summary ol { list-style: none; margin: 16px 0; padding: 0; border: 1px solid var(--border); border-radius: 10px; }
.summary li { display: flex; gap: 10px; padding: 10px 14px; border-bottom: 1px solid var(--border); }
.summary li:last-child { border-bottom: 0; }
.summary li a { font-family: var(--mono); font-weight: 600; }
.summary .missing { color: var(--bad); font-weight: 600; }
.summary textarea { width: 100%; min-height: 72px; margin: 6px 0 16px; }
.summary .send { display: flex; align-items: center; gap: 14px; }
.answer.notes { grid-template-columns: minmax(220px, 1fr) minmax(280px, 1.4fr); }
.explain.calm { background: #121a26; color: #b9c8ea; border-bottom-color: #22324a; }
.preview { padding: 18px 20px; }
.preview + .preview, .older .preview { margin-top: 12px; }
.preview-head { display: flex; align-items: flex-start; gap: 14px; }
.preview h3 { margin: 0; font-size: 16px; font-weight: 650; }
.preview-head p { margin: 2px 0 0; color: var(--muted); font-size: 13px; }
.preview .action { margin-left: auto; flex: none; }
.preview-summary { margin: 10px 0 0; }
.older { margin-top: 12px; }
.older summary { cursor: pointer; color: var(--muted); }
#zoom { position: fixed; inset: 0; z-index: 10; overflow: auto; background: rgba(5,7,10,.94); cursor: zoom-out; }
#zoom img { display: block; margin: 24px auto; max-width: none; }
@media (max-width: 760px) {
  .answer { grid-template-columns: 1fr; }
  .toolbar .where { display: none; }
  .need { grid-template-columns: auto 1fr auto; }
  .need .meta { display: none; }
}
"#;

/// A page in the devws frame: the top bar (devws, then where you are), and
/// `body` under it.
pub fn page(
    title: &str,
    crumbs: &[(&str, Option<&str>)],
    body: &str,
    script: Option<&str>,
) -> String {
    let trail: String = crumbs
        .iter()
        .map(|(label, link)| match link {
            Some(link) => format!("<span><a href=\"{link}\">{}</a></span>", escape(label)),
            None => format!("<span><strong>{}</strong></span>", escape(label)),
        })
        .collect();
    let bar = format!(
        "<header class=\"topbar\"><a class=\"brand\" href=\"/\"><span class=\"mark\">d</span>devws</a><nav class=\"crumbs\">{trail}</nav><span class=\"live\"><i></i>Live</span></header>"
    );
    document(title, &format!("{bar}{body}"), script)
}

/// A bare document: the style, `body` and its script.
pub fn document(title: &str, body: &str, script: Option<&str>) -> String {
    let script = script
        .map(|name| format!("<script src=\"/{name}\"></script>"))
        .unwrap_or_default();
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{}</title><style>{STYLE}</style></head><body>{body}{script}</body></html>",
        escape(title)
    )
}

/// A state as a coloured pill: green working, amber waiting for the user,
/// red when gone, grey otherwise.
pub fn state_pill(state: &str) -> String {
    let tone = match state {
        "working" => " good",
        "waits for you" => " warn",
        "closed" | "lost" | "unavailable" => " bad",
        _ => "",
    };
    format!("<span class=\"pill{tone}\">{}</span>", escape(state))
}
