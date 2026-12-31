//! Random histories of deposits, withdrawals, fees and stops.

use super::world::*;
use proptest::prelude::*;
use soroban_sdk::Address;
use std::vec;
use std::vec::Vec;

#[derive(Clone, Copy, Debug)]
enum Act {
    Credit,
    CreditAgain,
    Withdraw,
    WithdrawAgain,
    Collect,
    Wait,
    StopCredits,
    StopWithdrawals,
    Resume,
}

/// The numbers choose who and how much.
type Step = (Act, u32, u32);

fn history() -> impl Strategy<Value = Vec<Step>> {
    use Act::*;
    let act = prop_oneof![
        8 => Just(Credit), 2 => Just(CreditAgain), 8 => Just(Withdraw), 2 => Just(WithdrawAgain),
        3 => Just(Collect), 3 => Just(Wait),
        1 => Just(StopCredits), 1 => Just(StopWithdrawals), 2 => Just(Resume),
    ];
    prop::collection::vec((act, any::<u32>(), any::<u32>()), 10..60)
}

fn run(steps: Vec<Step>) {
    let mut w = World::new();
    let users: Vec<Address> = (0..3).map(|_| w.user()).collect();
    let watcher = w.gateway.config().watchers.get_unchecked(0);
    let treasury = w.gateway.config().treasury;
    let (mut deposits, mut salts) = (Vec::new(), Vec::new());
    let mut credited = 0;
    let mut burned = 0;
    for (act, who, much) in steps {
        let user = &users[who as usize % users.len()];
        let units = i128::from(much % 20_000_000);
        match act {
            Act::Credit => {
                let id = w.unused();
                if w.try_credit(&id, user, units).is_ok() {
                    deposits.push((id, user.clone(), units));
                    credited += units;
                }
            }
            Act::CreditAgain => {
                if let Some((id, to, units)) = deposits.get(who as usize % deposits.len().max(1)) {
                    assert!(w.try_credit(id, to, *units).is_err());
                }
            }
            Act::Withdraw => {
                let salt = w.unused();
                let units = units.min(w.token.balance(user));
                if let Ok(Ok(id)) = w.gateway.try_withdraw(user, &salt, &units, &w.payee()) {
                    burned += w.gateway.withdrawal(&id).unwrap().units;
                    salts.push((user.clone(), salt));
                }
            }
            Act::WithdrawAgain => {
                if let Some((owner, salt)) = salts.get(who as usize % salts.len().max(1)) {
                    let again = w.gateway.try_withdraw(owner, salt, &20_000, &w.payee());
                    assert!(again.is_err());
                }
            }
            Act::Collect => {
                let _ = w.gateway.try_collect();
            }
            Act::Wait => w.wait(u64::from(much % 200_000)),
            Act::StopCredits => w.gateway.stop_credits(&watcher),
            Act::StopWithdrawals => {
                let _ = w.gateway.try_stop_withdrawals(&watcher);
            }
            Act::Resume => {
                w.gateway.resume_credits();
                w.gateway.resume_withdrawals();
            }
        }
        let holders = users.iter().chain([&w.gateway.address, &treasury]);
        let held: i128 = holders.map(|a| w.token.balance(a)).sum();
        assert_eq!(held, w.issuer.state().issued);
        assert_eq!(held, credited - burned);
    }
}

#[test]
fn the_balances_are_what_the_issuer_has_issued() {
    proptest!(ProptestConfig::with_cases(64), |(steps in history())| run(steps));
    // The histories are only worth something if they can do both.
    run(vec![
        (Act::Credit, 0, 5_000_000),
        (Act::Withdraw, 0, 2_000_000),
    ]);
}
