//! The view's share of the Claude Code integration: what the island shows of the sessions.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).
//!
//! A child module of `app`, so it reaches the view's private parts and `app.rs` only gets the lines that call into it.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use island_core::claude::{Session, State, Switches};
use island_core::i18n::Arg;
use island_core::motion::Spring;
use island_core::notifications::Notif;
use island_core::state::{Mode, Tab};

use super::IslandView;
use crate::win::{self, Event};

mod ring;
mod tab;

/// Marks a notification in the feed as a session's, in the place of an app's id; the session's id follows it.
const SOURCE: &str = "rustyisland.claude:";

/// The sessions as the watcher last sent them, in the order of the list. One list for the program and not a field of
/// the view: every monitor's view shows the same sessions, and upstream's view and its constructor stay as they are.
static SESSIONS: Mutex<Vec<Session>> = Mutex::new(Vec::new());

fn current() -> MutexGuard<'static, Vec<Session>> {
    SESSIONS.lock().unwrap_or_else(|e| e.into_inner())
}

/// The sessions the island shows: all of them, or none while they are switched off in Settings.
fn shown() -> Vec<Session> {
    if win::claude::switches().sessions { current().clone() } else { Vec::new() }
}

/// Whether one of the sessions the island shows waits for the user.
fn one_waits() -> bool {
    win::claude::switches().sessions && current().iter().any(|s| s.state.waiting())
}

/// Puts the fork's tab among the island's, last before the gear, while the "Claude" switch is on. The tab is not one of
/// the settings' own (`Settings::ALL_MAIN_TABS`), so upstream's list, its settings file and its tests stay as they are.
pub(super) fn with_tab(tabs: &mut Vec<Tab>) {
    // Windows' pictures of the programs a session runs in: asked for once, where waiting holds nothing up
    static ASKED: std::sync::Once = std::sync::Once::new();
    ASKED.call_once(|| {
        let _ = std::thread::Builder::new().name("ri-claude-icons".into()).spawn(|| {
            win::init_com();
            ring::load_host_icons();
        });
    });
    if win::claude::switches().sessions {
        tabs.push(Tab::Claude);
    }
}

/// An id for a notification about a session: above every id Windows gives out, and just below the island's own ids
/// (`island_core::notifications::is_own`). So it is held back like any app's notification (Do Not Disturb, a full
/// screen, a focus session, "Popups off"), which the island's own are not.
fn notif_id() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(u32::MAX - 1_000_000);
    NEXT.fetch_sub(1, Ordering::Relaxed)
}

impl IslandView {
    /// The watcher's news: the sessions as they are now, and those among them the user should hear about.
    pub(super) fn claude_changed(&mut self, sessions: &[Session], alerts: Vec<Session>) {
        *current() = sessions.to_vec();
        // Switched off, the island shows no session: what it still says about one leaves with the rest below.
        let switches = win::claude::switches();
        let (sessions, alerts) = if switches.sessions { (sessions, alerts) } else { (&[][..], Vec::new()) };
        // What a notification says about a session holds only while the session stays as it is. Once the session is
        // answered, works again, ends or has something new to say, its notification leaves the list by itself.
        let peeked = self.feed.latest().map(|n| n.id);
        let outdated: Vec<u32> = self
            .feed
            .items()
            .filter(|n| {
                n.aumid.strip_prefix(SOURCE).is_some_and(|id| {
                    alerts.iter().any(|s| s.id == id) || !sessions.iter().any(|s| s.id == id && (s.state.waiting() || s.state == State::Done))
                })
            })
            .map(|n| n.id)
            .collect();
        for id in &outdated {
            self.feed.remove(*id);
        }
        if self.island.mode() == Mode::Peek && peeked.is_some_and(|id| outdated.contains(&id)) {
            let now = self.now();
            self.island.close();
            self.peek.retarget(now, 0.0, Spring::SNAP);
        }
        // The closed island says that a session waits. Opened, it shows which one and what it asks: on the fork's tab.
        if alerts.iter().any(|s| s.state.waiting()) && self.island.mode() != Mode::Open {
            self.island.select_tab(Tab::Claude);
        }
        // One view tells all of them, with a notification that every monitor's island peeks. With the popups switched
        // off it is listed without a peek and without a sound, and the session's row still gets its dot.
        if !self.is_primary {
            return;
        }
        for s in alerts {
            let title = self.claude_title(&s);
            let notif = Notif { id: notif_id(), aumid: format!("{SOURCE}{}", s.id), app: "Claude".into(), title, body: s.detail, at: s.updated_at };
            let _ = self.tx.send(Event::Toast { notif, icon: None, peek: switches.popups, silent: false });
        }
    }

    /// The fork's two switches in the Settings tab, at the right end of the row of tabs: "Claude", whether the island
    /// shows the sessions at all, and "Popups", whether one that starts to wait or finishes opens a peek. They stand in
    /// that row because the page has no line to spare: it fills the open island, which is as tall as it gets.
    pub(super) fn claude_switches(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let k = self.layout.scale;
        let on = win::claude::switches();
        div()
            .ml_auto()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0 * k))
            .child(self.claude_chip("claude-sessions", "Claude".into(), on.sessions, cx, |s| s.sessions = !s.sessions))
            // dimmed while it has nothing to act on: no session shown, no popup of one
            .child(
                div()
                    .when(!on.sessions, |d| d.opacity(0.4))
                    .child(self.claude_chip("claude-popups", self.tr("Popups"), on.popups, cx, |s| s.popups = !s.popups)),
            )
    }

    /// A switch in the look of upstream's `chip_c`, a little narrower, and as tall as the tab chips it stands beside. The
    /// row does not wrap and the page has no line to spare: two wider chips would stick out of the row in the languages
    /// with a long word for "Tabs", and a taller one would make the page scroll.
    fn claude_chip(&self, id: &'static str, label: String, on: bool, cx: &mut Context<Self>, change: fn(&mut Switches)) -> impl IntoElement {
        let k = self.layout.scale;
        let p = self.pal;
        div()
            .id(id)
            .flex_none()
            .px(px(5.0 * k))
            .py(px(3.5 * k))
            .rounded_md()
            .cursor_pointer()
            .bg(rgba(if on { p.chip_on_bg } else { p.chip_off_bg }))
            .text_color(rgb(if on { p.chip_on_text } else { p.text }))
            .text_size(px(10.5 * k))
            .line_height(px(12.5 * k))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| this.claude_switch(cx, change)))
    }

    fn claude_switch(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Switches)) {
        let mut switches = win::claude::switches();
        change(&mut switches);
        win::claude::set_switches(switches);
        // the tab comes and goes with the "Claude" switch
        let mut tabs = self.settings.tabs();
        with_tab(&mut tabs);
        tabs.push(Tab::Settings);
        self.island.set_available(&tabs);
        // every monitor's view takes the sessions anew, to show them or to drop them
        let sessions = current().clone();
        let _ = self.tx.send(Event::Claude { sessions, alerts: Vec::new() });
        cx.notify();
    }

    /// "demo-app needs permission": a session and its state in a few words.
    fn claude_title(&self, s: &Session) -> String {
        let name = [Arg::Named("name", if s.project.is_empty() { "Claude" } else { &s.project })];
        match s.state {
            State::WaitingPermission => self.trf("{name} needs permission", &name),
            State::WaitingQuestion => self.trf("{name} has a question", &name),
            State::Done => self.trf("{name} is done", &name),
            State::Working => self.trf("{name} is working", &name),
            State::Idle => self.trf("{name} is idle", &name),
        }
    }

    /// Whether a notification in the feed is a session's. The feed holds it for the peek; in the list the session's own
    /// row says the same, and says it for as long as it is true.
    pub(super) fn claude_notif(n: &Notif) -> bool {
        n.aumid.starts_with(SOURCE)
    }

    /// The session has a notification in the feed: news the user has not looked at.
    fn claude_news(&self, id: &str) -> bool {
        self.feed.items().any(|n| n.aumid.strip_prefix(SOURCE) == Some(id))
    }

    /// How many rows the open island lists, for its height, where that is the fork's to say: the cards of the fork's
    /// tab, and in the Notifications tab the notifications without those that stand for a session (they are in the
    /// feed for their peek; the session's card says the same). None leaves the count to upstream.
    pub(super) fn claude_tab_rows(&self) -> Option<usize> {
        match self.island.tab() {
            // in units of a plain card and the gap below it
            Tab::Claude => Some(((tab::height(&shown(), win::unix_now()) / 50.0).ceil() as usize).max(1)),
            Tab::Notifications if self.feed.items().any(Self::claude_notif) => {
                Some(self.feed.items().filter(|n| !Self::claude_notif(n)).count().max(1))
            }
            _ => None,
        }
    }

    /// The sessions as the first rows of the Notifications tab's list.
    pub(super) fn claude_rows(&self, mut list: Div, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let sessions = shown();
        let now = win::unix_now();
        for s in &sessions {
            list = list.child(self.claude_row(s, now, window, cx));
        }
        list
    }

    /// One session in the list, in the shape of upstream's notification card (`notif_card` in app.rs): its state and
    /// project, the detail, how long it has been so. A click goes to its editor window, the X takes it off the list.
    fn claude_row(&self, s: &Session, now: u64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let k = self.layout.scale;
        let p = self.pal;
        let waiting = s.state.waiting();
        let icon = match s.state {
            State::WaitingPermission => IconName::ShieldQuestionMark,
            State::WaitingQuestion => IconName::MessageCircleQuestionMark,
            State::Done => IconName::CircleCheck,
            State::Working => IconName::LoaderCircle,
            State::Idle => IconName::CircleDashed,
        };
        // the one that waits stands out, as a notification's badge does
        let badge = if waiting { rgb(if self.settings.rusty_theme { self.accent() } else { 0xf2a20c }) } else { rgba(p.chip_off_bg) };
        let (open, forget) = (s.id.clone(), s.id.clone());
        div()
            .id(SharedString::from(format!("claude-{}", s.id)))
            .w_full()
            .flex()
            .flex_row()
            .gap(px(9.0 * k))
            .p(px(7.0 * k))
            .rounded_xl()
            .cursor_pointer()
            .bg(rgba(p.card))
            .hover(move |d| d.bg(rgba(p.hover)))
            .when(s.faded(now), |d| d.opacity(0.55))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.claude_open(&open, cx);
                cx.stop_propagation();
            }))
            .child(
                div()
                    .size(px(32.0 * k))
                    .flex_none()
                    .rounded(px(9.0 * k))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(badge)
                    .child(Self::icon(icon.path(), 16.0 * k, if waiting { self.badge_fg() } else { p.dim })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(self.scroll_text(
                        format!("claude-{}", s.id),
                        self.claude_title(s).into(),
                        12.5,
                        true,
                        p.text,
                        &self.active_font(),
                        false,
                        true,
                        true,
                        window,
                        cx,
                    ))
                    .child(div().text_color(rgb(p.dim)).text_size(px(11.5 * k)).line_clamp(2).child(s.detail.clone())),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_end()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0 * k))
                            // a dot for news not looked at yet; "Clear all" takes it away with the notifications
                            .children(self.claude_news(&s.id).then(|| div().size(px(5.0 * k)).rounded_full().bg(rgb(self.accent()))))
                            .child(div().text_size(px(10.5 * k)).text_color(rgb(p.dim)).child(self.ago_text(now, s.updated_at))),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("claude-x-{}", s.id)))
                            .cursor_pointer()
                            .child(Self::icon("icons/x.svg", 11.0 * k, p.dim))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                // the watcher sees the file go and sends the list without it
                                win::claude::forget(&forget);
                                cx.stop_propagation();
                            })),
                    ),
            )
            .into_any_element()
    }

    /// A click on a session, in the list, on its peek or on the closed island: the editor window of its project comes
    /// to the front, and the island gets out of its way. False when no such window is found.
    fn claude_open(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        // looked at: its news is none any more
        let news: Vec<u32> = self.feed.items().filter(|n| n.aumid.strip_prefix(SOURCE) == Some(id)).map(|n| n.id).collect();
        for n in news {
            self.feed.remove(n);
        }
        let session = current().iter().find(|s| s.id == id).cloned();
        let found = session.is_some_and(|s| win::claude::focus_editor(&s.project, &s.source));
        // a peek has been answered by the click whether or not there is a window to show
        if found || self.island.mode() == Mode::Peek {
            let now = self.now();
            self.island.close();
            self.open.retarget(now, 0.0, Spring::CLOSE);
            self.peek.retarget(now, 0.0, Spring::SNAP);
        }
        cx.notify();
        found
    }

    /// Whether the closed island is to show a waiting session now: as long as one waits. It comes up over a maximized
    /// window and with "Always hide" too, which is the point of it, but not over a program in full screen, where the
    /// user's switch keeps the island away.
    pub(super) fn claude_waiting_shown(&self) -> bool {
        !self.island.hidden_by_fullscreen() && one_waits()
    }

    /// The closed island while a session waits: what it wants, and how many more wait. None when there is nothing to
    /// show, so that `render` goes on to what upstream puts there.
    pub(super) fn claude_mini(&self, mini_v: f32, now: f64, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if mini_v <= 0.5 || !self.claude_waiting_shown() {
            return None;
        }
        // the one that has waited longest is first in the list
        let (first, others) = {
            let list = current();
            let mut waiting = list.iter().filter(|s| s.state.waiting());
            (waiting.next()?.clone(), waiting.count())
        };
        let k = self.layout.scale;
        // fades in and out as upstream's own contents of the closed island do (`render` in app.rs)
        let reveal = if self.island.hidden() { 1.0 } else { ((self.reveal.value(now) as f32 - 0.35) / 0.55).clamp(0.0, 1.0) };
        let tuck = (self.tuck.value(now) as f32).clamp(0.0, 1.0);
        let alpha = ((mini_v - 0.45) / 0.45).clamp(0.0, 1.0) * (1.0 - tuck * 2.0).clamp(0.0, 1.0) * reveal;
        let icon = if first.state == State::WaitingQuestion { IconName::MessageCircleQuestionMark } else { IconName::ShieldQuestionMark };
        let mut row = div()
            .size_full()
            .px(px(9.0 * k))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0 * k))
            .child(Self::icon(icon.path(), 12.5 * k, self.accent()))
            .child(self.scroll_text(
                "claude-mini".into(),
                self.claude_title(&first).into(),
                11.5,
                false,
                self.pal.text,
                &self.active_font(),
                true,
                true,
                true,
                window,
                cx,
            ));
        if others > 0 {
            row = row.child(
                div()
                    .flex_none()
                    .font_family(self.mono_font.clone())
                    .text_size(px(10.5 * k))
                    .text_color(rgb(self.accent()))
                    .child(format!("+{others}")),
            );
        }
        Some(div().size_full().opacity(alpha).child(row).into_any_element())
    }

    /// A click on a notification. True when it was a session's, which no app stands behind that Windows could start.
    pub(super) fn open_claude_notif(&mut self, id: u32, cx: &mut Context<Self>) -> bool {
        let Some(session) = self.feed.get(id).and_then(|n| n.aumid.strip_prefix(SOURCE)).map(str::to_string) else {
            return false;
        };
        self.claude_open(&session, cx);
        true
    }
}
