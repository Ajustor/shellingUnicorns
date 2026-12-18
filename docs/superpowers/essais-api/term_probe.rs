use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term, TermDamage, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Processor, StdSyncHandler};

#[derive(Clone, Default)]
pub struct Listener(pub Arc<Mutex<Vec<String>>>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let s = match &event {
            Event::PtyWrite(text) => format!("PtyWrite({text:?})"),
            Event::Title(t) => format!("Title({t})"),
            Event::ResetTitle => "ResetTitle".into(),
            Event::ChildExit(status) => format!("ChildExit({:?})", status.code()),
            Event::Wakeup => "Wakeup".into(),
            Event::Bell => "Bell".into(),
            other => format!("{other:?}"),
        };
        if let Ok(mut v) = self.0.lock() {
            v.push(s);
        }
    }
}

/// Our own Dimensions impl (TermSize lives in term::test, avoid it).
pub struct Size {
    pub cols: usize,
    pub rows: usize,
}
impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

pub fn run() {
    let listener = Listener::default();
    let config = Config { scrolling_history: 10_000, ..Config::default() };
    let term = Term::new(config, &Size { cols: 20, rows: 5 }, listener.clone());
    let term = Arc::new(FairMutex::new(term));
    let mut parser: Processor<StdSyncHandler> = Processor::new();

    {
        let mut t = term.lock();
        // title, colors, bold, wide char, combining mark, DSR CPR request, DA, bell
        let bytes = "\x1b]0;hello title\x07\x1b[1;31mAB\x1b[0m \x1b[38;2;1;2;3m\x1b[48;5;200mC\x1b[0m 漢e\u{301}\x1b[6n\x1b[c\x07\r\n\x1b[?1h\x1b[5 q";
        parser.advance(&mut *t, bytes.as_bytes());
        println!("sync timeout pending: {:?}", parser.sync_timeout().sync_timeout());
    }

    let mut t = term.lock();
    let content = t.renderable_content();
    println!(
        "cursor {:?} shape {:?} display_offset {} mode APP_CURSOR={} SHOW_CURSOR={}",
        content.cursor.point,
        content.cursor.shape,
        content.display_offset,
        content.mode.contains(TermMode::APP_CURSOR),
        content.mode.contains(TermMode::SHOW_CURSOR)
    );
    let _ = CursorShape::Beam;
    for indexed in content.display_iter {
        let point: Point = indexed.point;
        let cell = &indexed.cell; // &Cell
        if point.line != Line(0) || point.column >= Column(12) {
            continue;
        }
        let zw: Option<&[char]> = cell.zerowidth();
        println!(
            "  {:?} c={:?} fg={:?} bg={:?} flags={:?} wide={} spacer={} zw={:?}",
            point.column,
            cell.c,
            cell.fg,
            cell.bg,
            cell.flags,
            cell.flags.contains(Flags::WIDE_CHAR),
            cell.flags.contains(Flags::WIDE_CHAR_SPACER),
            zw
        );
    }
    let style = t.cursor_style();
    println!("cursor_style shape={:?} blinking={}", style.shape, style.blinking);
    match &t.colors()[NamedColor::Foreground] {
        c => println!("colors[Foreground] (None = use theme) = {c:?}"),
    }
    let _ = Color::Named(NamedColor::DimRed);
    match t.damage() {
        TermDamage::Full => println!("damage: Full"),
        TermDamage::Partial(it) => {
            for d in it {
                println!("damage line {} {}..={}", d.line, d.left, d.right);
            }
        }
    }
    t.reset_damage();
    t.resize(Size { cols: 30, rows: 8 });
    t.scroll_display(Scroll::Delta(3));
    t.scroll_display(Scroll::Bottom);
    println!("grid {}x{} history {}", t.columns(), t.screen_lines(), t.grid().history_size());
    drop(t);
    println!("events: {:?}", listener.0.lock().map(|v| v.clone()).unwrap_or_default());
}

pub fn sync_probe() {
    let mut t = Term::new(Config::default(), &Size { cols: 10, rows: 2 }, Listener::default());
    let mut p: Processor = Processor::new();
    p.advance(&mut t, b"\x1b[?2026hXYZ");
    let row: String = t.renderable_content().display_iter.take(3).map(|c| c.cell.c).collect();
    println!("during BSU: row0={row:?} timeout={:?}", p.sync_timeout().sync_timeout().map(|i| i.saturating_duration_since(std::time::Instant::now())));
    p.stop_sync(&mut t);
    let row: String = t.renderable_content().display_iter.take(3).map(|c| c.cell.c).collect();
    println!("after stop_sync: row0={row:?}");
}
