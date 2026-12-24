//! Open, Save As and Insert: the file dialog the Ruztpi applications share, in a frame of ours.

use std::path::{Path, PathBuf};

use ruztpi_dialog::{FileDialog, FileIcon, HEIGHT, Outcome, WIDTH};

use crate::lang::tr;

use crate::canvas::{Canvas, R};
use crate::dialogs::{DOCUMENTS, PICTURES, SAVES};

const BAR: i32 = 20;
const EDGE: i32 = 3;
const SELECT: u32 = 0x0a246a;

pub(crate) struct Files {
    pub name: &'static str,
    title: String,
    dialog: FileDialog,
    pub r: R,
}

/// What a file dialog came to.
pub(crate) enum Chosen {
    Nothing,
    Cancel,
    File(PathBuf),
}

impl From<Outcome> for Chosen {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Stay => Self::Nothing,
            Outcome::Cancel => Self::Cancel,
            Outcome::Accept(path) => Self::File(path),
        }
    }
}

impl Files {
    /// `name` is the action: open, saveAs, pdf or picture. `current` is the document's
    /// own file, which Save As may replace without asking.
    pub fn new(name: &'static str, dir: &Path, suggested: &str, current: Option<&Path>) -> Self {
        let (title, dialog) = match name {
            "saveAs" => ("", FileDialog::save(dir, suggested).extensions(&SAVES).current(current)),
            "pdf" => ("Export PDF", FileDialog::save(dir, suggested).extensions(&["pdf"])),
            "picture" => ("Insert Picture", FileDialog::open(dir).extensions(&PICTURES).icon(FileIcon::Picture)),
            _ => ("", FileDialog::open(dir).extensions(&DOCUMENTS)),
        };
        // The dialog names itself in the language of its labels.
        let title = if title.is_empty() { dialog.title() } else { tr(title) }.to_owned();
        Self { name, title, dialog, r: R::new(0, 0, WIDTH + 2 * EDGE, HEIGHT + BAR + 2 * EDGE) }
    }

    pub fn place(&mut self, window: R) {
        self.r.x = ((window.w - self.r.w) / 2).max(0);
        self.r.y = ((window.h - self.r.h) / 2).max(0);
    }

    fn inside(&self, x: i32, y: i32) -> (i32, i32) {
        (x - self.r.x - EDGE, y - self.r.y - EDGE - BAR)
    }

    pub fn key(&mut self, symbol: u32, held: bool) -> Chosen {
        self.dialog.key(symbol, held).into()
    }

    /// Type text into the name, as pasting does.
    pub fn text(&mut self, text: &str) {
        for c in text.lines().next().unwrap_or_default().chars().filter(|c| !c.is_control()) {
            let code = u32::from(c);
            // X11 has keys of its own for Latin-1 only.
            self.dialog.key(if code < 0x100 { code } else { 0x0100_0000 + code }, false);
        }
    }

    pub fn press(&mut self, x: i32, y: i32, double: bool) -> Chosen {
        let (x, y) = self.inside(x, y);
        self.dialog.press(x, y, double).into()
    }

    pub fn motion(&mut self, x: i32, y: i32) {
        let (x, y) = self.inside(x, y);
        self.dialog.motion(x, y);
    }

    pub fn release(&mut self, x: i32, y: i32) -> Chosen {
        let (x, y) = self.inside(x, y);
        self.dialog.release(x, y).into()
    }

    pub fn wheel(&mut self, down: bool) {
        self.dialog.wheel(down);
    }

    pub fn draw(&mut self, c: &mut Canvas) {
        c.raised(self.r);
        c.fill(R::new(self.r.x + EDGE, self.r.y + EDGE, self.r.w - 2 * EDGE, BAR - 2), SELECT);
        c.styled(self.r.x + 9, self.r.y + EDGE, &self.title, 0xffffff, true);
        let (left, top) = (self.r.x + EDGE, self.r.y + EDGE + BAR);
        let seen = c.clipped(R::new(left, top, WIDTH, HEIGHT));
        if seen.empty() {
            return;
        }
        let pixels = self.dialog.render();
        for y in seen.y..seen.bottom() {
            let from = ((y - top) * WIDTH + seen.x - left) as usize;
            if let Some(row) = pixels.get(from..from + seen.w as usize) {
                c.row(seen.x, y, seen.w).copy_from_slice(row);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Chosen, Files};

    const RETURN: u32 = 0xff0d;

    #[test]
    fn saving_adds_a_type_and_asks_before_replacing() {
        let dir = std::env::temp_dir().join(format!("gc-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let mut save = Files::new("saveAs", &dir, "Book1.xlsx", None);
        save.text("nota 1.2");
        assert!(matches!(save.key(RETURN, false), Chosen::File(p) if p == dir.join("nota 1.2.xlsx")));
        let old = dir.join("lama.xlsx");
        std::fs::write(&old, "").unwrap();
        let mut other = Files::new("saveAs", &dir, "lama.xlsx", None);
        assert!(matches!(other.key(RETURN, false), Chosen::Nothing));
        assert!(matches!(other.key(RETURN, false), Chosen::File(p) if p == old));
        let mut own = Files::new("saveAs", &dir, "lama.xlsx", Some(&old));
        assert!(matches!(own.key(RETURN, false), Chosen::File(p) if p == old));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
