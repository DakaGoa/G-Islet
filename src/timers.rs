//! Pomodoro, countdown and stopwatch. Time is passed in so the logic is testable.

use std::time::{Duration, Instant};

const ZERO: Duration = Duration::ZERO;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Focus,
    Break,
    Countdown,
    Stopwatch,
}

#[derive(Debug)]
pub struct Timer {
    pub mode: Mode,
    pub length: Duration,
    banked: Duration,
    started: Option<Instant>,
    pub sessions: u32,
}

impl Timer {
    pub fn new(mode: Mode, length: Duration) -> Self {
        Self { mode, length, banked: ZERO, started: None, sessions: 0 }
    }
    pub fn running(&self) -> bool {
        self.started.is_some()
    }
    pub fn elapsed(&self, now: Instant) -> Duration {
        self.banked + self.started.map_or(ZERO, |s| now.saturating_duration_since(s))
    }
    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        (self.mode != Mode::Stopwatch).then(|| self.length.saturating_sub(self.elapsed(now)))
    }
    /// What the clock face shows: time left, or time elapsed for the stopwatch.
    pub fn shown(&self, now: Instant) -> Duration {
        self.remaining(now).unwrap_or_else(|| self.elapsed(now))
    }
    pub fn start(&mut self, now: Instant) {
        if self.remaining(now) == Some(ZERO) {
            self.reset();
        }
        self.started.get_or_insert(now);
    }
    pub fn pause(&mut self, now: Instant) {
        if let Some(s) = self.started.take() {
            self.banked += now.saturating_duration_since(s);
        }
    }
    pub fn reset(&mut self) {
        self.banked = ZERO;
        self.started = None;
    }
    /// Switch mode, keeping the session count.
    pub fn set(&mut self, mode: Mode, length: Duration) {
        let sessions = self.sessions;
        *self = Self::new(mode, length);
        self.sessions = sessions;
    }
    /// Call every frame. Returns a message when a phase ends.
    pub fn tick(&mut self, now: Instant, focus: Duration, brk: Duration) -> Option<&'static str> {
        if !self.running() || self.remaining(now) != Some(ZERO) {
            return None;
        }
        match self.mode {
            Mode::Focus => {
                self.sessions += 1;
                self.set(Mode::Break, brk);
                self.start(now);
                Some("Focus session done. Take a break.")
            }
            Mode::Break => {
                self.set(Mode::Focus, focus);
                self.start(now);
                Some("Break is over. Back to focus.")
            }
            Mode::Countdown => {
                self.pause(now);
                Some("Time's up.")
            }
            Mode::Stopwatch => None,
        }
    }
    /// A copy that survives a restart: a running timer keeps counting while G-Islet is closed.
    pub fn save(&self, now: Instant, unix_now: u64) -> Saved {
        Saved {
            mode: self.mode,
            length_s: self.length.as_secs(),
            elapsed_ms: self.elapsed(now).as_millis() as u64,
            saved_at: self.running().then_some(unix_now),
            sessions: self.sessions,
        }
    }
    pub fn restore(s: &Saved, now: Instant, unix_now: u64) -> Self {
        let away = s.saved_at.map_or(ZERO, |at| Duration::from_secs(unix_now.saturating_sub(at)));
        let mut t = Self::new(s.mode, Duration::from_secs(s.length_s));
        t.sessions = s.sessions;
        t.banked = Duration::from_millis(s.elapsed_ms) + away;
        if s.saved_at.is_some() {
            t.started = Some(now);
        }
        t
    }
    pub fn label(&self) -> &'static str {
        match self.mode {
            Mode::Focus => "Focus",
            Mode::Break => "Break",
            Mode::Countdown => "Timer",
            Mode::Stopwatch => "Stopwatch",
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Saved {
    mode: Mode,
    length_s: u64,
    elapsed_ms: u64,
    /// Unix time it was saved, if it was running.
    saved_at: Option<u64>,
    sessions: u32,
}

pub fn mins(m: u32) -> Duration {
    Duration::from_secs(u64::from(m) * 60)
}

pub fn clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_and_resume_keep_elapsed_time() {
        let t0 = Instant::now();
        let mut t = Timer::new(Mode::Countdown, mins(10));
        t.start(t0);
        t.pause(t0 + Duration::from_secs(60));
        assert_eq!(t.remaining(t0 + Duration::from_secs(500)), Some(mins(9)));
        t.start(t0 + Duration::from_secs(500));
        assert_eq!(t.remaining(t0 + Duration::from_secs(560)), Some(mins(8)));
    }

    #[test]
    fn focus_rolls_into_break_and_back() {
        let t0 = Instant::now();
        let mut t = Timer::new(Mode::Focus, mins(25));
        t.start(t0);
        assert_eq!(t.tick(t0 + mins(10), mins(25), mins(5)), None);
        assert!(t.tick(t0 + mins(25), mins(25), mins(5)).is_some());
        assert_eq!((t.mode, t.sessions, t.running()), (Mode::Break, 1, true));
        assert!(t.tick(t0 + mins(30), mins(25), mins(5)).is_some());
        assert_eq!((t.mode, t.sessions), (Mode::Focus, 1));
    }

    #[test]
    fn countdown_stops_and_restarts_from_full() {
        let t0 = Instant::now();
        let mut t = Timer::new(Mode::Countdown, mins(1));
        t.start(t0);
        assert_eq!(t.tick(t0 + mins(2), mins(25), mins(5)), Some("Time's up."));
        assert!(!t.running());
        assert_eq!(t.tick(t0 + mins(3), mins(25), mins(5)), None);
        t.start(t0 + mins(3));
        assert_eq!(t.remaining(t0 + mins(3)), Some(mins(1)));
    }

    #[test]
    fn running_timer_keeps_counting_across_restart() {
        let t0 = Instant::now();
        let mut t = Timer::new(Mode::Countdown, mins(10));
        t.start(t0);
        let saved = t.save(t0 + mins(2), 1_000);
        let back = Timer::restore(&saved, t0, 1_000 + 180); // closed for 3 minutes
        assert!(back.running());
        assert_eq!(back.remaining(t0), Some(mins(5)));
        let mut paused = Timer::new(Mode::Stopwatch, ZERO);
        paused.start(t0);
        paused.pause(t0 + Duration::from_secs(7));
        let back = Timer::restore(&paused.save(t0, 50), t0, 999);
        assert_eq!((back.running(), back.shown(t0)), (false, Duration::from_secs(7)));
    }

    #[test]
    fn stopwatch_counts_up_and_formats() {
        let t0 = Instant::now();
        let mut t = Timer::new(Mode::Stopwatch, Duration::ZERO);
        t.start(t0);
        assert_eq!(t.shown(t0 + Duration::from_secs(3725)), Duration::from_secs(3725));
        assert_eq!(clock(Duration::from_secs(3725)), "1:02:05");
        assert_eq!(clock(Duration::from_secs(65)), "01:05");
    }
}
