//! What the panel remembers from one frame to the next, on every system: what
//! just finished, how far the lists are scrolled and where the mouse is.

use crate::model::{Snapshot, State, Target};
use crate::render::{self, Column, Frame, Hit, JOB_ROWS, SESSION_ROWS};
use crate::{sound, workshop};
use std::collections::HashMap;
use std::time::Instant;

pub const FAST_MS: u32 = 33;
pub const SLOW_MS: u32 = 500;
const FLASH_SECONDS: f32 = 6.0;
/// A scrolled list goes back to the top, where the urgent things are.
const SCROLL_HOLD_SECONDS: u64 = 30;

pub struct Panel {
    started: Instant,
    last_states: HashMap<String, State>,
    flash: Option<(State, Instant)>,
    session_scroll: usize,
    job_scroll: usize,
    /// Wheel movement not yet worth a whole row, in 120ths of a notch.
    wheel: i32,
    scrolled_at: Instant,
    /// When each pixel worker appeared, so new ones can drop in.
    born: HashMap<String, f32>,
    /// What can be clicked, as last painted.
    pub hits: Vec<Hit>,
    /// Where the mouse is, in design units, while it is over the panel.
    pub pointer: Option<(f32, f32)>,
}

impl Panel {
    pub fn new() -> Panel {
        Panel {
            started: Instant::now(),
            last_states: HashMap::new(),
            flash: None,
            session_scroll: 0,
            job_scroll: 0,
            wheel: 0,
            scrolled_at: Instant::now(),
            born: HashMap::new(),
            hits: Vec::new(),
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
            self.session_scroll = 0;
            if chime {
                sound::play(if state == State::Waiting { sound::Sound::NeedsYou } else { sound::Sound::Finished });
            }
        }
        if self.flash.is_some_and(|(_, at)| at.elapsed().as_secs_f32() > FLASH_SECONDS) {
            self.flash = None;
        }

        if self.scrolled_at.elapsed().as_secs() >= SCROLL_HOLD_SECONDS {
            (self.session_scroll, self.job_scroll) = (0, 0);
        }
        // Lists shrink as things finish.
        self.session_scroll = render::scrolled(self.session_scroll, 0, snapshot.sessions.len(), SESSION_ROWS);
        self.job_scroll = render::scrolled(self.job_scroll, 0, snapshot.jobs.len(), JOB_ROWS);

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
            session_scroll: self.session_scroll,
            job_scroll: self.job_scroll,
            pointer: self.pointer,
        }
    }

    /// Where a click at a point leads, if anywhere.
    pub fn target(&self, point: (f32, f32)) -> Option<Target> {
        render::hit_at(&self.hits, point).map(|h| h.target.clone())
    }

    /// The mouse wheel over one of the lists: 120 a notch, positive is up.
    pub fn wheel(&mut self, column: Column, delta: i32, snapshot: &Snapshot) {
        self.wheel += delta;
        let rows_down = -(self.wheel / 120);
        self.wheel %= 120;
        match column {
            Column::Sessions => {
                let total = snapshot.sessions.len();
                self.session_scroll = render::scrolled(self.session_scroll, rows_down, total, SESSION_ROWS)
            }
            Column::Jobs => {
                self.job_scroll = render::scrolled(self.job_scroll, rows_down, snapshot.jobs.len(), JOB_ROWS)
            }
        }
        self.scrolled_at = Instant::now();
    }
}
