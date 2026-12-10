//! The devws page's look: one dark stylesheet for every page, and the frame around each page (its top bar and title). The pages say
//! what to show; this says how it looks.

use crate::http::escape;

/// The stylesheet. Tokens first, then the parts: the top
/// bar, sections and cards, pills, Needs you and its dialogs, the user's
/// strip of thumbnails and viewer, a slice's dialog, the agent roster, the
/// image grid, the history, and the review carousel. Font sizes are the
/// page's own: the user's reference images were drawn larger, and only
/// their art was taken.
pub const STYLE: &str = r#"
/* Layout: a top bar, then one column of sections; the review is a full-height
   stage with its toolbar above and the answer panel below. A terminal look:
   near-black navy, a mint accent, amber for what waits on the user, coral
   for what undoes work; monospace for everything but headings. */
:root {
  /* One dark theme, as the user prefers. */
  --bg: #0a1016; --surface: #0e161d; --surface-2: #121c24; --border: #22303a; --border-strong: #2e3f4b;
  --text: #e6edf3; --muted: #93a1ad; --faint: #66737e;
  --accent: #6ee7b7; --accent-text: #06231a; --accent-soft: #0f2a22; --accent-line: #2d6b55;
  --good: #6ee7b7; --good-soft: #0f2a22; --bad: #f2777a; --bad-soft: #2a1214; --bad-line: #7a3335;
  --warn: #f2b84f; --warn-soft: #211a0c; --warn-line: #6b5121;
  --stage: #070c11; --shadow: 0 1px 2px rgba(0,0,0,.45);
  --display: "Space Grotesk", "Avenir Next", "SF Pro Display", -apple-system, "Segoe UI", system-ui, sans-serif;
  --mono: ui-monospace, "SF Mono", "JetBrains Mono", "Cascadia Code", Menlo, monospace;
  --sans: var(--mono);
  color-scheme: dark;
}
*, *::before, *::after { box-sizing: border-box; }
[hidden] { display: none !important; }
html, body { margin: 0; }
body { font: 14px/1.55 var(--mono); color: var(--text); background: var(--bg); -webkit-font-smoothing: antialiased; }
h1, h2, h3 { font-family: var(--display); }
a { color: var(--accent); text-decoration: none; }
a:hover { text-decoration: underline; }
:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; border-radius: 4px; }
.mono { font-family: var(--mono); font-size: 12.5px; }
.muted { color: var(--muted); }
.good { color: var(--good); } .bad { color: var(--bad); }
/* A thin upright bar between items of one line. */
.sep { flex: none; align-self: stretch; width: 1px; min-height: 1.2em; background: var(--border-strong); }

/* Top bar */
.topbar { position: sticky; top: 0; z-index: 5; display: flex; align-items: center; gap: 16px; height: 52px; padding: 0 24px; background: var(--bg); border-bottom: 1px solid var(--border); }
.brand { display: flex; align-items: center; gap: 10px; padding-right: 16px; border-right: 1px solid var(--border-strong); font: 650 15px var(--display); color: var(--text); letter-spacing: -.01em; }
.brand:hover { text-decoration: none; }
.mark { color: var(--accent); font: 700 14px/1 var(--mono); letter-spacing: -.04em; }
.crumbs { display: flex; align-items: center; gap: 8px; color: var(--muted); }
.crumbs span + span::before { content: "/"; margin-right: 8px; color: var(--faint); }
.crumbs a { color: var(--accent); }
.crumbs strong { color: var(--text); font-weight: 500; }
.topbar .live { margin-left: auto; display: flex; align-items: center; gap: 8px; color: var(--text); font-size: 12.5px; }
.live i { width: 7px; height: 7px; border-radius: 50%; background: var(--good); box-shadow: 0 0 0 3px var(--good-soft); }

/* Page and sections */
.page { position: relative; max-width: 1120px; margin: 0 auto; padding: 28px 24px 72px; }
.page-head { position: relative; }
.page-head h1 { margin: 0; font-size: 22px; font-weight: 700; letter-spacing: -.015em; }
.page-head p { margin: 4px 0 0; color: var(--muted); }
.status-row { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; margin-top: 8px; color: var(--text); }
.status-row .pill { height: 24px; }
.page-head .subtitle { margin-top: 8px; color: var(--muted); }
.circuit { position: absolute; top: -8px; right: 0; width: 260px; height: 96px; pointer-events: none; color: var(--accent); opacity: .45; }
.section { margin-top: 32px; }
.section-head { display: flex; align-items: center; gap: 10px; margin-bottom: 12px; }
.section-head::after { content: ""; flex: 1; height: 1px; margin-left: 12px; background: var(--border); }
.section-head h2 { margin: 0; font-size: 15px; font-weight: 700; letter-spacing: -.005em; }
.section-head .count { color: var(--muted); font-size: 12.5px; }
.section-note { margin: -4px 0 12px; color: var(--muted); font-size: 12.5px; }
.card { background: var(--surface); border: 1px solid var(--border); border-radius: 6px; box-shadow: var(--shadow); }
.banner { padding: 12px 16px; border-radius: 6px; margin-top: 20px; border: 1px solid; }
.banner.good { background: var(--good-soft); border-color: var(--accent-line); color: var(--good); }
.banner.bad { background: var(--bad-soft); border-color: var(--bad-line); color: var(--bad); }

/* Buttons: outlined mint; primary filled; ghost plain; danger coral */
.button { display: inline-flex; align-items: center; justify-content: center; gap: 8px; height: 36px; padding: 0 16px; border-radius: 5px; border: 1px solid var(--accent); background: transparent; color: var(--accent); font: 600 13px var(--mono); cursor: pointer; text-decoration: none; white-space: nowrap; }
.button:hover { background: var(--accent-soft); text-decoration: none; }
.button:disabled { opacity: .4; cursor: default; background: transparent; }
.button.primary { background: var(--accent); color: var(--accent-text); }
.button.primary:hover { filter: brightness(1.08); }
.button.primary:disabled { background: var(--accent); filter: none; }
.button.ghost { color: var(--text); border-color: var(--border-strong); }
.button.ghost:hover { background: var(--surface-2); border-color: var(--muted); }
.button.danger { color: var(--bad); border-color: var(--bad); }
.button.danger:hover { background: var(--bad-soft); }
.link-button { background: none; border: 0; padding: 0; font: inherit; font-size: 12.5px; color: var(--muted); cursor: pointer; }
.link-button:hover { color: var(--bad); }

/* Pills: a dot, a thin tinted frame */
.pill { display: inline-flex; align-items: center; gap: 7px; height: 22px; padding: 0 9px; border-radius: 4px; border: 1px solid var(--border-strong); font-size: 12px; font-weight: 500; white-space: nowrap; background: var(--surface-2); color: var(--muted); }
.pill::before { content: ""; width: 7px; height: 7px; border-radius: 50%; background: currentColor; }
.pill.good { background: var(--good-soft); border-color: var(--accent-line); color: var(--good); }
.pill.warn { background: var(--warn-soft); border-color: var(--warn-line); color: var(--warn); }
.pill.bad { background: var(--bad-soft); border-color: var(--bad-line); color: var(--bad); }
.tag { display: inline-block; padding: 1px 7px; border-radius: 4px; border: 1px solid var(--border-strong); color: var(--muted); font-size: 11px; font-weight: 600; letter-spacing: .04em; text-transform: uppercase; }

/* Rows of thumbnails: a preview set, images to approve */
.thumbs { display: flex; gap: 10px; margin-top: 16px; overflow-x: auto; padding-bottom: 2px; }
.thumbs img { height: 104px; border-radius: 5px; border: 1px solid var(--border); background: var(--stage); }

/* Needs you: one amber frame per thing waiting; its button opens the dialog */
.needs { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
.need { width: 100%; display: grid; grid-template-columns: minmax(170px, auto) auto 1fr auto; align-items: center; gap: 18px; padding: 14px 18px; border: 1px solid var(--warn); border-radius: 6px; background: linear-gradient(90deg, var(--warn-soft), var(--surface) 70%); color: var(--text); font: inherit; text-align: left; cursor: pointer; }
.need:hover { border-color: #ffd27a; }
.need:hover .button { background: var(--accent-soft); }
.need-flag { display: flex; align-items: center; gap: 10px; color: var(--warn); font: 650 15px var(--display); white-space: nowrap; }
.need-flag svg { flex: none; }
.need-what { min-width: 0; display: flex; flex-direction: column; gap: 3px; }
.need-title { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.need .meta { color: var(--muted); font-size: 12px; letter-spacing: .03em; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.need .sep { min-height: 32px; background: var(--warn-line); }
.kind { justify-self: start; display: inline-block; padding: 1px 7px; border-radius: 4px; border: 1px solid var(--border-strong); font-size: 11px; font-weight: 600; letter-spacing: .04em; text-transform: uppercase; color: var(--muted); }

/* Dialogs: a mint-framed sheet over the page, scrolling inside */
dialog.sheet { width: min(760px, calc(100vw - 32px)); max-height: calc(100vh - 64px); padding: 0; border: 1.5px solid var(--accent); border-radius: 8px; background: var(--surface); color: var(--text); box-shadow: 0 24px 80px rgba(0,0,0,.7); }
dialog.sheet[open] { display: flex; flex-direction: column; }
dialog.sheet::backdrop { background: rgba(4,8,12,.78); }
.sheet header { display: flex; align-items: center; gap: 12px; margin: 0 18px; padding: 14px 0; border-bottom: 1px solid var(--border-strong); }
.sheet header h3 { flex: 1; min-width: 0; margin: 0; font-size: 15px; font-weight: 700; }
.dialog-kicker { flex: 1; min-width: 0; color: var(--text); font-size: 13px; letter-spacing: .02em; }
.dialog-kicker b { color: var(--accent); font-weight: 600; }
.sheet .close { flex: none; display: inline-flex; align-items: center; gap: 6px; height: 30px; padding: 0 8px; border: 0; border-radius: 5px; background: none; color: var(--text); font: 13px var(--mono); cursor: pointer; }
.sheet .close b { color: var(--accent); font-weight: 600; }
.sheet .close:hover { background: var(--surface-2); }
.dialog-title { margin: 0; padding: 14px 18px 12px; font-size: 22px; font-weight: 700; letter-spacing: -.01em; border-bottom: 1px solid var(--border-strong); margin-inline: 0; }
.sheet-body { min-height: 0; overflow: auto; padding: 16px 18px 18px; scrollbar-color: var(--border) transparent; }
.sheet-body h4 { display: flex; align-items: center; gap: 12px; margin: 18px 0 8px; font: 700 15px var(--display); color: var(--text); }
.sheet-body h4::after { content: ""; flex: 1; height: 1px; background: var(--border-strong); }
.sheet-body h4:first-child { margin-top: 0; }
.sheet-body ul { margin: 0; padding-left: 20px; }
.sheet-body li { margin: 3px 0; }
.sheet-body p { margin: 0 0 8px; }
.sheet .lead { color: var(--muted); }
.warning { display: flex; gap: 10px; align-items: baseline; margin: 0 0 8px; padding-bottom: 8px; border-bottom: 1px solid var(--border-strong); color: var(--text); }
.warning::before { content: "⚠"; color: var(--warn); }
.quote { margin: 0; padding: 10px 12px; border-radius: 5px; border: 1px solid var(--border); background: var(--surface-2); white-space: pre-wrap; overflow-wrap: anywhere; }
.facts { display: grid; grid-template-columns: max-content 1fr; gap: 6px 16px; margin: 0 0 8px; }
.facts dt { color: var(--muted); }
.facts dd { margin: 0; min-width: 0; }
.sheet form { margin-top: 16px; padding-top: 4px; border-top: 1px solid var(--border-strong); }
.sheet form label { display: block; margin: 14px 0 8px; font: 700 15px var(--display); }
.sheet textarea { width: 100%; min-height: 96px; resize: vertical; }
.actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 10px; margin-top: 16px; padding-top: 16px; border-top: 1px solid var(--border-strong); }
.actions.split .danger { margin-right: auto; }

/* A slice's dialog: its files and its checklist side by side */
.slice-columns { display: grid; grid-template-columns: minmax(200px, .8fr) 1px minmax(0, 1.4fr); gap: 22px; margin: 8px 0 4px; }
.slice-columns > .sep { width: 1px; }
.files-box { list-style: none; margin: 0; padding: 4px 10px; border: 1px solid var(--border-strong); border-radius: 5px; background: var(--stage); }
.sheet-body .files-box li { margin: 0; padding: 8px 2px; overflow-wrap: anywhere; }
.files-box li + li { border-top: 1px solid var(--border); }
.files-box a { color: var(--accent); text-decoration: underline; text-underline-offset: 3px; }
.checklist { list-style: none; margin: 0; padding: 0; }
.sheet-body .checklist li { display: flex; align-items: flex-start; gap: 14px; margin: 0; padding: 8px 0; }
.checklist li + li { border-top: 1px solid var(--border-strong); margin-left: 40px !important; padding-left: 0; }
.checklist li + li .n { margin-left: -40px; }
.checklist .n { flex: none; display: grid; place-items: center; width: 26px; height: 26px; border: 1.5px solid var(--accent); border-radius: 4px; color: var(--accent); font-weight: 700; font-size: 13px; }

/* The user's images: a strip of thumbnails, one viewer */
.strip { display: flex; align-items: center; gap: 16px; padding: 14px 16px; transition: border-color .15s, background .15s; }
.strip.over { border-color: var(--accent); background: var(--accent-soft); }
.strip .empty { flex: 1; padding: 0; }
.thumbs-small { flex: 1; min-width: 0; display: flex; gap: 12px; overflow-x: auto; padding: 2px; }
.thumb { flex: none; width: 150px; aspect-ratio: 4 / 3; padding: 0; border: 1px solid var(--border-strong); border-radius: 6px; overflow: hidden; background: var(--stage); cursor: zoom-in; }
.thumb:hover { border-color: var(--accent); }
.thumb img { width: 100%; height: 100%; object-fit: cover; object-position: top; display: block; }
.strip .sep { min-height: 72px; }
.strip .button { flex: none; }
dialog.viewer { width: min(1100px, calc(100vw - 32px)); }
.viewer header h3 { flex: none; }
.viewer-where { flex: 1; color: var(--text); font-size: 13px; }
.viewer-where b { color: var(--accent); font-weight: 600; }
.viewer .close { font-size: 18px; color: var(--accent); }
.viewer-stage { min-height: 0; display: flex; align-items: center; gap: 14px; padding: 18px; background: var(--surface); }
.viewer-stage img { flex: 1; min-width: 0; max-height: calc(100vh - 230px); object-fit: contain; border: 1px solid var(--border-strong); border-radius: 4px; background: var(--stage); }
.viewer-foot { display: flex; align-items: center; gap: 16px; margin: 0 18px; padding: 12px 0 16px; border-top: 1px solid var(--border-strong); }
.viewer-foot p { flex: 1; margin: 0; white-space: pre-wrap; }
.viewer-foot form { flex: none; }

/* A committed file: Markdown formatted, other text with line numbers */
.file-head { display: flex; align-items: flex-end; justify-content: space-between; gap: 16px; margin-bottom: 20px; }
.file-head h1.mono { font-size: 18px; overflow-wrap: anywhere; }
.card.file { padding: 24px 28px; overflow-x: auto; }
.prose { max-width: 860px; line-height: 1.65; font-family: var(--display); }
.prose h1, .prose h2, .prose h3, .prose h4 { margin: 1.6em 0 .5em; line-height: 1.25; letter-spacing: -.01em; }
.prose h1 { font-size: 24px; } .prose h2 { font-size: 19px; padding-bottom: 6px; border-bottom: 1px solid var(--border); } .prose h3 { font-size: 16px; }
.prose > :first-child { margin-top: 0; }
.prose p, .prose ul, .prose ol, .prose table, .prose pre, .prose blockquote { margin: 0 0 1em; }
.prose li { margin: 3px 0; }
.prose a { color: var(--accent); }
.prose code { font-family: var(--mono); font-size: .9em; padding: 1px 5px; border-radius: 4px; background: var(--surface-2); }
.prose pre { padding: 12px 14px; border-radius: 5px; border: 1px solid var(--border); background: var(--stage); overflow-x: auto; }
.prose pre code { padding: 0; background: none; }
.prose table { border-collapse: collapse; display: block; overflow-x: auto; }
.prose th, .prose td { padding: 6px 12px; border: 1px solid var(--border); text-align: left; vertical-align: top; }
.prose th { background: var(--surface-2); }
.prose blockquote { padding-left: 14px; border-left: 3px solid var(--accent-line); color: var(--muted); }
table.code { border-collapse: collapse; font: 12.5px/1.6 var(--mono); }
table.code td { padding: 0 12px 0 0; white-space: pre; vertical-align: top; }
table.code td.line { color: var(--faint); text-align: right; user-select: none; }
.sheet .files a { color: var(--accent); }
.sheet-body li a { color: var(--accent); }

/* The team */
.roster { overflow-x: auto; }
.roster td { white-space: nowrap; }
.table { width: 100%; border-collapse: separate; border-spacing: 0; }
.table th { text-align: left; padding: 10px 16px; font-size: 12.5px; font-weight: 500; color: var(--muted); background: var(--surface-2); border-bottom: 1px solid var(--border-strong); white-space: nowrap; }
.table td { padding: 10px 16px; border-bottom: 1px solid var(--border); vertical-align: middle; }
.table tr:last-child td { border-bottom: 0; }
.table tr:hover td { background: var(--surface-2); }
.who strong { font-weight: 700; }
.who .muted { margin-left: 6px; font-size: 12.5px; }

/* Images, theirs and the user's */
.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(210px, 1fr)); gap: 14px; }
.tile { overflow: hidden; margin: 0; display: flex; flex-direction: column; }
.tile a.shot { display: block; aspect-ratio: 4 / 3; background: var(--stage); }
.tile a.shot img { width: 100%; height: 100%; object-fit: cover; object-position: top; display: block; }
.tile figcaption { padding: 10px 12px 12px; display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
.tile figcaption .row { display: flex; align-items: center; gap: 8px; }
.tile figcaption .row form { margin-left: auto; }
.tile .comment { color: var(--muted); font-style: italic; }
.pick { color: var(--accent); cursor: pointer; text-decoration: underline; }
.chosen { display: flex; flex-direction: column; gap: 8px; margin: 12px 0; }
.chosen div { display: flex; align-items: center; gap: 12px; padding: 8px; background: var(--surface); border: 1px solid var(--border); border-radius: 6px; }
.chosen img { height: 48px; width: 64px; object-fit: cover; border-radius: 4px; }
.chosen span { min-width: 0; max-width: 220px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--muted); font-size: 13px; }
input[type=text], .chosen input, textarea { font: inherit; color: var(--text); background: var(--stage); border: 1px solid var(--border-strong); border-radius: 5px; padding: 10px 12px; }
.chosen input { flex: 1; }
input:focus, textarea:focus { outline: none; border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
.upload-actions { display: flex; justify-content: flex-end; }
/* Sending waits for chosen files: until then the button is not shown. */
.upload-actions:has(#give:disabled) { display: none; }

/* History: one framed row per answered round */
.history { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
.history-row { display: flex; align-items: center; gap: 16px; padding: 12px 18px; border: 1px solid var(--border-strong); border-radius: 6px; background: var(--surface); color: var(--text); }
.history-row:hover { text-decoration: none; border-color: var(--accent-line); background: var(--surface-2); }
.history-row strong { min-width: 160px; font-weight: 700; }
.history-row .meta { margin-left: auto; color: var(--muted); font-size: 12.5px; }
.history-row .chevron { color: var(--text); font-size: 18px; line-height: 1; }
.history-row b { font-weight: 500; }
.history .empty, .card .empty { padding: 18px 16px; color: var(--muted); }
.empty { padding: 18px 16px; color: var(--muted); }

/* Teams */
.teams { display: grid; grid-template-columns: repeat(auto-fill, minmax(300px, 1fr)); gap: 14px; }
.team-card { display: block; padding: 18px; color: var(--text); }
.team-card:hover { text-decoration: none; border-color: var(--accent); }
.team-card h3 { margin: 0 0 4px; font-size: 15px; font-weight: 700; }
.team-card p { margin: 0 0 12px; color: var(--muted); font-size: 13px; }
.quiet .team-card { opacity: .6; }
.quiet .team-card:hover { opacity: 1; }

/* Review: a full-height stage, a toolbar above, the answer below */
.review { height: 100vh; display: grid; grid-template-rows: auto auto 1fr; background: var(--stage); }
.toolbar { display: flex; align-items: center; gap: 16px; height: 52px; padding: 0 20px; background: var(--bg); color: var(--text); border-bottom: 1px solid var(--border); }
.toolbar a { color: var(--accent); }
.toolbar .title { font-weight: 700; font-family: var(--display); }
.toolbar .where { color: var(--muted); font-size: 13px; }
.dots { display: flex; gap: 7px; margin-left: 8px; }
.dots button { width: 10px; height: 10px; padding: 0; border-radius: 50%; border: 1.5px solid var(--faint); background: transparent; cursor: pointer; }
.dots button.done { background: var(--good); border-color: var(--good); }
.dots button.here { box-shadow: 0 0 0 3px var(--accent-soft); border-color: var(--accent); }
.dots button:last-child { border-radius: 3px; }
.toolbar .nav { margin-left: auto; display: flex; gap: 8px; align-items: center; }
.arrow { flex: none; display: grid; place-items: center; width: 36px; height: 40px; border-radius: 5px; border: 1.5px solid var(--accent); background: var(--surface); color: var(--accent); font: 700 17px var(--mono); cursor: pointer; }
.arrow:hover { background: var(--accent-soft); }
.explain { margin: 0; padding: 9px 20px; background: var(--warn-soft); color: var(--warn); font-size: 13px; border-bottom: 1px solid var(--warn-line); }
form.slides { min-height: 0; display: flex; }
.slide { flex: 1; min-height: 0; display: grid; grid-template-rows: 1fr auto; }
.stage { min-height: 0; display: flex; align-items: center; justify-content: center; padding: 20px; }
.stage img { max-width: 100%; max-height: 100%; object-fit: contain; border-radius: 4px; border: 1px solid var(--border); box-shadow: 0 10px 40px rgba(0,0,0,.5); cursor: zoom-in; }
.stage iframe { width: 100%; height: 100%; border: 0; border-radius: 4px; background: #fff; }
.answer { display: grid; grid-template-columns: minmax(220px, 1fr) auto minmax(280px, 1.4fr); gap: 20px; align-items: start; padding: 16px 20px; background: var(--surface); border-top: 1px solid var(--border); }
.answer .note { margin: 0; }
.answer .note .mono { color: var(--accent); margin-right: 6px; }
.choice { display: flex; gap: 8px; }
.choice label { display: flex; align-items: center; gap: 8px; height: 40px; padding: 0 18px; border-radius: 5px; border: 1.5px solid var(--border-strong); background: var(--surface); font-weight: 600; cursor: pointer; user-select: none; }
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
.summary ol { list-style: none; margin: 16px 0; padding: 0; border: 1px solid var(--border); border-radius: 6px; }
.summary li { display: flex; gap: 10px; padding: 10px 14px; border-bottom: 1px solid var(--border); }
.summary li:last-child { border-bottom: 0; }
.summary li a { font-family: var(--mono); font-weight: 600; }
.summary .missing { color: var(--bad); font-weight: 600; }
.summary textarea { width: 100%; min-height: 72px; margin: 6px 0 16px; }
.summary .send { display: flex; align-items: center; gap: 14px; }
.answer.notes { grid-template-columns: minmax(220px, 1fr) minmax(280px, 1.4fr); }
.explain.calm { background: var(--accent-soft); color: var(--accent); border-bottom-color: var(--accent-line); }
.preview { padding: 18px 20px; }
.preview + .preview, .older .preview { margin-top: 12px; }
.preview-head { display: flex; align-items: flex-start; gap: 14px; }
.preview h3 { margin: 0; font-size: 16px; font-weight: 700; }
.preview-head p { margin: 2px 0 0; color: var(--muted); font-size: 13px; }
.preview .action { margin-left: auto; flex: none; }
.preview-summary { margin: 10px 0 0; }
.older { margin-top: 12px; }
.older summary { cursor: pointer; color: var(--muted); }
#zoom { position: fixed; inset: 0; z-index: 10; overflow: auto; background: rgba(4,8,12,.94); cursor: zoom-out; }
#zoom img { display: block; margin: 24px auto; max-width: none; }
@media (max-width: 760px) {
  .page { padding: 20px 16px 56px; }
  .topbar { padding: 0 16px; gap: 10px; }
  .circuit { display: none; }
  .answer { grid-template-columns: 1fr; }
  .toolbar .where { display: none; }
  .need { grid-template-columns: 1fr; gap: 8px; }
  .need .sep { display: none; }
  .need .button { justify-self: start; }
  .slice-columns { grid-template-columns: 1fr; }
  .slice-columns > .sep { display: none; }
  .strip { flex-wrap: wrap; }
  .thumbs-small { flex-basis: 100%; }
  .need-title { white-space: normal; }
  .strip .sep { display: none; }
  .history-row strong { min-width: 0; }
  .history-row .meta { display: none; }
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
        "<header class=\"topbar\"><a class=\"brand\" href=\"/\"><span class=\"mark\">&gt;_</span>devws</a><nav class=\"crumbs\">{trail}</nav><span class=\"live\"><i></i>Live</span></header>"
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

/// A state as a coloured pill: mint working or done, amber waiting for the
/// user, coral when gone, grey otherwise.
pub fn state_pill(state: &str) -> String {
    let tone = match state {
        "working" | "done" => " good",
        "waits for you" => " warn",
        "closed" | "lost" | "unavailable" => " bad",
        _ => "",
    };
    format!("<span class=\"pill{tone}\">{}</span>", escape(state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_has_the_prompt_mark_and_keeps_todays_type_sizes() {
        let html = page("t", &[("Teams", Some("/"))], "<main></main>", None);
        assert!(html.contains("<span class=\"mark\">&gt;_</span>devws"));
        assert!(STYLE.contains("body { font: 14px/1.55 var(--mono)"));
        assert!(STYLE.contains(".page-head h1 { margin: 0; font-size: 22px"));
        assert!(STYLE.contains(".section-head h2 { margin: 0; font-size: 15px"));
        assert!(
            !STYLE.contains("@import") && !STYLE.contains("url(http"),
            "the page never calls out for fonts"
        );
    }

    #[test]
    fn a_state_pill_is_mint_when_working_or_done_amber_when_it_waits_coral_when_gone() {
        assert!(state_pill("working").contains("pill good"));
        assert!(state_pill("done").contains("pill good"));
        assert!(state_pill("waits for you").contains("pill warn"));
        assert!(state_pill("lost").contains("pill bad"));
        assert_eq!(state_pill("idle"), "<span class=\"pill\">idle</span>");
    }
}
