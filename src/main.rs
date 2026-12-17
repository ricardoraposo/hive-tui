mod answer;
mod api;
mod app;
mod blocks;
mod caret;
mod paths;
mod prs;
mod worktrees;
mod render;
mod commands;
mod history;
mod images;
mod tree;
mod select;
mod newchat;
mod places;
mod leader;
mod links;
mod mcp;
mod paste;
mod search;
mod seat;
mod shell;
mod side;
mod transcript;
mod ui;
mod views;

use app::{App, Msg};
use ratatui::crossterm::event::{self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, KeyEventKind, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags};
use ratatui::crossterm::execute;
use std::io::{Write, stdout};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const SEATS_EVERY: Duration = Duration::from_millis(1200);
const LAYOUT_EVERY: Duration = Duration::from_secs(5);
const LIMITS_EVERY: Duration = Duration::from_secs(120);
const PRS_EVERY: Duration = Duration::from_secs(30);

fn watch_prs(tx: mpsc::Sender<Msg>) {
    let mut stamp: Option<String> = None;
    loop {
        let got = prs::fetch(stamp.as_deref());
        if let Ok(Some((_, s))) = &got {
            stamp = Some(s.clone());
        }
        let msg = match got {
            Ok(Some((list, _))) => Some(Msg::Prs(Ok(list))),
            Ok(None) => None,
            Err(e) => Some(Msg::Prs(Err(e))),
        };
        if let Some(msg) = msg
            && tx.send(msg).is_err()
        {
            return;
        }
        thread::sleep(PRS_EVERY);
    }
}

fn watch_limits(tx: mpsc::Sender<Msg>) {
    let socket = paths::hive_socket();
    loop {
        let limits = api::get(&socket, "/api/limits").unwrap_or_default();
        if tx.send(Msg::Limits(limits)).is_err() {
            return;
        }
        thread::sleep(LIMITS_EVERY);
    }
}

fn watch(tx: mpsc::Sender<Msg>, wake: Arc<AtomicBool>) {
    let socket = paths::hive_socket();
    let mut layout_at: Option<Instant> = None;
    loop {
        let (seats, brief) = match api::fetch_hive(&socket) {
            Ok((seats, brief)) => (Ok(seats), Some(brief)),
            Err(e) => (Err(e), None),
        };
        if tx.send(Msg::Seats(seats)).is_err() {
            return;
        }
        if let Some(brief) = brief
            && tx.send(Msg::WorktreeBrief(brief)).is_err()
        {
            return;
        }
        if layout_at.is_none_or(|at| at.elapsed() >= LAYOUT_EVERY) {
            layout_at = Some(Instant::now());
            if tx.send(Msg::Layout(blocks::read())).is_err() {
                return;
            }
        }
        let started = Instant::now();
        while started.elapsed() < SEATS_EVERY {
            if wake.swap(false, Ordering::Relaxed) {
                layout_at = None;
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

fn dump() -> Result<(), String> {
    let seats = api::fetch_seats(&paths::hive_socket())?;
    let mut app = App::new();
    app.on_msg(Msg::Seats(Ok(seats)));
    app.on_msg(Msg::Layout(blocks::read()));
    for row in &app.rows {
        match row {
            app::Row::Header { label, current, .. } => println!("\n{}{}", label.to_uppercase(), if *current { "  (on screen)" } else { "" }),
            app::Row::Settled { count, .. } => println!("  {count} settled"),
            app::Row::Seat(name) => {
                let s = app.seat(name).cloned().unwrap_or_default();
                println!("  {:<10} {:<40} {} · {}", s.state, s.label(), s.agent, s.model);
            }
        }
    }
    Ok(())
}

fn main() {
    if std::env::args().any(|a| a == "--list") {
        if let Err(e) = dump() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    let (tx, rx) = mpsc::channel();
    let wake = Arc::new(AtomicBool::new(false));
    {
        let wake = wake.clone();
        let tx = tx.clone();
        thread::spawn(move || watch(tx, wake));
    }
    {
        let tx = tx.clone();
        thread::spawn(move || watch_limits(tx));
    }
    {
        let tx = tx.clone();
        thread::spawn(move || watch_prs(tx));
    }
    let mut terminal = ratatui::init();
    let _ = execute!(stdout(), EnableBracketedPaste, EnableMouseCapture, PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES));
    let _ = stdout().write_all(b"\x1b[>4;2m");
    let _ = stdout().flush();
    let mut app = App::new();
    app.tx = Some(tx);
    if let Ok((w, _)) = ratatui::crossterm::terminal::size() {
        app.set_width(w);
    }
    app.images = images::Images::detect();
    if app.images.on() {
        app.say(format!("images on: {}", app.images.kind), false);
    }
    let mut keylog = std::env::var_os("HIVE_TUI_KEYLOG").and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok());
    let result = (|| -> std::io::Result<()> {
        loop {
            while let Ok(msg) = rx.try_recv() {
                app.on_msg(msg);
            }
            if let Ok((w, _)) = ratatui::crossterm::terminal::size() {
                app.set_width(w);
            }
            app.on_tick();
            terminal.draw(|f| ui::draw(f, &mut app))?;
            if std::mem::take(&mut app.links_dirty) {
                let _ = links::emit(&mut stdout(), &app.links);
            }
            if event::poll(Duration::from_millis(100))? {
                loop {
                    let got = event::read()?;
                    if let Some(log) = keylog.as_mut() {
                        let _ = writeln!(log, "{got:?}");
                    }
                    match got {
                        Event::Key(key) if key.kind != KeyEventKind::Release => app.on_key(key),
                        Event::Paste(text) => app.on_paste(text),
                        Event::Mouse(m) => app.on_mouse(m),
                        Event::Resize(w, _) => app.set_width(w),
                        _ => {}
                    }
                    if app.quit || !event::poll(Duration::ZERO)? {
                        break;
                    }
                }
            }
            if app.refresh {
                app.refresh = false;
                wake.store(true, Ordering::Relaxed);
            }
            if app.quit {
                return Ok(());
            }
        }
    })();
    let _ = stdout().write_all(b"\x1b[>4m");
    let _ = execute!(stdout(), PopKeyboardEnhancementFlags, DisableMouseCapture, DisableBracketedPaste);
    ratatui::restore();
    if let Err(e) = result {
        eprintln!("{e}");
    }
}
