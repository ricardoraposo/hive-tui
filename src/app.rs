use crate::api::Seat;
use crate::blocks::Layout;
use crate::caret;
use crate::commands::{self, Outcome, Picker};
use crate::seat;
use crate::shell;
use crate::transcript::{Item, shell_item};
use crate::transcript::Transcript;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use ratatui::text::Line;
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    Rail,
    Chat,
    Input,
    Answer,
    Filter,
    Pick,
    Queue,
    Command,
    NewChat,
}

pub const COMMANDS: [(&str, &str); 28] = [
    ("q", "close the hive tui (also :q! :qa :wq :x, or ZZ)"),
    ("new", "new chat panel: :new [prompt]"),
    ("history", "closed chats, to open again: :history [words]"),
    ("close", "close the chat in focus, like the app's close (:close! skips the question)"),
    ("block", "go to a block: :block 2"),
    ("move", "move the chat in focus to a block: :move 2 · next · prev · new"),
    ("usage", "usage and limits"),
    ("providers", "providers"),
    ("prs", "pull requests the hive watches"),
    ("worktrees", "worktrees on this machine, to sweep the idle ones"),
    ("chats", "back to the chats"),
    ("mode", "mid-turn messages: :mode smart | queue | steer"),
    ("model", "model of the chat in focus: :model sonnet"),
    ("effort", "effort of the chat in focus: :effort high"),
    ("account", "login of the chat in focus"),
    ("compact", "compact the chat in focus"),
    ("fresh", "fresh conversation in the chat in focus"),
    ("context", "context of the chat in focus"),
    ("mcp", "MCP servers of the chat in focus"),
    ("agents", "agents of the chat in focus"),
    ("stop", "stop the turn of the chat in focus"),
    ("queue", "the queue of the chat in focus"),
    ("zoom", "full screen for this chat, again to go back"),
    ("list", "hide or show the list of chats"),
    ("mini", "minimize or expand the list"),
    ("tools", "show or fold tool calls"),
    ("find", "find a chat: :find backoffice"),
    ("help", "all keys"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Chats,
    Usage,
    Providers,
    Prs,
    Worktrees,
}

#[derive(Clone, Debug)]
pub enum Row {
    Header { label: String, current: bool, block: bool },
    Seat(String),
    Settled { parent: String, count: usize, open: bool, depth: usize },
}

pub enum Msg {
    Seats(Result<Vec<Seat>, String>),
    Layout(Option<Layout>),
    Done { name: String, outcome: Outcome, restore: Option<String> },
    Limits(serde_json::Value),
    Usage(Result<serde_json::Value, String>),
    Providers(Result<serde_json::Value, String>),
    Prs(Result<Vec<crate::prs::Pr>, String>),
    WorktreeBrief(Option<crate::worktrees::Brief>),
    Worktrees(Result<crate::worktrees::Report, String>),
    Swept(Result<crate::worktrees::Swept, String>),
    TreeGone(Result<(), String>),
    Updated(Result<String, String>),
    Image(String, Result<image::DynamicImage, String>),
    Spawned(Result<String, String>),
    Agents(Result<Vec<crate::newchat::Agent>, String>),
    Models(String, Result<Vec<crate::newchat::Model>, String>),
    BlockSize(usize),
    History(Result<Vec<crate::history::Entry>, String>),
    McpList(String, Result<Vec<crate::mcp::Server>, String>),
    McpLogin(String, Result<serde_json::Value, String>),
    McpRedirect(String, Result<(), String>),
    McpBack(String, String, bool, Option<Vec<crate::mcp::Server>>),
    Deep(String, std::collections::HashMap<String, String>),
    Context(String, usize, Option<f64>),
}

pub struct ContextUse {
    pub pct: Option<f64>,
    pub turns: usize,
    pub at: Instant,
}

pub use crate::answer::Answering;

pub struct Viewer {
    pub paths: Vec<String>,
    pub at: usize,
}

#[derive(Default)]
pub struct LineCache {
    pub key: (String, u64, u16, bool, u64, u16),
    pub lines: Vec<Line<'static>>,
    pub placed: Vec<(usize, u16, String)>,
}

pub struct App {
    pub seats: Vec<Seat>,
    pub layout: Option<Layout>,
    pub error: Option<String>,
    pub rows: Vec<Row>,
    pub selected: Option<String>,
    pub transcripts: HashMap<String, Transcript>,
    pub focus: Focus,
    pub drafts: HashMap<String, String>,
    pub tails: HashMap<String, usize>,
    pub filter: String,
    pub scrolls: HashMap<String, usize>,
    pub zoom: bool,
    pub side_at: usize,
    pub side_hits: Vec<(ratatui::layout::Rect, usize)>,
    pub rail: bool,
    pub rail_mini: bool,
    pub show_tools: bool,
    pub help: bool,
    pub status: Option<(String, Instant, bool)>,
    pub toast: Option<(String, String, Instant)>,
    pub answering: Answering,
    pub tick: u64,
    pub quit: bool,
    pub armed_stop: Option<Instant>,
    pub command: String,
    pub command_history: Vec<String>,
    pub command_back: usize,
    pub command_from: Option<Focus>,
    pub back_to_input: bool,
    pub pending_z: bool,
    pub leader: Option<String>,
    pub closing: Option<String>,
    pub views: HashMap<String, crate::select::PaneView>,
    pub selection: Option<crate::select::Selection>,
    pub viewer: Option<Viewer>,
    pub cleared_at: Option<Instant>,
    pub rail_hits: Vec<(ratatui::layout::Rect, String)>,
    pub links: Vec<crate::links::Link>,
    pub links_print: u64,
    pub links_dirty: bool,
    pub pressed_link: Option<String>,
    pub history: Option<crate::history::History>,
    pub mcp: Option<crate::mcp::Panel>,
    pub context: HashMap<String, ContextUse>,
    pub context_asking: std::collections::HashSet<String>,
    pub depth: HashMap<String, usize>,
    pub settled_open: std::collections::HashSet<String>,
    pub awaiting: Option<(std::collections::HashSet<String>, String, Instant, String)>,
    pub new_chat: Option<crate::newchat::NewChat>,
    pub places: crate::places::Places,
    pub block_size: usize,
    pub term_width: u16,
    pub caches: HashMap<String, LineCache>,
    pub totals: HashMap<String, usize>,
    pub attached: HashMap<String, Vec<String>>,
    pub in_flight: HashMap<String, Vec<String>>,
    pub images: crate::images::Images,
    pub loaded: bool,
    pub refresh: bool,
    pub touched: bool,
    pub tx: Option<Sender<Msg>>,
    pub busy: HashMap<String, String>,
    pub picker: Option<Picker>,
    pub suggest_at: usize,
    pub view: View,
    pub limits: Option<serde_json::Value>,
    pub usage: Option<serde_json::Value>,
    pub usage_at: Option<Instant>,
    pub providers: Option<serde_json::Value>,
    pub prs: Option<Vec<crate::prs::Pr>>,
    pub pr_at: usize,
    pub wt_brief: Option<crate::worktrees::Brief>,
    pub wt: Option<crate::worktrees::Report>,
    pub wt_pick: String,
    pub wt_hours: u64,
    pub wt_ask: Option<crate::worktrees::Ask>,
    pub wt_busy: Option<String>,
    pub wt_asked: Option<Instant>,
    pub wt_loading: bool,
    pub provider_at: usize,
    pub updating: Option<String>,
    pub armed_update: Option<Instant>,
    pub follow_up: String,
    pub follow_up_set: bool,
    pub queue_at: usize,
    pub idle_queue: HashMap<String, Instant>,
}

pub fn state_rank(seat: &Seat) -> u8 {
    if seat.needs_you() {
        return 0;
    }
    match seat.state.as_str() {
        "answered" => 1,
        "working" => 2,
        "done" => 3,
        "ready" => 4,
        "stalled" => 5,
        _ => 6,
    }
}

impl App {
    pub fn new() -> Self {
        App {
            seats: Vec::new(),
            layout: None,
            error: None,
            rows: Vec::new(),
            selected: None,
            transcripts: HashMap::new(),
            focus: Focus::Chat,
            drafts: HashMap::new(),
            tails: HashMap::new(),
            filter: String::new(),
            scrolls: HashMap::new(),
            zoom: false,
            side_at: 0,
            side_hits: Vec::new(),
            rail: true,
            rail_mini: false,
            show_tools: true,
            help: false,
            status: None,
            toast: None,
            answering: Answering::default(),
            tick: 0,
            quit: false,
            armed_stop: None,
            command: String::new(),
            command_history: Vec::new(),
            command_back: 0,
            command_from: None,
            back_to_input: false,
            pending_z: false,
            leader: None,
            closing: None,
            views: HashMap::new(),
            selection: None,
            viewer: None,
            cleared_at: None,
            rail_hits: Vec::new(),
            links: Vec::new(),
            links_print: 0,
            links_dirty: false,
            pressed_link: None,
            history: None,
            mcp: None,
            context: HashMap::new(),
            context_asking: std::collections::HashSet::new(),
            depth: HashMap::new(),
            settled_open: std::collections::HashSet::new(),
            awaiting: None,
            new_chat: None,
            places: crate::places::Places::load(),
            block_size: 4,
            term_width: 0,
            caches: HashMap::new(),
            totals: HashMap::new(),
            attached: HashMap::new(),
            in_flight: HashMap::new(),
            images: crate::images::Images::off(),
            loaded: false,
            refresh: false,
            touched: false,
            tx: None,
            busy: HashMap::new(),
            picker: None,
            suggest_at: 0,
            view: View::Chats,
            limits: None,
            usage: None,
            usage_at: None,
            providers: None,
            prs: None,
            pr_at: 0,
            wt_brief: None,
            wt: None,
            wt_pick: String::new(),
            wt_hours: 1,
            wt_ask: None,
            wt_busy: None,
            wt_asked: None,
            wt_loading: false,
            provider_at: 0,
            updating: None,
            armed_update: None,
            follow_up: "smart".into(),
            follow_up_set: false,
            queue_at: 0,
            idle_queue: HashMap::new(),
        }
    }

    pub fn seat(&self, name: &str) -> Option<&Seat> {
        self.seats.iter().find(|s| s.name == name)
    }

    pub fn say(&mut self, text: impl Into<String>, error: bool) {
        self.status = Some((text.into(), Instant::now(), error));
    }

    pub fn on_msg(&mut self, msg: Msg) {
        match msg {
            Msg::Seats(Ok(seats)) => {
                self.seats = seats;
                self.error = None;
                self.loaded = true;
                if !self.seats.is_empty() {
                    let alive = self.seats.iter().map(|s| s.name.clone()).collect();
                    let gui = self.layout.as_ref().map(|l| l.blocks.clone()).unwrap_or_default();
                    self.places.prune(&alive, &gui);
                }
                self.rebuild();
                self.find_born();
            }
            Msg::Spawned(Ok(name)) => {
                if let Some(a) = self.awaiting.as_mut() {
                    a.1 = name.clone();
                }
                self.say(format!("opening {name}…"), false);
                self.find_born();
            }
            Msg::Spawned(Err(e)) => {
                self.awaiting = None;
                if let Some(h) = self.history.as_mut() {
                    h.reviving = false;
                    h.error = Some(format!("could not reopen it: {e}"));
                    return;
                }
                if let Some(nc) = self.new_chat.as_mut() {
                    nc.sending = false;
                }
                self.say(format!("the new chat did not open: {e}"), true);
            }
            Msg::Agents(agents) => {
                let prefer = self.selected.as_ref().and_then(|n| self.seat(n)).map(|s| s.agent.clone()).unwrap_or_default();
                if let Some(nc) = self.new_chat.as_mut() {
                    nc.set_agents(agents, &prefer);
                    if let Some(id) = nc.agent_id() {
                        if !nc.models.contains_key(&id) {
                            self.fetch_models(id);
                        }
                    }
                }
            }
            Msg::Models(agent, models) => {
                if let Some(nc) = self.new_chat.as_mut() {
                    nc.set_models(agent, models);
                }
            }
            Msg::BlockSize(n) => self.block_size = n,
            Msg::Context(name, turns, pct) => {
                self.context_asking.remove(&name);
                self.context.insert(name, ContextUse { pct, turns, at: Instant::now() });
            }
            Msg::History(found) => {
                if let Some(h) = self.history.as_mut() {
                    h.loading = false;
                    match found {
                        Ok(entries) => h.entries = entries,
                        Err(e) => h.error = Some(e),
                    }
                }
            }
            Msg::McpList(seat, found) => {
                if let Some(p) = self.mcp.as_mut().filter(|p| p.seat == seat) {
                    p.loading = false;
                    match found {
                        Ok(list) => {
                            p.servers = list;
                            p.cursor = p.cursor.min(p.servers.len().saturating_sub(1));
                        }
                        Err(e) => p.note = Some((e, true)),
                    }
                }
            }
            Msg::McpLogin(server, job) => self.on_mcp_login(server, job),
            Msg::McpRedirect(server, done) => {
                if let Some(l) = self.mcp.as_mut().and_then(|p| p.login.as_mut()).filter(|l| l.server == server) {
                    l.sending = false;
                    match done {
                        Ok(()) => l.said = "finishing the login…".into(),
                        Err(e) => l.said = format!("the url did not go through: {e}"),
                    }
                }
            }
            Msg::McpBack(seat, said, bad, list) => {
                if let Some(p) = self.mcp.as_mut().filter(|p| p.seat == seat) {
                    p.login = None;
                    p.note = Some((said, bad));
                    if let Some(list) = list {
                        p.servers = list;
                    }
                }
            }
            Msg::Deep(asked, found) => {
                if let Some(h) = self.history.as_mut() {
                    h.got_deep(asked, found);
                }
            }
            Msg::Seats(Err(e)) => {
                self.error = Some(e);
                self.loaded = true;
            }
            Msg::Done { name, outcome, restore } => self.done(name, outcome, restore),
            Msg::Limits(limits) => self.limits = Some(limits),
            Msg::Image(path, result) => self.images.loaded(path, result),
            Msg::Usage(Ok(usage)) => {
                self.usage = Some(usage);
                self.usage_at = Some(Instant::now());
            }
            Msg::Usage(Err(e)) => self.say(format!("usage: {e}"), true),
            Msg::Providers(Ok(p)) => self.providers = Some(p),
            Msg::Providers(Err(e)) => self.say(format!("providers: {e}"), true),
            Msg::Prs(Ok(list)) => {
                self.pr_at = self.pr_at.min(list.len().saturating_sub(1));
                self.prs = Some(list);
            }
            Msg::Prs(Err(e)) if self.view == View::Prs => self.say(format!("pull requests: {e}"), true),
            Msg::Prs(Err(_)) => {}
            Msg::WorktreeBrief(brief) => self.wt_brief = brief,
            Msg::Worktrees(got) => {
                self.wt_loading = false;
                match got {
                    Ok(report) => {
                        let list = crate::worktrees::ordered(&report.trees);
                        if !list.iter().any(|t| t.path == self.wt_pick) {
                            self.wt_pick = list.first().map(|t| t.path.clone()).unwrap_or_default();
                        }
                        self.wt = Some(report);
                    }
                    Err(e) if self.view == View::Worktrees => self.say(format!("worktrees: {e}"), true),
                    Err(_) => {}
                }
            }
            Msg::Swept(result) => {
                self.wt_busy = None;
                match result {
                    Ok(s) if s.removed == 0 && s.kept == 0 => self.say("nothing to sweep", false),
                    Ok(s) => {
                        let kept = if s.kept > 0 { format!(" · {} kept", s.kept) } else { String::new() };
                        let gone = if s.removed == 1 { "1 worktree".to_string() } else { format!("{} worktrees", s.removed) };
                        self.say(format!("swept {gone} · freed {}{kept}", crate::worktrees::size(s.freed)), false);
                    }
                    Err(e) => self.say(format!("sweep: {e}"), true),
                }
                self.fetch_worktrees(true);
            }
            Msg::TreeGone(result) => {
                self.wt_busy = None;
                match result {
                    Ok(()) => self.say("worktree deleted · the branch stays", false),
                    Err(e) => self.say(format!("delete: {e}"), true),
                }
                self.fetch_worktrees(true);
            }
            Msg::Updated(result) => {
                self.updating = None;
                match result {
                    Ok(text) => self.say(text, false),
                    Err(e) => self.say(e, true),
                }
                self.fetch_providers(false);
            }
            Msg::Layout(layout) => {
                if !self.follow_up_set {
                    if let Some(mode) = layout.as_ref().and_then(|l| l.follow_up.clone()) {
                        self.follow_up = mode;
                    }
                }
                self.layout = layout;
                self.rebuild();
                if !self.touched {
                    let first = self.seat_names().first().cloned();
                    self.switch_to(first);
                }
            }
        }
    }

    pub fn on_tick(&mut self) {
        self.tick = self.tick.wrapping_add(1);
        self.tick_worktrees();
        self.tick_mcp();
        if let Some(asked) = self.history.as_mut().and_then(|h| h.deep_now()) {
            self.spawn_fetch(move || {
                let found = crate::history::deep(&asked);
                Msg::Deep(asked, found)
            });
        }
        if self.toast.as_ref().is_some_and(|(_, _, at)| at.elapsed() > Duration::from_millis(1800)) {
            self.toast = None;
        }
        for t in self.transcripts.values_mut() {
            t.poll();
        }
        let names: Vec<String> = self.transcripts.keys().cloned().collect();
        for name in names {
            let busy = self.seat(&name).is_some_and(|s| s.working());
            let Some(t) = self.transcripts.get_mut(&name) else { continue };
            if t.queued.is_empty() || t.held || busy || !t.live.is_empty() {
                self.idle_queue.remove(&name);
                continue;
            }
            let since = *self.idle_queue.entry(name.clone()).or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_secs(6) {
                t.forget_queue();
                self.idle_queue.remove(&name);
            }
        }
        self.ask_context();
        if self.focus == Focus::Queue && self.transcript().is_none_or(|t| t.queued.is_empty()) {
            self.leave_aside();
        }
        if self.status.as_ref().is_some_and(|(_, at, _)| at.elapsed() > Duration::from_secs(5)) {
            self.status = None;
        }
        if self.armed_stop.is_some_and(|at| at.elapsed() > Duration::from_secs(2)) {
            self.armed_stop = None;
        }
        if self.focus == Focus::Answer && self.pending_questions() == 0 {
            self.leave_aside();
        }
    }

    fn leave_aside(&mut self) {
        self.focus = if std::mem::take(&mut self.back_to_input) { Focus::Input } else { Focus::Chat };
    }

    pub fn aside_waiting(&self) -> String {
        let asked = if self.pending_questions() > 0 { " · ? alt+a answers" } else { "" };
        let queued = if self.transcript().is_some_and(|t| !t.queued.is_empty()) { " · alt+q queue" } else { "" };
        format!("{asked}{queued}")
    }

    fn aside_from_input(&mut self, to: Focus) {
        match to {
            Focus::Answer if self.pending_questions() == 0 => return self.say("no question waiting in this chat", false),
            Focus::Queue if self.transcript().is_none_or(|t| t.queued.is_empty()) => return self.say("nothing waiting in this chat's queue", false),
            Focus::Queue => self.queue_at = 0,
            _ => {}
        }
        self.back_to_input = true;
        self.focus = to;
    }

    fn matches(&self, seat: &Seat) -> bool {
        let q = self.filter.to_lowercase();
        q.is_empty()
            || seat.name.to_lowercase().contains(&q)
            || seat.title.to_lowercase().contains(&q)
            || seat.repo.to_lowercase().contains(&q)
    }

    pub fn rail_is_mini(&self) -> bool {
        self.rail_mini && self.focus != Focus::Filter && self.filter.is_empty()
    }

    pub fn block_cap(&self) -> Option<usize> {
        crate::places::block_capacity(self.term_width, self.rail, self.rail_is_mini())
    }

    fn block_capacity(&self) -> usize {
        self.block_cap().unwrap_or(self.block_size)
    }

    pub fn set_width(&mut self, width: u16) {
        let before = self.block_cap();
        self.term_width = width;
        if self.block_cap() != before {
            self.rebuild();
        }
    }

    fn toggle_rail(&mut self) {
        let before = self.block_cap();
        self.rail = !self.rail;
        if !self.rail && self.focus == Focus::Rail {
            self.focus = Focus::Chat;
        }
        if self.block_cap() != before {
            self.rebuild();
        }
    }

    fn toggle_rail_mini(&mut self) {
        let before = self.block_cap();
        if !self.rail {
            self.rail = true;
            self.rail_mini = true;
        } else {
            self.rail_mini = !self.rail_mini;
        }
        if self.block_cap() != before {
            self.rebuild();
        }
    }

    pub fn rebuild(&mut self) {
        let mut rows = Vec::new();
        let mut by_state: Vec<&Seat> = self.seats.iter().collect();
        by_state.sort_by(|a, b| state_rank(a).cmp(&state_rank(b)).then(a.name.cmp(&b.name)));
        if !self.filter.is_empty() {
            rows.push(Row::Header { label: format!("matching “{}”", self.filter), current: false, block: false });
            rows.extend(by_state.iter().filter(|s| self.matches(s)).map(|s| Row::Seat(s.name.clone())));
        } else if let Some(layout) = self.layout.as_ref().filter(|l| !l.blocks.is_empty() || !self.places.list.is_empty() || !self.places.moves.is_empty()) {
            let blocks = self.blocks_now();
            let tree = crate::tree::build(&blocks, &self.seats, layout.current, &self.settled_open, self.selected.as_deref());
            self.depth = tree.depth;
            self.rows = tree.rows;
            return self.after_rows();
        } else {
            let groups: [(&str, fn(&Seat) -> bool); 3] = [
                ("needs you", |s| s.needs_you()),
                ("working", |s| !s.needs_you() && s.working()),
                ("resting", |s| !s.needs_you() && !s.working()),
            ];
            for (label, test) in groups {
                let here: Vec<&&Seat> = by_state.iter().filter(|s| test(s)).collect();
                if here.is_empty() {
                    continue;
                }
                rows.push(Row::Header { label: label.into(), current: false, block: false });
                rows.extend(here.iter().map(|s| Row::Seat(s.name.clone())));
            }
        }
        self.depth.clear();
        self.rows = rows;
        self.after_rows();
    }

    fn after_rows(&mut self) {
        let names = self.seat_names();
        let keep = self.selected.as_ref().is_some_and(|n| names.contains(n));
        if !keep {
            let first = names.first().cloned();
            if self.filter.is_empty() || first.is_some() {
                self.switch_to(first);
            }
        } else {
            self.sync_panes();
        }
    }

    pub fn seat_names(&self) -> Vec<String> {
        self.rows
            .iter()
            .filter_map(|r| match r {
                Row::Seat(n) => Some(n.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn transcript(&self) -> Option<&Transcript> {
        self.selected.as_ref().and_then(|n| self.transcripts.get(n))
    }

    pub fn scroll_of(&self, name: &str) -> usize {
        self.scrolls.get(name).copied().unwrap_or(0)
    }

    pub fn panes(&self) -> Vec<String> {
        let Some(selected) = self.selected.clone() else { return Vec::new() };
        if self.zoom || !self.filter.is_empty() {
            return vec![selected];
        }
        let mut group: Vec<String> = Vec::new();
        let mut in_block = false;
        for row in &self.rows {
            match row {
                Row::Header { block, .. } => {
                    if group.contains(&selected) {
                        break;
                    }
                    group.clear();
                    in_block = *block;
                }
                Row::Seat(n) => group.push(n.clone()),
                Row::Settled { .. } => {}
            }
        }
        if !in_block || !group.contains(&selected) {
            return vec![selected];
        }
        let deep = |n: &String| self.depth.get(n).copied().unwrap_or(0) > 0;
        let mut out: Vec<String> = group.iter().filter(|n| !deep(n)).cloned().collect();
        if deep(&selected) {
            out.push(selected);
        }
        out
    }

    fn sync_panes(&mut self) {
        let panes = self.panes();
        self.transcripts.retain(|n, _| panes.contains(n));
        self.caches.retain(|n, _| panes.contains(n));
        for name in panes {
            if !self.transcripts.contains_key(&name) {
                let t = Transcript::open(&name);
                self.transcripts.insert(name, t);
            }
        }
    }

    fn switch_to(&mut self, name: Option<String>) {
        if name == self.selected && name.as_ref().is_none_or(|n| self.transcripts.contains_key(n)) {
            return;
        }
        self.selected = name;
        self.answering = Answering::default();
        self.back_to_input = false;
        self.sync_panes();
        if self.focus == Focus::Answer {
            self.focus = Focus::Chat;
        }
    }

    fn step_pane(&mut self, delta: isize, wrap: bool) {
        let panes = self.panes();
        let at = self.selected.as_ref().and_then(|s| panes.iter().position(|n| n == s)).unwrap_or(0) as isize;
        let next = at + delta;
        if next < 0 && !wrap {
            self.focus = Focus::Chat;
            self.step_block(-1);
            if let Some(last) = self.panes().last().cloned() {
                self.switch_to(Some(last));
            }
            return;
        }
        if next >= panes.len() as isize && !wrap {
            self.focus = Focus::Chat;
            return self.step_block(1);
        }
        let next = next.rem_euclid(panes.len().max(1) as isize) as usize;
        if let Some(name) = panes.get(next).cloned() {
            self.switch_to(Some(name));
        }
    }

    fn step(&mut self, delta: isize) {
        let names = self.seat_names();
        if names.is_empty() {
            return;
        }
        let at = self.selected.as_ref().and_then(|s| names.iter().position(|n| n == s)).unwrap_or(0) as isize;
        let next = (at + delta).rem_euclid(names.len() as isize) as usize;
        self.switch_to(Some(names[next].clone()));
    }

    fn block_starts(&self) -> Vec<usize> {
        let names = self.seat_names();
        let mut starts = Vec::new();
        let mut seen = 0;
        let mut header_open = false;
        for row in &self.rows {
            match row {
                Row::Header { .. } => header_open = true,
                Row::Settled { .. } => {}
                Row::Seat(_) => {
                    if header_open {
                        starts.push(seen);
                        header_open = false;
                    }
                    seen += 1;
                }
            }
        }
        starts.retain(|&i| i < names.len());
        starts
    }

    fn jump_block(&mut self, index: usize) {
        let starts = self.block_starts();
        if let Some(&at) = starts.get(index) {
            let names = self.seat_names();
            self.switch_to(Some(names[at].clone()));
        }
    }

    fn family(&self) -> (Option<String>, Vec<String>) {
        let names = self.seat_names();
        let deep = |n: &String| self.depth.get(n).copied().unwrap_or(0);
        let Some(at) = self.selected.as_ref().and_then(|s| names.iter().position(|n| n == s)) else { return (None, Vec::new()) };
        let root = (0..=at).rev().find(|&i| deep(&names[i]) == 0).unwrap_or(at);
        let mut out = vec![names[root].clone()];
        out.extend(names.iter().skip(root + 1).take_while(|n| deep(n) > 0).cloned());
        (Some(names[root].clone()), out)
    }

    fn step_family(&mut self, delta: isize) {
        let (_, family) = self.family();
        if family.len() < 2 {
            return self.say("this chat has no sub chats open", false);
        }
        let at = self.selected.as_ref().and_then(|s| family.iter().position(|n| n == s)).unwrap_or(0) as isize;
        let next = (at + delta).rem_euclid(family.len() as isize) as usize;
        self.switch_to(Some(family[next].clone()));
        self.focus = Focus::Chat;
    }

    fn toggle_settled(&mut self) {
        let (Some(root), _) = self.family() else { return };
        if !self.settled_open.remove(&root) {
            self.settled_open.insert(root);
        }
        self.rebuild();
    }

    fn step_block(&mut self, delta: isize) {
        let starts = self.block_starts();
        if starts.is_empty() {
            return;
        }
        let names = self.seat_names();
        let at = self.selected.as_ref().and_then(|s| names.iter().position(|n| n == s)).unwrap_or(0);
        let current = starts.iter().rposition(|&s| s <= at).unwrap_or(0) as isize;
        let next = (current + delta).rem_euclid(starts.len() as isize) as usize;
        self.switch_to(Some(names[starts[next]].clone()));
    }

    pub fn blocks_now(&self) -> Vec<crate::blocks::Block> {
        let blocks = self.placed();
        match self.block_cap() {
            Some(cap) => crate::places::reflow(blocks, &self.alive(), cap),
            None => blocks,
        }
    }

    fn placed(&self) -> Vec<crate::blocks::Block> {
        let gui = self.layout.as_ref().map(|l| l.blocks.clone()).unwrap_or_default();
        let mut blocks = self.places.apply(&gui);
        let alive = self.alive();
        let mut loose: Vec<&str> = self
            .seats
            .iter()
            .filter(|s| !blocks.iter().any(|b| b.keys.contains(&s.name)))
            .filter(|s| s.by.is_empty() || s.by == s.name || !alive.contains(&s.by))
            .map(|s| s.name.as_str())
            .collect();
        loose.sort();
        for name in loose {
            crate::places::put_in(&mut blocks, name, crate::places::LOOSE_BLOCK);
        }
        blocks
    }

    fn alive(&self) -> std::collections::HashSet<String> {
        self.seats.iter().map(|s| s.name.clone()).collect()
    }

    pub fn block_seats(&self, id: &str) -> Vec<String> {
        let alive = self.alive();
        self.blocks_now().into_iter().find(|b| b.id == id).map(|b| b.keys.into_iter().filter(|k| alive.contains(k)).collect()).unwrap_or_default()
    }

    fn fetch_models(&self, agent: String) {
        self.spawn_fetch(move || {
            let models = crate::newchat::fetch_models(&agent);
            Msg::Models(agent, models)
        });
    }

    fn target_for_new(&self) -> (String, usize) {
        let blocks = self.blocks_now();
        let from = self
            .selected
            .as_ref()
            .and_then(|n| blocks.iter().position(|b| b.keys.contains(n)))
            .or(self.layout.as_ref().and_then(|l| l.current))
            .unwrap_or(0);
        crate::places::target_for(&blocks, &self.alive(), from, self.block_capacity())
    }

    fn open_new_chat(&mut self, prompt: String) {
        let (target, number) = self.target_for_new();
        self.new_chat = Some(crate::newchat::NewChat::new(prompt, target, number));
        self.view = View::Chats;
        self.help = false;
        self.focus = Focus::NewChat;
        self.spawn_fetch(|| Msg::Agents(crate::newchat::fetch_agents()));
        self.spawn_fetch(|| match crate::newchat::fetch_block_size() {
            Some(n) => Msg::BlockSize(n),
            None => Msg::BlockSize(4),
        });
    }

    fn ask_context(&mut self) {
        for name in self.panes() {
            if self.context_asking.contains(&name) {
                continue;
            }
            let Some(seat) = self.seat(&name).cloned() else { continue };
            if seat.working() {
                continue;
            }
            let turns = self.transcripts.get(&name).map(|t| t.items.iter().filter(|i| matches!(i, crate::transcript::Item::TurnEnd { .. })).count()).unwrap_or(0);
            let stale = match self.context.get(&name) {
                None => true,
                Some(c) => c.turns != turns || c.at.elapsed() > Duration::from_secs(120),
            };
            if !stale {
                continue;
            }
            self.context_asking.insert(name.clone());
            let place = seat.place.clone();
            self.spawn_fetch(move || {
                let pct = crate::seat::control(&name, &place, "context", serde_json::Value::Null)
                    .ok()
                    .and_then(|d| d.get("percentage").and_then(serde_json::Value::as_f64));
                Msg::Context(name, turns, pct)
            });
        }
    }

    fn move_chat(&mut self, arg: &str) {
        use crate::places::{block_id, fresh_id, shown_index, shown_number};
        let Some(name) = self.selected.clone() else { return self.say("no chat in focus", true) };
        let blocks = self.blocks_now();
        let alive = self.alive();
        let root = self.family().0.unwrap_or_else(|| name.clone());
        let here = blocks.iter().position(|b| b.keys.contains(&name)).or_else(|| blocks.iter().position(|b| b.keys.contains(&root)));
        let others = |i: usize| blocks[i].keys.iter().any(|k| alive.contains(k) && *k != name);
        let count = blocks.iter().filter(|b| b.keys.iter().any(|k| alive.contains(k))).count();
        let limit = self.block_cap();
        let has_room = |i: usize| limit.is_none_or(|cap| blocks[i].keys.iter().filter(|k| alive.contains(*k)).count() < cap);
        let target = match arg {
            "next" | ">" | "+" => match (here.map_or(0, |h| h + 1)..blocks.len()).find(|&i| others(i) && has_room(i)) {
                Some(i) => block_id(&blocks, i),
                None if here.is_some_and(|h| !others(h)) => {
                    let msg = if (here.map_or(0, |h| h + 1)..blocks.len()).any(others) {
                        "later blocks are full at this width"
                    } else {
                        "this chat is already alone in the last block"
                    };
                    return self.say(msg, false);
                }
                None => fresh_id(),
            },
            "prev" | "previous" | "<" | "-" => match here.and_then(|h| (0..h).rev().find(|&i| others(i))) {
                Some(i) if !has_room(i) => return self.say(format!("block {} is full at this width", shown_number(&blocks, &alive, i)), false),
                Some(i) => block_id(&blocks, i),
                None => return self.say("there is no block before this one", false),
            },
            "new" => fresh_id(),
            n => match n.parse::<usize>().ok().map(|n| (n, shown_index(&blocks, &alive, n))) {
                Some((_, Some(i))) if here == Some(i) && blocks[i].keys.contains(&name) => {
                    return self.say(format!("this chat is already in block {n}"), false);
                }
                Some((n, Some(i))) if !has_room(i) => return self.say(format!("block {n} is full at this width"), false),
                Some((_, Some(i))) => block_id(&blocks, i),
                Some((n, None)) if n == count + 1 => fresh_id(),
                _ => return self.say("which block? :move 2 · next · prev · new", true),
            },
        };
        self.places.move_to(&name, &target);
        self.rebuild();
        let now = self.blocks_now();
        let number = now.iter().position(|b| b.keys.contains(&name)).map(|i| shown_number(&now, &self.alive(), i)).unwrap_or(0);
        self.say(format!("moved to block {number}"), false);
    }

    fn shift_chat(&mut self, delta: isize) {
        use crate::places::{shift, shown_number, Shift};
        let Some(name) = self.selected.clone() else { return self.say("no chat in focus", true) };
        let placed = self.placed();
        let alive = self.alive();
        let key = if placed.iter().any(|b| b.keys.contains(&name)) { name.clone() } else { self.family().0.unwrap_or_else(|| name.clone()) };
        let block_of = |app: &Self| {
            let now = app.blocks_now();
            now.iter().position(|b| b.keys.contains(&key)).map(|i| shown_number(&now, &alive, i))
        };
        let before = block_of(self);
        match shift(&placed, &alive, self.block_cap(), &key, delta) {
            Shift::Edge if delta < 0 => return self.say("this chat is already the first one", false),
            Shift::Edge => return self.say("this chat is already the last one", false),
            Shift::Swapped(blocks) | Shift::NewBlock(blocks) => self.places.arrange(blocks),
        }
        self.rebuild();
        self.switch_to(Some(name));
        let after = block_of(self);
        if after != before {
            self.say(format!("moved to block {}", after.unwrap_or(0)), false);
        }
    }

    fn target_block(&self) -> String {
        self.target_for_new().0
    }

    fn open_mcp(&mut self) {
        let Some(name) = self.selected.clone() else { return self.say("no chat in focus", true) };
        let place = self.seat(&name).map(|s| s.place.clone()).unwrap_or_default();
        self.help = false;
        self.leader = None;
        self.view = View::Chats;
        self.mcp = Some(crate::mcp::Panel::new(&name, &place));
        self.load_mcp();
    }

    fn load_mcp(&mut self) {
        let Some(p) = self.mcp.as_mut() else { return };
        p.loading = true;
        let (seat, place) = (p.seat.clone(), p.place.clone());
        self.spawn_fetch(move || {
            let found = crate::mcp::list(&seat, &place);
            Msg::McpList(seat, found)
        });
    }

    fn key_mcp(&mut self, key: KeyEvent, ctrl: bool) {
        let Some(p) = self.mcp.as_mut() else { return };
        if let Some(l) = p.login.as_mut() {
            match key.code {
                KeyCode::Esc => {
                    p.login = None;
                    p.note = Some(("login left behind; enter starts it again".into(), false));
                }
                KeyCode::Enter if !l.redirect.trim().is_empty() && !l.sending => {
                    l.sending = true;
                    l.said = "sending the url…".into();
                    let (seat, server, url) = (p.seat.clone(), l.server.clone(), l.redirect.trim().to_string());
                    self.spawn_fetch(move || {
                        let done = crate::mcp::redirect(&seat, &server, &url);
                        Msg::McpRedirect(server, done)
                    });
                }
                KeyCode::Char('o') if l.redirect.is_empty() && !l.url.is_empty() => {
                    let url = l.url.clone();
                    self.open_link(&url);
                }
                KeyCode::Backspace => {
                    l.redirect.pop();
                }
                KeyCode::Char('u') if ctrl => l.redirect.clear(),
                KeyCode::Char(c) if !ctrl => l.redirect.push(c),
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.mcp = None,
            KeyCode::Char('c') if ctrl => self.mcp = None,
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => p.step(1),
            KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => p.step(-1),
            KeyCode::Char('n') if ctrl => p.step(1),
            KeyCode::Char('p') if ctrl => p.step(-1),
            KeyCode::Char('r') if ctrl => {
                p.note = None;
                self.load_mcp();
            }
            KeyCode::Char('r') => {
                let Some(server) = p.current().map(|s| s.name.clone()) else { return };
                p.note = Some((format!("reconnecting {server}…"), false));
                let (seat, place) = (p.seat.clone(), p.place.clone());
                self.spawn_fetch(move || {
                    let (said, bad, list) = crate::mcp::reconnect(&seat, &place, &server);
                    Msg::McpBack(seat, said, bad, list)
                });
            }
            KeyCode::Enter | KeyCode::Char('a') => {
                let Some(server) = p.current().cloned() else { return };
                if server.status != "needs-auth" && key.code == KeyCode::Enter {
                    p.note = Some((format!("{} is {} · r reconnects it", server.name, crate::mcp::status_words(&server.status)), false));
                    return;
                }
                p.note = None;
                p.login = Some(crate::mcp::Login::new(&server.name));
                let (seat, place, name) = (p.seat.clone(), p.place.clone(), server.name.clone());
                self.spawn_fetch(move || {
                    let job = crate::mcp::start(&seat, &name, &place);
                    Msg::McpLogin(name, job)
                });
            }
            _ => {}
        }
    }

    fn tick_mcp(&mut self) {
        let Some(p) = self.mcp.as_mut() else { return };
        let Some(l) = p.login.as_mut() else { return };
        if l.started.elapsed() > crate::mcp::LOGIN_WAIT {
            let server = l.server.clone();
            p.login = None;
            p.note = Some((format!("the login to {server} timed out"), true));
            return;
        }
        if l.asked.is_none() || !l.due() {
            return;
        }
        l.polling = true;
        l.asked = Some(Instant::now());
        let (seat, server) = (p.seat.clone(), l.server.clone());
        self.spawn_fetch(move || {
            let job = crate::mcp::poll(&seat, &server);
            Msg::McpLogin(server, job)
        });
    }

    fn on_mcp_login(&mut self, server: String, job: Result<serde_json::Value, String>) {
        let Some(p) = self.mcp.as_mut() else { return };
        let Some(l) = p.login.as_mut().filter(|l| l.server == server) else { return };
        l.polling = false;
        if l.asked.is_none() {
            l.asked = Some(Instant::now());
        }
        let job = match job {
            Ok(job) => job,
            Err(e) => {
                p.login = None;
                p.note = Some((format!("the login did not start: {e}"), true));
                return;
            }
        };
        let text = |k: &str| job.get(k).and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let url = text("url");
        let mut open = None;
        if !url.is_empty() && l.url.is_empty() {
            l.url = url.clone();
            l.said = "finish the login in the browser".into();
            if !l.opened {
                l.opened = true;
                open = Some(url);
            }
        }
        match text("state").as_str() {
            "done" => {
                l.said = "reconnecting…".into();
                l.sending = true;
                let (seat, place) = (p.seat.clone(), p.place.clone());
                self.spawn_fetch(move || {
                    let (said, bad, list) = crate::mcp::reconnect(&seat, &place, &server);
                    Msg::McpBack(seat, said, bad, list)
                });
            }
            "failed" => {
                let why = text("error");
                p.login = None;
                p.note = Some((if why.is_empty() { "the login did not go through".into() } else { why }, true));
            }
            _ => {}
        }
        if let Some(url) = open {
            self.open_link(&url);
        }
    }

    fn open_history(&mut self) {
        self.help = false;
        self.leader = None;
        self.history = Some(crate::history::History { loading: true, ..Default::default() });
        self.spawn_fetch(|| Msg::History(crate::history::fetch()));
    }

    fn key_history(&mut self, key: KeyEvent, ctrl: bool) {
        let alive = self.alive();
        let Some(h) = self.history.as_mut() else { return };
        if h.reviving {
            if key.code == KeyCode::Esc || (ctrl && key.code == KeyCode::Char('c')) {
                self.awaiting = None;
                self.history = None;
            }
            return;
        }
        match key.code {
            KeyCode::Esc => self.history = None,
            KeyCode::Char('c') if ctrl => {
                if h.query.is_empty() {
                    self.history = None;
                } else {
                    h.clear();
                }
            }
            KeyCode::Char('u') if ctrl => h.clear(),
            KeyCode::Down | KeyCode::Tab => h.step(1),
            KeyCode::Up | KeyCode::BackTab => h.step(-1),
            KeyCode::Char('n') | KeyCode::Char('j') if ctrl => h.step(1),
            KeyCode::Char('p') | KeyCode::Char('k') if ctrl => h.step(-1),
            KeyCode::PageDown => h.step(10),
            KeyCode::PageUp => h.step(-10),
            KeyCode::Backspace => h.erase(),
            KeyCode::Char('r') if ctrl => {
                h.loading = true;
                h.error = None;
                self.spawn_fetch(|| Msg::History(crate::history::fetch()));
            }
            KeyCode::Enter => {
                let Some(entry) = h.current() else { return };
                if !entry.seat.is_empty() && alive.contains(&entry.seat) {
                    self.history = None;
                    self.view = View::Chats;
                    self.switch_to(Some(entry.seat.clone()));
                    self.focus = Focus::Chat;
                    return self.say(format!("{} is already open", entry.seat), false);
                }
                h.reviving = true;
                h.error = None;
                let body = crate::history::revive_body(&entry);
                let target = self.target_block();
                self.awaiting = Some((alive, String::new(), Instant::now(), target));
                self.spawn_fetch(move || {
                    Msg::Spawned(
                        crate::api::post(&crate::paths::hive_socket(), "/api/revive", &body)
                            .map(|r| r.get("name").and_then(serde_json::Value::as_str).unwrap_or("").to_string()),
                    )
                });
            }
            KeyCode::Char(ch) if !ctrl => h.typed(ch),
            _ => {}
        }
    }

    fn close_new_chat(&mut self) {
        self.new_chat = None;
        self.focus = Focus::Chat;
    }

    fn send_new_chat(&mut self) {
        let Some(nc) = self.new_chat.as_mut() else { return };
        if nc.sending {
            return;
        }
        let text = nc.prompt.trim().to_string();
        if text.is_empty() && nc.images.is_empty() {
            nc.field = crate::newchat::Field::Prompt;
            return self.say("write what the new chat should do first", true);
        }
        let (text, images) = crate::paste::finish(&text, &nc.images);
        let body = nc.body(&text, &images);
        nc.picked().save();
        nc.sending = true;
        let target = nc.target.clone();
        let known = self.alive();
        self.awaiting = Some((known, String::new(), Instant::now(), target));
        self.say("opening a new chat…", false);
        self.spawn_fetch(move || {
            Msg::Spawned(
                crate::api::post(&crate::paths::hive_socket(), "/api/spawn", &body)
                    .map(|r| r.get("name").and_then(serde_json::Value::as_str).unwrap_or("").to_string()),
            )
        });
    }

    fn key_new_chat(&mut self, key: KeyEvent, ctrl: bool, alt: bool) {
        use crate::newchat::Field;
        let Some(nc) = self.new_chat.as_mut() else { return self.close_new_chat() };
        if nc.sending {
            if key.code == KeyCode::Esc {
                self.awaiting = None;
                self.close_new_chat();
            }
            return;
        }
        match key.code {
            KeyCode::Esc => return self.close_new_chat(),
            KeyCode::Tab => return nc.step_field(1),
            KeyCode::BackTab => return nc.step_field(-1),
            _ => {}
        }
        if nc.field != Field::Prompt {
            let wants = match key.code {
                KeyCode::Down | KeyCode::Char('j') | KeyCode::Right | KeyCode::Char('l') => nc.move_choice(1),
                KeyCode::Up | KeyCode::Char('k') | KeyCode::Left | KeyCode::Char('h') => nc.move_choice(-1),
                KeyCode::Enter => {
                    nc.step_field(1);
                    None
                }
                KeyCode::Char(c) if !ctrl && !alt => {
                    nc.field = Field::Prompt;
                    nc.caret = nc.prompt.len();
                    nc.insert(c.encode_utf8(&mut [0; 4]));
                    None
                }
                _ => None,
            };
            if let Some(agent) = wants {
                self.fetch_models(agent);
            }
            return;
        }
        let plain = !alt && !key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Enter if plain => self.send_new_chat(),
            KeyCode::Char('v') if ctrl || alt => self.attach_to_new_chat(None),
            _ => {
                if !caret::edit(&mut nc.prompt, &mut nc.caret, &key) && key.code == KeyCode::Up {
                    nc.step_field(-1);
                }
            }
        }
    }

    fn attach_to_new_chat(&mut self, files: Option<Vec<std::path::PathBuf>>) {
        self.spawn_fetch(move || {
            let result = match files {
                None => crate::paste::attach_clipboard("", "local").map(|p| vec![p]),
                Some(list) => list.iter().map(|f| crate::paste::attach_file("", "local", f)).collect(),
            };
            match result {
                Ok(paths) => Msg::Done { name: String::new(), outcome: Outcome::Attached(paths), restore: None },
                Err(e) => Msg::Done { name: String::new(), outcome: Outcome::Error(e), restore: None },
            }
        });
    }

    fn find_born(&mut self) {
        let Some((known, wanted, since, target)) = self.awaiting.as_ref() else { return };
        let target = target.clone();
        if since.elapsed() > Duration::from_secs(120) {
            self.awaiting = None;
            return;
        }
        let born = self
            .seats
            .iter()
            .find(|s| !wanted.is_empty() && s.name == *wanted)
            .or_else(|| self.seats.iter().find(|s| !known.contains(&s.name)))
            .map(|s| s.name.clone());
        if let Some(name) = born {
            self.awaiting = None;
            self.new_chat = None;
            self.history = None;
            if !target.is_empty() {
                self.places.put(&name, &target);
                self.rebuild();
            }
            self.view = View::Chats;
            self.switch_to(Some(name.clone()));
            self.focus = Focus::Chat;
            self.say(format!("opened {name}"), false);
        }
    }

    fn next_needing(&mut self) {
        let names = self.seat_names();
        let at = self.selected.as_ref().and_then(|s| names.iter().position(|n| n == s)).unwrap_or(0);
        for i in 1..=names.len() {
            let name = &names[(at + i) % names.len()];
            if self.seat(name).is_some_and(|s| s.needs_you()) {
                self.switch_to(Some(name.clone()));
                return;
            }
        }
        self.say("no chat needs you now", false);
    }

    pub fn pending_questions(&self) -> usize {
        self.transcript().and_then(|t| t.pending.as_ref()).map(|p| p.questions.len()).unwrap_or(0)
    }

    fn scroll_by(&mut self, delta: isize) {
        let Some(name) = self.selected.clone() else { return };
        let now = self.scroll_of(&name) as isize;
        self.scrolls.insert(name, (now + delta).max(0) as usize);
    }

    fn scroll_to(&mut self, value: usize) {
        if let Some(name) = self.selected.clone() {
            self.scrolls.insert(name, value);
        }
    }

    pub fn draft(&self) -> &str {
        self.selected.as_ref().and_then(|n| self.drafts.get(n)).map(String::as_str).unwrap_or("")
    }

    fn draft_mut(&mut self) -> Option<&mut String> {
        let name = self.selected.clone()?;
        Some(self.drafts.entry(name).or_default())
    }

    pub fn caret_of(&self, name: &str) -> usize {
        let text = self.drafts.get(name).map(String::as_str).unwrap_or("");
        caret::from_tail(text, self.tails.get(name).copied().unwrap_or(0))
    }

    fn set_caret_of(&mut self, name: &str, at: usize) {
        let text = self.drafts.get(name).map(String::as_str).unwrap_or("");
        let tail = caret::to_tail(text, at);
        if tail == 0 {
            self.tails.remove(name);
        } else {
            self.tails.insert(name.to_string(), tail);
        }
    }

    fn insert_at_caret(&mut self, name: &str, text: &str) {
        let at = self.caret_of(name);
        self.drafts.entry(name.to_string()).or_default().insert_str(at, text);
        self.set_caret_of(name, at + text.len());
    }

    fn type_text(&mut self, text: &str) {
        let Some(name) = self.selected.clone() else { return };
        self.suggest_at = 0;
        self.insert_at_caret(&name, text);
    }

    fn edit_draft(&mut self, key: &KeyEvent) {
        let Some(name) = self.selected.clone() else { return };
        let mut text = self.drafts.get(&name).cloned().unwrap_or_default();
        let mut at = self.caret_of(&name);
        if !caret::edit(&mut text, &mut at, key) {
            return;
        }
        if self.drafts.get(&name).map(String::as_str).unwrap_or("") != text {
            self.suggest_at = 0;
        }
        self.drafts.insert(name.clone(), text);
        self.set_caret_of(&name, at);
    }

    fn launch(&mut self, name: &str, doing: String, restore: Option<String>, job: impl FnOnce() -> Outcome + Send + 'static) {
        let Some(tx) = self.tx.clone() else {
            let outcome = job();
            self.done(name.to_string(), outcome, restore);
            return;
        };
        self.busy.insert(name.to_string(), doing);
        let name = name.to_string();
        std::thread::spawn(move || {
            let outcome = job();
            let _ = tx.send(Msg::Done { name, outcome, restore });
        });
    }

    fn done(&mut self, name: String, outcome: Outcome, restore: Option<String>) {
        self.busy.remove(&name);
        let flown = self.in_flight.remove(&name);
        if name.is_empty() {
            match outcome {
                Outcome::Error(e) => self.say(e, true),
                Outcome::Note(text) => self.say(text, false),
                Outcome::Attached(paths) => {
                    if let Some(nc) = self.new_chat.as_mut() {
                        let mut marks = Vec::new();
                        for path in paths {
                            nc.images.push(path);
                            marks.push(crate::paste::mark(nc.images.len()));
                        }
                        let at = caret::snap(&nc.prompt, nc.caret);
                        let gap = if at == 0 || nc.prompt[..at].ends_with([' ', '\n']) { "" } else { " " };
                        nc.insert(&format!("{gap}{} ", marks.join(" ")));
                        nc.field = crate::newchat::Field::Prompt;
                    }
                }
                _ => {}
            }
            return;
        }
        let push = |app: &mut App, item: Item| {
            if let Some(t) = app.transcripts.get_mut(&name) {
                t.push_local(item);
            }
        };
        match outcome {
            Outcome::Sent => {}
            Outcome::AnswerFiles(id, at, paths) => {
                if self.answering.id == id {
                    if let Some(files) = self.answering.files.get_mut(at) {
                        files.extend(paths);
                    }
                }
            }
            Outcome::Attached(paths) => {
                let list = self.attached.entry(name.clone()).or_default();
                let mut marks = Vec::new();
                for path in paths {
                    list.push(path);
                    marks.push(crate::paste::mark(list.len()));
                }
                let at = self.caret_of(&name);
                let before = self.drafts.get(&name).and_then(|d| d[..at].chars().next_back());
                let gap = if before.is_some_and(|c| c != ' ' && c != '\n') { " " } else { "" };
                self.insert_at_caret(&name, &format!("{gap}{} ", marks.join(" ")));
            }
            Outcome::Note(text) => {
                self.say(format!("{name}: {text}"), false);
                push(self, Item::Note { text });
            }
            Outcome::Info { title, lines } => push(self, Item::Info { title, lines }),
            Outcome::Shell(event) => push(self, shell_item(&event)),
            Outcome::Pick(picker) => {
                if self.selected.as_deref() == Some(name.as_str()) {
                    self.picker = Some(picker);
                    self.focus = Focus::Pick;
                }
            }
            Outcome::Error(e) => {
                self.say(format!("{name}: {e}"), true);
                if let Some(text) = restore {
                    let draft = self.drafts.entry(name.clone()).or_default();
                    if draft.is_empty() {
                        *draft = text;
                        self.tails.remove(&name);
                        if let Some(images) = flown {
                            self.attached.insert(name.clone(), images);
                        }
                    }
                }
            }
        }
    }

    fn send(&mut self) {
        let Some(name) = self.selected.clone() else { return };
        let text = self.draft().trim().to_string();
        if text.is_empty() {
            return;
        }
        let seat = self.seat(&name).cloned().unwrap_or_default();
        if shell::line_of(&text).is_none() && commands::native_of(&text).is_none() {
            let attached = self.attached.remove(&name).unwrap_or_default();
            let (text, images) = crate::paste::finish(&text, &attached);
            self.drafts.remove(&name);
            self.tails.remove(&name);
            self.scrolls.remove(&name);
            self.suggest_at = 0;
            return self.say_with_mode(&name, &seat.place, text, images, None);
        }
        let place = seat.place.clone();
        self.drafts.remove(&name);
        self.tails.remove(&name);
        self.scrolls.remove(&name);
        self.suggest_at = 0;
        if let Some((line, quiet)) = shell::line_of(&text) {
            let (n, p) = (name.clone(), place.clone());
            self.launch(&name, format!("$ {line}"), Some(text), move || match seat::shell(&n, &p, &line, quiet) {
                Ok(Some(event)) => Outcome::Shell(event),
                Ok(None) => Outcome::Sent,
                Err(e) => Outcome::Error(e),
            });
            return;
        }
        if let Some((cmd, arg)) = commands::native_of(&text) {
            if cmd == "mcp" {
                return self.open_mcp();
            }
            let (n, p, agent) = (name.clone(), place.clone(), seat.agent.clone());
            self.launch(&name, format!("/{cmd}"), Some(text), move || commands::run(&n, &p, &agent, &cmd, &arg));
        }
    }

    fn say_with_mode(&mut self, name: &str, place: &str, text: String, images: Vec<String>, forced: Option<&str>) {
        let working = self.seat(name).is_some_and(|s| s.working()) || self.transcripts.get(name).is_some_and(|t| !t.live.is_empty());
        let mode = forced.unwrap_or(self.follow_up.as_str()).to_string();
        let context = if working && mode == "smart" { self.transcripts.get(name).map(|t| t.turn_context()).unwrap_or_default() } else { String::new() };
        let (n, p) = (name.to_string(), place.to_string());
        let doing = if working { format!("sending ({mode})") } else { "sending".to_string() };
        if !images.is_empty() {
            self.in_flight.insert(name.to_string(), images.clone());
        }
        self.launch(name, doing, Some(text.clone()), move || {
            let cid = seat::new_cid();
            let reply = match seat::say_as(&n, &p, &text, &cid, &images) {
                Ok(r) => r,
                Err(e) => return Outcome::Error(e),
            };
            if reply.get("queued").and_then(serde_json::Value::as_bool) != Some(true) {
                return Outcome::Sent;
            }
            let steer_now = |why: String| match seat::say_now(&n, &p, &cid) {
                Ok(()) => Outcome::Note(why),
                Err(e) => Outcome::Note(format!("kept in the queue: the chat did not take a steer ({e})")),
            };
            match mode.as_str() {
                "steer" => steer_now("steered into the turn".into()),
                "smart" if !context.is_empty() => {
                    let body = serde_json::json!({ "seat": n, "text": text, "images": images.len(), "context": context });
                    match crate::api::post(&crate::paths::hive_socket(), "/api/route/steer", &body) {
                        Ok(d) if d.get("steer").and_then(serde_json::Value::as_bool) == Some(true) => {
                            let pct = d.get("probability").and_then(serde_json::Value::as_f64).map(|p| format!(" · {:.0}%", p * 100.0)).unwrap_or_default();
                            let reason = d.get("reason").and_then(serde_json::Value::as_str).unwrap_or("fits the active turn");
                            steer_now(format!("auto steer: {reason}{pct}"))
                        }
                        Ok(d) => Outcome::Note(format!("queued: {}", d.get("reason").and_then(serde_json::Value::as_str).unwrap_or("waits for the turn to end"))),
                        Err(e) => Outcome::Note(format!("queued (auto steer did not answer: {e})")),
                    }
                }
                _ => Outcome::Note("queued until the turn ends".into()),
            }
        });
    }

    fn queue_action(&mut self, action: char) {
        let Some(name) = self.selected.clone() else { return };
        let Some((cid, text)) = self.transcript().and_then(|t| t.queued.get(self.queue_at).cloned()) else { return };
        let place = self.seat(&name).map(|s| s.place.clone()).unwrap_or_default();
        let (n, p, c) = (name.clone(), place.clone(), cid.clone());
        match action {
            's' => self.launch(&name, "steering".into(), None, move || match seat::say_now(&n, &p, &c) {
                Ok(()) => Outcome::Note("steered into the turn".into()),
                Err(e) => Outcome::Error(e),
            }),
            'd' => self.launch(&name, "dropping".into(), None, move || match seat::unsay(&n, &p, &c) {
                Ok(()) => Outcome::Note("dropped from the queue".into()),
                Err(e) => Outcome::Error(e),
            }),
            'e' => {
                let draft = self.drafts.entry(name.clone()).or_default();
                *draft = if draft.is_empty() { text } else { format!("{draft}\n{text}") };
                self.tails.remove(&name);
                self.back_to_input = false;
                self.focus = Focus::Input;
                self.launch(&name, "taking it back".into(), None, move || match seat::unsay(&n, &p, &c) {
                    Ok(()) => Outcome::Sent,
                    Err(e) => Outcome::Error(e),
                });
                return;
            }
            _ => return,
        }
        self.queue_at = self.queue_at.saturating_sub(1);
    }

    fn key_queue(&mut self, key: KeyEvent) {
        let n = self.transcript().map(|t| t.queued.len()).unwrap_or(0).max(1);
        match key.code {
            KeyCode::Esc => self.leave_aside(),
            KeyCode::Char('j') | KeyCode::Down => self.queue_at = (self.queue_at + 1) % n,
            KeyCode::Char('k') | KeyCode::Up => self.queue_at = (self.queue_at + n - 1) % n,
            KeyCode::Char(c @ ('s' | 'd' | 'e')) => self.queue_action(c),
            KeyCode::Enter => self.queue_action('s'),
            KeyCode::Delete | KeyCode::Backspace => self.queue_action('d'),
            _ => {}
        }
    }

    fn spawn_fetch(&self, job: impl FnOnce() -> Msg + Send + 'static) {
        if let Some(tx) = self.tx.clone() {
            std::thread::spawn(move || {
                let _ = tx.send(job());
            });
        }
    }

    fn fetch_usage(&self, force: bool) {
        let path = if force { "/api/usage?force=1" } else { "/api/usage" };
        self.spawn_fetch(move || Msg::Usage(crate::api::get(&crate::paths::hive_socket(), path)));
        let lpath = if force { "/api/limits?force=1" } else { "/api/limits" };
        self.spawn_fetch(move || Msg::Limits(crate::api::get(&crate::paths::hive_socket(), lpath).unwrap_or_default()));
    }

    fn fetch_providers(&self, force: bool) {
        let path = if force { "/api/providers?force=1" } else { "/api/providers" };
        self.spawn_fetch(move || Msg::Providers(crate::api::get(&crate::paths::hive_socket(), path)));
    }

    fn open_view(&mut self, view: View) {
        self.view = view;
        match view {
            View::Usage if self.usage_at.is_none_or(|at| at.elapsed() > Duration::from_secs(300)) => self.fetch_usage(false),
            View::Providers => self.fetch_providers(false),
            View::Prs => self.fetch_prs(),
            View::Worktrees => self.fetch_worktrees(false),
            _ => {}
        }
    }

    fn fetch_worktrees(&mut self, force: bool) {
        self.wt_asked = Some(Instant::now());
        self.wt_loading = true;
        let hours = self.wt_hours;
        self.spawn_fetch(move || Msg::Worktrees(crate::worktrees::fetch(&crate::paths::hive_socket(), hours, force)));
    }

    fn tick_worktrees(&mut self) {
        if self.view != View::Worktrees || self.wt_loading {
            return;
        }
        let beat = if self.wt.as_ref().is_some_and(|r| r.measuring) { crate::worktrees::MEASURING_BEAT } else { crate::worktrees::BEAT };
        if self.wt_asked.is_none_or(|at| at.elapsed() >= beat) {
            self.fetch_worktrees(false);
        }
    }

    fn picked_tree(&self) -> Option<crate::worktrees::Tree> {
        self.wt.as_ref().and_then(|r| r.trees.iter().find(|t| t.path == self.wt_pick).cloned())
    }

    fn step_tree(&mut self, to: impl Fn(usize, usize) -> usize) {
        let Some(report) = self.wt.as_ref() else { return };
        let list = crate::worktrees::ordered(&report.trees);
        if list.is_empty() {
            return;
        }
        let at = list.iter().position(|t| t.path == self.wt_pick).unwrap_or(0);
        self.wt_pick = list[to(at, list.len()).min(list.len() - 1)].path.clone();
    }

    fn ask_worktrees(&mut self, ask: crate::worktrees::Ask) {
        if let Some(word) = &self.wt_busy {
            let word = word.split(' ').next().unwrap_or("working").to_string();
            return self.say(format!("still {word} · wait for it to end"), false);
        }
        self.wt_ask = Some(ask);
    }

    fn run_worktrees(&mut self, ask: crate::worktrees::Ask) {
        use crate::worktrees::Ask;
        let socket = crate::paths::hive_socket();
        match ask {
            Ask::Sweep { hours } | Ask::Stale { hours } => {
                self.wt_busy = Some("sweeping… the list follows as each folder goes".into());
                self.spawn_fetch(move || Msg::Swept(crate::worktrees::sweep(&socket, hours)));
            }
            Ask::Remove { path, force } => {
                self.wt_busy = Some(format!("deleting {path}"));
                self.spawn_fetch(move || Msg::TreeGone(crate::worktrees::remove(&socket, &path, force)));
            }
        }
    }

    fn key_worktrees(&mut self, key: KeyEvent) -> bool {
        use crate::worktrees::Ask;
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.step_tree(|at, _| at + 1),
            KeyCode::Char('k') | KeyCode::Up => self.step_tree(|at, _| at.saturating_sub(1)),
            KeyCode::Char('g') | KeyCode::Home => self.step_tree(|_, _| 0),
            KeyCode::Char('G') | KeyCode::End => self.step_tree(|_, n| n - 1),
            KeyCode::Char('r') => {
                self.say("asking the repos again", false);
                self.fetch_worktrees(true);
            }
            KeyCode::Char('h') => {
                let hours = crate::worktrees::HOURS;
                let at = hours.iter().position(|h| *h == self.wt_hours).unwrap_or(0);
                self.wt_hours = hours[(at + 1) % hours.len()];
                self.say(format!("idle after {} hour{}", self.wt_hours, if self.wt_hours == 1 { "" } else { "s" }), false);
                self.fetch_worktrees(false);
            }
            KeyCode::Char('y') => {
                if let Some(t) = self.picked_tree() {
                    let how = crate::select::copy(&t.path);
                    self.say(format!("path copied with {how}"), false);
                }
            }
            KeyCode::Char('s') => match self.wt.as_ref().map(|r| r.sweep) {
                Some(n) if n > 0 => self.ask_worktrees(Ask::Sweep { hours: self.wt_hours }),
                Some(_) => self.say("nothing to sweep · what is left holds work or has a chat in it", false),
                None => {}
            },
            KeyCode::Char('S') => match self.wt.as_ref().map(|r| (r.stale, r.stale_hours)) {
                Some((n, hours)) if n > 0 => self.ask_worktrees(Ask::Stale { hours }),
                Some((_, hours)) => self.say(format!("no worktree untouched for {}+ days", hours / 24), false),
                None => {}
            },
            KeyCode::Char('d') => {
                let Some(t) = self.picked_tree() else { return true };
                if !t.seat.is_empty() {
                    self.say(format!("{} is working in it · close that chat first", t.seat), true);
                } else {
                    self.ask_worktrees(Ask::Remove { path: t.path.clone(), force: !t.keep.is_empty() });
                }
            }
            _ => return false,
        }
        true
    }

    fn fetch_prs(&self) {
        self.spawn_fetch(|| Msg::Prs(crate::prs::fetch(None).map(|got| got.map(|(list, _)| list).unwrap_or_default())));
    }

    fn picked_pr(&self) -> Option<crate::prs::Pr> {
        self.prs.as_ref().and_then(|list| crate::prs::ordered(list).get(self.pr_at).cloned())
    }

    fn key_prs(&mut self, key: KeyEvent) -> bool {
        let n = self.prs.as_ref().map(Vec::len).unwrap_or(0);
        match key.code {
            KeyCode::Char('j') | KeyCode::Down if n > 0 => self.pr_at = (self.pr_at + 1).min(n - 1),
            KeyCode::Char('k') | KeyCode::Up => self.pr_at = self.pr_at.saturating_sub(1),
            KeyCode::Char('g') | KeyCode::Home => self.pr_at = 0,
            KeyCode::Char('G') | KeyCode::End => self.pr_at = n.saturating_sub(1),
            KeyCode::Char('r') => {
                self.say("checking again", false);
                self.fetch_prs();
            }
            KeyCode::Char('o') => {
                if let Some(url) = self.picked_pr().map(|p| p.url).filter(|u| !u.is_empty()) {
                    self.open_link(&url);
                }
            }
            KeyCode::Enter => {
                let Some(p) = self.picked_pr() else { return true };
                if p.session.is_empty() {
                    self.say("no chat opened this one · o opens it on GitHub", false);
                } else if self.seat(&p.session).is_some() {
                    self.view = View::Chats;
                    self.focus = Focus::Chat;
                    self.switch_to(Some(p.session.clone()));
                } else {
                    self.say("the chat that opened it is closed · o opens it on GitHub", false);
                }
            }
            _ => return false,
        }
        true
    }

    fn key_view(&mut self, key: KeyEvent) {
        if self.view == View::Prs && self.key_prs(key) {
            return;
        }
        if self.view == View::Worktrees && self.key_worktrees(key) {
            return;
        }
        match key.code {
            KeyCode::Esc => self.view = View::Chats,
            KeyCode::Char('U') => self.open_view(View::Usage),
            KeyCode::Char('P') => self.open_view(View::Providers),
            KeyCode::Char('?') => self.help = true,
            KeyCode::Char('r') if self.view == View::Usage => {
                self.say("counting again", false);
                self.fetch_usage(true);
            }
            KeyCode::Char('r') => {
                self.say("checking again", false);
                self.fetch_providers(true);
            }
            KeyCode::Char('j') | KeyCode::Down if self.view == View::Providers => self.provider_at += 1,
            KeyCode::Char('k') | KeyCode::Up if self.view == View::Providers => self.provider_at = self.provider_at.saturating_sub(1),
            KeyCode::Char('u') if self.view == View::Providers && self.updating.is_none() => self.update_provider(),
            _ => {}
        }
        let total = self.providers.as_ref().map(|p| crate::views::provider_rows(p).len()).unwrap_or(0);
        self.provider_at = self.provider_at.min(total.saturating_sub(1));
    }

    fn update_provider(&mut self) {
        let Some(row) = self.providers.as_ref().and_then(|p| crate::views::provider_rows(p).get(self.provider_at).cloned()) else { return };
        let id = row.get("id").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let name = row.get("name").and_then(serde_json::Value::as_str).unwrap_or(&id).to_string();
        if self.armed_update.is_none_or(|at| at.elapsed() > Duration::from_secs(3)) {
            self.armed_update = Some(Instant::now());
            self.say(format!("press u again to update {name}"), false);
            return;
        }
        self.armed_update = None;
        self.updating = Some(format!("updating {name}"));
        self.spawn_fetch(move || {
            let body = serde_json::json!({ "action": "update", "id": id });
            Msg::Updated(crate::api::post(&crate::paths::hive_socket(), "/api/provider", &body).map(|_| format!("{name} updated")))
        });
    }

    fn send_steering(&mut self) {
        let Some(name) = self.selected.clone() else { return };
        let text = self.draft().trim().to_string();
        if text.is_empty() || text.starts_with('/') || text.starts_with('!') {
            return self.send();
        }
        let place = self.seat(&name).map(|s| s.place.clone()).unwrap_or_default();
        let attached = self.attached.remove(&name).unwrap_or_default();
        let (text, images) = crate::paste::finish(&text, &attached);
        self.drafts.remove(&name);
        self.tails.remove(&name);
        self.scrolls.remove(&name);
        self.say_with_mode(&name, &place, text, images, Some("steer"));
    }

    pub fn suggestions(&self) -> Vec<(String, String)> {
        if self.focus != Focus::Input {
            return Vec::new();
        }
        let draft = self.draft();
        let Some(typed) = draft.strip_prefix('/') else { return Vec::new() };
        if typed.chars().any(char::is_whitespace) {
            return Vec::new();
        }
        let typed = typed.to_lowercase();
        let mut all: Vec<(String, String)> = commands::NATIVE.iter().map(|(n, d)| (n.to_string(), d.to_string())).collect();
        if let Some(t) = self.transcript() {
            for (n, d) in &t.commands {
                if !all.iter().any(|(m, _)| m == n) {
                    all.push((n.clone(), d.clone()));
                }
            }
        }
        let mut hits: Vec<(String, String)> = all.iter().filter(|(n, _)| n.to_lowercase().starts_with(&typed)).cloned().collect();
        hits.extend(all.iter().filter(|(n, _)| !n.to_lowercase().starts_with(&typed) && n.to_lowercase().contains(&typed)).cloned());
        hits.truncate(8);
        if hits.len() == 1 && hits[0].0.to_lowercase() == typed {
            return Vec::new();
        }
        hits
    }

    fn typed_whole_command(&self) -> bool {
        let typed = self.draft().trim().trim_start_matches('/').to_lowercase();
        self.suggestions().iter().any(|(n, _)| n.to_lowercase() == typed)
    }

    fn complete(&mut self) -> bool {
        let hits = self.suggestions();
        let Some((name, _)) = hits.get(self.suggest_at.min(hits.len().saturating_sub(1))).cloned() else { return false };
        if let Some(d) = self.draft_mut() {
            *d = format!("/{name} ");
        }
        if let Some(seat) = self.selected.clone() {
            self.tails.remove(&seat);
        }
        self.suggest_at = 0;
        true
    }

    fn key_pick(&mut self, key: KeyEvent) {
        let Some(picker) = self.picker.as_mut() else {
            self.focus = Focus::Chat;
            return;
        };
        let n = picker.rows.len().max(1);
        match key.code {
            KeyCode::Esc => {
                self.picker = None;
                self.focus = Focus::Chat;
            }
            KeyCode::Char('j') | KeyCode::Down => picker.cursor = (picker.cursor + 1) % n,
            KeyCode::Char('k') | KeyCode::Up => picker.cursor = (picker.cursor + n - 1) % n,
            KeyCode::Enter => self.choose(None),
            KeyCode::Char(c) if c.is_ascii_digit() && c != '0' => self.choose(Some(c as usize - '1' as usize)),
            _ => {}
        }
    }

    fn choose(&mut self, at: Option<usize>) {
        let Some(picker) = self.picker.take() else { return };
        self.focus = Focus::Chat;
        let Some(row) = picker.rows.get(at.unwrap_or(picker.cursor)).cloned() else { return };
        let (name, place, kind) = (picker.name.clone(), picker.place.clone(), picker.kind);
        let value = row.value.clone();
        self.launch(&picker.name, format!("{} → {}", picker.title, row.label), None, move || commands::apply(&name, &place, kind, &value));
    }

    fn selected_working(&self) -> bool {
        let Some(name) = self.selected.as_ref() else { return false };
        self.seat(name).is_some_and(|s| s.working()) || self.transcripts.get(name).is_some_and(|t| !t.live.is_empty())
    }

    fn stop_now(&mut self) {
        let Some(name) = self.selected.clone() else { return };
        self.armed_stop = None;
        let place = self.seat(&name).map(|s| s.place.clone()).unwrap_or_default();
        let n = name.clone();
        self.say(format!("stopping {name}"), false);
        self.launch(&name, "stopping".into(), None, move || match seat::interrupt(&n, &place) {
            Ok(()) => Outcome::Note("stopped".into()),
            Err(e) => Outcome::Error(e),
        });
    }

    fn scroll_pane(&mut self, name: &str, delta: isize) {
        let now = self.scroll_of(name) as isize;
        self.scrolls.insert(name.to_string(), (now + delta).max(0) as usize);
    }

    pub fn on_mouse(&mut self, m: MouseEvent) {
        use ratatui::crossterm::event::{MouseButton, MouseEventKind};
        let at = |r: &ratatui::layout::Rect| m.column >= r.x && m.column < r.x + r.width && m.row >= r.y && m.row < r.y + r.height;
        let hit = self.views.iter().find(|(_, v)| at(&v.area)).map(|(n, v)| (n.clone(), v.clone()));
        match m.kind {
            MouseEventKind::ScrollUp => {
                if let Some((name, _)) = hit {
                    self.scroll_pane(&name, 3);
                }
            }
            MouseEventKind::ScrollDown => {
                if let Some((name, _)) = hit {
                    self.scroll_pane(&name, -3);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                self.selection = None;
                self.pressed_link = self.links.iter().find(|l| at(&l.area)).map(|l| l.url.clone());
                if self.viewer.is_some() {
                    self.viewer = None;
                    return;
                }
                if let Some((_, i)) = self.side_hits.iter().find(|(r, _)| at(r)).cloned() {
                    if self.focus == Focus::NewChat {
                        return;
                    }
                    self.focus = Focus::Rail;
                    self.side_at = i;
                    return self.side_open(i, false);
                }
                if let Some((_, name)) = self.rail_hits.iter().find(|(r, _)| at(r)).cloned() {
                    if self.focus == Focus::NewChat {
                        return;
                    }
                    if let Some(parent) = name.strip_prefix("\u{1}settled:") {
                        let parent = parent.to_string();
                        if !self.settled_open.remove(&parent) {
                            self.settled_open.insert(parent);
                        }
                        return self.rebuild();
                    }
                    self.view = View::Chats;
                    self.focus = Focus::Chat;
                    if !self.filter.is_empty() {
                        self.filter.clear();
                        self.rebuild();
                    }
                    self.switch_to(Some(name));
                    return;
                }
                let Some((name, view)) = hit else { return };
                if let Some((_, path)) = view.images.iter().find(|(r, _)| at(r)) {
                    let path = path.clone();
                    if self.selected.as_deref() != Some(name.as_str()) {
                        self.switch_to(Some(name.clone()));
                    }
                    return self.open_viewer(Some(path));
                }
                if self.focus == Focus::NewChat || self.view != View::Chats {
                    return;
                }
                if self.selected.as_deref() != Some(name.as_str()) {
                    self.switch_to(Some(name.clone()));
                }
                if at(&view.input) {
                    self.focus = Focus::Input;
                } else if at(&view.body) {
                    self.focus = Focus::Chat;
                    let point = (view.begin + (m.row - view.body.y) as usize, (m.column - view.body.x) as usize);
                    self.selection = Some(crate::select::Selection { pane: name, anchor: point, head: point, linewise: false, dragging: true });
                } else {
                    self.focus = Focus::Chat;
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let Some(sel) = self.selection.clone().filter(|s| s.dragging) else { return };
                let Some(view) = self.views.get(&sel.pane).cloned() else { return };
                let body = view.body;
                if m.row < body.y {
                    self.scroll_pane(&sel.pane, 1);
                } else if m.row >= body.y + body.height {
                    self.scroll_pane(&sel.pane, -1);
                }
                let row = m.row.clamp(body.y, body.y + body.height.saturating_sub(1));
                let col = m.column.clamp(body.x, body.x + body.width.saturating_sub(1));
                let line = (view.begin + (row - body.y) as usize).min(view.lines.len().saturating_sub(1));
                if let Some(s) = self.selection.as_mut() {
                    s.head = (line, (col - body.x) as usize);
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let Some(mut sel) = self.selection.clone().filter(|s| s.dragging) else { return };
                sel.dragging = false;
                if sel.anchor == sel.head {
                    self.selection = None;
                    if let Some(url) = self.pressed_link.take() {
                        self.open_link(&url);
                    }
                    return;
                }
                self.selection = Some(sel.clone());
                self.copy_selection(&sel);
            }
            _ => {}
        }
    }

    fn chat_images(&self, name: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for item in self.transcripts.get(name).map(|t| t.items.as_slice()).unwrap_or_default() {
            if let crate::transcript::Item::Image { path, .. } = item {
                if !out.contains(path) {
                    out.push(path.clone());
                }
            }
        }
        out
    }

    fn open_viewer(&mut self, path: Option<String>) {
        let Some(name) = self.selected.clone() else { return };
        let paths = self.chat_images(&name);
        if paths.is_empty() {
            return self.say("no image in this chat", false);
        }
        let wanted = path.or_else(|| self.views.get(&name).and_then(|v| v.images.last().map(|(_, p)| p.clone())));
        let at = wanted.and_then(|p| paths.iter().position(|x| *x == p)).unwrap_or(paths.len() - 1);
        if !self.images.on() {
            return self.open_outside(&paths[at]);
        }
        self.viewer = Some(Viewer { paths, at });
    }

    fn open_link(&mut self, url: &str) {
        let remote = std::env::var_os("SSH_CONNECTION").is_some() || std::env::var_os("SSH_TTY").is_some();
        let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        let opened = !remote
            && std::process::Command::new(opener)
                .arg(url)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .is_ok();
        if opened {
            self.toast = Some(("opening link".into(), crate::render::clip(url, 60), Instant::now()));
        } else {
            let how = crate::select::copy(url);
            self.toast = Some(("link copied to clipboard".into(), format!("{} · {how}", crate::render::clip(url, 50)), Instant::now()));
        }
    }

    fn open_outside(&mut self, path: &str) {
        let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        match std::process::Command::new(opener).arg(path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
            Ok(_) => self.say(format!("opened outside with {opener}"), false),
            Err(e) => self.say(format!("{opener} did not run: {e}"), true),
        }
    }

    fn key_viewer(&mut self, key: KeyEvent) {
        let Some(v) = self.viewer.as_mut() else { return };
        let n = v.paths.len();
        match key.code {
            KeyCode::Char('l') | KeyCode::Right | KeyCode::Char('n') | KeyCode::Char('j') => v.at = (v.at + 1).min(n - 1),
            KeyCode::Char('h') | KeyCode::Left | KeyCode::Char('p') | KeyCode::Char('k') => v.at = v.at.saturating_sub(1),
            KeyCode::Char('g') | KeyCode::Home => v.at = 0,
            KeyCode::Char('G') | KeyCode::End => v.at = n - 1,
            KeyCode::Char('O') | KeyCode::Enter => {
                let path = v.paths[v.at].clone();
                self.open_outside(&path);
            }
            KeyCode::Char('y') => {
                let path = v.paths[v.at].clone();
                let how = crate::select::copy_image(&path);
                match how {
                    Ok(how) => self.toast = Some(("image copied to clipboard".into(), how.to_string(), Instant::now())),
                    Err(e) => self.say(e, true),
                }
            }
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('o') => self.viewer = None,
            _ => {}
        }
    }

    fn copy_selection(&mut self, sel: &crate::select::Selection) {
        let Some(view) = self.views.get(&sel.pane) else { return };
        let text = crate::select::text_of(sel, &view.lines);
        if text.trim().is_empty() {
            return self.say("nothing to copy there", false);
        }
        let lines = text.lines().count();
        let how = crate::select::copy(&text);
        let what = if lines == 1 { format!("{} characters", text.chars().count()) } else { format!("{lines} lines") };
        self.toast = Some(("copied to clipboard".into(), format!("{what} · {how}"), Instant::now()));
    }

    fn start_visual(&mut self) {
        let Some(name) = self.selected.clone() else { return };
        let Some(view) = self.views.get(&name) else { return };
        if view.lines.is_empty() {
            return;
        }
        let last = (view.begin + view.body.height as usize).saturating_sub(1).min(view.lines.len() - 1);
        self.selection = Some(crate::select::Selection { pane: name, anchor: (last, 0), head: (last, 0), linewise: true, dragging: false });
        self.say("visual: j/k extend · y copies · esc leaves", false);
    }

    fn key_visual(&mut self, key: KeyEvent) {
        let Some(mut sel) = self.selection.clone() else { return };
        let Some(view) = self.views.get(&sel.pane).cloned() else { return };
        let last = view.lines.len().saturating_sub(1);
        let line = sel.head.0;
        let next = match key.code {
            KeyCode::Char('j') | KeyCode::Down => (line + 1).min(last),
            KeyCode::Char('k') | KeyCode::Up => line.saturating_sub(1),
            KeyCode::Char('J') | KeyCode::PageDown => (line + 10).min(last),
            KeyCode::Char('K') | KeyCode::PageUp => line.saturating_sub(10),
            KeyCode::Char('g') | KeyCode::Home => 0,
            KeyCode::Char('G') | KeyCode::End => last,
            KeyCode::Char('o') => {
                std::mem::swap(&mut sel.anchor, &mut sel.head);
                sel.head.0
            }
            KeyCode::Char('y') | KeyCode::Enter => {
                self.selection = None;
                return self.copy_selection(&sel);
            }
            KeyCode::Esc | KeyCode::Char('v') | KeyCode::Char('V') | KeyCode::Char('q') => {
                self.selection = None;
                return;
            }
            _ => return,
        };
        sel.head.0 = next;
        let height = view.body.height as usize;
        if next < view.begin {
            self.scroll_pane(&sel.pane, (view.begin - next) as isize);
        } else if next >= view.begin + height {
            self.scroll_pane(&sel.pane, -((next + 1 - view.begin - height) as isize));
        }
        self.selection = Some(sel);
    }

    fn step_away_from(&mut self, name: &str) {
        let zoomed = std::mem::replace(&mut self.zoom, false);
        let panes: Vec<String> = self.panes().into_iter().filter(|n| self.seat(n).is_some()).collect();
        self.zoom = zoomed;
        let at = panes.iter().position(|n| n == name);
        let beside = at.and_then(|i| panes.get(i + 1).or_else(|| i.checked_sub(1).and_then(|j| panes.get(j)))).cloned();
        if let Some(next) = beside {
            return self.switch_to(Some(next));
        }
        let starts = self.block_starts();
        let names = self.seat_names();
        let here = names.iter().position(|n| n == name).unwrap_or(0);
        let block = starts.iter().rposition(|&s| s <= here).unwrap_or(0);
        if starts.len() < 2 {
            return;
        }
        self.step_block(if block > 0 { -1 } else { 1 });
        if block > 0 {
            if let Some(last) = self.panes().last().cloned() {
                self.switch_to(Some(last));
            }
        }
    }

    fn close_chat(&mut self, name: String) {
        if self.selected.as_deref() == Some(name.as_str()) {
            self.step_away_from(&name);
        }
        let place = self.seat(&name).map(|s| s.place.clone()).unwrap_or_default();
        let n = name.clone();
        self.say(format!("closing {name}…"), false);
        self.spawn_fetch(move || {
            let body = serde_json::json!({ "name": n, "where": if place == "cloud" { "cloud" } else { "local" } });
            match crate::api::post(&crate::paths::hive_socket(), "/api/kill", &body) {
                Ok(_) => Msg::Done { name: String::new(), outcome: Outcome::Note(format!("closed {n}; the app's history can bring it back")), restore: None },
                Err(e) => Msg::Done { name: String::new(), outcome: Outcome::Error(format!("{n} did not close: {e}")), restore: None },
            }
        });
        self.refresh = true;
    }

    fn stop(&mut self) {
        let Some(name) = self.selected.clone() else { return };
        if self.armed_stop.is_none() {
            self.armed_stop = Some(Instant::now());
            self.say(format!("press x again to stop {name}"), false);
            return;
        }
        self.armed_stop = None;
        let place = self.seat(&name).map(|s| s.place.clone()).unwrap_or_default();
        let n = name.clone();
        self.launch(&name, "stopping".into(), None, move || match seat::interrupt(&n, &place) {
            Ok(()) => Outcome::Note("stopped".into()),
            Err(e) => Outcome::Error(e),
        });
    }

    pub fn asking(&self) -> Option<crate::transcript::Pending> {
        self.transcript().and_then(|t| t.pending.clone())
    }

    pub fn answer_hint(&self) -> &'static str {
        let Some(p) = self.asking() else { return "" };
        let a = &self.answering;
        if a.id == p.id && a.writing {
            return "type your answer · arrows move · shift+enter new line · enter save · ctrl+v image · ctrl+u clear · esc back to the options";
        }
        if a.id == p.id && a.reviewing(&p) {
            return "enter send · 1-9 change that answer · h back · i write a message instead · esc leave";
        }
        let more = if p.questions.len() > 1 { " · h/l other question" } else { "" };
        match p.questions.get(a.step).is_some_and(|q| q.multi) {
            true if more.is_empty() => "j/k move · space or 1-9 mark · enter confirm · o own answer · i write a message instead · esc leave",
            true => "j/k move · space or 1-9 mark · enter confirm · h/l other question · o own answer · i message instead · esc leave",
            false if more.is_empty() => "j/k move · 1-9 or enter pick · o own answer · i write a message instead · esc leave",
            false => "j/k move · 1-9 or enter pick · h/l other question · o own answer · i message instead · esc leave",
        }
    }

    fn advance(&mut self, p: &crate::transcript::Pending) {
        if p.questions.len() == 1 {
            return self.send_answers(p);
        }
        let next = self.answering.next_stop(p);
        self.answering.go(p, next);
    }

    fn send_answers(&mut self, p: &crate::transcript::Pending) {
        if let Some(gap) = self.answering.missing(p) {
            self.answering.go(p, gap);
            return self.say("this question has no answer yet", true);
        }
        let chosen = self.answering.answers(p);
        let name = self.selected.clone().unwrap_or_default();
        self.answering = Answering::default();
        self.leave_aside();
        let place = self.seat(&name).map(|s| s.place.clone()).unwrap_or_default();
        let (n, id) = (name.clone(), p.id.clone());
        self.launch(&name, "answering".into(), None, move || match seat::answer(&n, &place, &id, &chosen) {
            Ok(()) => Outcome::Note("answer sent".into()),
            Err(e) => Outcome::Error(e),
        });
    }

    fn attach_to_answer(&mut self) {
        let Some(name) = self.selected.clone() else { return };
        let place = self.seat(&name).map(|s| s.place.clone()).unwrap_or_default();
        let (id, at) = (self.answering.id.clone(), self.answering.step);
        let n = name.clone();
        self.launch(&name, "pasting the image".into(), None, move || match crate::paste::attach_clipboard(&n, &place) {
            Ok(path) => Outcome::AnswerFiles(id, at, vec![path]),
            Err(e) => Outcome::Error(e),
        });
    }

    pub fn on_paste(&mut self, text: String) {
        if let Some(l) = self.mcp.as_mut().and_then(|p| p.login.as_mut()) {
            l.redirect.push_str(text.trim());
            return;
        }
        if self.focus == Focus::NewChat {
            if let Some(files) = crate::paste::image_paths(&text) {
                return self.attach_to_new_chat(Some(files));
            }
            if let Some(nc) = self.new_chat.as_mut() {
                nc.field = crate::newchat::Field::Prompt;
                nc.insert(&text.replace("\r\n", "\n").replace('\r', "\n"));
            }
            return;
        }
        if self.focus == Focus::Answer && self.answering.writing {
            let step = self.answering.step;
            if let (Some(typed), Some(at)) = (self.answering.typed.get_mut(step), self.answering.carets.get_mut(step)) {
                caret::insert(typed, at, &text.replace("\r\n", "\n").replace('\r', "\n"));
            }
            return;
        }
        match self.focus {
            Focus::Filter => {
                self.filter.push_str(text.trim());
                self.rebuild();
            }
            _ => {
                self.focus = Focus::Input;
                if let Some(files) = crate::paste::image_paths(&text) {
                    return self.attach_files(files);
                }
                self.type_text(&text.replace("\r\n", "\n").replace('\r', "\n"));
            }
        }
    }

    fn attach_clipboard(&mut self) {
        let Some(name) = self.selected.clone() else { return };
        let place = self.seat(&name).map(|s| s.place.clone()).unwrap_or_default();
        let n = name.clone();
        self.launch(&name, "pasting the image".into(), None, move || match crate::paste::attach_clipboard(&n, &place) {
            Ok(path) => Outcome::Attached(vec![path]),
            Err(e) => Outcome::Error(e),
        });
    }

    fn attach_files(&mut self, files: Vec<std::path::PathBuf>) {
        let Some(name) = self.selected.clone() else { return };
        let place = self.seat(&name).map(|s| s.place.clone()).unwrap_or_default();
        let n = name.clone();
        let label = if files.len() == 1 { "attaching the image".to_string() } else { format!("attaching {} images", files.len()) };
        self.launch(&name, label, None, move || {
            let mut paths = Vec::new();
            for file in &files {
                match crate::paste::attach_file(&n, &place, file) {
                    Ok(p) => paths.push(p),
                    Err(e) => return Outcome::Error(e),
                }
            }
            Outcome::Attached(paths)
        });
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        self.touched = true;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if let Some(ask) = self.wt_ask.take() {
            if key.code == KeyCode::Char('y') && !ctrl && !alt && self.view == View::Worktrees {
                self.run_worktrees(ask);
            } else {
                self.say("kept, nothing was deleted", false);
            }
            return;
        }
        if self.history.is_some() {
            return self.key_history(key, ctrl);
        }
        if self.mcp.is_some() {
            return self.key_mcp(key, ctrl);
        }
        let in_list = matches!(self.focus, Focus::NewChat | Focus::Pick | Focus::Answer | Focus::Queue);
        let (key, ctrl) = match key.code {
            KeyCode::Char('n') if ctrl && in_list => (KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), false),
            KeyCode::Char('p') if ctrl && in_list => (KeyEvent::new(KeyCode::Up, KeyModifiers::NONE), false),
            _ => (key, ctrl),
        };
        if ctrl && key.code == KeyCode::Char('c') {
            self.help = false;
            self.pending_z = false;
            self.leader = None;
            if self.viewer.take().is_some() {
                return;
            }
            if self.selection.take().is_some() {
                return;
            }
            let just_cleared = self.cleared_at.is_some_and(|t| t.elapsed() < Duration::from_millis(600));
            if self.focus == Focus::NewChat {
                if let Some(nc) = self.new_chat.as_mut().filter(|nc| !nc.sending && (!nc.prompt.trim().is_empty() || !nc.images.is_empty())) {
                    nc.prompt.clear();
                    nc.caret = 0;
                    nc.images.clear();
                    self.cleared_at = Some(Instant::now());
                    return;
                }
                if just_cleared {
                    return;
                }
                self.awaiting = None;
                return self.close_new_chat();
            }
            if self.focus == Focus::Input {
                let name = self.selected.clone().unwrap_or_default();
                let has_text = !self.draft().is_empty() || self.attached.get(&name).is_some_and(|a| !a.is_empty());
                if has_text {
                    self.drafts.remove(&name);
                    self.tails.remove(&name);
                    self.attached.remove(&name);
                    self.suggest_at = 0;
                    self.cleared_at = Some(Instant::now());
                    return;
                }
                if just_cleared {
                    return;
                }
            }
            if matches!(self.focus, Focus::Rail | Focus::Chat | Focus::Input) && self.selected_working() {
                return self.stop_now();
            }
            match self.focus {
                Focus::NewChat => {}
                Focus::Rail | Focus::Chat => self.say("type :q and press enter to close the hive tui", false),
                Focus::Command => self.leave_command(),
                Focus::Filter => {
                    self.filter.clear();
                    self.focus = Focus::Chat;
                    self.rebuild();
                }
                Focus::Input | Focus::Answer | Focus::Pick | Focus::Queue => {
                    self.picker = None;
                    self.focus = Focus::Chat;
                }
            }
            return;
        }
        if self.focus == Focus::Command {
            return self.key_command(key);
        }
        if self.viewer.is_some() {
            return self.key_viewer(key);
        }
        if self.selection.as_ref().is_some_and(|s| s.linewise) && self.focus == Focus::Chat {
            return self.key_visual(key);
        }
        self.selection = None;
        if let Some(name) = self.closing.take() {
            if key.code == KeyCode::Char('y') && !ctrl && !alt {
                self.close_chat(name);
            } else {
                self.say("kept open", false);
            }
            return;
        }
        if self.leader.is_some() {
            return self.key_leader(key);
        }
        if matches!(self.focus, Focus::Rail | Focus::Chat) && !ctrl && !alt {
            if key.code == KeyCode::Char(' ') {
                self.help = false;
                self.pending_z = false;
                self.leader = Some(String::new());
                return;
            }
            if self.pending_z {
                self.pending_z = false;
                if matches!(key.code, KeyCode::Char('Z') | KeyCode::Char('Q')) {
                    self.quit = true;
                    return;
                }
            } else if key.code == KeyCode::Char('Z') {
                self.pending_z = true;
                return;
            }
            if key.code == KeyCode::Char(':') {
                return self.open_command("");
            }
        }
        if self.help {
            self.help = false;
            return;
        }
        if self.focus == Focus::NewChat {
            return self.key_new_chat(key, ctrl, alt);
        }
        if ctrl {
            match key.code {
                KeyCode::Char('n') => return self.step(1),
                KeyCode::Char('p') => return self.step(-1),
                KeyCode::Char('d') => return self.scroll_by(-15),
                KeyCode::Char('u') => return self.scroll_by(15),
                _ => {}
            }
        }
        if self.view != View::Chats && !matches!(self.focus, Focus::Input | Focus::Filter) {
            return self.key_view(key);
        }
        match self.focus {
            Focus::Input => self.key_input(key, ctrl, alt),
            Focus::Filter => self.key_filter(key),
            Focus::Answer => self.key_answer(key),
            Focus::Pick => self.key_pick(key),
            Focus::Queue => self.key_queue(key),
            Focus::Command => self.key_command(key),
            Focus::Rail | Focus::Chat => self.key_normal(key),
            Focus::NewChat => self.key_new_chat(key, ctrl, alt),
        }
    }

    fn open_command(&mut self, prefill: &str) {
        self.help = false;
        self.command_from = Some(self.focus);
        self.command = prefill.to_string();
        self.command_back = 0;
        self.focus = Focus::Command;
    }

    fn key_leader(&mut self, key: KeyEvent) {
        let Some(mut typed) = self.leader.take() else { return };
        match key.code {
            KeyCode::Esc => {}
            KeyCode::Backspace => {
                if typed.pop().is_some() {
                    self.leader = Some(typed);
                }
            }
            KeyCode::Char(c) => {
                typed.push(c);
                match crate::leader::step(&typed) {
                    crate::leader::Step::Wait => self.leader = Some(typed),
                    crate::leader::Step::Run(action) => self.leader_run(action),
                    crate::leader::Step::Miss => self.say(format!("nothing on space {}", typed.replace(' ', "space ")), true),
                }
            }
            _ => {}
        }
    }

    fn leader_run(&mut self, action: &str) {
        match action {
            "@find" => {
                self.view = View::Chats;
                self.focus = Focus::Filter;
                self.filter.clear();
                self.rebuild();
            }
            "@command" => self.open_command(""),
            "@settled" => self.toggle_settled(),
            "@images" => {
                self.view = View::Chats;
                self.open_viewer(None);
            }
            "@new" => self.open_new_chat(String::new()),
            "@history" => self.open_history(),
            "@refresh" => {
                self.refresh = true;
                self.say("refreshing", false);
            }
            "@needs" => {
                self.view = View::Chats;
                self.next_needing();
            }
            "@block+" | "@block-" => {
                self.view = View::Chats;
                self.step_block(if action == "@block+" { 1 } else { -1 });
            }
            "@write" | "@paste" => {
                if self.selected.is_none() {
                    return self.say("no chat in focus", true);
                }
                self.view = View::Chats;
                self.focus = Focus::Input;
                if action == "@paste" {
                    self.attach_clipboard();
                }
            }
            other => self.run_command(other),
        }
    }

    fn key_input(&mut self, key: KeyEvent, ctrl: bool, alt: bool) {
        match key.code {
            KeyCode::Esc => self.focus = Focus::Chat,
            KeyCode::Enter if alt || key.modifiers.contains(KeyModifiers::SHIFT) => self.type_text("\n"),
            KeyCode::Char('j') if ctrl => self.type_text("\n"),
            KeyCode::Enter if !self.suggestions().is_empty() && !self.typed_whole_command() => {
                self.complete();
            }
            KeyCode::Enter => self.send(),
            KeyCode::Char('s') if ctrl => self.send_steering(),
            KeyCode::Char('v') if ctrl || alt => self.attach_clipboard(),
            KeyCode::Char('a') if alt => self.aside_from_input(Focus::Answer),
            KeyCode::Char('q') if alt => self.aside_from_input(Focus::Queue),
            KeyCode::Down if !self.suggestions().is_empty() => {
                let n = self.suggestions().len();
                self.suggest_at = (self.suggest_at + 1) % n;
            }
            KeyCode::Up if !self.suggestions().is_empty() => {
                let n = self.suggestions().len();
                self.suggest_at = (self.suggest_at + n - 1) % n;
            }
            KeyCode::Tab if !self.suggestions().is_empty() => {
                self.complete();
            }
            KeyCode::Tab => self.step_pane(1, true),
            KeyCode::BackTab => self.step_pane(-1, true),
            _ => self.edit_draft(&key),
        }
    }

    fn key_filter(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.filter.clear();
                self.focus = Focus::Chat;
                self.rebuild();
            }
            KeyCode::Enter => {
                let picked = self.selected.clone().filter(|n| self.seat_names().contains(n));
                self.filter.clear();
                self.focus = Focus::Chat;
                self.rebuild();
                if let Some(name) = picked {
                    self.switch_to(Some(name));
                }
            }
            KeyCode::Down => self.step(1),
            KeyCode::Up => self.step(-1),
            KeyCode::Backspace => {
                self.filter.pop();
                self.rebuild();
            }
            KeyCode::Char(c) => {
                self.filter.push(c);
                self.rebuild();
            }
            _ => {}
        }
    }

    fn key_answer(&mut self, key: KeyEvent) {
        let Some(p) = self.asking() else {
            self.leave_aside();
            return;
        };
        self.answering.fit(&p);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let n = p.questions.len();
        let step = self.answering.step;
        if self.answering.writing {
            match key.code {
                KeyCode::Esc => self.answering.writing = false,
                KeyCode::Enter if !key.modifiers.intersects(KeyModifiers::SHIFT | KeyModifiers::ALT) => {
                    self.answering.writing = false;
                    if !self.answering.typed[step].trim().is_empty() || !self.answering.files[step].is_empty() {
                        self.answering.picked[step].clear();
                        self.advance(&p);
                    }
                }
                KeyCode::Char('u') if ctrl => self.answering.typed[step].clear(),
                KeyCode::Char('v') if ctrl => self.attach_to_answer(),
                _ => {
                    let a = &mut self.answering;
                    caret::edit(&mut a.typed[step], &mut a.carets[step], &key);
                }
            }
            return;
        }
        if key.code == KeyCode::Esc {
            self.leave_aside();
            return;
        }
        if key.code == KeyCode::Char('i') {
            self.back_to_input = false;
            self.focus = Focus::Input;
            return self.say("write a message: it drops the question and goes as the answer", false);
        }
        if self.answering.reviewing(&p) {
            match key.code {
                KeyCode::Enter => self.send_answers(&p),
                KeyCode::Char('h') | KeyCode::Left | KeyCode::BackTab | KeyCode::Char('k') | KeyCode::Up => self.answering.go(&p, n - 1),
                KeyCode::Char(c) if c.is_ascii_digit() && c != '0' && (c as usize - '1' as usize) < n => self.answering.go(&p, c as usize - '1' as usize),
                _ => {}
            }
            return;
        }
        let Some(q) = p.questions.get(step) else { return };
        let options = q.options.len();
        let cursor = self.answering.cursor;
        match key.code {
            KeyCode::Char('j') | KeyCode::Down if options > 0 => self.answering.cursor = (cursor + 1) % options,
            KeyCode::Char('k') | KeyCode::Up if options > 0 => self.answering.cursor = (cursor + options - 1) % options,
            KeyCode::Char('l') | KeyCode::Right | KeyCode::Tab if n > 1 => self.answering.go(&p, step + 1),
            KeyCode::Char('h') | KeyCode::Left | KeyCode::BackTab if step > 0 => self.answering.go(&p, step - 1),
            KeyCode::Char('o') => self.answering.writing = true,
            KeyCode::Char('v') if ctrl => {
                self.answering.writing = true;
                self.attach_to_answer();
            }
            KeyCode::Char(' ') if q.multi => self.answering.toggle(&p, cursor),
            KeyCode::Char(c) if q.multi && c.is_ascii_digit() && c != '0' => self.answering.toggle(&p, c as usize - '1' as usize),
            KeyCode::Char(c) if c.is_ascii_digit() && c != '0' => {
                if self.answering.choose(&p, c as usize - '1' as usize) {
                    self.advance(&p);
                }
            }
            KeyCode::Enter if q.multi => {
                if !self.answering.done(&p, step) {
                    self.answering.toggle(&p, cursor);
                }
                self.advance(&p);
            }
            KeyCode::Enter => {
                if options == 0 {
                    self.answering.writing = true;
                } else if self.answering.choose(&p, cursor) {
                    self.advance(&p);
                }
            }
            _ => {}
        }
    }

    fn leave_command(&mut self) {
        self.command.clear();
        self.focus = self.command_from.take().filter(|f| *f != Focus::Rail).unwrap_or(Focus::Chat);
    }

    pub fn command_hits(&self) -> Vec<(&'static str, &'static str)> {
        let typed = self.command.split_whitespace().next().unwrap_or("").to_lowercase();
        if self.command.contains(' ') {
            return Vec::new();
        }
        COMMANDS.iter().filter(|(n, _)| n.starts_with(&typed)).copied().collect()
    }

    fn key_command(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.leave_command(),
            KeyCode::Enter => {
                let line = self.command.trim().to_string();
                self.leave_command();
                if !line.is_empty() {
                    self.command_history.retain(|h| h != &line);
                    self.command_history.push(line.clone());
                    self.run_command(&line);
                }
            }
            KeyCode::Tab => {
                if let Some((name, _)) = self.command_hits().first() {
                    self.command = format!("{name} ");
                }
            }
            KeyCode::Up => {
                if self.command_back < self.command_history.len() {
                    self.command_back += 1;
                    self.command = self.command_history[self.command_history.len() - self.command_back].clone();
                }
            }
            KeyCode::Down => {
                if self.command_back > 1 {
                    self.command_back -= 1;
                    self.command = self.command_history[self.command_history.len() - self.command_back].clone();
                } else {
                    self.command_back = 0;
                    self.command.clear();
                }
            }
            KeyCode::Backspace => {
                if self.command.pop().is_none() {
                    self.leave_command();
                }
            }
            KeyCode::Char(c) => self.command.push(c),
            _ => {}
        }
    }

    fn run_command(&mut self, line: &str) {
        let (head, arg) = match line.split_once(char::is_whitespace) {
            Some((h, a)) => (h.to_lowercase(), a.trim().to_string()),
            None => (line.to_lowercase(), String::new()),
        };
        match head.as_str() {
            "q" | "q!" | "qa" | "qa!" | "qall" | "quit" | "quit!" | "wq" | "wq!" | "wqa" | "x" | "xa" | "exit" => self.quit = true,
            "w" => self.say("nothing to write here; :q closes", false),
            "new" | "spawn" => self.open_new_chat(arg.clone()),
            "history" | "hist" | "his" | "reopen" => {
                self.open_history();
                if let Some(h) = self.history.as_mut() {
                    h.query = arg.clone();
                    h.deep_due = Some(Instant::now());
                }
            }
            "block" | "b" => match arg.parse::<usize>() {
                Ok(n) if n > 0 => {
                    self.view = View::Chats;
                    self.jump_block(n - 1);
                }
                _ => self.say("which block? :block 2", true),
            },
            "move" | "mv" => {
                self.view = View::Chats;
                self.move_chat(&arg);
            }
            "usage" => self.open_view(View::Usage),
            "providers" => self.open_view(View::Providers),
            "prs" | "pr" | "pulls" => self.open_view(View::Prs),
            "worktrees" | "worktree" | "wt" | "trees" => self.open_view(View::Worktrees),
            "chats" => self.view = View::Chats,
            "mode" => match arg.as_str() {
                "smart" | "auto" | "queue" | "steer" => {
                    self.follow_up = if arg == "auto" { "smart".into() } else { arg.clone() };
                    self.follow_up_set = true;
                    self.say(format!("mid-turn messages: {}", self.follow_up), false);
                }
                _ => self.say(format!("mode is {} · :mode smart | queue | steer", self.follow_up), false),
            },
            "close" | "close!" | "bd" | "bd!" => {
                let Some(name) = self.selected.clone() else { return self.say("no chat in focus", true) };
                if head.ends_with('!') {
                    return self.close_chat(name);
                }
                let label = self.seat(&name).map(|s| s.label().to_string()).unwrap_or_else(|| name.clone());
                self.closing = Some(name);
                let warn = if self.selected_working() { " It is working now." } else { "" };
                self.say(format!("close “{label}”?{warn} y closes, any other key keeps it"), true);
            }
            "stop" => {
                self.armed_stop = Some(Instant::now());
                self.stop();
            }
            "queue" => {
                if self.transcript().is_some_and(|t| !t.queued.is_empty()) {
                    self.view = View::Chats;
                    self.queue_at = 0;
                    self.focus = Focus::Queue;
                } else {
                    self.say("nothing waiting in this chat's queue", false);
                }
            }
            "zoom" => self.toggle_zoom(),
            "list" => self.toggle_rail(),
            "mini" => self.toggle_rail_mini(),
            "tools" => self.show_tools = !self.show_tools,
            "find" => {
                self.view = View::Chats;
                self.filter = arg.clone();
                self.focus = Focus::Chat;
                self.rebuild();
                if !self.filter.is_empty() {
                    let first = self.seat_names().first().cloned();
                    self.filter.clear();
                    self.rebuild();
                    match first {
                        Some(name) => self.switch_to(Some(name)),
                        None => self.say(format!("no chat matches {arg}"), true),
                    }
                }
            }
            "help" | "h" => self.help = true,
            "mcp" => self.open_mcp(),
            other if commands::NATIVE.iter().any(|(n, _)| *n == other) => {
                let Some(name) = self.selected.clone() else { return self.say("no chat in focus", true) };
                let seat = self.seat(&name).cloned().unwrap_or_default();
                let (n, p, agent, cmd) = (name.clone(), seat.place.clone(), seat.agent.clone(), other.to_string());
                self.view = View::Chats;
                self.launch(&name, format!("/{cmd}"), None, move || commands::run(&n, &p, &agent, &cmd, &arg));
            }
            other => self.say(format!("not a command: {other} · :help"), true),
        }
    }

    fn toggle_zoom(&mut self) {
        self.zoom = !self.zoom;
        self.side_at = 0;
        if self.focus == Focus::Rail {
            self.focus = Focus::Chat;
        }
        self.sync_panes();
    }

    fn side_items(&self) -> Vec<crate::side::Item> {
        let Some(name) = self.selected.as_deref() else { return Vec::new() };
        crate::side::build(&self.seats, self.prs.as_deref().unwrap_or(&[]), name).items
    }

    fn side_open(&mut self, at: usize, github: bool) {
        use crate::side::Item;
        let Some(item) = self.side_items().get(at).cloned() else { return };
        match item {
            Item::Parent(name) | Item::Sub { name, .. } => {
                if github {
                    return self.say("o opens a pull request · enter goes to the chat", false);
                }
                self.switch_to(Some(name));
                self.side_at = 0;
            }
            Item::Pr(p) => {
                let elsewhere = !p.session.is_empty() && self.selected.as_deref() != Some(p.session.as_str()) && self.seat(&p.session).is_some();
                if elsewhere && !github {
                    self.switch_to(Some(p.session.clone()));
                    self.side_at = 0;
                } else if !p.url.is_empty() {
                    self.open_link(&p.url);
                }
            }
        }
    }

    fn key_side(&mut self, key: KeyEvent) -> bool {
        let n = self.side_items().len();
        match key.code {
            KeyCode::Char('j') | KeyCode::Down if n > 0 => self.side_at = (self.side_at + 1).min(n - 1),
            KeyCode::Char('k') | KeyCode::Up => self.side_at = self.side_at.saturating_sub(1),
            KeyCode::Char('g') | KeyCode::Home => self.side_at = 0,
            KeyCode::Char('G') | KeyCode::End => self.side_at = n.saturating_sub(1),
            KeyCode::Enter => self.side_open(self.side_at, false),
            KeyCode::Char('o') => self.side_open(self.side_at, true),
            KeyCode::Tab | KeyCode::Esc | KeyCode::Char('l') | KeyCode::Right => self.focus = Focus::Chat,
            _ => return false,
        }
        true
    }

    fn key_normal(&mut self, key: KeyEvent) {
        if self.zoom && self.focus == Focus::Rail && self.key_side(key) {
            return;
        }
        if self.zoom && self.focus == Focus::Chat && key.code == KeyCode::Tab && !self.side_hits.is_empty() {
            self.focus = Focus::Rail;
            return;
        }
        match key.code {
            KeyCode::Char('?') => self.help = true,
            KeyCode::Char('v') | KeyCode::Char('V') if self.focus == Focus::Chat => self.start_visual(),
            KeyCode::Char('o') => self.open_viewer(None),
            KeyCode::Char('j') | KeyCode::Down => self.scroll_by(-1),
            KeyCode::Char('k') | KeyCode::Up => self.scroll_by(1),
            KeyCode::PageDown => self.scroll_by(-15),
            KeyCode::PageUp => self.scroll_by(15),
            KeyCode::Char('G') | KeyCode::End => self.scroll_to(0),
            KeyCode::Char('g') | KeyCode::Home => self.scroll_to(usize::MAX / 2),
            KeyCode::Tab if self.focus == Focus::Rail => self.focus = Focus::Chat,
            KeyCode::Tab => self.step_pane(1, true),
            KeyCode::BackTab => self.step_pane(-1, true),
            KeyCode::Char('l') | KeyCode::Right if self.focus == Focus::Rail => self.focus = Focus::Chat,
            KeyCode::Char('l') | KeyCode::Right => self.step_pane(1, false),
            KeyCode::Char('h') | KeyCode::Left if self.focus == Focus::Chat => self.step_pane(-1, false),
            KeyCode::Char('L') => self.shift_chat(1),
            KeyCode::Char('H') => self.shift_chat(-1),
            KeyCode::Char('z') => self.toggle_zoom(),
            KeyCode::Char('\\') => self.toggle_rail(),
            KeyCode::Enter | KeyCode::Char('i') | KeyCode::Char('a') => {
                if self.selected.is_some() {
                    self.focus = if self.pending_questions() > 0 && key.code != KeyCode::Char('i') { Focus::Answer } else { Focus::Input };
                }
            }
            KeyCode::Char('/') => {
                self.focus = Focus::Filter;
                self.filter.clear();
                self.rebuild();
            }
            KeyCode::Esc => {
                if !self.filter.is_empty() {
                    self.filter.clear();
                    self.rebuild();
                }
                self.focus = Focus::Chat;
            }
            KeyCode::Char(']') => self.step_family(1),
            KeyCode::Char('[') => self.step_family(-1),
            KeyCode::Char(c) if c.is_ascii_digit() && c != '0' => self.jump_block(c as usize - '1' as usize),
            KeyCode::Char('n') => self.next_needing(),
            KeyCode::Char('x') => self.stop(),
            KeyCode::Char('t') => self.show_tools = !self.show_tools,
            KeyCode::Char('U') => self.open_view(View::Usage),
            KeyCode::Char('P') => self.open_view(View::Providers),
            KeyCode::Char('m') => {
                self.follow_up = match self.follow_up.as_str() {
                    "smart" => "queue",
                    "queue" => "steer",
                    _ => "smart",
                }
                .into();
                self.follow_up_set = true;
                let about = match self.follow_up.as_str() {
                    "smart" => "auto steer: the router decides if a message mid-turn goes in now or waits",
                    "queue" => "queue: a message mid-turn waits for the turn to end",
                    _ => "steer: a message mid-turn goes into the turn now",
                };
                self.say(about, false);
            }
            KeyCode::Char('Q') | KeyCode::Char('q') => {
                if self.transcript().is_some_and(|t| !t.queued.is_empty()) {
                    self.queue_at = 0;
                    self.focus = Focus::Queue;
                } else {
                    self.say("nothing waiting in this chat's queue", false);
                }
            }
            KeyCode::Char('r') => {
                self.refresh = true;
                self.say("refreshing", false);
            }
            _ => {}
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::{Block, Layout};

    fn app_with(blocks: &[&[&str]]) -> App {
        let mut app = App::new();
        app.places = crate::places::Places::default();
        app.seats = blocks.iter().flat_map(|b| b.iter()).map(|n| Seat { name: n.to_string(), state: "idle".into(), ..Default::default() }).collect();
        app.layout = Some(Layout {
            blocks: blocks.iter().enumerate().map(|(i, b)| Block { id: format!("b{i}"), label: String::new(), keys: b.iter().map(|n| n.to_string()).collect() }).collect(),
            current: Some(0),
            follow_up: None,
        });
        app.rebuild();
        app
    }

    fn press_input(app: &mut App, code: KeyCode, mods: KeyModifiers) {
        let ctrl = mods.contains(KeyModifiers::CONTROL);
        let alt = mods.contains(KeyModifiers::ALT);
        app.key_input(KeyEvent::new(code, mods), ctrl, alt);
    }

    fn typing_in(name: &str) -> App {
        let mut app = app_with(&[&[name]]);
        app.selected = Some(name.into());
        app.transcripts.insert(name.into(), Transcript::open("hive-tui-test-no-such-chat"));
        app.focus = Focus::Input;
        for c in "meio do texto".chars() {
            press_input(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
        }
        app
    }

    #[test]
    fn alt_a_answers_from_the_draft_and_comes_back_to_it() {
        let mut app = typing_in("a");
        let choice = crate::transcript::Choice { label: "sim".into(), description: String::new() };
        let question = crate::transcript::Question { header: "h".into(), question: "segue?".into(), options: vec![choice], multi: false };
        app.transcripts.get_mut("a").unwrap().pending = Some(crate::transcript::Pending { id: "q1".into(), questions: vec![question] });
        press_input(&mut app, KeyCode::Char('a'), KeyModifiers::ALT);
        assert_eq!(app.focus, Focus::Answer);
        assert_eq!(app.draft(), "meio do texto");
        app.key_answer(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.focus, Focus::Input);
        press_input(&mut app, KeyCode::Char('a'), KeyModifiers::ALT);
        app.transcripts.get_mut("a").unwrap().pending = None;
        app.key_answer(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
        assert_eq!(app.focus, Focus::Input);
        assert_eq!(app.draft(), "meio do texto");
        app.focus = Focus::Answer;
        app.transcripts.get_mut("a").unwrap().pending = None;
        app.key_answer(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.focus, Focus::Chat);
    }

    #[test]
    fn alt_q_opens_the_queue_from_the_draft_and_comes_back_to_it() {
        let mut app = typing_in("a");
        press_input(&mut app, KeyCode::Char('q'), KeyModifiers::ALT);
        assert_eq!(app.focus, Focus::Input);
        assert_eq!(app.draft(), "meio do texto");
        app.transcripts.get_mut("a").unwrap().queued = vec![("c1".into(), "depois".into())];
        press_input(&mut app, KeyCode::Char('q'), KeyModifiers::ALT);
        assert_eq!(app.focus, Focus::Queue);
        app.key_queue(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.focus, Focus::Input);
        assert_eq!(app.draft(), "meio do texto");
    }

    #[test]
    fn arrows_move_the_caret_inside_the_draft() {
        let mut app = app_with(&[&["a"]]);
        app.selected = Some("a".into());
        app.focus = Focus::Input;
        let press = |app: &mut App, code: KeyCode, mods: KeyModifiers| {
            let ctrl = mods.contains(KeyModifiers::CONTROL);
            let alt = mods.contains(KeyModifiers::ALT);
            app.key_input(KeyEvent::new(code, mods), ctrl, alt);
        };
        for c in "olá mundo".chars() {
            press(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
        }
        press(&mut app, KeyCode::Left, KeyModifiers::CONTROL);
        press(&mut app, KeyCode::Left, KeyModifiers::NONE);
        press(&mut app, KeyCode::Char(','), KeyModifiers::NONE);
        assert_eq!(app.draft(), "olá, mundo");
        press(&mut app, KeyCode::Home, KeyModifiers::NONE);
        press(&mut app, KeyCode::Delete, KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('O'), KeyModifiers::NONE);
        press(&mut app, KeyCode::End, KeyModifiers::NONE);
        press(&mut app, KeyCode::Backspace, KeyModifiers::NONE);
        assert_eq!(app.draft(), "Olá, mund");
        press(&mut app, KeyCode::Enter, KeyModifiers::SHIFT);
        press(&mut app, KeyCode::Char('x'), KeyModifiers::NONE);
        press(&mut app, KeyCode::Up, KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('!'), KeyModifiers::NONE);
        assert_eq!(app.draft(), "O!lá, mund\nx");
    }

    fn after_closing(blocks: &[&[&str]], closing: &str) -> Option<String> {
        let mut app = app_with(blocks);
        app.switch_to(Some(closing.to_string()));
        app.step_away_from(closing);
        app.selected
    }

    #[test]
    fn closing_a_chat_moves_to_the_one_beside_or_the_block_before() {
        let layout: &[&[&str]] = &[&["zz-a", "zz-b", "zz-c"], &["zz-d"], &["zz-e", "zz-f"]];
        assert_eq!(after_closing(layout, "zz-b").as_deref(), Some("zz-c"));
        assert_eq!(after_closing(layout, "zz-c").as_deref(), Some("zz-b"));
        assert_eq!(after_closing(layout, "zz-d").as_deref(), Some("zz-c"));
        assert_eq!(after_closing(layout, "zz-f").as_deref(), Some("zz-e"));
        let alone_first: &[&[&str]] = &[&["zz-a"], &["zz-d", "zz-e"]];
        assert_eq!(after_closing(alone_first, "zz-a").as_deref(), Some("zz-d"));
    }

    #[test]
    fn moving_a_chat_takes_it_to_the_block_asked_and_keeps_it_in_focus() {
        let mut app = app_with(&[&["zz-a", "zz-b"], &["zz-c"]]);
        app.switch_to(Some("zz-b".into()));
        app.move_chat("next");
        assert_eq!(app.block_seats("b1"), vec!["zz-c".to_string(), "zz-b".to_string()]);
        assert_eq!(app.selected.as_deref(), Some("zz-b"));
        assert_eq!(app.panes(), vec!["zz-c".to_string(), "zz-b".to_string()]);
        app.move_chat("prev");
        assert_eq!(app.block_seats("b0"), vec!["zz-a".to_string(), "zz-b".to_string()]);
        app.move_chat("new");
        assert_eq!(app.blocks_now().len(), 3);
        assert_eq!(app.panes(), vec!["zz-b".to_string()]);
        app.move_chat("1");
        assert_eq!(app.blocks_now()[0].keys, vec!["zz-a".to_string(), "zz-b".to_string()]);
        app.switch_to(Some("zz-c".into()));
        app.move_chat("next");
        assert_eq!(app.block_seats("b1"), vec!["zz-c".to_string()]);
        let mut app = app_with(&[&["zz-a"], &["zz-b"], &["zz-c"]]);
        app.switch_to(Some("zz-b".into()));
        app.move_chat("3");
        assert_eq!(app.block_seats("b2"), vec!["zz-c".to_string(), "zz-b".to_string()]);
        assert!(app.rows.iter().any(|r| matches!(r, Row::Header { label, .. } if label == "block 2")));
        assert!(!app.rows.iter().any(|r| matches!(r, Row::Header { label, .. } if label == "block 3")));
        app.move_chat("2");
        assert_eq!(app.status.as_ref().map(|s| s.0.as_str()), Some("this chat is already in block 2"));
    }

    #[test]
    fn arrows_move_the_caret_in_the_new_chat_prompt() {
        let mut app = app_with(&[&["zz-a"]]);
        app.new_chat = Some(crate::newchat::NewChat::new("abc".into(), "b0".into(), 1));
        app.focus = Focus::NewChat;
        for code in [KeyCode::Left, KeyCode::Left, KeyCode::Char('X')] {
            app.key_new_chat(KeyEvent::new(code, KeyModifiers::NONE), false, false);
        }
        app.key_new_chat(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT), false, false);
        app.on_paste("pq".into());
        let nc = app.new_chat.as_ref().unwrap();
        assert_eq!(nc.prompt, "aX\npqbc");
        assert_eq!(nc.caret, 5);
    }

    #[test]
    fn a_chat_in_no_block_gets_the_next_block() {
        let mut app = app_with(&[&["zz-a"], &["zz-b"]]);
        app.seats.push(Seat { name: "zz-c".into(), state: "idle".into(), ..Default::default() });
        app.seats.push(Seat { name: "zz-kid".into(), by: "zz-a".into(), state: "idle".into(), ..Default::default() });
        app.rebuild();
        assert!(app.rows.iter().any(|r| matches!(r, Row::Header { label, .. } if label == "block 3")));
        assert!(!app.rows.iter().any(|r| matches!(r, Row::Header { label, .. } if label == "outside blocks")));
        assert_eq!(app.block_seats(crate::places::LOOSE_BLOCK), vec!["zz-c".to_string()]);
        app.switch_to(Some("zz-c".into()));
        app.shift_chat(-1);
        assert_eq!(app.block_seats("b1"), vec!["zz-c".to_string()]);
    }

    #[test]
    fn shift_l_and_h_carry_the_chat_across_blocks_and_the_view_follows() {
        let mut app = app_with(&[&["zz-a", "zz-b"], &["zz-c", "zz-d"]]);
        app.switch_to(Some("zz-a".into()));
        app.shift_chat(1);
        assert_eq!(app.panes(), vec!["zz-b".to_string(), "zz-a".to_string()]);
        app.shift_chat(1);
        assert_eq!(app.selected.as_deref(), Some("zz-a"));
        assert_eq!(app.panes(), vec!["zz-a".to_string(), "zz-d".to_string()]);
        assert_eq!(app.block_seats("b0"), vec!["zz-b".to_string(), "zz-c".to_string()]);
        assert_eq!(app.status.as_ref().map(|s| s.0.as_str()), Some("moved to block 2"));
        app.shift_chat(1);
        app.shift_chat(1);
        assert_eq!(app.panes(), vec!["zz-a".to_string()]);
        assert_eq!(app.block_seats("b1"), vec!["zz-d".to_string()]);
        app.shift_chat(1);
        assert_eq!(app.status.as_ref().map(|s| s.0.as_str()), Some("this chat is already the last one"));
        app.shift_chat(-1);
        assert_eq!(app.panes(), vec!["zz-a".to_string()]);
        assert_eq!(app.blocks_now()[2].keys, vec!["zz-d".to_string()]);
        app.shift_chat(-1);
        assert_eq!(app.panes(), vec!["zz-b".to_string(), "zz-a".to_string()]);
        assert_eq!(app.block_seats("b1"), vec!["zz-c".to_string()]);
        app.shift_chat(-1);
        app.shift_chat(-1);
        assert_eq!(app.status.as_ref().map(|s| s.0.as_str()), Some("this chat is already the first one"));
        assert_eq!(app.panes(), vec!["zz-a".to_string(), "zz-b".to_string()]);
    }

    #[test]
    fn responsive_width_spills_block_1_overflow_to_block_2_and_restores() {
        let mut app = app_with(&[&["zz-a", "zz-b", "zz-c", "zz-d"], &["zz-e"]]);
        app.set_width(312);
        assert_eq!(app.block_cap(), Some(4));
        assert_eq!(app.panes(), vec!["zz-a", "zz-b", "zz-c", "zz-d"]);

        app.switch_to(Some("zz-d".into()));
        app.set_width(309);
        assert_eq!(app.block_cap(), Some(3));
        assert_eq!(app.blocks_now()[0].keys, vec!["zz-a", "zz-b", "zz-c"]);
        assert_eq!(app.blocks_now()[1].keys, vec!["zz-d", "zz-e"]);
        assert_eq!(app.selected.as_deref(), Some("zz-d"));
        assert_eq!(app.panes(), vec!["zz-d", "zz-e"]);

        app.set_width(312);
        assert_eq!(app.blocks_now()[0].keys, vec!["zz-a", "zz-b", "zz-c", "zz-d"]);
        assert_eq!(app.blocks_now()[1].keys, vec!["zz-e"]);
        assert_eq!(app.panes(), vec!["zz-a", "zz-b", "zz-c", "zz-d"]);

        app.switch_to(Some("zz-a".into()));
        app.set_width(379);
        assert_eq!(app.block_cap(), Some(5));
        assert_eq!(app.target_for_new(), ("b0".to_string(), 1));
    }

    #[test]
    fn sub_chat_squeezes_inside_its_parent_block_without_spilling() {
        let mut app = app_with(&[&["zz-a", "zz-b", "zz-c", "zz-d"]]);
        app.seats.push(Seat { name: "zz-sub".into(), by: "zz-a".into(), state: "idle".into(), ..Default::default() });
        app.set_width(312);
        app.rebuild();
        assert_eq!(app.panes(), vec!["zz-a", "zz-b", "zz-c", "zz-d"]);

        app.switch_to(Some("zz-sub".into()));
        assert_eq!(app.panes(), vec!["zz-a", "zz-b", "zz-c", "zz-d", "zz-sub"]);
        assert_eq!(app.blocks_now().len(), 1);
    }

    #[test]
    fn toggling_rail_and_moving_chats_respect_current_width() {
        let mut app = app_with(&[&["zz-a", "zz-b", "zz-c", "zz-d"]]);
        app.set_width(300);
        assert_eq!(app.block_cap(), Some(3));
        assert_eq!(app.blocks_now().len(), 2);
        assert_eq!(app.blocks_now()[1].keys, vec!["zz-d"]);

        app.toggle_rail();
        assert_eq!(app.block_cap(), Some(4));
        assert_eq!(app.blocks_now().len(), 1);
        assert_eq!(app.panes(), vec!["zz-a", "zz-b", "zz-c", "zz-d"]);

        app.toggle_rail();
        app.switch_to(Some("zz-d".into()));
        app.move_chat("1");
        assert_eq!(app.status.as_ref().map(|s| s.0.as_str()), Some("block 1 is full at this width"));
        assert_eq!(app.blocks_now()[1].keys, vec!["zz-d"]);
    }

    #[test]
    fn zoom_shows_a_side_with_the_session_prs_and_sub_chats_and_tab_walks_it() {
        let mut app = app_with(&[&["zz-boss"]]);
        app.loaded = true;
        app.seats[0].title = "Painel de sessão no zoom".into();
        app.seats[0].agent = "claude".into();
        app.seats[0].model = "opus".into();
        app.seats[0].repo = "o/hive-tui".into();
        app.seats[0].branch = "side-panel".into();
        app.seats.push(Seat { name: "zz-kid".into(), title: "Backend da rota".into(), by: "zz-boss".into(), state: "working".into(), model: "sonnet".into(), ..Default::default() });
        app.seats.push(Seat { name: "zz-grand".into(), title: "Testes".into(), by: "zz-kid".into(), state: "done".into(), ..Default::default() });
        app.prs = Some(vec![
            crate::prs::Pr { key: "o/api#12".into(), repo: "o/api".into(), number: 12, title: "feat: side panel".into(), state: "open".into(), ci: "failed".into(), session: "zz-boss".into(), ..Default::default() },
            crate::prs::Pr { key: "o/api#13".into(), repo: "o/api".into(), number: 13, title: "fix: route".into(), state: "open".into(), ci: "running".into(), session: "zz-kid".into(), ..Default::default() },
        ]);
        app.rebuild();
        app.switch_to(Some("zz-boss".into()));
        app.set_width(140);
        app.toggle_zoom();
        let backend = ratatui::backend::TestBackend::new(140, 34);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|f| crate::ui::draw(f, &mut app)).unwrap();
        let buf = terminal.backend().buffer().clone();
        let screen: Vec<String> = (0..34).map(|y| (0..140).map(|x| buf[(x, y)].symbol()).collect::<String>()).collect();
        if std::env::var_os("SHOW_SIDE").is_some() {
            eprintln!("{}", screen.join("\n"));
        }
        let all = screen.join("\n");
        for want in ["SESSION", "Painel de sessão no zoom", "PULL REQUESTS", "api#12", "a check failed", "api#13", "checks running · Backend da rota", "SUB CHATS", "Testes", "⎇ side-panel"] {
            assert!(all.contains(want), "missing {want}\n{all}");
        }
        assert!(app.views["zz-boss"].area.x >= 40);
        assert!(!app.side_hits.is_empty());

        app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.focus, Focus::Rail);
        let kid_at = app.side_items().iter().position(|i| matches!(i, crate::side::Item::Sub { name, .. } if name == "zz-kid")).unwrap();
        for _ in 0..kid_at {
            app.on_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE));
        }
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.selected.as_deref(), Some("zz-kid"));
        assert!(app.zoom);
        assert_eq!(app.focus, Focus::Rail);
        assert_eq!(app.side_items().first(), Some(&crate::side::Item::Parent("zz-boss".into())));
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.selected.as_deref(), Some("zz-boss"));
        app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.focus, Focus::Chat);
        app.on_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE));
        assert!(!app.zoom);
    }

    #[test]
    fn space_l_minimizes_rail_to_thin_strip_and_frees_block_width() {
        let mut app = app_with(&[&["zz-a", "zz-b", "zz-c", "zz-d"]]);
        app.loaded = true;
        app.set_width(284);
        assert_eq!(app.block_cap(), Some(3));
        assert_eq!(app.blocks_now().len(), 2);

        app.leader_run("mini");
        assert!(app.rail && app.rail_mini && app.rail_is_mini());
        assert_eq!(app.block_cap(), Some(4));
        assert_eq!(app.blocks_now().len(), 1);
        assert_eq!(app.panes(), vec!["zz-a", "zz-b", "zz-c", "zz-d"]);

        let backend = ratatui::backend::TestBackend::new(284, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|f| crate::ui::draw(f, &mut app)).unwrap();
        let buf = terminal.backend().buffer();
        let rail_row = |y: u16| (0..8).map(|x| buf[(x, y)].symbol()).collect::<String>();
        assert_eq!(rail_row(0), " hive   ");
        assert_eq!(rail_row(1), " ─────  ");
        assert_eq!(rail_row(2), " B1 ◂   ");
        assert_eq!(rail_row(3), "▌ · 1   ");
        assert_eq!(app.rail_hits.len(), 4);
        assert!(app.rail_hits.iter().all(|(r, _)| r.width == 7 && r.height == 1));
        assert_eq!(app.views["zz-a"].area.x, 8);

        app.focus = Focus::Filter;
        assert!(!app.rail_is_mini());
        app.focus = Focus::Chat;
        assert!(app.rail_is_mini());

        app.toggle_rail();
        assert!(!app.rail);
        app.leader_run("mini");
        assert!(app.rail && app.rail_is_mini());

        app.leader_run("mini");
        assert!(app.rail && !app.rail_mini);
        assert_eq!(app.block_cap(), Some(3));
    }

    fn worktrees_app() -> App {
        let mut app = app_with(&[&["zz-a"]]);
        app.view = View::Worktrees;
        let report = crate::worktrees::parse(&serde_json::json!({
            "hours": 1, "idle": 2, "sweep": 1, "stale": 0, "staleHours": 72, "sized": true, "bytes": 30, "idleBytes": 10,
            "trees": [
                { "repo": "api", "path": "/hub/.worktrees/a", "branch": "feat-a", "idle": true, "sweep": true, "bytes": 10 },
                { "repo": "api", "path": "/hub/.worktrees/b", "branch": "feat-b", "idle": true, "keep": "loose", "loose": 2, "bytes": 20 },
                { "repo": "web", "path": "/hub/.worktrees/c", "branch": "feat-c", "seat": "zz-a", "keep": "seat", "bytes": 0 }
            ]
        }));
        app.on_msg(Msg::Worktrees(Ok(report)));
        app
    }

    fn press(app: &mut App, c: char) {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }

    #[test]
    fn sweeping_worktrees_asks_first_and_only_y_runs_it() {
        use crate::worktrees::Ask;
        let mut app = worktrees_app();
        assert_eq!(app.wt_pick, "/hub/.worktrees/b");
        press(&mut app, 's');
        assert_eq!(app.wt_ask, Some(Ask::Sweep { hours: 1 }));
        press(&mut app, 'n');
        assert!(app.wt_ask.is_none() && app.wt_busy.is_none());
        press(&mut app, 's');
        press(&mut app, 'y');
        assert!(app.wt_ask.is_none() && app.wt_busy.is_some());
        press(&mut app, 's');
        assert!(app.wt_ask.is_none(), "no second sweep while one runs");
        app.on_msg(Msg::Swept(Ok(crate::worktrees::Swept { removed: 1, kept: 1, freed: 10 })));
        assert!(app.wt_busy.is_none());
        assert!(app.status.as_ref().is_some_and(|(text, _, _)| text.starts_with("swept 1 worktree")));
    }

    #[test]
    fn deleting_one_worktree_forces_only_what_holds_work_and_never_a_chat_folder() {
        use crate::worktrees::Ask;
        let mut app = worktrees_app();
        press(&mut app, 'd');
        assert_eq!(app.wt_ask, Some(Ask::Remove { path: "/hub/.worktrees/b".into(), force: true }));
        press(&mut app, 'x');
        press(&mut app, 'j');
        assert_eq!(app.wt_pick, "/hub/.worktrees/a");
        press(&mut app, 'd');
        assert_eq!(app.wt_ask, Some(Ask::Remove { path: "/hub/.worktrees/a".into(), force: false }));
        press(&mut app, 'x');
        press(&mut app, 'G');
        assert_eq!(app.wt_pick, "/hub/.worktrees/c");
        press(&mut app, 'd');
        assert!(app.wt_ask.is_none());
        press(&mut app, 'S');
        assert!(app.wt_ask.is_none());
        press(&mut app, 'h');
        assert_eq!(app.wt_hours, 3);
    }
}
