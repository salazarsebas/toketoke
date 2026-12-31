//! What worked against an earlier design of the vault, tried again.

use super::chain::Tx;
use super::world::*;
use crate::*;
use std::vec;

fn thief() -> std::vec::Vec<u8> {
    vec![0, 0x14, 6]
}

/// One payout must not complete two withdrawals to the same address, whoever
/// shows it and however often.
#[test]
fn an_old_payout_does_not_complete_a_new_withdrawal() {
    let mut w = World::new();
    let coins = w.capital(&[2_000_000, 2_000_000]);
    let (user, _) = w.funded(5_000_000);
    let script = w.script();
    let ask = |w: &mut World, who: &Address| {
        let salt = w.salt();
        w.bridge.request(who, &salt, &100_000, &w.b(&script))
    };
    let first = ask(&mut w, &user);
    let payout = w.approve(&coins[..1], std::slice::from_ref(&first));
    w.finish(&payout);
    let second = ask(&mut w, &user);
    let next = w.approve(&coins[1..], std::slice::from_ref(&second));
    assert_eq!(code(w.try_settle(&payout)), Error::NoRecord as u32);
    assert_eq!(w.stage(&second), Stage::Approved);
    w.finish(&next);
    assert_eq!(w.stage(&second), Stage::Paid);
}

/// Somebody else's request to an address does not stand in its owner's way.
#[test]
fn a_stranger_cannot_block_an_address() {
    let mut w = World::new();
    let (mallory, _) = w.funded(1_000_000);
    let (bob, _) = w.funded(1_000_000);
    let (script, salt) = (w.script(), w.salt());
    let request = |who: &Address| w.bridge.request(who, &salt, &2_000, &w.b(&script));
    assert_ne!(request(&mallory), request(&bob));
}

/// Two payouts, the second one spending the change of the first, shown in the
/// wrong order.
#[test]
fn a_payout_from_change_waits_for_the_change() {
    let mut w = World::new();
    let (user, coin) = w.funded(5_000_000);
    let (a, _) = w.request(&user, 100_000);
    let (b, _) = w.request(&user, 100_000);
    let first = w.approve(&[coin], &[a]);
    let change = (first.id(), 1);
    let ids = [b];
    assert_eq!(
        code(w.try_approve(&[change], &ids)),
        Error::CoinNotFree as u32
    );
    w.finish(&first);
    let second = w.approve(&[change], &ids);
    w.finish(&second);
    let b = w.bridge.books();
    assert_eq!((b.reserve, b.owed), (5_000_000 - 2 * 999_000, 0));
}

/// A deposit is credited, a reorganization replaces it by the depositor's own fee
/// bump to the same address, and that one is credited too.
#[test]
fn a_replaced_deposit_pays_for_nothing() {
    let mut w = World::new();
    let user = w.user();
    let old = w.deposit(&user, 5_000_000);
    w.mine(std::slice::from_ref(&old));
    w.mine_empty(1);
    w.try_credit(0, &user, &old).unwrap().unwrap();
    let new = Tx::new(
        old.inputs.clone(),
        vec![(1, thief()), old.outputs[1].clone()],
    );
    w.chain.sign(new.clone(), 0);
    let mut first = true;
    w.reorg(2, |_| {
        if std::mem::take(&mut first) {
            vec![new.clone()]
        } else {
            vec![]
        }
    });
    w.mine_empty(FINAL);
    // The coin that never was is old enough by its number, and still no use. An
    // order with it could never be mined, and its payees would wait for ever.
    let ids = [w.request(&user, 100_000).0];
    let ghost = (old.id(), 1);
    assert_eq!(
        code(w.try_approve(&[ghost], &ids)),
        Error::CoinNotFree as u32
    );
    w.try_credit(0, &user, &new).unwrap().unwrap();
    // One proof later the books know, and nothing moves until it is covered.
    w.bridge.discount(&w.point(&ghost));
    assert_eq!(w.surplus(), -5_000_000);
    assert_eq!(
        code(w.try_approve(&[(new.id(), 1)], &ids)),
        Error::Closed as u32
    );
}

/// A coin of the vault that came back after a reorganization is still a coin of
/// the vault. As a deposit it would be nobody's fault if it was stolen later.
#[test]
fn a_restored_coin_stays_what_it_was() {
    let mut w = World::new();
    let vault = w.vault();
    let tx = Tx::new(
        vec![w.fresh_coin()],
        vec![(777, thief()), (2_000_000, vault)],
    );
    w.bury(&tx);
    w.try_list(0, &tx).unwrap().unwrap();
    let coin = w.point(&(tx.id(), 1));
    w.reorg(FINAL, |_| vec![]);
    w.bridge.discount(&coin);
    w.bury(&tx);
    w.bridge.restore(&w.b(&tx.raw()), &1, &w.proof(&tx.id()));
    let c = w.bridge.coin(&coin).unwrap();
    assert_eq!((c.state, c.deposit), (Coin::Free, false));
}

/// Whoever may send money to the vault may do it in the largest transaction that
/// nodes relay, and it can still be shown.
#[test]
fn a_transaction_that_is_too_large_is_refused_cleanly() {
    let w = World::new();
    let raw = Bytes::from_slice(&w.env, &vec![0; crate::state::MAX_TX + 1]);
    let proof = Proof {
        height: 0,
        header: BytesN::from_array(&w.env, &[0; 80]),
        index: 0,
        siblings: w.b(&[]),
    };
    assert_eq!(
        code(w.bridge.try_report(&raw, &0, &proof)),
        Error::BadTransaction as u32
    );
}
