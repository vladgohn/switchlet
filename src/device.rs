//! What a device is doing. Two separate things: what the last check saw, and the operation in progress.

use std::time::{Duration, Instant};

pub const FAILED_FOR: Duration = Duration::from_secs(5);
/// A check that is silent for this long is given up, whatever it is doing.
pub const CHECK_LIMIT: Duration = Duration::from_secs(10);
const MISSES_FOR_OFF: u8 = 2;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seen {
    Unknown,
    On,
    Off,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Operation {
    None,
    Busy { goal: Seen, deadline: Instant },
    Failed { until: Instant, reason: String },
}

pub struct Device {
    pub seen: Seen,
    pub operation: Operation,
    /// The action program is still running.
    pub acting: bool,
    /// On, but not working. Told by a helper.
    pub fault: Option<String>,
    /// On, but with another machine. Told by a helper.
    pub away: bool,
    /// The program that runs once after the device came on has still to succeed.
    pub greet: bool,
    pub checked: Option<Instant>,
    misses: u8,
    checking: Option<Instant>,
    check_id: u32,
    action_id: u32,
}

impl Device {
    pub fn new() -> Self {
        Self {
            seen: Seen::Unknown,
            operation: Operation::None,
            acting: false,
            fault: None,
            away: false,
            greet: false,
            checked: None,
            misses: 0,
            checking: None,
            check_id: 0,
            action_id: 0,
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self.operation, Operation::Busy { .. })
    }

    /// Returns the ticket of the new check, or nothing while the previous one is running.
    pub fn begin_check(&mut self, now: Instant) -> Option<u32> {
        if self.checking.is_some() {
            return None;
        }
        self.checking = Some(now);
        self.checked = Some(now);
        self.check_id += 1;
        Some(self.check_id)
    }

    pub fn check_done(&mut self, ticket: u32, on: bool) {
        if ticket != self.check_id || self.checking.is_none() {
            return; // late answer
        }
        self.checking = None;
        self.observe(on);
    }

    fn observe(&mut self, on: bool) {
        if on {
            self.misses = 0;
            self.set(Seen::On);
        } else {
            self.misses = self.misses.saturating_add(1);
            if self.misses >= MISSES_FOR_OFF {
                self.set(Seen::Off);
            }
        }
    }

    pub fn set(&mut self, seen: Seen) {
        self.greet = seen == Seen::On && (self.greet || self.seen != Seen::On);
        self.seen = seen;
        if matches!(self.operation, Operation::Busy { goal, .. } if goal == seen) {
            self.operation = Operation::None;
        }
    }

    /// Returns the ticket of the action, or nothing if there is nothing to do.
    pub fn start(&mut self, goal: Seen, limit: Duration, now: Instant) -> Option<u32> {
        if self.busy() || self.acting || self.seen == goal {
            return None;
        }
        self.operation = Operation::Busy { goal, deadline: now + limit };
        self.acting = true;
        self.action_id += 1;
        // An answer that was asked for before the click says nothing about its result.
        self.checking = None;
        self.check_id += 1;
        self.misses = 0;
        Some(self.action_id)
    }

    pub fn action_done(&mut self, ticket: u32, result: Result<(), String>, now: Instant) {
        if ticket != self.action_id {
            return;
        }
        self.acting = false;
        if let (Err(reason), true) = (result, self.busy()) {
            self.operation = Operation::Failed { until: now + FAILED_FOR, reason };
        }
    }

    /// Time limits. Call often while something is going on.
    pub fn tick(&mut self, now: Instant) {
        if self.checking.is_some_and(|since| now >= since + CHECK_LIMIT) {
            self.checking = None;
            self.check_id += 1;
            self.observe(false);
        }
        match &self.operation {
            Operation::Busy { deadline, .. } if now >= *deadline => {
                self.acting = false;
                self.action_id += 1;
                self.operation = Operation::Failed { until: now + FAILED_FOR, reason: "No answer".into() };
            }
            Operation::Failed { until, .. } if now >= *until => self.operation = Operation::None,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const LIMIT: Duration = Duration::from_secs(20);

    fn check(d: &mut Device, on: bool) {
        let ticket = d.begin_check(Instant::now()).unwrap();
        d.check_done(ticket, on);
    }
    fn off() -> Device {
        let mut d = Device::new();
        check(&mut d, false);
        check(&mut d, false);
        d
    }

    #[test]
    fn off_needs_two_misses_and_on_needs_one_success() {
        let mut d = Device::new();
        assert_eq!(d.seen, Seen::Unknown);
        check(&mut d, true);
        assert_eq!(d.seen, Seen::On);
        check(&mut d, false);
        assert_eq!(d.seen, Seen::On);
        check(&mut d, false);
        assert_eq!(d.seen, Seen::Off);
    }

    #[test]
    fn busy_until_the_check_sees_the_goal() {
        let (mut d, now) = (off(), Instant::now());
        let action = d.start(Seen::On, LIMIT, now).unwrap();
        d.action_done(action, Ok(()), now);
        assert!(d.busy(), "a finished action is not a confirmed result");
        check(&mut d, false);
        assert!(d.busy());
        check(&mut d, true);
        assert_eq!((d.seen, &d.operation), (Seen::On, &Operation::None));
    }

    #[test]
    fn deadline_turns_red_for_five_seconds() {
        let (mut d, now) = (off(), Instant::now());
        d.start(Seen::On, LIMIT, now);
        d.tick(now + LIMIT - Duration::from_millis(1));
        assert!(d.busy());
        d.tick(now + LIMIT);
        assert!(matches!(&d.operation, Operation::Failed { reason, .. } if reason == "No answer"));
        d.tick(now + LIMIT + FAILED_FOR);
        assert_eq!(d.operation, Operation::None);
    }

    #[test]
    fn a_failed_action_keeps_its_reason() {
        let (mut d, now) = (off(), Instant::now());
        let action = d.start(Seen::On, LIMIT, now).unwrap();
        d.action_done(action, Err("no route".into()), now);
        assert!(matches!(&d.operation, Operation::Failed { reason, .. } if reason == "no route"));
    }

    #[test]
    fn repeated_clicks_and_reached_goals_start_nothing() {
        let (mut d, now) = (off(), Instant::now());
        assert!(d.start(Seen::Off, LIMIT, now).is_none());
        assert!(d.start(Seen::On, LIMIT, now).is_some());
        assert!(d.start(Seen::On, LIMIT, now).is_none());
    }

    #[test]
    fn answers_from_before_the_click_are_thrown_away() {
        let (mut d, now) = (Device::new(), Instant::now());
        check(&mut d, true);
        let old = d.begin_check(now).unwrap();
        d.start(Seen::Off, LIMIT, now);
        d.check_done(old, false);
        check(&mut d, false);
        assert!(d.busy(), "only one miss counts after the click");
    }

    #[test]
    fn a_silent_check_is_given_up_and_the_next_one_runs() {
        let (mut d, now) = (Device::new(), Instant::now());
        let lost = d.begin_check(now).unwrap();
        assert!(d.begin_check(now).is_none());
        d.tick(now + CHECK_LIMIT);
        assert!(d.begin_check(now + CHECK_LIMIT).is_some());
        d.check_done(lost, true);
        assert_eq!(d.seen, Seen::Unknown);
    }
}
