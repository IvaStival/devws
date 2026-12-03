//! An image drawn at full resolution in a dialog over the user's panels:
//! Ghostty, kitty and WezTerm take the image itself (the kitty graphics
//! protocol), sent through tmux and shown in a tmux popup by placeholder
//! characters, which a popup draws like any text; other terminals get
//! chafa's coloured characters in the popup.

use anyhow::{Result, ensure};
use std::io::Write;
use std::path::Path;
use std::process::Command;

/// The base64 the kitty protocol carries, in pieces of at most this much.
const CHUNK: usize = 4096;

/// Cell size in pixels when the terminal does not say.
const FALLBACK_CELL: (u32, u32) = (8, 16);

/// The image's id in the terminal: each image shown replaces the last, so
/// the terminal keeps one. Its placeholders carry it as their colour.
const IMAGE_ID: u32 = 0x00DA_7A01;

/// How much of the terminal the dialog may take, in percent.
const DIALOG_SHARE: u32 = 85;

/// The placeholder character a kitty-protocol terminal draws a piece of an
/// image in; the marks after it say which row and column of the image.
const PLACEHOLDER: char = '\u{10EEEE}';

/// The kitty protocol's row and column marks, in order (its
/// rowcolumn-diacritics table).
const MARKS: [char; 297] = [
    '\u{0305}',
    '\u{030D}',
    '\u{030E}',
    '\u{0310}',
    '\u{0312}',
    '\u{033D}',
    '\u{033E}',
    '\u{033F}',
    '\u{0346}',
    '\u{034A}',
    '\u{034B}',
    '\u{034C}',
    '\u{0350}',
    '\u{0351}',
    '\u{0352}',
    '\u{0357}',
    '\u{035B}',
    '\u{0363}',
    '\u{0364}',
    '\u{0365}',
    '\u{0366}',
    '\u{0367}',
    '\u{0368}',
    '\u{0369}',
    '\u{036A}',
    '\u{036B}',
    '\u{036C}',
    '\u{036D}',
    '\u{036E}',
    '\u{036F}',
    '\u{0483}',
    '\u{0484}',
    '\u{0485}',
    '\u{0486}',
    '\u{0487}',
    '\u{0592}',
    '\u{0593}',
    '\u{0594}',
    '\u{0595}',
    '\u{0597}',
    '\u{0598}',
    '\u{0599}',
    '\u{059C}',
    '\u{059D}',
    '\u{059E}',
    '\u{059F}',
    '\u{05A0}',
    '\u{05A1}',
    '\u{05A8}',
    '\u{05A9}',
    '\u{05AB}',
    '\u{05AC}',
    '\u{05AF}',
    '\u{05C4}',
    '\u{0610}',
    '\u{0611}',
    '\u{0612}',
    '\u{0613}',
    '\u{0614}',
    '\u{0615}',
    '\u{0616}',
    '\u{0617}',
    '\u{0657}',
    '\u{0658}',
    '\u{0659}',
    '\u{065A}',
    '\u{065B}',
    '\u{065D}',
    '\u{065E}',
    '\u{06D6}',
    '\u{06D7}',
    '\u{06D8}',
    '\u{06D9}',
    '\u{06DA}',
    '\u{06DB}',
    '\u{06DC}',
    '\u{06DF}',
    '\u{06E0}',
    '\u{06E1}',
    '\u{06E2}',
    '\u{06E4}',
    '\u{06E7}',
    '\u{06E8}',
    '\u{06EB}',
    '\u{06EC}',
    '\u{0730}',
    '\u{0732}',
    '\u{0733}',
    '\u{0735}',
    '\u{0736}',
    '\u{073A}',
    '\u{073D}',
    '\u{073F}',
    '\u{0740}',
    '\u{0741}',
    '\u{0743}',
    '\u{0745}',
    '\u{0747}',
    '\u{0749}',
    '\u{074A}',
    '\u{07EB}',
    '\u{07EC}',
    '\u{07ED}',
    '\u{07EE}',
    '\u{07EF}',
    '\u{07F0}',
    '\u{07F1}',
    '\u{07F3}',
    '\u{0816}',
    '\u{0817}',
    '\u{0818}',
    '\u{0819}',
    '\u{081B}',
    '\u{081C}',
    '\u{081D}',
    '\u{081E}',
    '\u{081F}',
    '\u{0820}',
    '\u{0821}',
    '\u{0822}',
    '\u{0823}',
    '\u{0825}',
    '\u{0826}',
    '\u{0827}',
    '\u{0829}',
    '\u{082A}',
    '\u{082B}',
    '\u{082C}',
    '\u{082D}',
    '\u{0951}',
    '\u{0953}',
    '\u{0954}',
    '\u{0F82}',
    '\u{0F83}',
    '\u{0F86}',
    '\u{0F87}',
    '\u{135D}',
    '\u{135E}',
    '\u{135F}',
    '\u{17DD}',
    '\u{193A}',
    '\u{1A17}',
    '\u{1A75}',
    '\u{1A76}',
    '\u{1A77}',
    '\u{1A78}',
    '\u{1A79}',
    '\u{1A7A}',
    '\u{1A7B}',
    '\u{1A7C}',
    '\u{1B6B}',
    '\u{1B6D}',
    '\u{1B6E}',
    '\u{1B6F}',
    '\u{1B70}',
    '\u{1B71}',
    '\u{1B72}',
    '\u{1B73}',
    '\u{1CD0}',
    '\u{1CD1}',
    '\u{1CD2}',
    '\u{1CDA}',
    '\u{1CDB}',
    '\u{1CE0}',
    '\u{1DC0}',
    '\u{1DC1}',
    '\u{1DC3}',
    '\u{1DC4}',
    '\u{1DC5}',
    '\u{1DC6}',
    '\u{1DC7}',
    '\u{1DC8}',
    '\u{1DC9}',
    '\u{1DCB}',
    '\u{1DCC}',
    '\u{1DD1}',
    '\u{1DD2}',
    '\u{1DD3}',
    '\u{1DD4}',
    '\u{1DD5}',
    '\u{1DD6}',
    '\u{1DD7}',
    '\u{1DD8}',
    '\u{1DD9}',
    '\u{1DDA}',
    '\u{1DDB}',
    '\u{1DDC}',
    '\u{1DDD}',
    '\u{1DDE}',
    '\u{1DDF}',
    '\u{1DE0}',
    '\u{1DE1}',
    '\u{1DE2}',
    '\u{1DE3}',
    '\u{1DE4}',
    '\u{1DE5}',
    '\u{1DE6}',
    '\u{1DFE}',
    '\u{20D0}',
    '\u{20D1}',
    '\u{20D4}',
    '\u{20D5}',
    '\u{20D6}',
    '\u{20D7}',
    '\u{20DB}',
    '\u{20DC}',
    '\u{20E1}',
    '\u{20E7}',
    '\u{20E9}',
    '\u{20F0}',
    '\u{2CEF}',
    '\u{2CF0}',
    '\u{2CF1}',
    '\u{2DE0}',
    '\u{2DE1}',
    '\u{2DE2}',
    '\u{2DE3}',
    '\u{2DE4}',
    '\u{2DE5}',
    '\u{2DE6}',
    '\u{2DE7}',
    '\u{2DE8}',
    '\u{2DE9}',
    '\u{2DEA}',
    '\u{2DEB}',
    '\u{2DEC}',
    '\u{2DED}',
    '\u{2DEE}',
    '\u{2DEF}',
    '\u{2DF0}',
    '\u{2DF1}',
    '\u{2DF2}',
    '\u{2DF3}',
    '\u{2DF4}',
    '\u{2DF5}',
    '\u{2DF6}',
    '\u{2DF7}',
    '\u{2DF8}',
    '\u{2DF9}',
    '\u{2DFA}',
    '\u{2DFB}',
    '\u{2DFC}',
    '\u{2DFD}',
    '\u{2DFE}',
    '\u{2DFF}',
    '\u{A66F}',
    '\u{A67C}',
    '\u{A67D}',
    '\u{A6F0}',
    '\u{A6F1}',
    '\u{A8E0}',
    '\u{A8E1}',
    '\u{A8E2}',
    '\u{A8E3}',
    '\u{A8E4}',
    '\u{A8E5}',
    '\u{A8E6}',
    '\u{A8E7}',
    '\u{A8E8}',
    '\u{A8E9}',
    '\u{A8EA}',
    '\u{A8EB}',
    '\u{A8EC}',
    '\u{A8ED}',
    '\u{A8EE}',
    '\u{A8EF}',
    '\u{A8F0}',
    '\u{A8F1}',
    '\u{AAB0}',
    '\u{AAB2}',
    '\u{AAB3}',
    '\u{AAB7}',
    '\u{AAB8}',
    '\u{AABE}',
    '\u{AABF}',
    '\u{AAC1}',
    '\u{FE20}',
    '\u{FE21}',
    '\u{FE22}',
    '\u{FE23}',
    '\u{FE24}',
    '\u{FE25}',
    '\u{FE26}',
    '\u{10A0F}',
    '\u{10A38}',
    '\u{1D185}',
    '\u{1D186}',
    '\u{1D187}',
    '\u{1D188}',
    '\u{1D189}',
    '\u{1D1AA}',
    '\u{1D1AB}',
    '\u{1D1AC}',
    '\u{1D1AD}',
    '\u{1D242}',
    '\u{1D243}',
    '\u{1D244}',
];

/// Whether a tmux client's terminal (`client_termtype`) shows images itself.
pub fn shows_images(termtype: &str) -> bool {
    let termtype = termtype.to_lowercase();
    ["ghostty", "kitty", "wezterm"]
        .iter()
        .any(|name| termtype.contains(name))
}

/// A PNG's width and height, from its header.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let number = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    Some((number(16)?, number(20)?))
}

/// The cells an image of `image` pixels takes to fill `cells` as much as it
/// can without changing its shape.
pub fn fit(image: (u32, u32), cells: (u16, u16), cell: (u32, u32)) -> (u16, u16) {
    let (width, height) = (image.0.max(1) as f64, image.1.max(1) as f64);
    let room_width = f64::from(cells.0) * f64::from(cell.0);
    let room_height = f64::from(cells.1) * f64::from(cell.1);
    let scale = (room_width / width).min(room_height / height);
    let columns = (width * scale / f64::from(cell.0)).floor().max(1.0) as u16;
    let rows = (height * scale / f64::from(cell.1)).floor().max(1.0) as u16;
    (columns.min(cells.0), rows.min(cells.1))
}

/// One escape sequence sent through tmux to the terminal outside it.
fn through_tmux(sequence: &str) -> String {
    format!("\x1bPtmux;{}\x1b\\", sequence.replace('\x1b', "\x1b\x1b"))
}

/// The kitty graphics sequences that send `png` to the terminal as image
/// `IMAGE_ID`, to be drawn over `cells` wherever its placeholders are
/// written, each wrapped for tmux. q=2: the terminal answers nothing, which
/// would otherwise arrive as typed keys.
pub fn kitty_png(png: &[u8], cells: (u16, u16)) -> String {
    let data = crate::mcp::base64(png);
    let pieces: Vec<&str> = data
        .as_bytes()
        .chunks(CHUNK)
        .map(|piece| std::str::from_utf8(piece).unwrap_or_default())
        .collect();
    let last = pieces.len().saturating_sub(1);
    pieces
        .iter()
        .enumerate()
        .map(|(index, piece)| {
            let more = u8::from(index != last);
            let control = if index == 0 {
                format!(
                    "a=T,U=1,f=100,q=2,i={IMAGE_ID},c={},r={},m={more}",
                    cells.0, cells.1
                )
            } else {
                format!("m={more}")
            };
            through_tmux(&format!("\x1b_G{control};{piece}\x1b\\"))
        })
        .collect()
}

/// The placeholder text that shows image `IMAGE_ID` over `cells`: its colour
/// names the image, each line's first mark its row, the second its column.
pub fn placeholders(cells: (u16, u16)) -> String {
    let columns = usize::from(cells.0).min(MARKS.len());
    let rows = usize::from(cells.1).min(MARKS.len());
    let (red, green, blue) = (IMAGE_ID >> 16, (IMAGE_ID >> 8) & 0xFF, IMAGE_ID & 0xFF);
    let mut text = format!("\x1b[38;2;{red};{green};{blue}m");
    for (row, row_mark) in MARKS.iter().enumerate().take(rows) {
        for column_mark in MARKS.iter().take(columns) {
            text.push(PLACEHOLDER);
            text.push(*row_mark);
            text.push(*column_mark);
        }
        if row + 1 < rows {
            text.push_str("\r\n");
        }
    }
    text.push_str("\x1b[0m");
    text
}

/// The most rows the image's note takes above it.
const CAPTION_ROWS: usize = 3;

/// The note shown above an image, wrapped to `width`, in at most
/// `CAPTION_ROWS` lines.
pub fn caption_lines(caption: &str, width: usize) -> Vec<String> {
    let width = width.max(10);
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in caption.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.len() > CAPTION_ROWS {
        lines.truncate(CAPTION_ROWS);
        let last = &mut lines[CAPTION_ROWS - 1];
        let kept: String = last.chars().take(width - 1).collect();
        *last = format!("{kept}…");
    }
    lines
        .into_iter()
        .map(|line| line.chars().take(width).collect())
        .collect()
}

/// Inside the dialog: the image's note, then its placeholders; Enter closes
/// it.
pub fn draw_placeholders(columns: u16, rows: u16, caption: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    write!(out, "\x1b[?25l\x1b[H")?;
    let lines = caption_lines(caption, usize::from(columns));
    for line in &lines {
        write!(out, "\x1b[1m{line}\x1b[0m\r\n")?;
    }
    if !lines.is_empty() {
        write!(out, "\r\n")?;
    }
    write!(out, "{}", placeholders((columns, rows)))?;
    out.flush()?;
    wait_for_close(&mut out)
}

/// Waits for the key that closes the dialog. The dialog takes the mouse and
/// the raw keys itself: in a plain line read, the mouse wheel reached the
/// dialog as typed text ("scroll-down…").
fn wait_for_close(out: &mut impl Write) -> Result<()> {
    use ratatui::crossterm::{event, execute, terminal};
    terminal::enable_raw_mode()?;
    execute!(out, event::EnableMouseCapture)?;
    let waited = loop {
        match event::read() {
            Ok(read) if closes_dialog(&read) => break Ok(()),
            Ok(_) => continue,
            Err(error) => break Err(error),
        }
    };
    execute!(out, event::DisableMouseCapture)?;
    terminal::disable_raw_mode()?;
    Ok(waited?)
}

/// Enter, Esc or q close the dialog; the wheel, clicks and other keys do
/// nothing.
fn closes_dialog(read: &ratatui::crossterm::event::Event) -> bool {
    use ratatui::crossterm::event::{Event, KeyCode, KeyEventKind};
    matches!(
        read,
        Event::Key(key) if key.kind == KeyEventKind::Press
            && matches!(key.code, KeyCode::Enter | KeyCode::Esc | KeyCode::Char('q'))
    )
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The tmux popup that shows the image's note and placeholders: just their
/// size, in the middle of the window, over the panels.
pub fn image_popup(program: &Path, name: &str, cells: (u16, u16), caption: &str) -> Vec<String> {
    let lines = caption_lines(caption, usize::from(cells.0)).len();
    let above = if lines == 0 { 0 } else { lines + 1 };
    vec![
        "display-popup".into(),
        "-E".into(),
        "-w".into(),
        (cells.0 + 2).to_string(),
        "-h".into(),
        (usize::from(cells.1) + 2 + above).to_string(),
        "-T".into(),
        format!(" {name} · Enter/Esc: close "),
        format!(
            "{} image-placeholders {} {} --caption {}",
            quoted(&program.to_string_lossy()),
            cells.0,
            cells.1,
            quoted(caption)
        ),
    ]
}

/// Shows an image in a dialog over the panels: at full resolution when the
/// user's terminal takes images, else with chafa.
pub fn show(file: &Path, caption: &str) -> Result<()> {
    let client = tmux(&[
        "display-message",
        "-p",
        "#{client_termtype}\t#{client_width}\t#{client_height}\t#{client_cell_width}\t#{client_cell_height}",
    ])
    .unwrap_or_default();
    let fields: Vec<&str> = client.split('\t').collect();
    let number = |index: usize| fields.get(index).and_then(|text| text.parse::<u32>().ok());
    let png = std::fs::read(file)
        .ok()
        .filter(|bytes| png_size(bytes).is_some());
    let (Some(png), Some(width), Some(height)) = (png, number(1), number(2)) else {
        return chafa_dialog(file, caption);
    };
    if !shows_images(fields[0]) {
        return chafa_dialog(file, caption);
    }
    let cell = match (number(3), number(4)) {
        (Some(cell_width), Some(cell_height)) if cell_width > 0 && cell_height > 0 => {
            (cell_width, cell_height)
        }
        _ => FALLBACK_CELL,
    };
    // The dialog's room inside its border, less the note above the image.
    let room = (
        (width * DIALOG_SHARE / 100).saturating_sub(2) as u16,
        (height * DIALOG_SHARE / 100).saturating_sub(3 + CAPTION_ROWS as u32) as u16,
    );
    let cells = fit(png_size(&png).unwrap_or((1, 1)), room, cell);
    if let Ok(pane) = std::env::var("TMUX_PANE") {
        // The image goes to the terminal from this pane: let it through.
        tmux(&["set-option", "-p", "-t", &pane, "allow-passthrough", "all"])?;
    }
    let mut out = std::io::stdout().lock();
    write!(out, "{}", kitty_png(&png, cells))?;
    out.flush()?;
    drop(out);
    let program = crate::executable::own()?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let arguments = image_popup(&program, &name, cells, caption);
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    tmux(&arguments).map(|_| ())
}

fn chafa_dialog(file: &Path, caption: &str) -> Result<()> {
    let arguments = chafa_popup(file, caption);
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    tmux(&arguments).map(|_| ())
}

/// The tmux popup that draws an image with chafa's characters over the whole
/// window, above every panel, until Enter.
pub fn chafa_popup(file: &Path, caption: &str) -> Vec<String> {
    let path = file.display().to_string();
    let quoted = format!("'{}'", path.replace('\'', "'\\''"));
    let name = caption_lines(caption, 70)
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            file.file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default()
        });
    vec![
        "display-popup".into(),
        "-E".into(),
        "-w".into(),
        format!("{DIALOG_SHARE}%"),
        "-h".into(),
        format!("{DIALOG_SHARE}%"),
        "-T".into(),
        format!(" {name} · Enter: close "),
        format!(
            "chafa --animate off --work 9 --size \"$(tput cols)x$(( $(tput lines) - 1 ))\" {quoted} || printf 'chafa could not draw it: open it on the references page\\n'; read line"
        ),
    ]
}

fn tmux(arguments: &[&str]) -> Result<String> {
    let program = std::env::var("DEVAGENTICS_TMUX").unwrap_or_else(|_| "tmux".to_string());
    let output = Command::new(program).args(arguments).output()?;
    ensure!(
        output.status.success(),
        "tmux: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_enter_esc_or_q_close_the_dialog() {
        use ratatui::crossterm::event::{
            Event, KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind,
        };
        let key = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
        assert!(closes_dialog(&key(KeyCode::Enter)));
        assert!(closes_dialog(&key(KeyCode::Esc)));
        assert!(closes_dialog(&key(KeyCode::Char('q'))));
        assert!(!closes_dialog(&key(KeyCode::Char('s'))));
        let wheel = Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 3,
            row: 3,
            modifiers: KeyModifiers::NONE,
        });
        assert!(!closes_dialog(&wheel));
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[0; 9000]);
        bytes
    }

    #[test]
    fn ghostty_kitty_and_wezterm_show_images() {
        assert!(shows_images("ghostty 1.4.0"));
        assert!(shows_images("xterm-kitty"));
        assert!(shows_images("WezTerm 20240203"));
        assert!(!shows_images("xterm-256color"));
        assert!(!shows_images(""));
    }

    #[test]
    fn a_png_says_its_size() {
        assert_eq!(png_size(&png(1200, 1000)), Some((1200, 1000)));
        assert_eq!(png_size(b"GIF89a"), None);
    }

    #[test]
    fn an_image_fills_the_window_without_changing_shape() {
        // 205×60 cells of 8×16: a 1200×1000 image is bound by height.
        let (columns, rows) = fit((1200, 1000), (205, 60), (8, 16));
        assert_eq!((columns, rows), (144, 60));
        // A wide image is bound by width.
        let (columns, rows) = fit((1560, 620), (205, 152), (8, 16));
        assert_eq!(columns, 205);
        assert!(rows < 152, "{rows}");
    }

    #[test]
    fn the_image_goes_through_tmux_in_pieces_and_asks_no_answer() {
        let image = png(10, 10);
        let drawn = kitty_png(&image, (20, 10));
        let pieces: Vec<&str> = drawn.split("\x1bPtmux;").skip(1).collect();
        assert!(pieces.len() >= 3, "{} pieces", pieces.len());
        assert!(
            pieces[0].starts_with(&format!(
                "\x1b\x1b_Ga=T,U=1,f=100,q=2,i={IMAGE_ID},c=20,r=10,m=1;"
            )),
            "{}",
            &pieces[0][..60]
        );
        assert!(pieces[1].starts_with("\x1b\x1b_Gm=1;"));
        assert!(pieces.last().unwrap().starts_with("\x1b\x1b_Gm=0;"));
        assert!(
            pieces
                .iter()
                .all(|piece| piece.ends_with("\x1b\x1b\\\x1b\\"))
        );
    }

    #[test]
    fn the_placeholders_name_the_image_and_each_cells_row_and_column() {
        let text = placeholders((3, 2));
        assert!(
            text.starts_with("\x1b[38;2;218;122;1m"),
            "the colour is the id"
        );
        let lines: Vec<&str> = text
            .trim_start_matches("\x1b[38;2;218;122;1m")
            .trim_end_matches("\x1b[0m")
            .split("\r\n")
            .collect();
        assert_eq!(lines.len(), 2);
        let second: Vec<char> = lines[1].chars().collect();
        assert_eq!(second.len(), 9, "three cells of three characters");
        assert_eq!(second[..3], [PLACEHOLDER, MARKS[1], MARKS[0]]);
        assert_eq!(second[6..], [PLACEHOLDER, MARKS[1], MARKS[2]]);
        assert_eq!(MARKS.len(), 297);
    }

    #[test]
    fn the_dialog_is_the_image_size_with_its_note_above() {
        let arguments = image_popup(
            Path::new("/bin/devagentics"),
            "r1.png",
            (120, 60),
            "r1 · Live view, it's the current agents only",
        );
        // 60 rows of image, one of note and one between, and the frame.
        assert_eq!(
            arguments[..6],
            ["display-popup", "-E", "-w", "122", "-h", "64"]
        );
        assert_eq!(
            arguments.last().unwrap(),
            "'/bin/devagentics' image-placeholders 120 60 --caption 'r1 · Live view, it'\\''s the current agents only'"
        );
        let none = image_popup(Path::new("/p"), "r1.png", (120, 60), "");
        assert_eq!(none[5], "62", "no note, no room for one");
    }

    #[test]
    fn a_long_note_wraps_in_at_most_three_lines() {
        let note = "word ".repeat(40);
        let lines = caption_lines(&note, 20);
        assert_eq!(lines.len(), 3);
        assert!(lines.iter().all(|line| line.chars().count() <= 20));
        assert!(lines[2].ends_with('…'));
        assert_eq!(caption_lines("short", 20), ["short"]);
    }

    #[test]
    fn the_popup_quotes_the_path() {
        let arguments = chafa_popup(Path::new("/x/it's r1.png"), "r1 · dense");
        assert_eq!(
            arguments[..6],
            ["display-popup", "-E", "-w", "85%", "-h", "85%"]
        );
        let script = arguments.last().unwrap();
        assert!(script.contains("'/x/it'\\''s r1.png'"), "{script}");
        assert!(script.ends_with("read line"), "{script}");
    }
}
