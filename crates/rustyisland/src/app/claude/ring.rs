//! The ring around a session's icon, and the icons themselves. The ring's colour and motion say what the session is
//! doing; the icon inside says where it runs.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use gpui_kit::*;
use island_core::claude::{Host, State};

use crate::win::image::Raw;

/// A session at work. Claude's own warm colour; a colour is no logo.
pub(in crate::app) const CLAY: u32 = 0xd97757;
/// A session that waits for the user: the colour upstream gives a notification's badge.
pub(in crate::app) const AMBER: u32 = 0xf2a20c;
/// A session that has finished.
pub(in crate::app) const GREEN: u32 = 0x3dd68c;

/// What the state is painted in. None for a session that neither works, waits nor has just finished.
pub(in crate::app) fn state_color(state: State, faded: bool) -> Option<u32> {
    match state {
        _ if faded => None,
        State::Working => Some(CLAY),
        State::WaitingPermission | State::WaitingQuestion => Some(AMBER),
        State::Done => Some(GREEN),
        State::Idle => None,
    }
}

fn with_alpha(color: u32, alpha: f32) -> Rgba {
    rgba((color << 8) | (alpha.clamp(0.0, 1.0) * 255.0) as u32)
}

/// A ring of `size` px around `inner`. A session at work has an arc that goes round, one that waits a ring that
/// breathes, a finished one a whole ring; the rest only the pale track. `moving` is the time in seconds the motion is
/// drawn for, and None where nothing is to move ("Reduce motion", a faded session).
pub(in crate::app) fn ring(state: State, faded: bool, size: f32, width: f32, track: u32, moving: Option<f64>, inner: AnyElement) -> Div {
    let color = state_color(state, faded);
    let drawn = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (cx, cy) = (f32::from(b.origin.x) + f32::from(b.size.width) / 2.0, f32::from(b.origin.y) + f32::from(b.size.height) / 2.0);
            let r = (f32::from(b.size.width).min(f32::from(b.size.height)) - width) / 2.0;
            if r <= 0.0 {
                return;
            }
            let at = |angle: f32| point(px(cx + r * angle.cos()), px(cy + r * angle.sin()));
            // in two halves: an arc that is a whole turn has no two ends to tell its way by
            let mut arc = |from: f32, to: f32, color: Rgba| {
                let mut pb = PathBuilder::stroke(px(width));
                pb.move_to(at(from));
                pb.arc_to(point(px(r), px(r)), px(0.0), false, true, at((from + to) / 2.0));
                pb.arc_to(point(px(r), px(r)), px(0.0), false, true, at(to));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, color);
                }
            };
            arc(0.0, TAU, rgba(track));
            let Some(color) = color else { return };
            match (state, moving) {
                // a third of the ring, once round in a good second
                (State::Working, Some(time)) => {
                    let from = ((time / 1.15).fract() as f32) * TAU - TAU / 4.0;
                    arc(from, from + TAU * 0.32, with_alpha(color, 1.0));
                }
                (State::WaitingPermission | State::WaitingQuestion, Some(time)) => {
                    let breath = 0.5 + 0.5 * ((time * TAU as f64 / 1.4).cos() as f32);
                    arc(0.0, TAU, with_alpha(color, 0.35 + 0.65 * breath));
                }
                _ => arc(0.0, TAU, with_alpha(color, 1.0)),
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    div().relative().size(px(size)).flex_none().flex().items_center().justify_center().child(drawn).child(inner)
}

/// The icons of the programs a session can run in, as Windows itself shows them (the Start menu's): asked once, by the
/// watcher's thread, because asking takes a moment. Nothing of them is in this repository.
static HOST_ICONS: OnceLock<[Option<Arc<Raw>>; 3]> = OnceLock::new();

/// Called once from a thread that may wait.
pub(in crate::app) fn load_host_icons() {
    HOST_ICONS.get_or_init(|| {
        let icon = |ids: &[&str]| ids.iter().find_map(|id| crate::win::appicon::for_app(id));
        [
            icon(&["Microsoft.VisualStudioCode", "Code.exe"]),
            icon(&["Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "WindowsTerminal.exe"]),
            icon(&[crate::win::claude::DESKTOP_APP, "claude.exe"]),
        ]
    });
}

thread_local! {
    /// The pictures GPUI draws, by the pixels they were made of.
    static IMAGES: RefCell<HashMap<usize, Arc<RenderImage>>> = RefCell::new(HashMap::new());
}

pub(super) fn image(raw: &Arc<Raw>) -> Option<Arc<RenderImage>> {
    IMAGES.with(|images| {
        let mut images = images.borrow_mut();
        let key = Arc::as_ptr(raw) as usize;
        if !images.contains_key(&key) {
            let buf = image::RgbaImage::from_raw(raw.w, raw.h, raw.bgra.clone())?;
            images.insert(key, Arc::new(RenderImage::new(vec![image::Frame::new(buf)])));
        }
        images.get(&key).cloned()
    })
}

/// The icon of the program a session runs in, `size` px: Windows' own picture of it, or a plain glyph where the
/// program is not installed or not known.
pub(in crate::app) fn host_icon(host: Host, size: f32, glyph_color: u32) -> AnyElement {
    let slot = match host {
        Host::VsCode => Some(0),
        Host::Terminal => Some(1),
        Host::Desktop => Some(2),
        Host::Unknown => None,
    };
    let picture = slot.and_then(|slot| HOST_ICONS.get()?.get(slot)?.as_ref()).and_then(image);
    match picture {
        Some(picture) => img(picture).size(px(size)).flex_none().object_fit(ObjectFit::Contain).into_any_element(),
        None => {
            let glyph = match host {
                Host::VsCode => "icons/code.svg",
                Host::Terminal => "icons/square-terminal.svg",
                Host::Desktop => "icons/app-window.svg",
                Host::Unknown => "icons/sparkle.svg",
            };
            svg().path(glyph).size(px(size)).flex_none().text_color(rgb(glyph_color)).into_any_element()
        }
    }
}

/// Claude's own mark as a file on this PC, for the tab's icon: one the user has put beside the island's settings
/// (`claude-icon.svg`), or the one that comes with Claude Code's extension for Visual Studio Code. It is drawn in one
/// colour, as every icon of the tab bar is. None where neither is there: a plain glyph then stands for it. Looked for
/// once.
pub(in crate::app) fn mark_file() -> Option<SharedString> {
    static FILE: OnceLock<Option<SharedString>> = OnceLock::new();
    FILE.get_or_init(|| {
        let own = crate::app::data_dir().map(|dir| dir.join("claude-icon.svg")).filter(|file| file.is_file());
        let extension = || {
            let extensions = PathBuf::from(std::env::var_os("USERPROFILE")?).join(".vscode").join("extensions");
            let mut found: Vec<PathBuf> = std::fs::read_dir(extensions)
                .ok()?
                .flatten()
                .filter(|entry| entry.file_name().to_string_lossy().starts_with("anthropic.claude-code-"))
                .map(|entry| entry.path().join("resources").join("claude-logo.svg"))
                .filter(|file| file.is_file())
                .collect();
            // the latest version's, by its folder's name
            found.sort();
            found.pop()
        };
        own.or_else(extension).and_then(|file| file.to_str().map(|file| SharedString::from(file.to_string())))
    })
    .clone()
}

/// The mark in one colour, `size` px.
pub(in crate::app) fn mark(size: f32, color: u32) -> Svg {
    match mark_file() {
        Some(file) => svg().external_path(file).size(px(size)).flex_none().text_color(rgb(color)),
        None => svg().path("icons/sparkle.svg").size(px(size)).flex_none().text_color(rgb(color)),
    }
}
