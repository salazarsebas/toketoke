//! Every treacherous answer of an RPC server, as a table.

use std::time::Duration;

use toketoke_chains::stellar::rules::{
    Attempt, Found, Ledger, Raise, Verdict, Window, can_still_run, judge, pause,
};

const BUILT: u64 = 1_000_000;
const UNTIL: u64 = BUILT + 45;
const WEEK: u64 = 7 * 86_400;

fn attempt() -> Attempt {
    Attempt {
        hash: [7; 32],
        account: "G".into(),
        sequence: 42,
        xdr: vec![1],
        built_at: BUILT,
        valid_until: UNTIL,
    }
}

fn window(oldest: u64, latest: u64) -> Window {
    Window {
        oldest: Ledger {
            sequence: 1,
            closed_at: oldest,
        },
        latest: Ledger {
            sequence: 2,
            closed_at: latest,
        },
    }
}

#[test]
fn not_found_is_judged_by_the_clock_of_the_same_answer() {
    let cases = [
        (
            "not in a ledger yet",
            BUILT - WEEK,
            BUILT + 5,
            Verdict::Open,
        ),
        (
            "in the last second it can still be applied",
            BUILT - WEEK,
            UNTIL,
            Verdict::Open,
        ),
        (
            "the first ledger after the bound",
            BUILT - WEEK,
            UNTIL + 1,
            Verdict::Dead,
        ),
        // : our own clock is far past the bound, but this server is a minute behind and has not seen the ledger.
        (
            "a server that is behind",
            BUILT - WEEK,
            UNTIL - 60,
            Verdict::Open,
        ),
        (
            "a server that was built after a reset, or keeps too little",
            BUILT + 1,
            UNTIL + 500,
            Verdict::Forgotten,
        ),
        (
            "it still covers the ledger we built on",
            BUILT,
            UNTIL + 500,
            Verdict::Dead,
        ),
    ];
    for (what, oldest, latest, expected) in cases {
        assert_eq!(
            judge(&attempt(), Found::NotFound, &window(oldest, latest)),
            expected,
            "{what}"
        );
    }
}

#[test]
fn a_result_in_a_ledger_counts_whatever_the_clock_says() {
    for latest in [BUILT, UNTIL + 500] {
        let w = window(BUILT - WEEK, latest);
        assert_eq!(
            judge(&attempt(), Found::Applied { ledger: 9 }, &w),
            Verdict::Applied { ledger: 9 }
        );
        assert_eq!(
            judge(&attempt(), Found::Failed { ledger: 9 }, &w),
            Verdict::Failed { ledger: 9 }
        );
    }
}

#[test]
fn a_forgotten_attempt_is_over_if_its_number_is_used_or_its_time_has_passed() {
    let at = |closed_at| Ledger {
        sequence: 3,
        closed_at,
    };
    assert!(can_still_run(&attempt(), 41, at(UNTIL)));
    assert!(!can_still_run(&attempt(), 41, at(UNTIL + 1)));
    assert!(
        !can_still_run(&attempt(), 42, at(BUILT + 5)),
        "this one ran, or another one with its number"
    );
    assert!(!can_still_run(&attempt(), 50, at(BUILT + 5)));
}

#[test]
fn a_step_that_keeps_failing_slows_down_but_never_stops() {
    let minutes: Vec<u64> = [0, 1, 3, 4, 5, 6, 7, 8, 9, u16::MAX]
        .map(|n| pause(n).as_secs() / 60)
        .to_vec();
    assert_eq!(minutes, [0, 0, 0, 1, 2, 4, 8, 16, 16, 16]);
}

#[test]
fn a_bid_grows_tenfold_and_a_restart_bids_the_same() {
    let raise = Raise {
        start: 100,
        most: 50_000,
        every: Duration::from_secs(10),
    };
    let bids: Vec<u32> = [0, 9, 10, 19, 20, 30, 10_000]
        .map(|s| raise.bid(BUILT, BUILT + s))
        .to_vec();
    assert_eq!(bids, [100, 100, 1_000, 1_000, 10_000, 50_000, 50_000]);
    assert_eq!(
        raise.bid(BUILT, BUILT - 5),
        100,
        "a server that is behind the ledger we built on"
    );
}
