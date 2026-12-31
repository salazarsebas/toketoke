//! When to look at something again.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// Pause between two questions to the server. They cost the chains nothing, so what is new is seen soon.
const ASK: Duration = Duration::from_secs(3);

/// A look reads both chains from two servers each, often public ones that count requests. What is new is looked at at
/// once. What was refused is looked at again soon, because one server is often a few seconds behind the other, and then
/// less and less often. What was signed waits the longest.
pub struct Pace {
    longest: Duration,
    /// When to look again, and the pause until then.
    next: HashMap<String, (Instant, Duration)>,
}

impl Pace {
    pub fn new(longest: Duration) -> Self {
        Pace {
            longest,
            next: HashMap::new(),
        }
    }

    /// How long to wait before the server is asked again.
    pub fn ask(&self) -> Duration {
        ASK.min(self.longest)
    }

    pub fn is_due(&self, item: &str, now: Instant) -> bool {
        self.next.get(item).is_none_or(|(at, _)| now >= *at)
    }

    pub fn looked(&mut self, item: &str, signed: bool, now: Instant) {
        let pause = match self.next.get(item) {
            _ if signed => self.longest,
            Some((_, pause)) => (*pause * 2).min(self.longest),
            None => self.ask(),
        };
        self.next.insert(item.into(), (now + pause, pause));
    }

    /// Forgets what was due long ago: the server names it no more.
    pub fn forget(&mut self, now: Instant) {
        self.next.retain(|_, (at, _)| now < *at + self.longest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONGEST: Duration = Duration::from_secs(20);

    /// The pauses after each of these looks, in seconds.
    fn pauses(longest: Duration, looks: &[bool]) -> Vec<u64> {
        let (mut pace, mut now) = (Pace::new(longest), Instant::now());
        let mut found = Vec::new();
        for signed in looks {
            assert!(pace.is_due("a", now));
            pace.looked("a", *signed, now);
            let start = now;
            while !pace.is_due("a", now) {
                now += Duration::from_secs(1);
            }
            found.push((now - start).as_secs());
        }
        found
    }

    #[test]
    fn a_refused_item_is_looked_at_again_soon_and_then_less_often() {
        assert_eq!(pauses(LONGEST, &[false; 6]), [3, 6, 12, 20, 20, 20]);
    }

    #[test]
    fn a_signed_item_waits_the_longest() {
        assert_eq!(pauses(LONGEST, &[true, true]), [20, 20]);
        assert_eq!(pauses(LONGEST, &[false, true, false]), [3, 20, 20]);
    }

    #[test]
    fn no_pause_is_longer_than_the_operator_wants() {
        let short = Duration::from_secs(2);
        assert_eq!(Pace::new(short).ask(), short);
        assert_eq!(pauses(short, &[false, false, true]), [2, 2, 2]);
    }

    #[test]
    fn one_item_does_not_hold_up_another() {
        let (mut pace, now) = (Pace::new(LONGEST), Instant::now());
        pace.looked("a", true, now);
        assert!(!pace.is_due("a", now));
        assert!(pace.is_due("b", now));
    }

    #[test]
    fn it_forgets_only_what_was_not_named_for_long() {
        let (mut pace, now) = (Pace::new(LONGEST), Instant::now());
        pace.looked("a", true, now);
        pace.forget(now + LONGEST * 2 - Duration::from_secs(1));
        assert_eq!(pace.next.len(), 1);
        pace.forget(now + LONGEST * 2);
        assert!(pace.next.is_empty());
    }
}
