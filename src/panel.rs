//! What the panel remembers from one frame to the next, on every system: what
//! just finished, how far the lists are scrolled and where the mouse is.

use crate::link::{Link, Sending};
use crate::model::{Snapshot, State, Target};
use crate::render::{self, Column, Drawn, Frame, View};
use crate::{sound, workshop};
use std::collections::HashMap;
use std::time::Instant;

pub const FAST_MS: u32 = 33;
pub const SLOW_MS: u32 = 500;
const FLASH_SECONDS: f32 = 6.0;
/// A scrolled list goes back to the top, where the urgent things are.
const SCROLL_HOLD_SECONDS: u64 = 30;
const NOTICE_SECONDS: u64 = 9;

/// Put a code for another computer on the clipboard, and say what to do with it.
pub fn copy_code(link: &Link) -> String {
    let copied = link.invite().and_then(|code| {
        let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        clipboard.set_text(code).map_err(|e| e.to_string())?;
        Ok(clipboard)
    });
    match copied {
        Ok(clipboard) => {
            // On Linux what was copied is gone as soon as nobody holds on to it.
            std::mem::forget(clipboard);
            "Code copied. On the other computer, open StatusBoard and choose Computers, \
             Paste a code. If this computer asks about the network, allow private networks. \
             Keep the code to yourself: it is a key."
                .into()
        }
        Err(e) => format!("Could not copy a code ({e}). In a terminal, statusboard --invite prints one."),
    }
}

/// Start sending to the panel whose code is on the clipboard.
pub fn paste_code(link: &Link) -> String {
    let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
    match link.join(&text) {
        Ok(name) => format!("Sending to {name}: what runs on this computer, its load and its temperatures."),
        Err(e) => e,
    }
}

/// How a panel this computer sends to is listed in the menu.
pub fn sending_label(to: &Sending) -> String {
    format!("Stop sending to {} ({})", to.name, if to.connected { "connected" } else { "trying to connect" })
}

pub struct Panel {
    started: Instant,
    last_states: HashMap<String, State>,
    flash: Option<(State, Instant)>,
    /// The first item shown of each `Column`.
    scroll: [usize; 3],
    /// Wheel movement not yet worth a whole row, in 120ths of a notch.
    wheel: i32,
    scrolled_at: Instant,
    /// When each pixel worker appeared, so new ones can drop in.
    born: HashMap<String, f32>,
    notice: Option<(String, Instant)>,
    /// What can be clicked and scrolled, as last painted.
    pub drawn: Drawn,
    pub view: View,
    /// Where the mouse is, in design units, while it is over the panel.
    pub pointer: Option<(f32, f32)>,
}

impl Panel {
    pub fn new() -> Panel {
        Panel {
            started: Instant::now(),
            last_states: HashMap::new(),
            flash: None,
            scroll: [0; 3],
            wheel: 0,
            scrolled_at: Instant::now(),
            born: HashMap::new(),
            notice: None,
            drawn: Drawn::default(),
            view: View::Auto,
            pointer: None,
        }
    }

    /// Note state changes, sounding the chime for them, and say whether
    /// anything is moving.
    pub fn observe(&mut self, snapshot: &Snapshot, chime: bool) -> bool {
        let mut event = None;
        for s in &snapshot.sessions {
            let before = self.last_states.insert(s.id.clone(), s.state);
            if before.is_some_and(|b| b != s.state) && matches!(s.state, State::Done | State::Waiting) {
                // If both happen at once, being needed matters more.
                if event != Some(State::Waiting) {
                    event = Some(s.state);
                }
            }
        }
        if let Some(state) = event {
            self.flash = Some((state, Instant::now()));
            self.scroll[Column::Sessions as usize] = 0;
            if chime {
                sound::play(if state == State::Waiting { sound::Sound::NeedsYou } else { sound::Sound::Finished });
            }
        }
        if self.flash.is_some_and(|(_, at)| at.elapsed().as_secs_f32() > FLASH_SECONDS) {
            self.flash = None;
        }

        if self.scrolled_at.elapsed().as_secs() >= SCROLL_HOLD_SECONDS {
            self.scroll = [0; 3];
        }
        if self.notice.as_ref().is_some_and(|(_, at)| at.elapsed().as_secs() >= NOTICE_SECONDS) {
            self.notice = None;
        }

        self.flash.is_some()
            || snapshot.sessions.iter().any(|s| matches!(s.state, State::Working | State::Waiting))
            || snapshot.jobs.iter().any(|j| matches!(j.state, State::Working | State::Waiting))
            || snapshot.services.iter().any(|s| s.busy)
    }

    /// Everything needed to draw one frame.
    pub fn frame<'a>(&'a mut self, snapshot: &'a Snapshot) -> Frame<'a> {
        let flash = self.flash.map(|(state, at)| {
            let t = at.elapsed().as_secs_f32();
            let fade = (1.0 - t / FLASH_SECONDS).max(0.0);
            (state, fade * (0.6 + 0.4 * (t * 8.0).cos()))
        });
        let time = self.started.elapsed().as_secs_f32();
        let crew = workshop::crew(snapshot);
        self.born.retain(|key, _| crew.iter().any(|w| w.key == *key));
        for worker in &crew {
            self.born.entry(worker.key.clone()).or_insert(time);
        }
        Frame {
            snapshot,
            born: &self.born,
            time,
            flash,
            scroll: self.scroll,
            view: &self.view,
            notice: self.notice.as_ref().map(|(text, _)| text.as_str()),
            pointer: self.pointer,
        }
    }

    /// Where a click at a point leads, if anywhere.
    pub fn target(&self, point: (f32, f32)) -> Option<Target> {
        render::hit_at(&self.drawn.hits, point).map(|h| h.target.clone())
    }

    /// Tell the user something for a while, across the middle of the panel.
    pub fn say(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
    }

    /// The mouse wheel at a point: 120 a notch, positive is up.
    pub fn wheel(&mut self, point: (f32, f32), delta: i32) {
        let Some(list) = self.drawn.lists.iter().find(|l| l.area.contains(point)) else { return };
        self.wheel += delta;
        let down = -(self.wheel / 120);
        self.wheel %= 120;
        let first = &mut self.scroll[list.column as usize];
        *first = list.scrolled(*first, down);
        self.scrolled_at = Instant::now();
    }
}
