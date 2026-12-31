//! Who can stop what, and that a stop never keeps anybody's money.

use super::world::*;
use crate::*;
use soroban_sdk::IntoVal;
use soroban_sdk::testutils::{Address as _, MockAuth, MockAuthInvoke};

const STOPPED: u32 = Error::Stopped as u32;

impl World {
    fn watcher(&self, i: u32) -> Address {
        self.bridge.config().watchers.get(i).unwrap()
    }
}

#[test]
fn only_watchers_stop_and_only_the_council_resumes() {
    let w = World::new();
    let not = Error::NotAWatcher as u32;
    let config = w.bridge.config();
    for nobody in [
        &w.stranger,
        &config.relayer,
        &config.council,
        &config.cosigner_council,
    ] {
        assert_eq!(code(w.bridge.try_stop_credits(nobody)), not);
        assert_eq!(code(w.bridge.try_stop_payouts(nobody)), not);
    }
    w.env.set_auths(&[]);
    assert!(w.bridge.try_stop_credits(&w.watcher(0)).is_err());
    assert!(w.bridge.try_stop_payouts(&w.watcher(0)).is_err());
    let resumed_by = |who: &Address| {
        ["resume_credits", "resume_payouts"].map(|fn_name| {
            let invoke = MockAuthInvoke {
                contract: &w.bridge.address,
                fn_name,
                args: ().into_val(&w.env),
                sub_invokes: &[],
            };
            let auths = [MockAuth {
                address: who,
                invoke: &invoke,
            }];
            let bridge = w.bridge.mock_auths(&auths);
            match fn_name {
                "resume_credits" => bridge.try_resume_credits().is_ok(),
                _ => bridge.try_resume_payouts().is_ok(),
            }
        })
    };
    assert_eq!(resumed_by(&w.watcher(0)), [false; 2]);
    assert_eq!(resumed_by(&config.relayer), [false; 2]);
    assert_eq!(resumed_by(&config.cosigner_council), [false; 2]);
    assert_eq!(resumed_by(&config.council), [true; 2]);
}

/// One council alone could otherwise give the vault to itself.
#[test]
fn new_holders_need_both_councils() {
    let w = World::new();
    let config = w.bridge.config();
    let next = keys(&w.env, 1);
    let invoke = MockAuthInvoke {
        contract: &w.bridge.address,
        fn_name: "rotate",
        args: (next.clone(),).into_val(&w.env),
        sub_invokes: &[],
    };
    let by = |address| MockAuth {
        address,
        invoke: &invoke,
    };
    let (one, two) = (by(&config.council), by(&config.cosigner_council));
    assert!(
        w.bridge
            .mock_auths(std::slice::from_ref(&one))
            .try_rotate(&next)
            .is_err()
    );
    assert!(
        w.bridge
            .mock_auths(std::slice::from_ref(&two))
            .try_rotate(&next)
            .is_err()
    );
    assert_eq!(w.bridge.mock_auths(&[one, two]).rotate(&next), 1);
}

/// Whoever steals the relayer's key can reserve every coin again and again, and
/// whoever steals a watcher's can keep deposits closed. The operators end both.
#[test]
fn the_council_names_relayer_and_watchers() {
    let mut w = World::new();
    let coins = w.capital(&[2_000_000]);
    let (user, _) = w.funded(1_000_000);
    let (id, _) = w.request(&user, 50_000);
    let old = w.bridge.config();
    let relayer = Address::generate(&w.env);
    let mut kept = old.watchers.slice(1..);
    kept.push_front(Address::generate(&w.env));
    w.bridge.stop_payouts(&w.watcher(1));

    let invoke = MockAuthInvoke {
        contract: &w.bridge.address,
        fn_name: "appoint",
        args: (relayer.clone(), kept.clone()).into_val(&w.env),
        sub_invokes: &[],
    };
    let by = |address| MockAuth {
        address,
        invoke: &invoke,
    };
    let watcher = w.watcher(0);
    for other in [&old.relayer, &old.cosigner_council, &watcher] {
        assert!(
            w.bridge
                .mock_auths(&[by(other)])
                .try_appoint(&relayer, &kept)
                .is_err()
        );
    }
    w.bridge
        .mock_auths(&[by(&old.council)])
        .appoint(&relayer, &kept);

    w.env.mock_all_auths();
    w.bridge.resume_payouts();
    let (points, ids) = (w.points(&coins), w.ids(std::slice::from_ref(&id)));
    // The old relayer waits like anybody else.
    assert_eq!(
        code(w.bridge.try_approve(&old.relayer, &points, &ids)),
        Error::TooEarly as u32
    );
    w.bridge.approve(&relayer, &points, &ids);
    assert_eq!(
        code(w.bridge.try_stop_credits(&old.watchers.get(0).unwrap())),
        Error::NotAWatcher as u32
    );
    // Who stays does not get another stop by that, who is new can use theirs.
    assert_eq!(
        code(w.bridge.try_stop_payouts(&w.watcher(1))),
        Error::StoppedRecently as u32
    );
    w.bridge.stop_payouts(&kept.get(0).unwrap());
    assert_eq!(w.bridge.stops().last.len(), kept.len());
}

#[test]
fn a_stop_blocks_one_direction() {
    let mut w = World::new();
    let coins = w.capital(&[2_000_000, 2_000_000]);
    let (user, _) = w.funded(5_000_000);
    let late = w.deposit(&user, 1_000_000);
    w.bury(&late);
    let (a, _) = w.request(&user, 100_000);
    let (b, _) = w.request(&user, 100_000);

    w.bridge.stop_credits(&w.watcher(3));
    assert_eq!(code(w.try_credit(0, &user, &late)), STOPPED);
    w.approve(&coins[..1], &[a]);

    w.bridge.stop_payouts(&w.watcher(3));
    assert_eq!(
        code(w.try_approve(&coins[1..], std::slice::from_ref(&b))),
        STOPPED
    );
    w.bridge.resume_credits();
    w.try_credit(0, &user, &late).unwrap().unwrap();
    w.bridge.resume_payouts();
    w.approve(&coins[1..], &[b]);
}

/// Everything somebody may need to get money back, with both directions stopped.
#[test]
fn every_way_out_stays_open() {
    let mut w = World::new();
    let coins = w.capital(&[2_000_000, 2_000_000]);
    let (user, _) = w.funded(5_000_000);
    let (wants, script) = w.request(&user, 100_000);
    let (paid, _) = w.request(&user, 100_000);
    let (robbed, _) = w.request(&user, 100_000);
    let waiting = w.deposit(&user, 1_000_000);
    w.bury(&waiting);
    let payout = w.approve(&coins[..1], std::slice::from_ref(&paid));
    let lost = w.approve(&coins[1..], std::slice::from_ref(&robbed));
    w.bridge.stop_credits(&w.watcher(0));
    w.bridge.stop_payouts(&w.watcher(1));

    // A request can be made and taken back.
    let (more, _) = w.request(&user, 10_000);
    for id in [&wants, &more] {
        w.bridge.cancel(id, &user);
    }
    // A deposit goes back.
    let refund = w.recorded(&w.try_refuse(0, &user, &waiting).unwrap().unwrap());
    w.finish(&refund);
    // What was approved is completed.
    w.finish(&payout);
    assert_eq!(w.stage(&paid), Stage::Paid);
    // Losses are counted, and new coins too.
    let theft = super::chain::Tx::new(lost.inputs.clone(), std::vec![(1_900_000, script)]);
    w.bury(&theft);
    w.try_report(&theft, 0).unwrap().unwrap();
    w.capital(&[3_000_000]);
    w.bridge.pay_fees();
    // Only somebody whose tokens are gone has to wait, and not for long.
    w.rotate();
    let fresh = w.capital(&[3_000_000]);
    assert_eq!(w.stage(&robbed), Stage::Unpaid);
    assert_eq!(
        code(w.try_approve(&fresh, std::slice::from_ref(&robbed))),
        STOPPED
    );
    w.wait(STOP_LENGTH);
    w.approve(&fresh, &[robbed]);
}

#[test]
fn a_payout_stop_ends_alone_and_cannot_be_repeated_at_once() {
    let mut w = World::new();
    let coins = w.capital(&[2_000_000]);
    let (user, _) = w.funded(5_000_000);
    let (id, _) = w.request(&user, 100_000);
    let ids = [id];
    let start = w.env.ledger().timestamp();
    let recently = Error::StoppedRecently as u32;
    let stop = |w: &World, i: u32| w.bridge.try_stop_payouts(&w.watcher(i));

    stop(&w, 0).unwrap().unwrap();
    assert_eq!(w.bridge.stops().payouts_until, start + STOP_LENGTH);
    assert_eq!(code(stop(&w, 0)), recently);
    w.wait(STOP_LENGTH - 1);
    assert_eq!(code(w.try_approve(&coins, &ids)), STOPPED);
    // The council ending a stop does not give the watcher another one.
    w.bridge.resume_payouts();
    assert_eq!(code(stop(&w, 0)), recently);
    // Another watcher may still see something.
    stop(&w, 1).unwrap().unwrap();
    assert_eq!(code(w.try_approve(&coins, &ids)), STOPPED);
    w.wait(STOP_LENGTH);
    assert_eq!(code(stop(&w, 0)), recently);
    w.approve(&coins, &ids);
    w.wait(STOP_PAUSE - 2 * STOP_LENGTH);
    assert_eq!(code(stop(&w, 0)), recently);
    w.wait(1);
    stop(&w, 0).unwrap().unwrap();
}

/// One watcher who does nothing else leaves six days of every week.
#[test]
fn one_watcher_cannot_close_the_way_out() {
    let w = World::new();
    let start = w.env.ledger().timestamp();
    let mut stopped = 0;
    while w.env.ledger().timestamp() < start + 28 * 86_400 {
        let _ = w.bridge.try_stop_payouts(&w.watcher(0));
        w.wait(3_600);
        let still = w.bridge.stops().payouts_until > w.env.ledger().timestamp() - 1;
        stopped += u32::from(still);
    }
    assert_eq!(stopped, 4 * 24);
}

#[test]
fn a_repeated_credit_stop_changes_nothing() {
    let w = World::new();
    w.bridge.stop_credits(&w.watcher(0));
    let once = w.bridge.stops();
    w.bridge.stop_credits(&w.watcher(0));
    w.bridge.stop_credits(&w.watcher(1));
    assert_eq!(w.bridge.stops(), once);
    // One call of the council is enough, however many stopped.
    w.bridge.resume_credits();
    assert!(!w.bridge.stops().credits);
}

#[test]
fn limits_say_what_fits_right_now() {
    let mut w = World::new();
    assert_eq!(
        w.bridge.limits(),
        Limits {
            credit: 300_000_000,
            payout: WINDOW
        }
    );
    let coins = w.capital(&[90_000_000]);
    let (user, _) = w.funded(90_000_000);
    let (id, _) = w.request(&user, 5_000_000);
    let before = w.bridge.limits();
    w.approve(&coins, &[id]);
    let after = w.bridge.limits();
    assert_eq!(before.payout - after.payout, 49_950_000);
    w.wait(86_400);
    assert_eq!(
        w.bridge.limits(),
        Limits {
            credit: 300_000_000,
            payout: WINDOW
        }
    );
}
