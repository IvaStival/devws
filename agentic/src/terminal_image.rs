//! An image drawn at full resolution in the user's terminal: Ghostty, kitty
//! and WezTerm take the image itself (the kitty graphics protocol) through
//! tmux, so a mockup's details can be read; other terminals get chafa's
//! coloured characters.

use anyhow::{Context, Result, ensure};
use std::io::Write;
use std::path::Path;
use std::process::Command;

/// The base64 the kitty protocol carries, in pieces of at most this much.
const CHUNK: usize = 4096;

/// Cell size in pixels when the terminal does not say.
const FALLBACK_CELL: (u32, u32) = (8, 16);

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

/// The kitty graphics sequences that draw `png` over `cells` at the cursor,
/// each wrapped for tmux. q=2: the terminal answers nothing, which would
/// otherwise arrive as typed keys.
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
                format!("a=T,f=100,q=2,c={},r={},m={more}", cells.0, cells.1)
            } else {
                format!("m={more}")
            };
            through_tmux(&format!("\x1b_G{control};{piece}\x1b\\"))
        })
        .collect()
}

/// Draws an image in this pane, which fills its own tmux window, until
/// Enter. Run by `show` in that window.
pub fn draw_here(file: &Path) -> Result<()> {
    let png = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let size = png_size(&png).context("only a PNG is drawn at full resolution")?;
    if let Ok(pane) = std::env::var("TMUX_PANE") {
        // Lets this pane's image reach the terminal; only this pane's.
        Command::new("tmux")
            .args(["set-option", "-p", "-t", &pane, "allow-passthrough", "on"])
            .status()?;
    }
    let window = ratatui::crossterm::terminal::window_size()?;
    let cell = if window.width > 0 && window.columns > 0 {
        (
            u32::from(window.width) / u32::from(window.columns),
            u32::from(window.height) / u32::from(window.rows),
        )
    } else {
        FALLBACK_CELL
    };
    let cells = fit(size, (window.columns, window.rows.saturating_sub(1)), cell);
    let mut out = std::io::stdout().lock();
    write!(out, "\x1b[2J\x1b[H{}", kitty_png(&png, cells))?;
    write!(
        out,
        "\x1b[{};1H{} · Enter: close",
        window.rows,
        file.file_name().unwrap_or_default().to_string_lossy()
    )?;
    out.flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    // The terminal forgets the image, so it never shows through later.
    write!(out, "{}", through_tmux("\x1b_Ga=d,q=2\x1b\\"))?;
    out.flush()?;
    Ok(())
}

/// Shows an image over the whole tmux window: at full resolution in its own
/// window when the user's terminal takes images, else with chafa in a popup.
pub fn show(file: &Path) -> Result<()> {
    let termtype = tmux(&["display-message", "-p", "#{client_termtype}"]).unwrap_or_default();
    let is_png = std::fs::read(file)
        .ok()
        .is_some_and(|bytes| png_size(&bytes).is_some());
    if shows_images(&termtype) && is_png {
        let program = crate::executable::own()?;
        let program = program.to_string_lossy();
        let file = file.to_string_lossy();
        tmux(&[
            "new-window",
            "-n",
            "image",
            "--",
            &program,
            "image-window",
            &file,
        ])?;
        return Ok(());
    }
    let arguments = chafa_popup(file);
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    tmux(&arguments).map(|_| ())
}

/// The tmux popup that draws an image with chafa's characters over the whole
/// window, above every panel, until Enter.
pub fn chafa_popup(file: &Path) -> Vec<String> {
    let path = file.display().to_string();
    let quoted = format!("'{}'", path.replace('\'', "'\\''"));
    let name = file
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    vec![
        "display-popup".into(),
        "-E".into(),
        "-w".into(),
        "100%".into(),
        "-h".into(),
        "100%".into(),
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
        assert!(pieces[0].starts_with("\x1b\x1b_Ga=T,f=100,q=2,c=20,r=10,m=1;"));
        assert!(pieces[1].starts_with("\x1b\x1b_Gm=1;"));
        assert!(pieces.last().unwrap().starts_with("\x1b\x1b_Gm=0;"));
        assert!(
            pieces
                .iter()
                .all(|piece| piece.ends_with("\x1b\x1b\\\x1b\\"))
        );
    }

    #[test]
    fn the_popup_quotes_the_path() {
        let arguments = chafa_popup(Path::new("/x/it's r1.png"));
        assert_eq!(
            arguments[..6],
            ["display-popup", "-E", "-w", "100%", "-h", "100%"]
        );
        let script = arguments.last().unwrap();
        assert!(script.contains("'/x/it'\\''s r1.png'"), "{script}");
        assert!(script.ends_with("read line"), "{script}");
    }
}
