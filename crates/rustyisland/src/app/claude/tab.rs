//! The Claude tab of the open island: every session as a card, the ones that need the user first.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use island_core::claude::hook::Answer;
use island_core::claude::usage::{self, Window as Spell};
use island_core::claude::{Activity, Ask, Session, State, model_name};
use island_core::i18n::Arg;
use island_core::state::{Mode, Tab};

use super::ring::{self, AMBER, CLAY, GREEN};
use crate::app::IslandView;
use crate::win::claude::{Link, Place};
use crate::win::{self, Event};

thread_local! {
    /// How far the list is scrolled. Kept here and not in the view: the view is upstream's, and gets no new field.
    static SCROLL: ScrollHandle = ScrollHandle::new();
}

/// How much of a command a card shows. What does not fit here cannot be allowed here: nothing is allowed unread.
const ASK_LINES: usize = 3;
const ASK_LINE: usize = 60;

/// The requests answered in the island, until the session's file says that the answer has arrived: the buttons go at
/// once, and a second click cannot send a second answer.
static SENT: Mutex<Vec<(String, Answer)>> = Mutex::new(Vec::new());

fn sent(ask: &str) -> Option<Answer> {
    SENT.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(id, _)| id == ask).map(|(_, answer)| *answer)
}

fn send(ask: &str, answer: Answer) {
    if !win::claude::answer(ask, answer) {
        return;
    }
    let mut sent = SENT.lock().unwrap_or_else(|e| e.into_inner());
    sent.push((ask.to_string(), answer));
    let extra = sent.len().saturating_sub(16);
    sent.drain(..extra);
}

/// How tall a line of a command is set, and the row of the buttons below it, in design px.
const CODE_LINE: f32 = 15.0;
const BUTTONS: f32 = 22.0;
/// How tall the line of the plan's figures is, below the cards.
const LIMITS: f32 = 16.0;

/// The lines of a command as a card shows them, and whether that is the whole of it. A request that names nothing
/// (a tool the hook knows no words for) is not whole either: there is nothing to read.
pub(super) fn ask_lines(target: &str) -> (Vec<&str>, bool) {
    let lines: Vec<&str> = target.lines().collect();
    let whole = !lines.is_empty() && lines.len() <= ASK_LINES && lines.iter().all(|line| line.chars().count() <= ASK_LINE) && !target.ends_with('…');
    (lines.into_iter().take(ASK_LINES).collect(), whole)
}

/// How tall a command is as a card sets it, in design px. Nothing where the request names nothing.
pub(super) fn code_height(target: &str) -> f32 {
    match ask_lines(target).0.len() {
        0 => 0.0,
        lines => 10.0 + CODE_LINE * lines as f32,
    }
}

/// How tall a request is in a card: the command, and the buttons below it.
pub(super) fn ask_height(target: &str) -> f32 {
    let code = code_height(target);
    if code > 0.0 { code + 5.0 + BUTTONS } else { BUTTONS }
}

/// How tall a line of the empty tab is that connects Claude Code in one place.
const CONNECT: f32 = 20.0;

/// How tall the cards are together, in design px: for the height of the open island.
pub(super) fn height(sessions: &[Session], unix: u64) -> f32 {
    let card = |s: &Session| if s.answerable(unix) { 46.0 + 5.0 + ask_height(&s.target) + 2.0 } else { 46.0 };
    let limits = if win::claude::usage().is_some() { 5.0 + LIMITS } else { 0.0 };
    if sessions.is_empty() {
        // the two lines that say so, and a line for each place Claude Code can be connected in
        let places = if win::claude_hook::has_wsl() { 2.0 } else { 1.0 };
        return 12.0 + 20.0 + 17.0 + (CONNECT + 3.0) * places + 3.0 + limits;
    }
    sessions.iter().map(card).sum::<f32>() + 4.0 * sessions.len().saturating_sub(1) as f32 + limits
}

/// A time as a stopwatch shows it: "0:42", "12:05", "1:02:33".
pub(super) fn clock(secs: u64) -> String {
    let (hours, minutes, seconds) = (secs / 3600, secs / 60 % 60, secs % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

impl IslandView {
    /// The tab's icon in the tab bar, drawn as upstream's `tab_icon` draws its own, with Claude's mark in the place of
    /// an icon of the set and in the same plain colours as the other tabs' icons. None while the fork's "Claude" switch
    /// is off, which takes the tab away.
    pub(in crate::app) fn claude_tab_icon(&self, on_dark_media: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !win::claude::switches().sessions {
            return None;
        }
        let k = self.layout.scale;
        let on = self.island.tab() == Tab::Claude;
        let (fg_on, fg_off) = if on_dark_media { (0xf2f2f5, 0xc8c8d2) } else { (self.pal.text, self.pal.dim) };
        Some(
            div()
                .id("tab-claude")
                .w(px(26.0 * k))
                .h(px(26.0 * k))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(1.5 * k))
                .cursor_pointer()
                .child(ring::mark(14.0 * k, if on { fg_on } else { fg_off }))
                .child(div().size(px(3.0 * k)).rounded_full().bg(rgb(if on { fg_on } else { 0x000000 })).opacity(if on { 1.0 } else { 0.0 }))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.island.select_tab(Tab::Claude);
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    /// The tab's page: a line that sums the sessions up, and their cards.
    pub(in crate::app) fn claude_body(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let k = self.layout.scale;
        let p = self.pal;
        let sessions = super::shown();
        let unix = win::unix_now();
        let moving = (!self.settings.reduce_motion).then(|| self.now());
        let waiting = sessions.iter().filter(|s| s.state.waiting()).count();
        let working = sessions.iter().filter(|s| s.state == State::Working && !s.faded(unix)).count();

        let chip = |text: String, bg: Rgba, fg: u32| {
            div().flex_none().px(px(6.0 * k)).py(px(1.5 * k)).rounded_full().bg(bg).text_color(rgb(fg)).text_size(px(10.5 * k)).child(text)
        };
        let count = |key: &str, n: usize| self.trf(key, &[Arg::Named("n", &n.to_string())]);
        let mut header = div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.0 * k))
            .px(px(2.0 * k))
            .child(div().text_size(px(12.5 * k)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.text)).child("Claude"));
        if waiting > 0 {
            header = header.child(chip(count("{n} waiting", waiting), rgba((AMBER << 8) | 0x38), AMBER));
        }
        if working > 0 {
            header = header.child(chip(count("{n} working", working), rgba(p.chip_off_bg), p.text));
        }
        // At the header's right end: how many sessions there are, and whether their news opens a peek, in the look of
        // the Notifications tab's own switch for that.
        let switches = win::claude::switches();
        let quiet = !switches.popups;
        header = header.child(
            div()
                .ml_auto()
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0 * k))
                .children((!sessions.is_empty()).then(|| div().text_size(px(10.5 * k)).text_color(rgb(p.dim)).child(count("{n} open", sessions.len()))))
                .child(
                    div()
                        .id("claude-popups")
                        .flex_none()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0 * k))
                        .px(px(6.0 * k))
                        .py(px(2.5 * k))
                        .rounded_md()
                        .cursor_pointer()
                        .bg(rgba(if quiet { p.chip_on_bg } else { p.chip_off_bg }))
                        .text_color(rgb(if quiet { p.chip_on_text } else { p.text }))
                        .text_size(px(10.5 * k))
                        .child(Self::icon(if quiet { "icons/bell-off.svg" } else { "icons/bell.svg" }, 10.5 * k, if quiet { p.chip_on_text } else { p.text }))
                        .child(if quiet { self.tr("Popups off") } else { self.tr("Popups") })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.claude_switch(cx, |s| s.popups = !s.popups);
                            cx.stop_propagation();
                        })),
                )
        );


        let mut col = div().flex().flex_col().gap(px(4.0 * k));
        for s in &sessions {
            col = col.child(self.claude_card(s, unix, moving, window, cx));
        }
        if sessions.is_empty() {
            col = col.child(
                div()
                    .p(px(6.0 * k))
                    .flex()
                    .flex_col()
                    .gap(px(3.0 * k))
                    .text_size(px(12.0 * k))
                    .text_color(rgb(p.dim))
                    .child(self.tr("No Claude Code session is open"))
                    .child(div().text_size(px(10.5 * k)).child(self.tr("Sessions show up here once Claude Code is connected:")))
                    .child(self.claude_connect(Place::Windows, self.tr("Claude Code on Windows"), cx))
                    .children(win::claude_hook::has_wsl().then(|| self.claude_connect(Place::Wsl, self.tr("Claude Code in WSL"), cx))),
            );
        }
        let list = SCROLL.with(|handle| self.scrolled("claude-list", handle, col));
        div().flex_1().min_h(px(0.0)).flex().flex_col().gap(px(5.0 * k)).child(header).child(list).children(self.claude_limits(unix)).into_any_element()
    }

    /// A line of the empty tab for one of the places Claude Code runs in: whether its hook is in place, and a button
    /// that installs it. The installer's own last words stand there where it did not get through.
    fn claude_connect(&self, place: Place, label: String, cx: &mut Context<Self>) -> Div {
        let k = self.layout.scale;
        let p = self.pal;
        let small = |text: String, color: u32| div().min_w(px(0.0)).text_size(px(10.5 * k)).line_height(px(16.0 * k)).text_color(rgb(color)).truncate().child(text);
        let button = |label: String| {
            div()
                .id(if place == Place::Wsl { "claude-connect-wsl" } else { "claude-connect-windows" })
                .flex_none()
                .px(px(9.0 * k))
                .rounded_lg()
                .cursor_pointer()
                .text_size(px(10.5 * k))
                .line_height(px(18.0 * k))
                .bg(rgba(p.chip_on_bg))
                .text_color(rgb(p.chip_on_text))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    // every view shows how it went: the watcher's own event makes them draw anew
                    let tx = this.tx.clone();
                    win::claude::connect(place, move || {
                        let _ = tx.send(Event::Claude { sessions: super::current().clone(), alerts: Vec::new() });
                    });
                    cx.stop_propagation();
                    cx.notify();
                }))
        };
        let row = div().h(px(CONNECT * k)).flex().flex_row().items_center().gap(px(8.0 * k)).child(div().flex_none().text_size(px(11.5 * k)).text_color(rgb(p.text)).child(label));
        match win::claude::link(place) {
            Link::On => row.child(small(self.tr("Connected"), GREEN)),
            Link::Busy => row.child(small(self.tr("Connecting…"), p.dim)),
            Link::Off => row.child(div().flex_1()).child(button(self.tr("Connect"))),
            Link::Failed(said) => row.child(small(said, AMBER).flex_1()).child(button(self.tr("Try again"))),
        }
    }

    /// How much of the plan is used, in one line below the cards: the five hours and the week, each with a bar, its
    /// per cent and the time until it starts anew. Claude Code fetches the figures when it sees fit, so its copy of
    /// them can be hours old: the line is then dim and says how old. None where no figures are known.
    fn claude_limits(&self, unix: u64) -> Option<Div> {
        let figures = win::claude::usage()?;
        let k = self.layout.scale;
        let p = self.pal;
        let small = |text: String, color: u32| div().flex_none().text_size(px(10.5 * k)).line_height(px(LIMITS * k)).text_color(rgb(color)).child(text);
        let meter = |label: String, spell: Spell| {
            // a spell that has started anew since the figures were fetched: what it held says nothing now
            let known = !spell.passed(unix);
            let full = if known { (spell.used / 100.0).clamp(0.0, 1.0) } else { 0.0 };
            let bar = div().h_full().w(relative(full)).rounded_full().bg(rgb(if spell.used >= 80.0 { AMBER } else { CLAY }));
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0 * k))
                .child(small(label, p.dim))
                .child(div().flex_1().min_w(px(12.0 * k)).h(px(4.0 * k)).rounded_full().bg(rgba(p.track)).child(bar))
                .child(small(if known { format!("{}%", spell.percent()) } else { "–".into() }, p.text).font_family(self.mono_font.clone()))
                .children(spell.left(unix).map(|left| {
                    div()
                        .flex_none()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2.0 * k))
                        .child(Self::icon(IconName::RotateCcw.path(), 9.0 * k, p.dim))
                        .child(small(usage::span(left), p.dim))
                }))
        };
        let old = figures.stale(unix);
        Some(
            div()
                .flex_none()
                .h(px(LIMITS * k))
                .px(px(2.0 * k))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0 * k))
                .when(old, |d| d.opacity(0.6))
                .children(figures.five_hour.map(|spell| meter(self.tr("5 h"), spell)))
                .children(figures.week.map(|spell| meter(self.tr("Week"), spell)))
                .children(old.then(|| small(self.trf("{age} old", &[Arg::Named("age", &self.ago_text(unix, figures.fetched_at))]), p.dim))),
        )
    }

    /// One session: its ring with the program it runs in, what it is called and where, what it does or asks or has
    /// answered, and for how long. A click goes to its window.
    fn claude_card(&self, s: &Session, unix: u64, moving: Option<f64>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let k = self.layout.scale;
        let p = self.pal;
        let faded = s.faded(unix);
        let waiting = s.state.waiting();
        let (open, forget) = (s.id.clone(), s.id.clone());
        // beside the name: the project where the session has a title of its own, and that it runs in WSL
        let place = if s.source.starts_with("wsl:") { "WSL" } else { "" };
        let tag = match (s.title.is_empty(), place.is_empty()) {
            (true, _) => place.to_string(),
            (false, true) => s.project.clone(),
            (false, false) => format!("{} · {place}", s.project),
        };
        let (line, line_color, mono) = self.claude_line(s);
        let time = match s.state {
            State::Working | State::WaitingPermission | State::WaitingQuestion => s.prompted_at().map(|at| clock(unix.saturating_sub(at))),
            State::Done | State::Idle => None,
        }
        .unwrap_or_else(|| self.ago_text(unix, s.updated_at));
        let small: Vec<String> = [(!s.model.is_empty()).then(|| model_name(&s.model)), s.context_percent().map(|pc| format!("{pc}%"))].into_iter().flatten().collect();
        let gone = !waiting && s.state != State::Working;
        // the island may answer this request: the command stands below, whole, with the buttons
        let ask = s.ask.as_ref().filter(|_| s.answerable(unix));
        let (line, line_color, mono) = match ask {
            Some(_) if matches!(s.tool.as_str(), "Bash" | "PowerShell") => (self.tr("Wants to run a command"), p.dim, false),
            Some(_) => (self.trf("Wants to use {name}", &[Arg::Named("name", &s.tool)]), p.dim, false),
            None => (line, line_color, mono),
        };

        let row = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(9.0 * k))
            .child(ring::ring(s.state, faded, 32.0 * k, 2.0 * k, p.chip_off_bg, moving.filter(|_| !faded), ring::host_icon(s.host, 17.0 * k, p.dim)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(5.0 * k))
                            .child(div().min_w(px(0.0)).child(self.scroll_text(
                                format!("claude-card-{}", s.id),
                                s.name().to_string().into(),
                                12.5,
                                true,
                                p.text,
                                &self.active_font(),
                                false,
                                true,
                                true,
                                window,
                                cx,
                            )))
                            .children((!tag.is_empty()).then(|| div().flex_none().text_size(px(10.5 * k)).text_color(rgb(p.dim)).child(tag))),
                    )
                    .child(
                        div()
                            .text_size(px(11.0 * k))
                            .text_color(rgb(line_color))
                            .when(mono, |d| d.font_family(self.mono_font.clone()))
                            .truncate()
                            .child(line),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(1.0 * k))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(5.0 * k))
                            // a dot for news not looked at yet: it began to wait or has finished
                            .children(self.claude_news(&s.id).then(|| div().size(px(5.0 * k)).rounded_full().bg(rgb(self.accent()))))
                            .child(div().font_family(self.mono_font.clone()).text_size(px(10.5 * k)).text_color(rgb(if gone { p.dim } else { p.text })).child(time))
                            // a session that is done or idle can be taken off the list: one that died says nothing
                            .children(gone.then(|| {
                                div()
                                    .id(SharedString::from(format!("claude-card-x-{}", s.id)))
                                    .cursor_pointer()
                                    .child(Self::icon("icons/x.svg", 10.5 * k, p.dim))
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        // the watcher sees the file go and sends the list without it
                                        win::claude::forget(&forget);
                                        cx.stop_propagation();
                                    }))
                            })),
                    )
                    .children((!small.is_empty()).then(|| div().text_size(px(10.0 * k)).text_color(rgb(p.dim)).child(small.join(" · ")))),
            );

        div()
            .id(SharedString::from(format!("claude-card-{}", s.id)))
            .w_full()
            .flex()
            .flex_col()
            .gap(px(5.0 * k))
            .px(px(7.0 * k))
            .py(px(6.0 * k))
            .rounded_xl()
            .cursor_pointer()
            .bg(if waiting { rgba((AMBER << 8) | 0x26) } else { rgba(p.card) })
            .hover(move |d| d.bg(rgba(p.hover)))
            .when(faded, |d| d.opacity(0.55))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.claude_open(&open, cx);
                cx.stop_propagation();
            }))
            .child(row)
            .children(ask.map(|ask| self.claude_ask(s, ask, cx)))
            .into_any_element()
    }

    /// The request of a card, where the island may answer it: what is asked, as it was written, and the buttons. A
    /// command that does not fit the card is not allowed from it: the card then sends the user to the session's
    /// window, where all of it can be read. To deny is safe either way.
    pub(super) fn claude_ask(&self, s: &Session, ask: &Ask, cx: &mut Context<Self>) -> AnyElement {
        let k = self.layout.scale;
        let p = self.pal;
        let whole = ask_lines(&s.target).1;
        let note = |text: String| div().text_size(px(10.5 * k)).line_height(px(14.0 * k)).text_color(rgb(p.dim)).truncate().child(text);
        let button = |what: &str, label: String, strong: bool, answer: Answer| {
            let id = ask.id.clone();
            div()
                .id(SharedString::from(format!("claude-{what}-{}", s.id)))
                .flex_none()
                .px(px(10.0 * k))
                .py(px(3.0 * k))
                .rounded_lg()
                .cursor_pointer()
                .text_size(px(11.0 * k))
                .line_height(px((BUTTONS - 6.0) * k))
                .bg(rgba(if strong { p.chip_on_bg } else { p.chip_off_bg }))
                .text_color(rgb(if strong { p.chip_on_text } else { p.text }))
                .child(label)
                .on_click(cx.listener(move |_, _, _, cx| {
                    send(&id, answer);
                    cx.stop_propagation();
                    cx.notify();
                }))
        };
        let mut buttons = div().h(px(BUTTONS * k)).flex_none().flex().flex_row().items_center().gap(px(6.0 * k));
        buttons = match sent(&ask.id) {
            Some(Answer::Allow) => buttons.child(note(self.tr("Allowed"))),
            Some(Answer::Deny) => buttons.child(note(self.tr("Denied"))),
            None if whole => buttons.child(button("allow", self.tr("Allow"), true, Answer::Allow)).child(button("deny", self.tr("Deny"), false, Answer::Deny)),
            None if s.target.is_empty() => buttons.child(button("deny", self.tr("Deny"), false, Answer::Deny)).child(note(self.tr("Open it to see what it asks"))),
            None => buttons.child(button("deny", self.tr("Deny"), false, Answer::Deny)).child(note(self.tr("Open it to read all of the command"))),
        };
        div().flex().flex_col().gap(px(5.0 * k)).children((!s.target.is_empty()).then(|| self.claude_code(s))).child(buttons).into_any_element()
    }

    /// What a session asks to do, as it was written: the first lines of it, in the fixed-width font.
    pub(super) fn claude_code(&self, s: &Session) -> Div {
        let k = self.layout.scale;
        let mut code = div()
            .flex()
            .flex_col()
            .rounded(px(7.0 * k))
            .px(px(8.0 * k))
            .py(px(5.0 * k))
            .bg(rgba(0x00000048))
            .font_family(self.mono_font.clone())
            .text_size(px(11.0 * k))
            .line_height(px(CODE_LINE * k))
            .text_color(rgb(self.pal.text));
        for line in ask_lines(&s.target).0 {
            code = code.child(div().truncate().child(line.to_string()));
        }
        code
    }

    /// A card's second line, its colour, and whether it is a command to be set in the fixed-width font.
    fn claude_line(&self, s: &Session) -> (String, u32, bool) {
        let dim = self.pal.dim;
        let named = |key: &str, name: &str| self.trf(key, &[Arg::Named("name", name)]);
        match s.state {
            State::WaitingPermission => {
                let what = s.target.lines().find(|line| !line.trim().is_empty()).unwrap_or("").trim();
                if what.is_empty() {
                    (s.detail.clone(), AMBER, false)
                } else if matches!(s.tool.as_str(), "Bash" | "PowerShell") {
                    (what.to_string(), AMBER, true)
                } else {
                    (format!("{} {what}", s.tool), AMBER, true)
                }
            }
            State::WaitingQuestion => (s.detail.clone(), AMBER, false),
            State::Working => match s.activity() {
                // before its first tool, and between two: the prompt it works on
                Activity::Thinking if !s.detail.is_empty() => (s.detail.clone(), dim, false),
                Activity::Thinking => (self.tr("Thinking"), dim, false),
                Activity::Running(command) => (named("Running {name}", command), dim, false),
                Activity::Editing(file) => (named("Editing {name}", file), dim, false),
                Activity::Reading(file) => (named("Reading {name}", file), dim, false),
                Activity::Searching => (self.tr("Searching"), dim, false),
                Activity::Browsing => (self.tr("Browsing the web"), dim, false),
                Activity::Using(tool) => (named("Using {name}", tool), dim, false),
            },
            State::Done => (s.detail.clone(), dim, false),
            State::Idle => (self.tr("Nothing asked yet"), dim, false),
        }
    }

    /// Keeps the island drawn anew while something of the fork's moves on it: a ring that turns or breathes, a time
    /// that counts; in the tab, on a session's card where the island peeks, and on the closed island. Fifteen pictures
    /// a second are enough for a ring; with "Reduce motion" the rings stand still and only the times count, once a
    /// second. Nothing is asked for while none of it is on show.
    pub(in crate::app) fn claude_keep_moving(&mut self, cx: &mut Context<Self>) {
        /// A wake-up is on its way: one is enough, however often the view is drawn meanwhile.
        static ON_ITS_WAY: AtomicBool = AtomicBool::new(false);
        let moves = match self.island.mode() {
            Mode::Open => {
                let unix = win::unix_now();
                self.island.tab() == Tab::Claude && super::shown().iter().any(|s| !s.faded(unix) && (s.state == State::Working || s.state.waiting()))
            }
            Mode::Peek => self.claude_peek_moves(),
            Mode::Closed => self.claude_mini_shown(),
        };
        if !moves || ON_ITS_WAY.swap(true, Ordering::Relaxed) {
            return;
        }
        let pause = Duration::from_millis(if self.settings.reduce_motion { 1000 } else { 66 });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(pause).await;
            ON_ITS_WAY.store(false, Ordering::Relaxed);
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    // by name: the toolkit has a `test` of its own, which `super::*` would put in the place of Rust's
    use super::{ASK_LINE, ASK_LINES, BUTTONS, CODE_LINE, ask_height, ask_lines, clock, code_height};

    #[test]
    fn only_a_command_that_fits_the_card_is_whole() {
        assert!(ask_lines("npm run migrate --env staging").1);
        assert!(ask_lines("cd deploy\n./check.sh --all\n./release.sh").1);
        assert!(ask_lines(&"x".repeat(ASK_LINE)).1);
        // a fourth line, a line that is too long, a command the hook has cut short
        assert_eq!(ask_lines("a\nb\nc\nd"), (vec!["a", "b", "c"], false));
        assert!(!ask_lines(&"x".repeat(ASK_LINE + 1)).1);
        assert!(!ask_lines("git commit -m …").1);
    }

    #[test]
    fn a_request_that_names_nothing_is_not_whole() {
        assert_eq!(ask_lines(""), (Vec::new(), false));
    }

    #[test]
    fn a_request_is_as_tall_as_its_command_and_its_buttons() {
        assert_eq!((code_height(""), ask_height("")), (0.0, BUTTONS));
        assert_eq!(code_height("ls"), 10.0 + CODE_LINE);
        // no taller than the lines a card shows
        assert_eq!(ask_height("a\nb\nc\nd\ne"), 10.0 + CODE_LINE * ASK_LINES as f32 + 5.0 + BUTTONS);
    }

    #[test]
    fn a_time_reads_as_a_stopwatch_shows_it() {
        assert_eq!([clock(0), clock(42), clock(725), clock(3753)], ["0:00", "0:42", "12:05", "1:02:33"]);
    }
}
