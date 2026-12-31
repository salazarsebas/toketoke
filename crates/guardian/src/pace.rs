//! When to look at something, and when to look again.

use std::{
    collections::HashMap,
    fmt::Debug,
    time::{Duration, Instant},
};

use toketoke_bitcoin::hash::{Native, Sha256};

use crate::relay::line;

/// Pause between two questions to the server. They cost the chains nothing, so what is new is seen soon.
const ASK: Duration = Duration::from_secs(3);
/// New items that get a look within the longest pause. The server cannot bring more than about ten a minute to Stellar,
/// so nobody waits for this, and one that makes items up cannot use up what our nodes allow.
const NEW: usize = 40;

/// What came of a look, for the log. `Ok` if every key signed and the server took it.
pub type Outcome = Result<String, String>;

/// Something the server named.
pub struct Item {
    /// For the log.
    pub name: String,
    /// All that the server said about it. Two entries that differ in anything are two items, so that a wrong one does
    /// not stand in the way of the right one.
    key: [u8; 32],
}

impl Item {
    pub fn new(name: &str, entry: &impl Debug) -> Self {
        Item {
            name: line(name),
            key: Native.sha256(format!("{entry:?}").as_bytes()),
        }
    }
}

struct Seen {
    next: Instant,
    pause: Duration,
    /// What came of the last look, so that the log repeats nothing.
    said: String,
}

/// A look reads both chains from two servers each, often public ones that count requests. What is new is looked at at
/// once. What was refused is looked at again soon, because one server is often a few seconds behind the other, and then
/// less and less often. What was signed waits the longest.
pub struct Pace {
    longest: Duration,
    seen: HashMap<[u8; 32], Seen>,
    /// When the count of new items began, and how many there were.
    new: (Instant, usize),
}

impl Pace {
    pub fn new(longest: Duration) -> Self {
        Pace {
            longest,
            seen: HashMap::new(),
            new: (Instant::now(), 0),
        }
    }

    /// How long to wait before the server is asked again.
    pub fn ask(&self) -> Duration {
        ASK.min(self.longest)
    }

    /// Looks if it is time for that, and says what came of it unless that is what it said the last time.
    pub async fn look(&mut self, item: Item, look: impl Future<Output = Outcome>) {
        if !self.is_due(&item, Instant::now()) {
            return;
        }
        let outcome = look.await;
        let signed = outcome.is_ok();
        let what = outcome.unwrap_or_else(|refusal| refusal);
        if self.looked(&item, signed, &what, Instant::now()) {
            println!("{}: {what}", item.name);
        }
    }

    /// Whoever is told that an item is due looks at it.
    fn is_due(&mut self, item: &Item, now: Instant) -> bool {
        if let Some(seen) = self.seen.get(&item.key) {
            return now >= seen.next;
        }
        if now >= self.new.0 + self.longest {
            self.new = (now, 0);
        }
        self.new.1 += 1;
        self.new.1 <= NEW
    }

    /// Notes what came of a look. True if that is not what was said the last time.
    fn looked(&mut self, item: &Item, signed: bool, what: &str, now: Instant) -> bool {
        let before = self.seen.get(&item.key);
        let pause = match before {
            _ if signed => self.longest,
            Some(seen) => (seen.pause * 2).min(self.longest),
            None => self.ask(),
        };
        let other = before.is_none_or(|seen| seen.said != what);
        let seen = Seen {
            next: now + pause,
            pause,
            said: what.into(),
        };
        self.seen.insert(item.key, seen);
        other
    }

    /// Forgets what was due long ago: the server names it no more.
    pub fn forget(&mut self, now: Instant) {
        self.seen.retain(|_, seen| now < seen.next + self.longest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONGEST: Duration = Duration::from_secs(20);

    fn item(entry: &str) -> Item {
        Item::new("an item", &entry)
    }

    /// The pauses after each of these looks, in seconds.
    fn pauses(longest: Duration, looks: &[bool]) -> Vec<u64> {
        let (mut pace, mut now) = (Pace::new(longest), Instant::now());
        let (mut found, a) = (Vec::new(), item("a"));
        for signed in looks {
            assert!(pace.is_due(&a, now));
            pace.looked(&a, *signed, "", now);
            let start = now;
            while !pace.is_due(&a, now) {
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
        // The same deposit once with a wrong recipient and once with the right one.
        let (wrong, right) = (item("deposit 1 to a"), item("deposit 1 to b"));
        pace.looked(&wrong, false, "", now);
        assert!(!pace.is_due(&wrong, now));
        assert!(pace.is_due(&right, now));
    }

    #[test]
    fn a_server_that_makes_items_up_gets_only_so_many_looks() {
        let (mut pace, now) = (Pace::new(LONGEST), Instant::now());
        let known = item("known");
        pace.looked(&known, true, "", now);
        let due = |pace: &mut Pace, from: usize, now| {
            (from..from + 1000)
                .filter(|n| pace.is_due(&item(&n.to_string()), now))
                .count()
        };
        assert_eq!(due(&mut pace, 0, now), NEW);
        assert_eq!(due(&mut pace, 1000, now + LONGEST / 2), 0);
        // What it knows keeps its turn, and the next stretch has room for new ones again.
        assert!(pace.is_due(&known, now + LONGEST));
        assert_eq!(due(&mut pace, 2000, now + LONGEST), NEW);
    }

    #[tokio::test]
    async fn what_is_not_due_is_not_even_begun() {
        let (mut pace, mut looks) = (Pace::new(LONGEST), 0);
        for _ in 0..2 {
            let look = async {
                looks += 1;
                Ok("signed".into())
            };
            pace.look(item("a"), look).await;
        }
        assert_eq!(looks, 1);
    }

    #[test]
    fn it_says_a_thing_once() {
        let (mut pace, now, a) = (Pace::new(LONGEST), Instant::now(), item("a"));
        assert!(pace.looked(&a, false, "too early", now));
        assert!(!pace.looked(&a, false, "too early", now));
        assert!(pace.looked(&a, true, "signed", now));
        assert_eq!(Item::new("a\nb", &"").name, "a b");
    }

    #[test]
    fn it_forgets_only_what_was_not_named_for_long() {
        let (mut pace, now) = (Pace::new(LONGEST), Instant::now());
        pace.looked(&item("a"), true, "", now);
        pace.forget(now + LONGEST * 2 - Duration::from_secs(1));
        assert_eq!(pace.seen.len(), 1);
        pace.forget(now + LONGEST * 2);
        assert!(pace.seen.is_empty());
    }
}
