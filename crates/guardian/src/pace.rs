//! When to look at something, and when to look again.

use std::{
    collections::{HashMap, HashSet},
    fmt::Debug,
    pin::Pin,
    time::{Duration, Instant},
};

use toketoke_bitcoin::hash::{Native, Sha256};

use crate::relay::line;

/// Pause between two questions to the server. They cost the chains nothing, so what is new is seen soon.
const ASK: Duration = Duration::from_secs(3);
/// Looks within the longest pause, whatever the server names. So many can also be saved up. The server cannot bring
/// more than about ten things a minute to Stellar, so nobody waits for this, and one that makes things up cannot use up
/// what our nodes allow.
const LOOKS: u32 = 40;

/// What came of a look, for the log. `Ok` if every key signed and the server took it.
pub type Outcome = Result<String, String>;

type Look<'a> = Pin<Box<dyn Future<Output = Outcome> + Send + 'a>>;

/// Something the server named.
pub struct Item<'a> {
    /// For the log.
    name: String,
    /// All that the server said about it. Two entries that differ in anything are two items, so that a wrong one does
    /// not stand in the way of the right one.
    key: [u8; 32],
    /// Makes the look. A look takes far more memory than what the server said, so only one that is due is made.
    look: Box<dyn FnOnce() -> Look<'a> + Send + 'a>,
}

impl<'a> Item<'a> {
    pub fn new<L>(name: &str, entry: &impl Debug, look: impl FnOnce() -> L + Send + 'a) -> Self
    where
        L: Future<Output = Outcome> + Send + 'a,
    {
        Item {
            name: line(name),
            key: Native.sha256(format!("{entry:?}").as_bytes()),
            look: Box::new(|| Box::pin(look())),
        }
    }
}

/// One of these, one of those, and so on, so that however many there are of one kind, the other gets its turn.
pub fn turns<T>(
    these: impl IntoIterator<Item = T>,
    those: impl IntoIterator<Item = T>,
) -> impl Iterator<Item = T> {
    let (mut next, mut other) = (these.into_iter().fuse(), those.into_iter().fuse());
    let mut turn = false;
    std::iter::from_fn(move || {
        turn = !turn;
        match turn {
            true => next.next().or_else(|| other.next()),
            false => other.next().or_else(|| next.next()),
        }
    })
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
    /// Every look costs its share of the longest pause. This much was left at that time.
    left: (Duration, Instant),
}

impl Pace {
    pub fn new(longest: Duration) -> Self {
        Pace {
            longest,
            seen: HashMap::new(),
            left: (longest, Instant::now()),
        }
    }

    /// How long to wait before the server is asked again.
    pub fn ask(&self) -> Duration {
        ASK.min(self.longest)
    }

    /// Looks at what is due of all that the server names now. Says what came of it, unless that is what it said the
    /// last time.
    pub async fn round(&mut self, named: Vec<Item<'_>>) {
        for Item { name, key, look } in self.due(named, Instant::now()) {
            let outcome = look().await;
            let signed = outcome.is_ok();
            let what = outcome.unwrap_or_else(|refusal| refusal);
            if self.looked(key, signed, &what, Instant::now()) {
                println!("{name}: {what}");
            }
        }
    }

    /// What is due, in turn something new and what has waited longest. What is not named any more is forgotten.
    fn due<'a>(&mut self, named: Vec<Item<'a>>, now: Instant) -> Vec<Item<'a>> {
        let (mut keys, mut new, mut again) = (HashSet::new(), Vec::new(), Vec::new());
        for item in named {
            match self.seen.get(&item.key).map(|seen| seen.next) {
                _ if !keys.insert(item.key) => {}
                None => new.push(item),
                Some(next) if now >= next => again.push((next, item)),
                Some(_) => {}
            }
        }
        self.seen.retain(|key, _| keys.contains(key));
        again.sort_by_key(|(next, _)| *next);

        let (left, at) = self.left;
        let mut left = (left + now.saturating_duration_since(at)).min(self.longest);
        let due = turns(new, again.into_iter().map(|(_, item)| item))
            .map_while(|item| {
                left = left.checked_sub(self.longest / LOOKS)?;
                Some(item)
            })
            .collect();
        self.left = (left, now);
        due
    }

    /// Notes what came of a look. True if that is not what was said the last time.
    fn looked(&mut self, key: [u8; 32], signed: bool, what: &str, now: Instant) -> bool {
        let before = self.seen.get(&key);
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
        self.seen.insert(key, seen);
        other
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    use super::*;

    const LONGEST: Duration = Duration::from_secs(20);

    fn item(name: &str) -> Item<'static> {
        Item::new(name, &name, || async { Ok(String::new()) })
    }

    fn due(pace: &mut Pace, names: &[String], now: Instant) -> Vec<String> {
        let named = names.iter().map(|name| item(name)).collect();
        pace.due(named, now).into_iter().map(|i| i.name).collect()
    }

    fn names(numbers: std::ops::Range<usize>) -> Vec<String> {
        numbers.map(|n| n.to_string()).collect()
    }

    /// The pauses after each of these looks, in seconds.
    fn pauses(longest: Duration, looks: &[bool]) -> Vec<u64> {
        let (mut pace, mut now) = (Pace::new(longest), Instant::now());
        let (mut found, a) = (Vec::new(), ["a".to_string()]);
        assert_eq!(due(&mut pace, &a, now), a);
        for signed in looks {
            pace.looked(item("a").key, *signed, "", now);
            let start = now;
            while due(&mut pace, &a, now).is_empty() {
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
        let both = ["deposit 1 to a", "deposit 1 to b"].map(String::from);
        pace.looked(item(&both[0]).key, false, "", now);
        assert_eq!(due(&mut pace, &both, now), both[1..]);
    }

    /// The names that get a look, second by second, when the server names these and all is refused.
    fn flood(
        pace: &mut Pace,
        seconds: u32,
        named: impl Fn(usize) -> Vec<String>,
    ) -> Vec<Vec<String>> {
        let start = Instant::now() + LONGEST;
        let looks = (0..seconds).map(|second| {
            let now = start + Duration::from_secs(second.into());
            let looks = due(pace, &named(second as usize), now);
            for name in &looks {
                pace.looked(item(name).key, false, "", now);
            }
            looks
        });
        looks.collect()
    }

    #[test]
    fn a_server_that_makes_things_up_gets_only_so_many_looks() {
        // It goes on naming all that was refused, and every second a hundred things more.
        let looks = flood(&mut Pace::new(LONGEST), 100, |second| {
            names(0..100 * (second + 1))
        });
        let counts: Vec<_> = looks.iter().map(Vec::len).collect();
        assert_eq!((counts[0], &counts[1..]), (40, &[2; 99][..]));
    }

    #[test]
    fn whatever_comes_in_what_is_there_already_gets_its_look() {
        let mut pace = Pace::new(LONGEST);
        pace.looked(item("honest").key, false, "", Instant::now());
        let looks = flood(&mut pace, 100, |second| {
            let mut named = names(100 * second..100 * (second + 1));
            named.push("honest".into());
            named
        });
        let looked = looks.iter().flatten().filter(|name| *name == "honest");
        // At once, after 6 and 12 seconds, and then every 20.
        assert_eq!(looked.count(), 7);
    }

    #[test]
    fn in_turn_something_new_and_what_has_waited_longest() {
        let (mut pace, now) = (Pace::new(LONGEST), Instant::now());
        pace.looked(item("late").key, true, "", now);
        pace.looked(item("early").key, false, "", now);
        let named = ["late", "early", "new", "new", "newer"].map(String::from);
        let order = due(&mut pace, &named, now + LONGEST);
        assert_eq!(order, ["new", "early", "newer", "late"]);
    }

    #[test]
    fn each_kind_gets_its_turn() {
        let order = |a: &[u8], b: &[u8]| turns(a.to_vec(), b.to_vec()).collect::<Vec<_>>();
        assert_eq!(order(&[1, 2, 3, 4], &[8, 9]), [1, 8, 2, 9, 3, 4]);
        assert_eq!(order(&[1], &[7, 8, 9]), [1, 7, 8, 9]);
        assert_eq!(order(&[], &[7]), [7]);
    }

    #[tokio::test]
    async fn what_is_not_due_is_not_even_begun() {
        let (mut pace, looks) = (Pace::new(LONGEST), AtomicUsize::new(0));
        for _ in 0..2 {
            let look = || async {
                looks.fetch_add(1, Relaxed);
                Ok("signed".into())
            };
            pace.round(vec![Item::new("a", &"a", look)]).await;
        }
        assert_eq!(looks.into_inner(), 1);
    }

    #[test]
    fn it_says_a_thing_once() {
        let (mut pace, now, a) = (Pace::new(LONGEST), Instant::now(), item("a").key);
        assert!(pace.looked(a, false, "too early", now));
        assert!(!pace.looked(a, false, "too early", now));
        assert!(pace.looked(a, true, "signed", now));
        assert_eq!(item("a\nb").name, "a b");
    }

    #[test]
    fn it_forgets_what_is_not_named_any_more_and_nothing_else() {
        let (mut pace, now) = (Pace::new(LONGEST), Instant::now());
        for name in ["a", "b"] {
            pace.looked(item(name).key, false, "", now);
        }
        // A round before this one may have taken very long.
        due(&mut pace, &["a".into()], now + LONGEST * 100);
        assert_eq!(Vec::from_iter(pace.seen.keys()), [&item("a").key]);
    }
}
