//! A session's news as a card of its own, where the island peeks: who asks, what is asked as it was written, and the
//! answer's buttons; or what the session has answered. The island's own peek decides when it comes and goes; this file
//! only draws it, in a shape of its own size. A notification of the Claude desktop app itself gets the same card.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).

use std::sync::Mutex;

use gpui_kit::*;
use island_core::claude::{Activity, Host, Session, State};
use island_core::geometry::{Layout, RectF};
use island_core::i18n::Arg;
use island_core::state::{Mode, Tab};

use super::tab::{self, clock};
use super::{art, ring};
use crate::app::IslandView;
use crate::win;

/// The card in design px: its width, the room it leaves at its sides, above and below, and between its two parts.
const WIDTH: f32 = 380.0;
const SIDE: f32 = 11.0;
const ABOVE: f32 = 9.0;
const BELOW: f32 = 10.0;
const BETWEEN: f32 = 6.0;
/// Its head: the ring, with the two lines beside it.
const HEAD: f32 = 32.0;
/// A line of what a session asks or has answered, a line of a small note, and a row of the choices a question offers.
const TEXT: f32 = 16.0;
const NOTE: f32 = 14.0;
const CHOICES: f32 = 17.0;

/// What the island peeks at, where that is the fork's to draw.
pub(super) enum Peeked {
    /// A session that began to wait or has finished.
    Session(Session),
    /// A notification of the Claude desktop app itself (a chat that has answered, a session in the cloud): its id in
    /// the feed, its title and its text.
    App(u32, String, String),
}

impl Peeked {
    /// The text the card sets in up to two lines: what a session asks or has answered, what the app's notification
    /// says. Empty where the card has none.
    fn words(&self) -> String {
        let flat = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        match self {
            Peeked::Session(s) if s.state == State::WaitingPermission => String::new(),
            Peeked::Session(s) => flat(&s.detail),
            Peeked::App(_, _, text) => flat(text),
        }
    }
}

/// How tall the card is for what it says, in design px. `lines`: how many lines its text takes, none to two.
fn height(peeked: &Peeked, unix: u64, lines: usize) -> f32 {
    let text = TEXT * lines as f32;
    let body = match peeked {
        Peeked::Session(s) if s.state == State::WaitingPermission && s.answerable(unix) => tab::ask_height(&s.target),
        Peeked::Session(s) if s.state == State::WaitingPermission => match tab::code_height(&s.target) {
            code if code > 0.0 => code + 5.0 + NOTE,
            _ => NOTE,
        },
        Peeked::Session(s) if s.state == State::WaitingQuestion && !s.options.is_empty() => text + if lines > 0 { 5.0 } else { 0.0 } + CHOICES,
        _ => text,
    };
    ABOVE + HEAD + if body > 0.0 { BETWEEN + body } else { 0.0 } + BELOW
}

/// The card's height as it was last drawn. The island's shape is asked for before its content is drawn, and only the
/// drawing can measure whether a text takes a second line.
static DRAWN: Mutex<Option<f32>> = Mutex::new(None);

fn drawn() -> std::sync::MutexGuard<'static, Option<f32>> {
    DRAWN.lock().unwrap_or_else(|e| e.into_inner())
}

impl IslandView {
    /// What the peek shows, if that is a session's news or the desktop app's.
    pub(super) fn claude_peeked(&self) -> Option<Peeked> {
        if !win::claude::switches().sessions {
            return None;
        }
        let n = self.feed.latest()?;
        if let Some(id) = n.aumid.strip_prefix(super::SOURCE) {
            let s = super::current().iter().find(|s| s.id == id).cloned()?;
            return (s.state.waiting() || s.state == State::Done).then_some(Peeked::Session(s));
        }
        if !n.aumid.starts_with(win::claude::DESKTOP_APP_FAMILY) {
            return None;
        }
        // The app also notifies of a session that its own hook has just told of: that session's card says more.
        let unix = win::unix_now();
        let told = super::current().iter().find(|s| s.host == Host::Desktop && s.state == State::Done && s.age(unix) < 20).cloned();
        Some(match told {
            Some(s) => Peeked::Session(s),
            None => Peeked::App(n.id, n.title.clone(), n.body.clone()),
        })
    }

    /// Whether something moves on the card that peeks, so that it is drawn anew: the ring of a session that waits
    /// breathes, and the user's own picture for the news may be an animated one.
    pub(super) fn claude_peek_moves(&self) -> bool {
        match self.claude_peeked() {
            Some(Peeked::Session(s)) => s.state.waiting() || art::moves(s.state),
            Some(Peeked::App(..)) => art::moves(State::Done),
            None => false,
        }
    }

    /// Gives the peek the card's size while the card is on show, and while it goes away: the session may be answered,
    /// and its news gone from the feed, before the shape has closed.
    pub(in crate::app) fn claude_toast_shape(&self, now: f64, l: &mut Layout) {
        let mut drawn = drawn();
        let tall = match self.claude_peeked() {
            // not drawn yet: by the length of its text, for the one picture until it is
            Some(peeked) => Some(drawn.unwrap_or_else(|| {
                let lines = match peeked.words().chars().count() {
                    0 => 0,
                    1..=48 => 1,
                    _ => 2,
                };
                height(&peeked, win::unix_now(), lines)
            })),
            None if self.island.mode() != Mode::Peek && self.peek.value(now) > 0.01 => *drawn,
            None => {
                *drawn = None;
                None
            }
        };
        if let Some(tall) = tall {
            let (w, h) = ((WIDTH * l.scale).round().min(l.window.w), (tall * l.scale).round());
            let middle = l.peek.x + l.peek.w / 2.0;
            l.peek = RectF::new((middle - w / 2.0).round(), l.peek.y, w, h.min(l.window.h - l.peek.y));
        }
    }

    /// The island has opened from a peek, under the pointer that rested on it. Upstream then lands on its
    /// Notifications tab, where a session's news is not listed: from a session's card it lands on the fork's tab.
    pub(in crate::app) fn claude_opened(&mut self, before: Mode) {
        if before == Mode::Peek && self.island.mode() == Mode::Open && matches!(self.claude_peeked(), Some(Peeked::Session(_))) {
            self.island.select_tab(Tab::Claude);
        }
    }

    /// Whether a text needs a second line in the card.
    fn claude_wraps(&self, text: &str, window: &mut Window) -> bool {
        let k = self.layout.scale;
        let run = TextRun {
            len: text.len(),
            font: Font { family: self.active_font(), ..Font::default() },
            color: hsla(0.0, 0.0, 0.0, 1.0),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let wide = window.text_system().layout_line(text, px(11.5 * k), std::slice::from_ref(&run), None).width;
        f32::from(wide) > (WIDTH - 2.0 * SIDE) * k
    }

    /// The card. None where the peek is not the fork's to draw: `render` then goes on to upstream's own.
    pub(in crate::app) fn claude_toast(&self, peek_v: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let peeked = self.claude_peeked()?;
        let k = self.layout.scale;
        let p = self.pal;
        let unix = win::unix_now();
        let words = peeked.words();
        let lines = match words.is_empty() {
            true => 0,
            false if self.claude_wraps(&words, window) => 2,
            false => 1,
        };
        let tall = height(&peeked, unix, lines);
        if drawn().replace(tall) != Some(tall) {
            // the shape of this picture was made for another height: one more picture, in the right one
            window.request_animation_frame();
        }
        if peek_v <= 0.5 {
            return None;
        }
        let alpha = ((peek_v - 0.45) / 0.45).clamp(0.0, 1.0);
        let moving = (!self.settings.reduce_motion).then(|| self.now());
        let note = |text: String| div().text_size(px(10.5 * k)).line_height(px(NOTE * k)).text_color(rgb(p.dim)).truncate().child(text);
        // none where there are no words: the card is then its head alone
        let text = |color: u32| (lines > 0).then(|| div().text_size(px(11.5 * k)).line_height(px(TEXT * k)).text_color(rgb(color)).line_clamp(lines).child(words.clone()));

        let (state, host, title, sub, body): (State, Host, String, String, Option<AnyElement>) = match &peeked {
            Peeked::Session(s) => {
                let mut sub = vec![s.name().to_string()];
                if !s.title.is_empty() {
                    sub.push(s.project.clone());
                }
                if s.source.starts_with("wsl:") {
                    sub.push("WSL".into());
                }
                let (title, body) = match s.state {
                    State::WaitingPermission => {
                        let body = match s.ask.as_ref().filter(|_| s.answerable(unix)) {
                            Some(ask) => self.claude_ask(s, ask, cx),
                            // a session in a terminal, or one whose hook waits no longer: its own window has the answer
                            None => div()
                                .flex()
                                .flex_col()
                                .gap(px(5.0 * k))
                                .children((!s.target.is_empty()).then(|| self.claude_code(s)))
                                .child(note(self.tr("Answer it in the session's own window")))
                                .into_any_element(),
                        };
                        let body = Some(body);
                        let title = match s.activity() {
                            Activity::Running(_) => self.tr("Claude wants to run a command"),
                            Activity::Editing(_) => self.tr("Claude wants to change a file"),
                            // the hook knows no tool for it
                            Activity::Thinking => self.tr("Claude needs your permission"),
                            _ => self.trf("Claude wants to use {name}", &[Arg::Named("name", &s.tool)]),
                        };
                        (title, body)
                    }
                    State::WaitingQuestion => {
                        let choice = |label: &String| {
                            div()
                                .flex_none()
                                .px(px(7.0 * k))
                                .py(px(1.5 * k))
                                .rounded_full()
                                .bg(rgba(p.chip_off_bg))
                                .text_size(px(10.5 * k))
                                .line_height(px((CHOICES - 3.0) * k))
                                .text_color(rgb(p.text))
                                .child(label.clone())
                        };
                        let choices = (!s.options.is_empty()).then(|| div().flex().flex_row().gap(px(5.0 * k)).overflow_hidden().children(s.options.iter().map(choice)));
                        let body = (lines > 0 || choices.is_some()).then(|| div().flex().flex_col().gap(px(5.0 * k)).children(text(p.text)).children(choices).into_any_element());
                        (self.tr("Claude has a question"), body)
                    }
                    _ => {
                        // how long the answer took, beside where it was given
                        sub.extend(s.elapsed.map(clock));
                        (self.tr("Claude has finished"), text(p.dim).map(IntoElement::into_any_element))
                    }
                };
                (s.state, s.host, title, sub.join(" · "), body)
            }
            Peeked::App(_, title, _) => (State::Done, Host::Desktop, title.clone(), "Claude".into(), text(p.dim).map(IntoElement::into_any_element)),
        };

        let head = div()
            .h(px(HEAD * k))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(9.0 * k))
            // Claude's own mark in its own colour, or the user's picture, in a ring that says what the news is
            .child(ring::ring(state, false, HEAD * k, 2.0 * k, p.chip_off_bg, moving, art::inside(state, 24.0 * k, 16.0 * k, moving)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(self.scroll_text("claude-toast".into(), title.into(), 12.5, true, p.text, &self.active_font(), false, true, true, window, cx))
                    .child(div().text_size(px(10.5 * k)).line_height(px(NOTE * k)).text_color(rgb(p.dim)).truncate().child(sub)),
            )
            .child(ring::host_icon(host, 15.0 * k, p.dim));

        Some(
            div()
                .id("claude-toast")
                .size_full()
                .opacity(alpha)
                .px(px(SIDE * k))
                .pt(px(ABOVE * k))
                .pb(px(BELOW * k))
                .flex()
                .flex_col()
                .gap(px(BETWEEN * k))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    match &peeked {
                        Peeked::Session(s) => {
                            this.claude_open(&s.id, cx);
                        }
                        // the app's own notification: Windows brings the app to the front, as for any other
                        Peeked::App(id, ..) => this.open_notif(*id, window, cx),
                    }
                    cx.stop_propagation();
                }))
                .child(head)
                .children(body)
                .into_any_element(),
        )
    }
}
