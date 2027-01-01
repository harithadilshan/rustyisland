//! The user's own pictures for what a session is doing, in the place of Claude's mark inside the ring: one for a session
//! at work, one for a session that waits and one for a finished one, each a still picture or an animated one. They come
//! from a folder beside the island's settings, so nothing of them is in this repository.
//! Not in upstream rustyisland: this file belongs to the fork's claude-integration (`docs/claude-integration.md`).

use std::path::Path;
use std::sync::{Arc, OnceLock};

use gpui_kit::*;
use image::AnimationDecoder;
use island_core::claude::State;

use super::ring;
use crate::win::image::Raw;

/// The folder's name, in the island's data folder.
const FOLDER: &str = "claude-art";
/// The endings looked for, in this order. Only a GIF is taken for an animated picture.
const ENDINGS: [&str; 6] = ["gif", "png", "webp", "jpg", "jpeg", "bmp"];
/// A picture is drawn a few dozen px wide: it is kept no larger than this on a side.
const MAX_SIDE: u32 = 96;
/// A file larger than this is not read, and an animated picture is cut off after this many pictures.
const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_FRAMES: usize = 240;

/// One picture: its frames, each with the time it ends at, in seconds from the start. A still picture has one frame.
struct Art {
    frames: Vec<(Arc<Raw>, f64)>,
}

/// The pictures for a session at work, one that waits and a finished one.
static ART: OnceLock<[Option<Art>; 3]> = OnceLock::new();

fn of(state: State) -> Option<&'static Art> {
    let slot = match state {
        State::Working => 0,
        State::WaitingPermission | State::WaitingQuestion => 1,
        State::Done => 2,
        State::Idle => return None,
    };
    ART.get()?.get(slot)?.as_ref()
}

/// Reads the folder. Called once, from a thread that may take its time: a change to the folder counts from the
/// island's next start.
pub(in crate::app) fn load() {
    ART.get_or_init(|| {
        let folder = crate::app::data_dir().map(|dir| dir.join(FOLDER));
        ["working", "waiting", "done"].map(|name| folder.as_deref().and_then(|folder| read(folder, name)))
    });
}

fn read(folder: &Path, name: &str) -> Option<Art> {
    ENDINGS.iter().find_map(|ending| {
        let file = folder.join(format!("{name}.{ending}"));
        if !std::fs::metadata(&file).is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_FILE) {
            return None;
        }
        let bytes = std::fs::read(&file).ok()?;
        let moving = if *ending == "gif" { animated(&bytes) } else { None };
        moving.or_else(|| Some(Art { frames: vec![(crate::win::image::decode(&bytes, MAX_SIDE)?, 0.0)] }))
    })
}

/// The frames of a GIF with their times. None for what is no GIF, and for one with a single frame, which is a still
/// picture like any other.
fn animated(bytes: &[u8]) -> Option<Art> {
    let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let mut frames = Vec::new();
    let mut ends = 0.0;
    for frame in decoder.into_frames().take(MAX_FRAMES) {
        let frame = frame.ok()?;
        let (ms, per) = frame.delay().numer_denom_ms();
        // a frame that names no time means a tenth of a second, as browsers take it
        ends += if ms == 0 || per == 0 { 0.1 } else { (f64::from(ms) / f64::from(per) / 1000.0).max(0.02) };
        let picture = image::DynamicImage::ImageRgba8(frame.into_buffer());
        let picture = if picture.width() > MAX_SIDE || picture.height() > MAX_SIDE { picture.thumbnail(MAX_SIDE, MAX_SIDE) } else { picture };
        let (w, h) = (picture.width(), picture.height());
        let mut bgra = picture.into_rgba8().into_raw();
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        frames.push((Arc::new(Raw { w, h, bgra }), ends));
    }
    (frames.len() > 1).then_some(Art { frames })
}

/// Whether the picture for a session in this state is an animated one: the island is then drawn anew while it shows.
pub(in crate::app) fn moves(state: State) -> bool {
    of(state).is_some_and(|art| art.frames.len() > 1)
}

/// What stands inside the ring of a session's news: the user's picture for the state, round and `picture` px wide,
/// where there is one, else Claude's mark, `mark` px wide, in its own colour. `time` is the moment an animated picture
/// is drawn for, in seconds; None where nothing is to move ("Reduce motion"), which shows its first frame.
pub(in crate::app) fn inside(state: State, picture: f32, mark: f32, time: Option<f64>) -> AnyElement {
    let frame = of(state).and_then(|art| {
        let whole = art.frames.last()?.1;
        match time {
            Some(time) if whole > 0.0 => {
                let at = time.rem_euclid(whole);
                art.frames.iter().find(|(_, ends)| at < *ends).or(art.frames.last())
            }
            _ => art.frames.first(),
        }
    });
    match frame.and_then(|(raw, _)| ring::image(raw)) {
        Some(image) => img(image).size(px(picture)).flex_none().rounded_full().object_fit(ObjectFit::Cover).into_any_element(),
        None => ring::mark(mark, ring::CLAY).into_any_element(),
    }
}
