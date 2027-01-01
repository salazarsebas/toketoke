//! Random histories of locks, releases, fees and stops.

use super::world::*;
use proptest::prelude::*;
use soroban_sdk::{Address, token::StellarAssetClient};
use std::vec;
use std::vec::Vec;

#[derive(Clone, Copy, Debug)]
enum Act {
    Lock,
    LockAgain,
    Release,
    ReleaseAgain,
    /// Both quorums sign for a burn that never was.
    Steal,
    Gift,
    Collect,
    Wait,
    StopLocks,
    StopReleases,
    Resume,
    SetFees,
}

/// The numbers choose who and how much.
type Step = (Act, u32, u32);

fn history() -> impl Strategy<Value = Vec<Step>> {
    use Act::*;
    let act = prop_oneof![
        8 => Just(Lock), 2 => Just(LockAgain), 8 => Just(Release), 2 => Just(ReleaseAgain),
        1 => Just(Steal), 1 => Just(Gift), 3 => Just(Collect), 4 => Just(Wait),
        1 => Just(StopLocks), 1 => Just(StopReleases), 2 => Just(Resume), 1 => Just(SetFees),
    ];
    prop::collection::vec((act, any::<u32>(), any::<u32>()), 10..60)
}

fn run(steps: Vec<Step>) -> (i128, i128) {
    let mut w = World::new();
    let each = 1_000_000_000;
    let users: Vec<Address> = (0..3).map(|_| w.funded(each)).collect();
    let watcher = w.escrow.config().watchers.get_unchecked(0);
    let treasury = w.escrow.config().treasury;
    let (mut salts, mut burns) = (Vec::new(), Vec::new());
    let (mut locked, mut released, mut given) = (0, 0, 0);
    // Seconds since the start, for the limit.
    let mut time = 0;
    for (act, who, much) in steps {
        let user = &users[who as usize % users.len()];
        let units = i128::from(much % 12_000_000);
        match act {
            Act::Lock => {
                let salt = w.unused();
                if let Ok(Ok(id)) = w.escrow.try_lock(user, &salt, &units, &w.payee(), &units) {
                    let record = w.escrow.locked(&id).unwrap();
                    assert_eq!(record.units + record.fee, units);
                    locked += record.units;
                    salts.push((user.clone(), salt));
                }
            }
            Act::LockAgain => {
                if let Some((owner, salt)) = salts.get(who as usize % salts.len().max(1)) {
                    let again = w.escrow.try_lock(owner, salt, &20_000, &w.payee(), &20_000);
                    assert!(again.is_err());
                }
            }
            // Of the tokens on Thruput nobody can burn more than there are.
            Act::Release | Act::Steal => {
                let units = match act {
                    Act::Steal => units * 4,
                    _ => units.min(locked - released),
                };
                let id = w.unused();
                if w.try_release(&id, user, units).is_ok() {
                    released += units;
                    burns.push((id, user.clone(), units));
                }
            }
            Act::ReleaseAgain => {
                if let Some((id, to, units)) = burns.get(who as usize % burns.len().max(1)) {
                    assert!(w.try_release(id, to, *units).is_err());
                }
            }
            Act::Gift => {
                let token = StellarAssetClient::new(&w.env, &w.token.address);
                token.mint(&w.escrow.address, &units);
                given += units;
            }
            Act::Collect => {
                let _ = w.escrow.try_collect();
            }
            Act::Wait => {
                let seconds = much % 200_000;
                time += i128::from(seconds);
                w.wait(seconds.into());
            }
            Act::StopLocks => w.escrow.stop_locks(&watcher),
            Act::StopReleases => {
                let _ = w.escrow.try_stop_releases(&watcher);
            }
            Act::Resume => {
                w.escrow.resume_locks();
                w.escrow.resume_releases();
            }
            Act::SetFees => {
                let fee = |n: u32| i128::from(n % 6_000);
                let _ = w.escrow.try_set_fees(&fee(who), &fee(much));
            }
        }
        let state = w.escrow.state();
        assert_eq!(state.locked, locked - released);
        assert!(state.locked >= 0);
        assert!(w.token.balance(&w.escrow.address) >= state.locked);
        assert!(released <= BURST + PER_DAY * time / 86_400);
        let holders = users.iter().chain([&w.escrow.address, &treasury]);
        let held: i128 = holders.map(|a| w.token.balance(a)).sum();
        assert_eq!(held, 3 * each + given);
    }
    (locked, released)
}

#[test]
fn what_is_locked_is_always_there() {
    proptest!(ProptestConfig::with_cases(64), |(steps in history())| { run(steps); });
    // The histories are only worth something if they can do both.
    let (locked, released) = run(vec![
        (Act::Lock, 0, 5_000_000),
        (Act::Release, 0, 2_000_000),
        (Act::Collect, 0, 0),
    ]);
    assert!(locked > released && released > 0);
}
