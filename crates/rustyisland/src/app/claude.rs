//! The view's share of the Claude Code integration: what the island shows of the sessions.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).
//!
//! A child module of `app`, so it reaches the view's private parts and `app.rs` only gets the lines that call into it.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};

use gpui_kit::assets::IconName;
use gpui_kit::*;
use island_core::claude::{Session, State};
use island_core::i18n::Arg;
use island_core::motion::Spring;
use island_core::notifications::Notif;
use island_core::state::Mode;

use super::IslandView;
use crate::win::Event;

/// Marks a notification in the feed as a session's, in the place of an app's id; the session's id follows it.
const SOURCE: &str = "rustyisland.claude:";

/// The sessions as the watcher last sent them, in the order of the list. One list for the program and not a field of
/// the view: every monitor's view shows the same sessions, and upstream's view and its constructor stay as they are.
static SESSIONS: Mutex<Vec<Session>> = Mutex::new(Vec::new());

fn current() -> MutexGuard<'static, Vec<Session>> {
    SESSIONS.lock().unwrap_or_else(|e| e.into_inner())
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
        // One view tells all of them, with a notification that every monitor's island lists and peeks.
        if !self.is_primary {
            return;
        }
        for s in alerts {
            let title = self.claude_title(&s);
            let notif = Notif { id: notif_id(), aumid: format!("{SOURCE}{}", s.id), app: "Claude".into(), title, body: s.detail, at: s.updated_at };
            let _ = self.tx.send(Event::Toast { notif, icon: None, peek: true, silent: false });
        }
    }

    /// "demo-app needs permission": what a session wants from the user, or that it is done.
    fn claude_title(&self, s: &Session) -> String {
        let name = [Arg::Named("name", if s.project.is_empty() { "Claude" } else { &s.project })];
        match s.state {
            State::WaitingPermission => self.trf("{name} needs permission", &name),
            State::WaitingQuestion => self.trf("{name} has a question", &name),
            _ => self.trf("{name} is done", &name),
        }
    }

    /// Whether the closed island is to show a waiting session now: as long as one waits. It comes up over a maximized
    /// window and with "Always hide" too, which is the point of it, but not over a program in full screen, where the
    /// user's switch keeps the island away.
    pub(super) fn claude_waiting_shown(&self) -> bool {
        !self.island.hidden_by_fullscreen() && current().iter().any(|s| s.state.waiting())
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
        if !self.feed.get(id).is_some_and(|n| n.aumid.starts_with(SOURCE)) {
            return false;
        }
        self.feed.remove(id);
        let now = self.now();
        self.island.close();
        self.open.retarget(now, 0.0, Spring::CLOSE);
        self.peek.retarget(now, 0.0, Spring::SNAP);
        cx.notify();
        true
    }
}
