//! When the PC is about to freeze, and what to do about it.

use std::time::Duration;

/// How the PC is doing. Shares are 0 to 1.
#[derive(Debug, Clone, Copy)]
pub struct Signs {
    pub ram_free: f64,
    /// Of everything Windows can still promise to programs, the page file included. At 0 they crash.
    pub promise_free: f64,
    /// Pages read back from disk per second.
    pub paging: f64,
    pub cpu: f64,
    /// Windows' own taskbar doesn't answer.
    pub is_hung: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Short {
    Memory,
    Processor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    None,
    /// Start nothing new, and put what runs behind everything else.
    Hold,
    /// End the job that takes most of this.
    End(Short),
    Resume,
}

const RAM_LOW: f64 = 0.04;
const RAM_GONE: f64 = 0.015;
/// With less than this free, a lot of paging means it is running out rather than starting up.
const RAM_PAGING: f64 = 0.08;
const PAGING: f64 = 3000.0;
const PROMISE_LOW: f64 = 0.05;

/// A moment of it is normal: a big program starting looks the same.
const SURE: Duration = Duration::from_secs(4);
/// What holding on gets, and what ending one job gets, before the next step.
const PATIENCE: Duration = Duration::from_secs(10);
const CALM: Duration = Duration::from_secs(30);

pub fn short_of(s: &Signs) -> Option<Short> {
    if s.ram_free < RAM_LOW || s.promise_free < PROMISE_LOW || (s.ram_free < RAM_PAGING && s.paging > PAGING) {
        Some(Short::Memory)
    } else if s.is_hung && s.cpu > 0.95 {
        Some(Short::Processor)
    } else {
        None
    }
}

/// Times are since some moment in the past, the same for every call.
#[derive(Debug, Default)]
pub struct Safety {
    bad_since: Option<Duration>,
    calm_since: Option<Duration>,
    /// When it last did something, while it is holding everything back.
    acted: Option<Duration>,
}

impl Safety {
    pub fn is_holding(&self) -> bool {
        self.acted.is_some()
    }

    pub fn step(&mut self, now: Duration, signs: &Signs) -> Act {
        let Some(short) = short_of(signs) else {
            self.bad_since = None;
            let calm = *self.calm_since.get_or_insert(now);
            if self.acted.is_some() && now - calm >= CALM {
                self.acted = None;
                return Act::Resume;
            }
            return Act::None;
        };
        self.calm_since = None;
        let since = *self.bad_since.get_or_insert(now);
        let is_urgent = signs.ram_free < RAM_GONE || signs.promise_free < RAM_GONE;
        if now - since < SURE && !is_urgent {
            return Act::None;
        }
        match self.acted {
            None => {
                self.acted = Some(now);
                Act::Hold
            }
            Some(at) if now - at >= if is_urgent { SURE } else { PATIENCE } => {
                self.acted = Some(now);
                Act::End(short)
            }
            Some(_) => Act::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FINE: Signs = Signs { ram_free: 0.3, promise_free: 0.4, paging: 0.0, cpu: 0.9, is_hung: false };
    const LOW: Signs = Signs { ram_free: 0.02, ..FINE };

    fn acts(signs: impl Fn(u64) -> Signs, secs: u64) -> Vec<(u64, Act)> {
        let mut safety = Safety::default();
        (0..secs).step_by(2).map(|t| (t, safety.step(Duration::from_secs(t), &signs(t)))).filter(|(_, a)| *a != Act::None).collect()
    }

    #[test]
    fn first_holds_then_ends_one_at_a_time_then_goes_on() {
        let seen = acts(|t| if t < 26 { LOW } else { FINE }, 90);
        assert_eq!(seen, [(4, Act::Hold), (14, Act::End(Short::Memory)), (24, Act::End(Short::Memory)), (56, Act::Resume)]);
    }

    #[test]
    fn a_busy_pc_that_still_answers_is_left_alone() {
        assert_eq!(acts(|_| Signs { cpu: 1.0, ram_free: 0.05, ..FINE }, 120), []);
        assert_eq!(acts(|t| if t % 10 == 0 { LOW } else { FINE }, 120), []); // only for a moment
        let starting_up = Signs { paging: 9000.0, ..FINE };
        assert_eq!(acts(|_| starting_up, 60), []);
    }

    #[test]
    fn with_no_memory_left_it_doesnt_wait() {
        let seen = acts(|_| Signs { ram_free: 0.01, ..FINE }, 6);
        assert_eq!(seen, [(0, Act::Hold), (4, Act::End(Short::Memory))]);
    }

    #[test]
    fn a_frozen_taskbar_only_counts_when_the_processor_is_full() {
        assert_eq!(short_of(&Signs { is_hung: true, cpu: 1.0, ..FINE }), Some(Short::Processor));
        assert_eq!(short_of(&Signs { is_hung: true, cpu: 0.4, ..FINE }), None); // Windows' own trouble
    }
}
