//! The window: its state, commands, files and dialogs.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gridcraft_core::{CellRef, RangeRef, region};
use gridcraft_engine::selection::Selection;
use gridcraft_engine::{DocState, EngineError, Session, Trust, UiRequest, io};
use gridcraft_model::{CalcMode, ObjRef, Style, StyleTable, Workbook};
use serde_json::{Value as Json, json};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{ButtonPressEvent, KeyButMask, KeyPressEvent};

use crate::audit::{Pages, Traces};
use crate::canvas::{Canvas, R};
use crate::cells::Drag;
use crate::chrome::{Face, Popup, Status};
use crate::dialogs::{self, Steps};
use crate::edit::Edit;
use crate::files::{Chosen, Files};
use crate::fonts::{self, Type, fonts};
use crate::form::{self, Field, Form, Reply};
use crate::grid::Grid;
use crate::lang::{fill, tr};
use crate::objects::Objects;
use crate::preview;
use crate::suggest::Suggest;
use crate::xwin::Window;
use crate::{Result, TITLE, menu};

const DOUBLE_CLICK_MS: u32 = 450;
/// Most events handled before the window is painted again.
const BATCH: usize = 64;
pub(crate) const SHIFT: u8 = 1;
pub(crate) const CTRL: u8 = 2;
pub(crate) const ALT: u8 = 4;

/// Keys with a window action. The engine's own shortcuts cover the rest.
const KEYS: [(&str, &str); 35] = [
    ("Ctrl+N", "ui:new"),
    ("Ctrl+O", "ui:open"),
    ("Ctrl+S", "ui:save"),
    ("Ctrl+Shift+S", "ui:saveAs"),
    ("F12", "ui:saveAs"),
    ("Ctrl+P", "ui:print"),
    ("Ctrl+W", "ui:close"),
    ("Ctrl+F4", "ui:close"),
    ("Alt+F4", "ui:exit"),
    ("Ctrl+F", "ui:find"),
    ("Ctrl+H", "ui:replace"),
    ("Ctrl+G", "ui:goto"),
    ("F5", "ui:goto"),
    ("Ctrl+K", "ui:link"),
    ("Ctrl+1", "ui:formatCells"),
    ("Ctrl+V", "ui:paste"),
    ("Shift+Insert", "ui:paste"),
    ("Ctrl+Insert", "edit.copy"),
    ("Shift+Delete", "edit.cut"),
    ("Ctrl+Alt+V", "ui:pasteSpecial"),
    ("Ctrl+-", "ui:deleteCells"),
    ("Ctrl+Shift+=", "ui:insertCells"),
    ("Ctrl+F3", "ui:name"),
    ("Shift+F3", "ui:function"),
    ("Shift+F2", "ui:comment"),
    ("Alt+=", "ui:autoSum"),
    ("Alt+Down", "ui:pick"),
    ("F11", "ui:chart"),
    ("Shift+F11", "home.insertSheet"),
    ("F1", "ui:keys"),
    ("F7", "ui:spelling"),
    ("F6", "ui:tools"),
    ("F10", "ui:menu"),
    ("Shift+F10", "ui:context"),
    ("Ctrl+Y", "edit.redo"),
];

/// What to do once a workbook is saved or its changes are given up.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Then {
    #[default]
    Stay,
    Close,
    Exit,
}

/// What the window last showed, to find what changed.
#[derive(Default)]
pub(crate) struct Shown {
    /// Workbook and sheet.
    pub sheet: (u64, u64),
    pub version: (u64, usize),
    pub sel: Selection,
    pub refs: Vec<(gridcraft_core::RangeRef, u32)>,
    pub copied: Vec<gridcraft_core::RangeRef>,
    pub object: Option<(ObjRef, R)>,
    pub edit: R,
}

pub(crate) struct App {
    pub s: Session,
    pub win: Window,
    pub c: Canvas,
    pub grid: Grid,
    pub objects: Objects,
    keys: HashMap<(u8, String), String>,
    pub popup: Option<Popup>,
    pub form: Option<Form>,
    pub files: Option<Files>,
    pub edit: Option<Edit>,
    /// The selected chart, picture or shape.
    pub object: Option<ObjRef>,
    then: Then,
    /// Commands waiting for a yes to replace something.
    pending: Steps,
    /// The file that waits for its password.
    locked: PathBuf,
    /// What the last save could not keep, once said.
    lost: String,
    /// First rows and columns shown, by workbook and sheet.
    pub places: HashMap<(u64, u64), (u32, u32)>,
    dir: PathBuf,
    pub drag: Option<Drag>,
    /// Time, place and count of the last click.
    pub click: (u32, i32, i32, u8),
    pub tool: Option<(usize, usize)>,
    /// The toolbar has the keyboard.
    pub on_bar: bool,
    /// End was pressed: the next arrow jumps.
    pub end_mode: bool,
    /// The column Tab started from, where Enter goes back to.
    pub tab_from: Option<u32>,
    pub notice: String,
    /// The session, view or window changed since the last sync.
    pub touched: bool,
    pub follow: bool,
    pub shown: Shown,
    /// The selection the status bar's total is of.
    pub summed: Selection,
    /// Where the pointer was in the last drag.
    pub pointer: (i32, i32),
    /// The mark of a drag is on the cells.
    pub guided: bool,
    pub first_tab: usize,
    /// The statistic on the status bar.
    pub total: &'static str,
    /// The function being typed and its arguments.
    pub hint: (String, String),
    pub note: Option<(gridcraft_core::CellRef, R)>,
    pub faces: Vec<Vec<Face>>,
    pub status: Status,
    pub damage: Vec<R>,
    /// The window lost its picture, so all of the damage goes out.
    pub exposed: bool,
    pub quit: bool,
    pub traces: Traces,
    /// Page ends show on the sheet.
    pub breaks: bool,
    pub pages: Pages,
    pub suggest: Suggest,
    /// Where on the title bar a dialog is held while dragged.
    grab: Option<(i32, i32)>,
    /// The cell a range pick started at, and the range it made.
    pub picking: Option<CellRef>,
    pub picked: Option<RangeRef>,
}

/// The character a key types.
pub(crate) fn printable(key: u32) -> Option<char> {
    match key {
        0x20..=0x7e | 0xa0..=0xff => char::from_u32(key),
        0x0100_0100..=0x0110_ffff => char::from_u32(key & 0xff_ffff),
        0x20ac => Some('€'),
        0xffb0..=0xffb9 => char::from_u32(key - 0xffb0 + 48),
        0xffaa..=0xffaf => char::from_u32(key - 0xff80),
        _ => None,
    }
}

/// A key's name in the engine's shortcut spelling.
pub(crate) fn key_name(base: u32) -> Option<String> {
    let name = match base {
        form::BACKSPACE => "Backspace",
        form::TAB | form::BACKTAB => "Tab",
        form::ENTER | form::PAD_ENTER => "Enter",
        form::ESCAPE => "Escape",
        form::HOME => "Home",
        form::LEFT => "Left",
        form::UP => "Up",
        form::RIGHT => "Right",
        form::DOWN => "Down",
        form::PAGE_UP => "PageUp",
        form::PAGE_DOWN => "PageDown",
        form::END => "End",
        form::DELETE => "Delete",
        0xff63 => "Insert",
        0x20 => "Space",
        0xffbe..=0xffc9 => return Some(format!("F{}", base - 0xffbd)),
        _ => return printable(base).map(|c| c.to_uppercase().collect()),
    };
    Some(name.to_owned())
}

/// The keypad's caret keys as the ordinary ones.
fn off_keypad(key: u32) -> u32 {
    match key {
        0xff95 => form::HOME,
        0xff96 => form::LEFT,
        0xff97 => form::UP,
        0xff98 => form::RIGHT,
        0xff99 => form::DOWN,
        0xff9a => form::PAGE_UP,
        0xff9b => form::PAGE_DOWN,
        0xff9c => form::END,
        0xff9e => 0xff63,
        0xff9f => form::DELETE,
        _ => key,
    }
}

/// `Ctrl+Shift+K` as modifiers and a key.
fn shortcut(text: &str) -> (u8, String) {
    let mut mods = 0;
    let mut rest = text;
    while let Some((head, tail)) = rest.split_once('+').filter(|(h, t)| !h.is_empty() && !t.is_empty()) {
        mods |= match head {
            "Cmd" | "Ctrl" => CTRL,
            "Shift" => SHIFT,
            "Alt" => ALT,
            _ => break,
        };
        rest = tail;
    }
    (mods, rest.to_owned())
}

fn shortcuts() -> HashMap<(u8, String), String> {
    let mut keys = HashMap::new();
    for spec in gridcraft_engine::command_specs() {
        if let Some(key) = spec.shortcut {
            keys.entry(shortcut(key)).or_insert_with(|| spec.id.to_owned());
        }
    }
    keys.extend(KEYS.iter().map(|(key, act)| (shortcut(key), (*act).to_owned())));
    keys
}

fn locale() -> String {
    let var = |name: &&str| std::env::var(name).ok().filter(|v| !v.is_empty());
    ["LC_ALL", "LC_NUMERIC", "LANG"].iter().find_map(var).filter(|l| !matches!(l.as_str(), "C" | "POSIX" | "C.UTF-8")).unwrap_or_else(|| "id".into())
}

/// Three empty sheets in the classic default font and row height.
fn blank(n: usize) -> DocState {
    let mut wb = Workbook::new();
    let mut style = Style::default();
    style.font.name = "Arial".into();
    style.font.size = 10.0;
    wb.styles = StyleTable::with_default(style);
    while wb.sheets.len() < 3 {
        let name = wb.next_sheet_name();
        wb.sheets.push(Arc::new(gridcraft_model::Sheet::new(name)));
    }
    for sh in &mut wb.sheets {
        Arc::make_mut(sh).default_row_height = 17.0;
    }
    wb.region = region::lookup(&locale());
    DocState::new(wb, None, format!("Book{n}"), Trust::Local)
}

/// A message of the engine without its prefix, in the user's language when that is known.
pub(crate) fn told(e: &EngineError) -> String {
    match e {
        EngineError::Confirm(text) | EngineError::Approve(text) => tr(text).to_owned(),
        e => tr(&e.to_string()).to_owned(),
    }
}

/// Run the commands as one undo step.
pub(crate) fn execute(s: &mut Session, steps: &Steps, overwrite: bool) -> gridcraft_engine::Result<Json> {
    let run = |s: &mut Session, (id, params): &(&'static str, Json)| {
        let mut params = params.clone();
        if overwrite {
            params["overwrite"] = json!(true);
        }
        s.execute(id, params)
    };
    match steps.as_slice() {
        [] => Ok(Json::Null),
        [one] => run(s, one),
        many => s.grouped("Format", |s| many.iter().try_fold(Json::Null, |_, step| run(s, step))),
    }
}

pub(crate) fn run(files: &[PathBuf]) -> Result<()> {
    let win = Window::new(800, 560)?;
    let mut s = Session::new();
    // Without this the session gives every document it runs a command on its own en-US region.
    s.set_system_region(region::lookup(&locale()));
    s.prefs.sheets_in_new_workbook = 3;
    s.prefs.user_name = std::env::var("USER").unwrap_or_default();
    // The session runs commands while no lock on the fonts is held, so this can take it.
    s.text_width = Some(Arc::new(|text, font, _| {
        let face = Type::new(&font.name, font.size * 96.0 / 72.0, font.bold, font.italic);
        fonts().width(face, text) as f32
    }));
    let dir = std::env::current_dir().ok().filter(|d| d.parent().is_some()).or_else(|| std::env::var_os("HOME").map(PathBuf::from));
    let mut app = App {
        s,
        c: Canvas::new(1, 1),
        grid: Grid::new(),
        objects: Objects::default(),
        win,
        keys: shortcuts(),
        popup: None,
        form: None,
        files: None,
        edit: None,
        object: None,
        then: Then::Stay,
        pending: Vec::new(),
        locked: PathBuf::new(),
        lost: String::new(),
        places: HashMap::new(),
        dir: dir.unwrap_or_else(|| "/".into()),
        drag: None,
        click: (0, 0, 0, 0),
        tool: None,
        on_bar: false,
        end_mode: false,
        tab_from: None,
        notice: String::new(),
        touched: true,
        follow: true,
        shown: Shown::default(),
        summed: Selection::default(),
        pointer: (0, 0),
        guided: false,
        first_tab: 0,
        total: "sum",
        hint: (String::new(), String::new()),
        note: None,
        faces: Vec::new(),
        status: Status::default(),
        damage: Vec::new(),
        exposed: true,
        quit: false,
        traces: Traces::default(),
        breaks: false,
        pages: Pages::default(),
        suggest: Suggest::default(),
        grab: None,
        picking: None,
        picked: None,
    };
    app.c.resize(800, 560);
    app.s.add_document(blank(1));
    if !fonts::installed() {
        app.notice = tr("No fonts found. Install font-liberation or font-dejavu.").into();
    }
    for file in files {
        app.open(&std::path::absolute(file).unwrap_or_else(|_| file.clone()), json!({}));
    }
    app.arrange();
    app.win.show()?;
    app.events()
}

impl App {
    fn events(&mut self) -> Result<()> {
        while !self.quit {
            let mut batch = vec![self.win.conn.wait_for_event()?];
            while batch.len() < BATCH
                && let Some(event) = self.win.conn.poll_for_event()?
            {
                batch.push(event);
            }
            for i in 0..batch.len() {
                // Only the newest of several pointer positions matters.
                let stale = matches!((&batch[i], batch.get(i + 1)), (Event::MotionNotify(_), Some(Event::MotionNotify(_))));
                if !stale && !self.event(&batch[i])? {
                    return Ok(());
                }
            }
            self.sync()?;
            self.paint()?;
        }
        Ok(())
    }

    /// Handle one event. False once the window is gone.
    fn event(&mut self, event: &Event) -> Result<bool> {
        match event {
            Event::KeyPress(k) => self.key(k)?,
            Event::ButtonPress(b) => self.press(b)?,
            Event::ButtonRelease(b) if b.detail == 1 => self.release(b.event_x.into(), b.event_y.into())?,
            Event::MotionNotify(m) => self.motion(m.event_x.into(), m.event_y.into(), m.state.contains(KeyButMask::BUTTON1)),
            Event::ConfigureNotify(e) => self.resize(e.width.into(), e.height.into()),
            Event::Expose(e) => {
                self.exposed = true;
                self.mark(R::new(e.x.into(), e.y.into(), e.width.into(), e.height.into()));
            }
            Event::MappingNotify(_) => self.win.remap()?,
            Event::SelectionRequest(e) => self.win.answer(e)?,
            Event::SelectionClear(_) => {
                // Another program copied something, so our copied cells are no longer what pastes.
                self.win.lost_clipboard();
                self.s.clipboard = None;
                self.touched = true;
            }
            Event::SelectionNotify(e) => match self.win.pasted(e) {
                Ok(Some(text)) => self.paste(&text),
                Ok(None) => self.say("The clipboard has no text"),
                Err(e) => self.say(&e.to_string()),
            },
            Event::ClientMessage(e) if self.win.closes(e) => self.act("ui:exit")?,
            Event::DestroyNotify(_) => return Ok(false),
            Event::Error(e) => return Err(format!("X11: {e:?}").into()),
            _ => {}
        }
        Ok(true)
    }

    pub fn mark(&mut self, r: R) {
        let r = r.cut(self.c.bounds());
        if r.empty() {
            return;
        }
        match self.damage.iter_mut().find(|d| !d.cut(r).empty()) {
            Some(d) => *d = d.join(r),
            None => self.damage.push(r),
        }
    }

    pub fn say(&mut self, text: &str) {
        let text = tr(text);
        if let Some(form) = &mut self.form {
            text.clone_into(&mut form.message);
            let r = form.r;
            self.mark(r);
        } else {
            text.clone_into(&mut self.notice);
            self.touched = true;
        }
    }

    fn resize(&mut self, w: i32, h: i32) {
        if (w, h) == (self.c.w, self.c.h) || w < 1 || h < 1 {
            return;
        }
        self.c.resize(w, h);
        if let Some(form) = &mut self.form {
            form.place(R::new(0, 0, w, h));
        }
        if let Some(files) = &mut self.files {
            files.place(R::new(0, 0, w, h));
        }
        self.popup = None;
        self.exposed = true;
        self.arrange();
    }

    /// Draw everything again.
    pub fn arrange(&mut self) {
        self.touched = true;
        self.shown.version = (0, 0);
        self.mark(self.c.bounds());
    }

    // ---- Commands ----

    /// Run a menu, toolbar or key action.
    pub fn act(&mut self, act: &str) -> Result<()> {
        self.close_popup();
        self.touched = true;
        self.notice.clear();
        if self.edit.is_some() && !matches!(act, "ui:function" | "ui:keys" | "ui:about" | "ui:menu" | "ui:tools") && !self.commit() {
            return Ok(());
        }
        if let Some(name) = act.strip_prefix("ui:") {
            return self.ui(name);
        }
        let (id, params) = menu::parse(act);
        self.command(id, params)
    }

    /// Run an engine command and take care of what it asks of the window.
    pub fn command(&mut self, id: &str, params: Json) -> Result<()> {
        self.touched = true;
        match self.s.execute(id, params.clone()) {
            Ok(v) => {
                if matches!(id, "edit.copy" | "edit.cut")
                    && let Some(text) = v["text"].as_str()
                {
                    self.win.offer(text.to_owned())?;
                }
                if id != "edit.copy" {
                    self.follow = true;
                }
            }
            Err(EngineError::Confirm(text)) => {
                let id = gridcraft_engine::find_command(id).map_or("", |c| c.id);
                self.confirm(&text, vec![(id, params)]);
            }
            Err(e) => self.say(&told(&e)),
        }
        self.requests();
        Ok(())
    }

    /// Dialogs and messages the engine asked for.
    pub fn requests(&mut self) {
        for request in self.s.take_ui_requests() {
            match request {
                UiRequest::Dialog(name, _) => match dialogs::build(&mut self.s, &name) {
                    Some(form) => self.show(form),
                    None => self.say("This needs the desktop version of GridCraft"),
                },
                UiRequest::Message(text) => self.say(&text),
                UiRequest::EditCell(text) => self.start_edit(text.as_deref(), false),
                UiRequest::InsertName(_) => {}
                UiRequest::OpenUrl(url) => self.say(&url),
            }
        }
    }

    fn confirm(&mut self, text: &str, steps: Steps) {
        self.ask("confirm", TITLE, &[tr(text).to_owned()], &["OK", "Cancel"]);
        self.pending = steps;
    }

    fn ui(&mut self, name: &str) -> Result<()> {
        match name {
            "new" => {
                let taken = |n: &usize| self.s.documents().iter().any(|d| d.path.is_none() && d.title == format!("Book{n}"));
                let n = (1..).find(|n| !taken(n)).unwrap_or(1);
                self.s.add_document(blank(n));
                self.arrange();
            }
            "open" | "saveAs" | "pdf" | "picture" | "import" => {
                let name = ["open", "saveAs", "pdf", "picture", "import"].into_iter().find(|n| *n == name).unwrap_or("open");
                self.file_dialog(name);
            }
            "save" => self.save(),
            "close" | "exit" => {
                self.then = if name == "exit" { Then::Exit } else { Then::Close };
                self.leave();
            }
            "paste" => return self.paste_cells(),
            "menu" => self.open_menu(0),
            "context" => {
                let at = self.s.active().map(|d| self.grid.cell(d.selection.active)).unwrap_or_default();
                self.context(at.x + 8, at.bottom());
            }
            "tools" => {
                self.on_bar = true;
                self.point_at(Some((0, 0)));
            }
            "freeze" => {
                let frozen = self.s.active().and_then(|d| d.wb.active()).is_some_and(|sh| sh.freeze.is_some());
                let at = self.s.active().map(|d| d.selection.active.a1()).unwrap_or_default();
                return if frozen { self.command("view.unfreezePanes", json!({})) } else { self.command("view.freezePanes", json!({"cell": at})) };
            }
            "automatic" => {
                let manual = self.s.active().is_some_and(|d| d.wb.calc.mode == CalcMode::Manual);
                return self.command("formulas.calculationOptions", json!({"mode": if manual { "automatic" } else { "manual" }}));
            }
            "autoSum" => return self.command("formulas.autoSum", json!({"enter": false})),
            "currency" => {
                let code = self.s.active().map(|d| dialogs::currency(&d.wb, if d.wb.region.tag == "id-ID" { 0 } else { 2 }));
                return self.command("home.numberFormat", json!({"code": code}));
            }
            "painter" => {
                if self.s.format_painter.take().is_none() {
                    return self.command("edit.formatPainter", json!({}));
                }
            }
            "deleteObject" => return self.delete_object(),
            "pick" => self.pick_list(),
            "zoomList" | "fontList" | "sizeList" | "borderList" | "fillList" | "colorList" => self.drop(name),
            "spelling" => self.spelling(),
            "tracePrecedents" => self.trace(true),
            "traceDependents" => self.trace(false),
            "traceError" => self.trace_error(),
            "removeArrows" => self.remove_arrows(),
            "pageBreaks" => {
                self.breaks = !self.breaks;
                self.pages = Pages::default();
                self.arrange();
            }
            "evaluate" | "watch" | "errors" => self.open_review(name),
            "preview" => self.open_preview(1),
            "pivot" | "pivotItems" | "pivotOptions" | "pivotDetails" | "pivotDelete" => return self.pivot_ui(name),
            "chartType" | "chartOptions" | "chartData" | "objectSize" | "shapeText" | "trendline" | "moveChart" => {
                if let Some(form) = self.object.and_then(|o| dialogs::object_form(&self.s, o, name)) {
                    self.show(form);
                }
            }
            _ => {
                if let Some(form) = dialogs::build(&mut self.s, name) {
                    self.show(form);
                }
            }
        }
        Ok(())
    }

    /// The PivotTable menu. Its dialogs are about the report the cursor is in.
    fn pivot_ui(&mut self, name: &str) -> Result<()> {
        let here = dialogs::pivot_here(&self.s);
        match (name, here) {
            ("pivot", None) => self.open_dialog("pivot"),
            ("pivot", Some(_)) => self.open_dialog("pivotFields"),
            (_, None) => self.say("Select a cell in a PivotTable first"),
            ("pivotDetails", Some(pivot)) => return self.command("pivot.showDetails", json!({"pivot": pivot})),
            ("pivotDelete", Some(pivot)) => {
                let text = "Delete this PivotTable and its report?";
                self.confirm(text, vec![("pivot.delete", json!({"pivot": pivot}))]);
            }
            (name, Some(_)) => self.open_dialog(name),
        }
        Ok(())
    }

    fn open_review(&mut self, name: &str) {
        match dialogs::review_form(&mut self.s, name) {
            Ok(form) => self.show(form),
            Err(why) => self.say(&why),
        }
    }

    fn open_preview(&mut self, page: usize) {
        // The window less the dialog's title, count and buttons.
        let room = (400.min(self.c.w - 30), self.c.h - 130);
        match preview::form(&mut self.s, page, room) {
            Ok(form) => self.show(form),
            Err(why) => self.say(&why),
        }
    }

    fn open_dialog(&mut self, name: &str) {
        if let Some(form) = dialogs::build(&mut self.s, name) {
            self.show(form);
        }
    }

    fn paste_cells(&mut self) -> Result<()> {
        if self.s.clipboard.is_some() {
            return self.command("edit.paste", json!({}));
        }
        match self.win.offered().map(str::to_owned) {
            Some(text) => {
                self.paste(&text);
                Ok(())
            }
            None => self.win.ask_clipboard(),
        }
    }

    fn paste(&mut self, text: &str) {
        self.touched = true;
        let line = || text.lines().next().unwrap_or_default();
        if let Some(files) = &mut self.files {
            files.text(text);
            let r = files.r;
            self.mark(r);
        } else if self.form.is_some() {
            for c in line().chars().filter(|c| !c.is_control()) {
                let window = self.c.bounds();
                if let Some(form) = &mut self.form {
                    form.key(0, Some(c), window);
                }
            }
            let r = self.form.as_ref().map(Form::extent).unwrap_or_default();
            self.mark(r);
        } else if let Some(edit) = &mut self.edit {
            edit.insert(text.trim_end_matches(['\r', '\n']).replace('\r', "").as_str());
        } else if let Err(e) = self.command("edit.paste", json!({"text": text})) {
            self.say(&e.to_string());
        }
    }

    // ---- Files ----

    pub fn show(&mut self, mut form: Form) {
        self.hide();
        form.place(self.c.bounds());
        self.mark(form.r);
        self.form = Some(form);
    }

    pub fn hide(&mut self) {
        (self.grab, self.picking) = (None, None);
        if self.picked.take().is_some() {
            self.touched = true;
        }
        if let Some(form) = self.form.take() {
            self.mark(form.extent());
        }
        if let Some(files) = self.files.take() {
            self.mark(files.r);
        }
    }

    /// Say in a box of its own that something did not work.
    pub fn fail(&mut self, text: &str) {
        self.then = Then::Stay;
        let lines = crate::paint::wrap(tr(text), fonts::UI, 400);
        self.ask("message", TITLE, &lines, &["OK"]);
    }

    fn ask(&mut self, name: &'static str, title: &str, lines: &[String], buttons: &[&'static str]) {
        let fields = lines.iter().map(Field::note).collect();
        self.show(Form::new(name, title, fields, buttons));
    }

    fn path(&self) -> Option<PathBuf> {
        self.s.active().and_then(|d| d.path.as_ref()).map(PathBuf::from)
    }

    fn file_dialog(&mut self, name: &'static str) {
        let path = self.path();
        let stem = path.as_deref().and_then(Path::file_stem).map_or_else(|| self.name(), |s| s.to_string_lossy().into_owned());
        let suggested = match name {
            "saveAs" => match path.as_deref().filter(|p| writable(p)).and_then(Path::file_name) {
                Some(n) => n.to_string_lossy().into_owned(),
                None => stem + ".xlsx",
            },
            "pdf" => stem + ".pdf",
            _ => String::new(),
        };
        self.hide();
        let mut files = Files::new(name, &self.dir, &suggested, path.as_deref());
        files.place(self.c.bounds());
        self.mark(files.r);
        self.files = Some(files);
    }

    fn open(&mut self, path: &Path, mut params: Json) {
        let Some(text) = path.to_str() else { return self.fail("That file name is not valid text") };
        params["path"] = json!(text);
        // An untouched new workbook makes way for the opened one.
        let unused =
            self.s.active().filter(|d| self.s.documents().len() == 1 && d.path.is_none() && !d.is_dirty() && d.undo.is_empty()).map(|d| d.uid);
        let read_only = params["readOnly"] == true;
        match self.s.execute("file.open", params) {
            Ok(_) => {
                if let Some(i) = unused.and_then(|uid| self.s.document_index(uid)) {
                    self.s.close_document(i);
                }
                self.hide();
                self.follow = true;
                self.arrange();
                self.requests();
                if read_only {
                    self.say("Opened read-only. Save it under another name.");
                }
            }
            Err(e) => {
                let e = e.to_string();
                if e.contains(io::PASSWORD_REQUIRED) {
                    path.clone_into(&mut self.locked);
                    self.show(Form::new("password", "Password", vec![Field::text("password", "Password", "")], &["OK", "Cancel"]));
                } else if e.contains(io::MODIFY_PASSWORD_REQUIRED) && !read_only {
                    self.open(path, json!({"readOnly": true}));
                } else {
                    self.fail(&e);
                }
            }
        }
    }

    fn save(&mut self) {
        match self.path().filter(|p| writable(p)) {
            Some(path) => self.write("saveAs", &path),
            None => self.file_dialog("saveAs"),
        }
    }

    /// Save or export to `path`, then go on closing if that is why it was saved.
    fn write(&mut self, name: &str, path: &Path) {
        let Some(text) = path.to_str() else { return self.fail("That file name is not valid text") };
        let id = if name == "pdf" { "file.exportPdf" } else { "file.saveAs" };
        let params = json!({"path": text});
        let lost = if name == "pdf" { String::new() } else { losses(&self.s, id, &params) };
        if let Err(e) = self.s.execute(id, params) {
            return self.fail(&told(&e));
        }
        self.hide();
        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let plain = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv") || e.eq_ignore_ascii_case("tsv"));
        let text = if plain { "{0} saved. This file type keeps one sheet's text, not its formats." } else { "{0} saved" };
        self.say(&fill(tr(text), &[&file]));
        if name == "pdf" {
            return;
        }
        // Said once, and before the workbook closes: it still has what the file does not.
        let news = if lost.is_empty() { String::new() } else { format!("{file}: {lost}") };
        if !news.is_empty() && news != self.lost {
            self.fail(&news);
        } else {
            self.finish();
        }
        self.lost = news;
    }

    /// Ask about unsaved changes, or close.
    fn leave(&mut self) {
        let dirty = |d: &DocState| d.is_dirty();
        if self.then == Then::Exit
            && !self.s.active().is_some_and(dirty)
            && let Some(i) = self.s.documents().iter().position(dirty)
        {
            self.s.set_active(i);
            self.arrange();
        }
        if self.s.active().is_some_and(dirty) {
            let lines = [fill(tr("Save the changes to {0}?"), &[&self.name()])];
            self.ask("unsaved", TITLE, &lines, &["Save", "Don't Save", "Cancel"]);
        } else {
            self.finish();
        }
    }

    /// The workbook is safe: do what was waiting for that.
    fn finish(&mut self) {
        match std::mem::take(&mut self.then) {
            Then::Stay => {}
            Then::Close => {
                self.s.close_document(self.s.active_index());
                if self.s.documents().is_empty() {
                    self.s.add_document(blank(1));
                }
                self.arrange();
            }
            Then::Exit if self.s.documents().iter().any(DocState::is_dirty) => {
                self.then = Then::Exit;
                self.leave();
            }
            Then::Exit => self.quit = true,
        }
    }

    pub fn name(&self) -> String {
        self.s.active().map(DocState::display_title).unwrap_or_default()
    }

    fn print(&mut self, form: &Form) -> std::result::Result<(), String> {
        let found = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("lp").is_file()));
        if !found {
            return Err("No lp program. Install cups-client, or use Export PDF".into());
        }
        let copies = form.num("copies")?;
        if !(1.0..=99.0).contains(&copies) {
            return Err(fill(tr("Enter {0} to {1}"), &["1", "99"]));
        }
        let mut what = json!({"sheets": if form.get("sheets") == "Entire Workbook" { "all" } else { "active" }});
        if form.get("sheets") == "Selection" {
            what["range"] = json!(self.s.active().map(|d| d.selection.current().a1()));
        }
        for id in ["from", "to"] {
            if !form.get(id).is_empty() {
                what[id] = json!(form.num(id)?);
            }
        }
        // A new private folder, so nobody can plant a link at the file's name.
        let version = self.s.active().map_or(0, |d| d.revision);
        let dir = std::env::temp_dir().join(format!("gridcraft-lite-{}-{version}", std::process::id()));
        std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
        let file = dir.join("print.pdf");
        let sent = self
            .s
            .run("file.exportPdf", {
                what["path"] = json!(file);
                what
            })
            .and_then(|_| {
                let run = std::process::Command::new("lp").arg("-n").arg(form::number(copies.floor())).arg("--").arg(&file).output();
                let out = run.map_err(|e| e.to_string())?;
                let problem = String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("Printing failed").to_owned();
                if out.status.success() { Ok(()) } else { Err(problem) }
            });
        let _ = std::fs::remove_dir_all(&dir);
        sent
    }

    fn spelling(&mut self) {
        match dialogs::build(&mut self.s, "spelling") {
            Some(form) => {
                let cell = form.get("cell");
                self.show(form);
                if let Err(e) = self.s.execute("selection.set", json!({"range": cell})) {
                    self.say(&told(&e));
                }
            }
            None => {
                self.hide();
                self.say("Spelling check complete");
            }
        }
        self.follow = true;
        self.touched = true;
    }

    // ---- Dialogs ----

    fn reply(&mut self, reply: Reply) -> Result<()> {
        let Some(mut form) = self.form.take() else { return Ok(()) };
        self.mark(form.extent());
        let button = match reply {
            Reply::Stay => {
                self.form = Some(form);
                return Ok(());
            }
            Reply::Press(b) => b,
            Reply::Cancel => {
                self.then = Then::Stay;
                self.touched = true;
                return Ok(());
            }
            Reply::Pick(id) => {
                self.picked(&mut form, id);
                self.form = Some(form);
                return Ok(());
            }
            // A double click or Enter in these lists picks the item; no button is meant.
            Reply::Open(id) if matches!(form.name, "pivotFields" | "pivotItems" | "scenarios") => {
                if form.name == "pivotItems" {
                    dialogs::toggle_item(&mut form, false);
                } else {
                    self.picked(&mut form, id);
                }
                self.form = Some(form);
                return Ok(());
            }
            Reply::Open(_) => 0,
        };
        self.touched = true;
        self.answer(form, button);
        Ok(())
    }

    /// A list took a new value: fill the fields that go with it.
    fn picked(&mut self, form: &mut Form, id: &str) {
        let value = form.get(id);
        match (form.name, id) {
            ("pivotFields", "list") => dialogs::pivot_picked(&mut self.s, form),
            ("pivotItems", "field") => dialogs::filter_picked(&mut self.s, form),
            ("pivotItems", _) => {}
            ("scenarios", "list") => dialogs::scenario_picked(&mut self.s, form),
            ("function", "kind") => {
                let names = dialogs::functions(&mut self.s, &value);
                if let Some(f) = form.field("function") {
                    f.list.items = names;
                    (f.list.sel, f.list.top) = (Some(0), 0);
                }
                dialogs::describe(&mut self.s, form);
            }
            ("function", _) => dialogs::describe(&mut self.s, form),
            (name, "list") => {
                let target = match name {
                    "goto" => "reference",
                    "zoom" => "percent",
                    "name" => "name",
                    _ => "word",
                };
                let refers = self.s.active().and_then(|d| d.wb.name(&value, d.sheet_index()).map(|n| n.formula.clone()));
                if let Some(f) = form.field(target) {
                    f.set(value);
                }
                if let (Some(f), Some(text)) = (form.field("refers"), refers) {
                    f.set(if text.starts_with('=') { text } else { format!("={text}") });
                }
            }
            _ => {}
        }
    }

    /// Do what a dialog's button says. The dialog stays open when that fails.
    fn answer(&mut self, form: Form, button: usize) {
        match (form.name, button) {
            ("message", _) => {}
            ("confirm", _) => {
                let steps = std::mem::take(&mut self.pending);
                if button == 0 {
                    self.run_steps(&steps, true);
                }
            }
            ("unsaved", 0) => self.save(),
            ("unsaved", 1) => {
                // Give up this workbook, then look at the others.
                if let Some(d) = self.s.active_mut() {
                    d.saved = d.wb.clone();
                }
                self.finish();
            }
            ("print", 0) => {
                let sent = self.print(&form);
                match sent {
                    Ok(()) => self.say("Sent to the printer"),
                    Err(e) => self.keep(form, &e),
                }
            }
            ("password", 0) => {
                let path = std::mem::take(&mut self.locked);
                self.open(&path, json!({"password": form.get("password")}));
            }
            ("pivotItems", 1 | 2) => {
                let mut form = form;
                dialogs::toggle_item(&mut form, button == 2);
                self.keep(form, "");
            }
            ("preview", 0 | 1) => {
                let page: usize = form.get("page").parse().unwrap_or(1);
                self.open_preview(if button == 0 { page.saturating_sub(1) } else { page + 1 });
            }
            ("preview", 2) => self.open_dialog("print"),
            ("errors", 0 | 1) => {
                let chosen = form.fields.iter().find(|f| f.id == "list").and_then(|f| f.list.sel);
                if let Some(cell) = chosen.and_then(|i| dialogs::references(&mut self.s, "errors").into_iter().nth(i)) {
                    if let Err(e) = self.command("edit.goTo", json!({"reference": cell})) {
                        self.say(&e.to_string());
                    }
                    if button == 1 {
                        // The arrows belong to the sheet that now shows.
                        if let Err(e) = self.sync() {
                            return self.say(&e.to_string());
                        }
                        self.trace_error();
                    }
                }
            }
            ("solver", 0) => match dialogs::solve(&mut self.s, &form) {
                Ok(lines) => {
                    self.follow = true;
                    self.ask("message", "Solver", &lines, &["OK"]);
                    self.requests();
                }
                Err(e) => self.keep(form, &e),
            },
            ("function", 0) => self.insert_function(&form.get("function")),
            ("find", 0) | ("replace", 0..=2) => self.find(form, button),
            ("filterTop" | "filterCustom", 0) => {
                let criterion = dialogs::filter(&form);
                match criterion {
                    Ok(params) => self.filter(params),
                    Err(e) => self.keep(form, &e),
                }
            }
            ("spelling", 0..=2) => {
                if let Err(e) = execute(&mut self.s, &dialogs::respell(&form, button), false) {
                    return self.keep(form, &told(&e));
                }
                self.spelling();
            }
            (name, b) if b == last(name) => self.then = Then::Stay,
            _ => self.submit(form, button),
        }
    }

    /// Put a dialog back with a message.
    fn keep(&mut self, form: Form, text: &str) {
        self.mark(form.r);
        self.form = Some(form);
        self.say(text);
    }

    fn submit(&mut self, form: Form, button: usize) {
        let steps = match dialogs::submit(&mut self.s, &form, button, self.object) {
            Ok(steps) => steps,
            Err(e) => return self.keep(form, &e),
        };
        match execute(&mut self.s, &steps, false) {
            Ok(_) => {
                self.follow = true;
                match form.name {
                    "symbol" => self.form = Some(form),
                    "shape" | "chart" => self.select_newest(),
                    // Stay open to go on with the next field or scenario.
                    "pivotFields" => self.open_dialog(form.name),
                    "scenarios" if button < 3 => self.open_dialog(form.name),
                    "watch" => self.open_review(form.name),
                    _ => {}
                }
            }
            Err(EngineError::Confirm(text)) => self.confirm(&text, steps),
            Err(e) => self.keep(form, &told(&e)),
        }
        self.requests();
    }

    pub fn run_steps(&mut self, steps: &Steps, overwrite: bool) {
        if let Err(e) = execute(&mut self.s, steps, overwrite) {
            self.fail(&told(&e));
        }
        self.requests();
        self.follow = true;
    }

    fn find(&mut self, form: Form, button: usize) {
        let within = if form.get("within") == "Workbook" { "workbook" } else { "sheet" };
        // Spaces count here, so read the fields as typed.
        let raw = |id: &str| form.fields.iter().find(|f| f.id == id).map(|f| f.text.clone()).unwrap_or_default();
        let mut params = json!({"what": raw("text"), "matchCase": form.on("case"), "wholeCell": form.on("whole"), "within": within});
        if raw("text").is_empty() {
            return self.keep(form, "Type the text to find");
        }
        let mut replaced = None;
        if button > 0 {
            params["with"] = json!(raw("with"));
            params["all"] = json!(button == 2);
            match self.s.execute("edit.replace", params.clone()) {
                Ok(v) => replaced = v["replaced"].as_u64(),
                Err(e) => return self.keep(form, &told(&e)),
            }
        }
        self.follow = true;
        let text = match (button, replaced) {
            (2, Some(n)) => fill(tr("{0} replaced"), &[&n.to_string()]),
            _ => match self.s.execute("edit.find", params) {
                Ok(v) => fill(tr("{0} found"), &[&v["count"].to_string()]),
                Err(_) => tr("The text was not found").to_owned(),
            },
        };
        self.keep(form, &text);
        self.dodge();
    }

    /// Move the dialog off the cell that was found.
    fn dodge(&mut self) {
        let Some(d) = self.s.active() else { return };
        let (cell, area) = (self.grid.cell(d.selection.active), self.grid.area);
        let Some(form) = &mut self.form else { return };
        let old = form.r;
        if !form.r.cut(cell).empty() {
            form.place(self.c.bounds());
            let low = cell.y + cell.h / 2 > area.y + area.h / 2;
            form.shift_to(if low { area.y } else { area.bottom() - old.h });
            let new = form.r;
            self.mark(old);
            self.mark(new);
        }
    }

    /// What a key or click did to the file dialog.
    fn choose_file(&mut self, chosen: Chosen) {
        let Some(name) = self.files.as_ref().map(|f| f.name) else { return };
        let path = match chosen {
            Chosen::Nothing => return self.mark(self.files.as_ref().map(|f| f.r).unwrap_or_default()),
            Chosen::Cancel => {
                self.then = Then::Stay;
                return self.hide();
            }
            Chosen::File(path) => path,
        };
        self.hide();
        self.touched = true;
        if let Some(dir) = path.parent() {
            self.dir = dir.to_path_buf();
        }
        match name {
            "open" => self.open(&path, json!({})),
            "saveAs" | "pdf" => self.write(name, &path),
            "import" => {
                let at = self.s.active().map(|d| d.selection.active.a1()).unwrap_or_default();
                if let Err(e) = self.command("data.fromTextCsv", json!({"path": path, "at": at})) {
                    self.fail(&e.to_string());
                }
            }
            _ => match self.s.execute("insert.picture", json!({"path": path})) {
                Ok(_) => self.select_newest(),
                Err(e) => self.fail(&told(&e)),
            },
        }
    }

    // ---- Keyboard ----

    fn key(&mut self, event: &KeyPressEvent) -> Result<()> {
        let (sym, base) = self.win.keysym(event);
        let (sym, base) = (off_keypad(sym), if (0xffaa..=0xffb9).contains(&sym) { sym } else { off_keypad(base) });
        let held = |m: KeyButMask| event.state.contains(m);
        let (ctrl, alt, shift) = (held(KeyButMask::CONTROL), held(KeyButMask::MOD1), held(KeyButMask::SHIFT));
        let typed = printable(sym).filter(|_| !ctrl && !alt);
        let mods = if shift { SHIFT } else { 0 } | if ctrl { CTRL } else { 0 } | if alt { ALT } else { 0 };
        if self.popup.is_some() {
            return self.popup_key(base, typed.or_else(|| printable(base)));
        }
        if self.form.is_some() || self.files.is_some() {
            return self.dialog_key(sym, base, mods, typed);
        }
        if self.on_bar && !ctrl && !alt {
            return self.bar_key(base);
        }
        self.touched = true;
        self.note = None;
        if alt
            && !ctrl
            && let Some(i) = printable(base).and_then(|c| menu::access(menu::MENUS.iter().map(|m| tr(m.title)), c))
        {
            self.open_menu(i);
            return Ok(());
        }
        self.notice.clear();
        if self.edit.is_some() {
            if mods & (CTRL | ALT | SHIFT) == 0 && self.names_key(base) {
                return Ok(());
            }
            return self.edit_key(base, mods, typed);
        }
        if self.cell_key(base, mods, typed)? {
            return Ok(());
        }
        let act = key_name(base).and_then(|name| self.keys.get(&(mods, name))).cloned();
        match act {
            Some(act) => self.act(&act),
            None => Ok(()),
        }
    }

    fn dialog_key(&mut self, sym: u32, base: u32, mods: u8, typed: Option<char>) -> Result<()> {
        let held = mods & (CTRL | ALT) != 0;
        if mods & CTRL != 0 && printable(base) == Some('v') {
            return match self.win.offered().map(str::to_owned) {
                Some(text) => {
                    self.paste(&text);
                    Ok(())
                }
                None => self.win.ask_clipboard(),
            };
        }
        if let Some(files) = &mut self.files {
            let chosen = files.key(sym, held);
            self.choose_file(chosen);
            return Ok(());
        }
        let window = self.c.bounds();
        let Some(form) = &mut self.form else { return Ok(()) };
        let before = form.extent();
        if held {
            if mods & CTRL != 0 && matches!(base, form::TAB | form::PAGE_DOWN | form::PAGE_UP) {
                form.next_tab(mods & SHIFT != 0 || base == form::PAGE_UP);
                self.mark(before);
            }
            return Ok(());
        }
        let key = if base == form::TAB && mods & SHIFT != 0 { form::BACKTAB } else { sym };
        let reply = form.key(key, typed, window);
        self.mark(before);
        self.reply(reply)
    }

    // ---- Pointer ----

    fn press(&mut self, b: &ButtonPressEvent) -> Result<()> {
        let (x, y) = (i32::from(b.event_x), i32::from(b.event_y));
        let held = |m: KeyButMask| b.state.contains(m);
        if matches!(b.detail, 4 | 5) {
            self.wheel(x, y, if b.detail == 4 { -1 } else { 1 }, held(KeyButMask::CONTROL), held(KeyButMask::SHIFT));
            return Ok(());
        }
        if !matches!(b.detail, 1 | 3) {
            return Ok(());
        }
        let (time, px, py, n) = self.click;
        let again = b.detail == 1 && b.time.wrapping_sub(time) < DOUBLE_CLICK_MS && (x - px).abs() < 4 && (y - py).abs() < 4;
        let double = again && n == 1;
        self.click = (b.time, x, y, if double { 2 } else { 1 });
        if self.popup.is_some() {
            return self.popup_press(x, y);
        }
        if let Some(files) = &mut self.files {
            let chosen = files.press(x, y, double);
            self.choose_file(chosen);
            return Ok(());
        }
        let window = self.c.bounds();
        if b.detail == 1 && self.pick_cell(x, y) {
            return Ok(());
        }
        if let Some(form) = &mut self.form {
            if b.detail == 1 && form.on_title(x, y) {
                self.grab = Some((x - form.r.x, y - form.r.y));
                return Ok(());
            }
            let before = form.extent();
            let reply = if form.press_tab(&self.c, x, y) { Reply::Stay } else { form.press(x, y, double, window) };
            self.mark(before);
            return self.reply(reply);
        }
        self.on_bar = false;
        self.notice.clear();
        self.touched = true;
        self.tab_from = None;
        self.note = None;
        if b.detail == 1 && self.press_name(x, y) {
            return Ok(());
        }
        if b.detail == 3 {
            self.right_click(x, y);
            Ok(())
        } else if self.grid.area.has(x, y) {
            self.click_grid(x, y, double, (held(KeyButMask::SHIFT), held(KeyButMask::CONTROL)))
        } else {
            self.click_chrome(x, y, double)
        }
    }

    fn wheel(&mut self, x: i32, y: i32, by: i32, ctrl: bool, across: bool) {
        if let Some(files) = &mut self.files {
            files.wheel(by > 0);
            let r = files.r;
            return self.mark(r);
        }
        match (&mut self.popup, &mut self.form) {
            (Some(Popup::List { list, .. }), _) => {
                list.scroll(by as isize * 3);
                let r = list.r;
                self.mark(r);
            }
            (Some(_), _) => {}
            (None, Some(form)) => {
                form.wheel(x, y, by as isize * 3);
                let r = form.extent();
                self.mark(r);
            }
            _ if ctrl => {
                let zoom = self.s.active().and_then(|d| d.wb.active()).map_or(100, |sh| i32::from(sh.zoom));
                let percent = (zoom / 10 * 10 - by * 10).clamp(20, 400);
                let _ = self.s.execute("view.zoom", json!({"percent": percent}));
                self.touched = true;
            }
            _ if across => self.scroll(0, i64::from(by)),
            _ => self.scroll(i64::from(by) * 3, 0),
        }
    }

    fn release(&mut self, x: i32, y: i32) -> Result<()> {
        if self.grab.take().is_some() || self.picking.take().is_some() {
            return Ok(());
        }
        if let Some(drag) = self.drag.take() {
            self.touched = true;
            return self.drop_drag(drag, x, y);
        }
        if self.popup.is_some() {
            return self.popup_release(x, y);
        }
        if let Some(files) = &mut self.files {
            let chosen = files.release(x, y);
            self.choose_file(chosen);
            return Ok(());
        }
        if self.form.is_some() {
            let before = self.form.as_ref().map_or(R::default(), Form::extent);
            let reply = self.form.as_mut().map_or(Reply::Stay, |f| f.release(x, y));
            let after = self.form.as_ref().map_or(before, Form::extent);
            self.mark(before.join(after));
            return self.reply(reply);
        }
        Ok(())
    }

    fn motion(&mut self, x: i32, y: i32, dragged: bool) {
        if let (Some((dx, dy)), Some(form)) = (self.grab, &mut self.form) {
            let before = form.extent();
            form.move_to(x - dx, y - dy, self.c.bounds());
            let after = form.extent();
            return self.mark(before.join(after));
        }
        if self.picking.is_some() {
            return self.pick_to(x, y);
        }
        if self.drag.is_some() {
            return self.drag_to(x, y);
        }
        if self.popup.is_some() {
            return self.popup_motion(x, y, dragged);
        }
        if let Some(files) = &mut self.files {
            if dragged {
                files.motion(x, y);
                let r = files.r;
                self.mark(r);
            }
        } else if let Some(form) = &mut self.form {
            if form.motion(x, y, dragged) {
                let r = form.extent();
                self.mark(r);
            }
        } else if !self.on_bar {
            let over = self.tool_at(x, y);
            self.point_at(over);
            self.hover(x, y);
        }
    }
}

/// The button that closes a dialog without doing anything.
fn last(name: &str) -> usize {
    match name {
        "replace" | "spelling" | "pivotFields" | "pivotItems" | "preview" => 3,
        "evaluate" => 0,
        "scenarios" => 4,
        "advancedFilter" | "watch" | "errors" | "trendline" => 2,
        "comment" | "link" | "conditional" | "validation" | "name" | "unsaved" => 2,
        _ => 1,
    }
}

/// What a save leaves out, as a sentence; empty when nothing.
fn losses(s: &Session, id: &str, params: &Json) -> String {
    let losses = gridcraft_engine::cmd::file::save_losses(s, id, params);
    if losses.left_out().is_empty() {
        return losses.messages().join(" ");
    }
    let parts: Vec<&str> = losses.left_out().iter().map(|p| tr(p)).collect();
    fill(tr("An .ods file cannot keep these yet: {0}. Save as .xlsx to keep them."), &[&parts.join(", ")])
}

/// The engine can write this kind of file.
fn writable(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("xlsm") || dialogs::SAVES.iter().any(|s| s.eq_ignore_ascii_case(e)))
}

#[cfg(test)]
mod tests {
    use super::{ALT, CTRL, blank, shortcut, shortcuts};
    use gridcraft_engine::Session;
    use serde_json::json;

    #[test]
    fn shortcuts_split_around_the_plus_key() {
        assert_eq!(shortcut("Cmd+Alt+="), (CTRL | ALT, "=".into()));
        assert_eq!(shortcut("Ctrl++"), (CTRL, "+".into()));
    }

    #[test]
    fn every_key_leads_to_something_that_exists() {
        for act in shortcuts().values().filter(|a| !a.starts_with("ui:")) {
            assert!(gridcraft_engine::find_command(act).is_some(), "{act}");
        }
    }

    #[test]
    fn a_new_workbook_keeps_its_font_and_rows_in_a_file() {
        let mut s = Session::new();
        s.add_document(blank(1));
        s.execute("cell.set", json!({"cell": "B2", "input": "Surat"})).expect("a value");
        let path = std::env::temp_dir().join(format!("gridcraft-lite-{}.xlsx", std::process::id()));
        s.execute("file.saveAs", json!({"path": path})).expect("saved");
        s.execute("file.open", json!({"path": path})).expect("opened");
        std::fs::remove_file(path).expect("removed");
        let d = s.active().expect("a workbook");
        let sh = d.wb.active().expect("a sheet");
        assert_eq!(d.wb.sheets.len(), 3);
        assert_eq!((d.wb.styles.get(sh.style_id(gridcraft_core::CellRef::new(5, 5))).font.name.as_str(), sh.default_row_height), ("Arial", 17.0));
    }
}
