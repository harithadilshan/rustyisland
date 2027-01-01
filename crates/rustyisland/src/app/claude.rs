//! The view's share of the Claude Code integration: what the island shows of the sessions.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).
//!
//! A child module of `app`, so it reaches the view's private parts and `app.rs` only gets the lines that call into it.

use std::sync::atomic::{AtomicU32, Ordering};

use gpui_kit::Context;
use island_core::claude::{Session, State};
use island_core::i18n::Arg;
use island_core::motion::Spring;
use island_core::notifications::Notif;
use island_core::state::Mode;

use super::IslandView;
use crate::win::Event;

/// Marks a notification in the feed as a session's, in the place of an app's id; the session's id follows it.
const SOURCE: &str = "rustyisland.claude:";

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
            let name = [Arg::Named("name", if s.project.is_empty() { "Claude" } else { &s.project })];
            let title = match s.state {
                State::WaitingPermission => self.trf("{name} needs permission", &name),
                State::WaitingQuestion => self.trf("{name} has a question", &name),
                _ => self.trf("{name} is done", &name),
            };
            let notif = Notif { id: notif_id(), aumid: format!("{SOURCE}{}", s.id), app: "Claude".into(), title, body: s.detail, at: s.updated_at };
            let _ = self.tx.send(Event::Toast { notif, icon: None, peek: true, silent: false });
        }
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
