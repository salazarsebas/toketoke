//! One test for each rule and for each way out.

use super::chain::{Point, Tx};
use super::world::*;
use crate::*;
use soroban_sdk::Vec as SVec;
use soroban_sdk::testutils::{Address as _, EnvTestConfig};
use std::vec;
use std::vec::Vec;

const THIEF: [u8; 22] = [
    0, 0x14, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6,
];

fn thief() -> Vec<u8> {
    THIEF.to_vec()
}

fn anchor() -> (i64, Vec<u8>) {
    (ANCHOR.0, ANCHOR.1.to_vec())
}

fn one<T>(x: &T) -> &[T] {
    std::slice::from_ref(x)
}

#[test]
fn deposit_request_payout_and_proof() {
    let mut w = World::new();
    let (user, coin) = w.funded(5_000_009);
    assert_eq!((w.balance(&user), w.fees()), (499_500, 500));
    let (id, script) = w.request(&user, 200_000);
    assert_eq!((w.balance(&user), w.escrow()), (299_500, 200_000));

    let tx = w.approve(&[coin], one(&id));
    assert_eq!(
        (w.escrow(), w.fees(), w.stage(&id)),
        (0, 700, Stage::Approved)
    );
    assert_eq!((tx.version, &tx.inputs[..]), (3, &[coin][..]));
    // No satoshi goes to a miner, so what leaves the vault is what was burned.
    assert_eq!(
        tx.outputs,
        [(1_998_000, script), (3_002_009, w.vault()), anchor()]
    );
    let b = w.bridge.books();
    assert_eq!(
        (b.reserve, b.issued, b.owed),
        (5_000_009, 3_002_000, 1_998_000)
    );

    w.finish(&tx);
    let b = w.bridge.books();
    assert_eq!((b.reserve, b.issued, b.owed), (3_002_009, 3_002_000, 0));
    assert_eq!(
        (w.stage(&id), w.state(&coin)),
        (Stage::Paid, Some(Coin::Spent))
    );
    assert_eq!(w.state(&(tx.id(), 1)), Some(Coin::Free));
}

#[test]
fn nobody_has_to_sign_on_stellar_except_the_owner() {
    let mut w = World::new();
    let (user, coin) = w.funded(5_000_000);
    let late = w.deposit(&user, 1_000_000);
    w.bury(&late);
    let (id, _) = w.request(&user, 100_000);
    w.wait(PATIENCE);
    w.mine_empty(1);
    // From here on only what contracts authorize among themselves counts.
    w.env.set_auths(&[]);
    w.try_credit(0, &user, &late).unwrap().unwrap();
    let txid = w
        .bridge
        .approve(&w.stranger, &w.points(&[coin]), &w.ids(&[id]));
    let tx = w.recorded(&txid);
    w.finish(&tx);
}

#[test]
fn an_owner_can_cancel_until_the_approval() {
    let mut w = World::new();
    let (user, coin) = w.funded(5_000_000);
    let (a, _) = w.request(&user, 100_000);
    let (b, _) = w.request(&user, 100_000);
    w.bridge.cancel(&a, &w.stranger);
    assert_eq!(w.balance(&w.stranger), 100_000);
    let not = Error::NotRequested as u32;
    assert_eq!(code(w.bridge.try_cancel(&a, &user)), not);
    assert_eq!(code(w.try_approve(&[coin], &[a])), not);
    w.approve(&[coin], one(&b));
    assert_eq!(code(w.bridge.try_cancel(&b, &user)), not);
}

#[test]
fn only_the_owner_cancels() {
    let mut w = World::new();
    let (user, _) = w.funded(5_000_000);
    let (id, _) = w.request(&user, 100_000);
    w.env.set_auths(&[]);
    assert!(w.bridge.try_cancel(&id, &w.stranger).is_err());
    assert_eq!(w.escrow(), 100_000);
}

#[test]
fn a_withdrawal_is_on_one_record_only() {
    let mut w = World::new();
    let coins = w.capital(&[2_000_000, 2_000_000]);
    let (user, _) = w.funded(5_000_000);
    let (a, _) = w.request(&user, 50_000);
    let (b, _) = w.request(&user, 50_000);
    let not = Error::NotRequested as u32;
    assert_eq!(
        code(w.try_approve(&coins[..1], &[a.clone(), a.clone()])),
        not
    );
    assert_eq!(code(w.try_approve(&coins[..1], &[])), not);
    // Out of order is refused too, which is how a repetition is noticed.
    let mut wrong = w.ids(&[a.clone().max(b.clone())]);
    wrong.append(&w.ids(&[a.clone().min(b.clone())]));
    assert_eq!(
        code(
            w.bridge
                .try_approve(&w.relayer, &w.points(&coins[..1]), &wrong)
        ),
        not
    );
    w.approve(&coins[..1], one(&a));
    assert_eq!(code(w.try_approve(&coins[1..], one(&a))), not);
    assert_eq!(code(w.try_approve(&coins[1..], &[a, b])), not);
}

#[test]
fn a_record_is_completed_by_a_final_proof_of_its_transaction() {
    let mut w = World::new();
    let (user, coin) = w.funded(5_000_000);
    let (id, _) = w.request(&user, 100_000);
    let tx = w.approve(&[coin], &[id]);
    let other = Tx::new(vec![w.fresh_coin()], vec![(5, thief())]);
    w.mine(&[tx.clone(), other.clone()]);
    w.mine_empty(FINAL - 2);
    assert_eq!(code(w.try_settle(&tx)), Error::TooFewConfirmations as u32);
    w.mine_empty(1);
    assert_eq!(code(w.try_settle(&other)), Error::NoRecord as u32);
    let txid = BytesN::from_array(&w.env, &tx.id());
    assert_eq!(
        code(w.bridge.try_settle(&txid, &w.proof(&other.id()))),
        bitcoin_client::Error::NotInBlock as u32
    );
    w.try_settle(&tx).unwrap().unwrap();
    assert_eq!(code(w.try_settle(&tx)), Error::NoRecord as u32);
}

#[test]
fn anybody_can_prove_a_theft_and_the_register_closes() {
    let mut w = World::new();
    let spare = w.capital(&[7_000_000]);
    let (user, coin) = w.funded(5_000_000);
    let (id, _) = w.request(&user, 100_000);
    let late = w.deposit(&user, 1_000_000);
    let theft = Tx::new(
        vec![w.fresh_coin(), coin],
        vec![(4_900_000, thief()), (90_000, w.vault())],
    );
    w.mine(&[late.clone(), theft.clone()]);
    w.mine_empty(FINAL - 1);
    // What the thief sent back cannot be listed while the coin still counts.
    assert_eq!(code(w.try_list(0, &theft)), Error::SpendsListed as u32);
    assert_eq!(code(w.try_report(&theft, 0)), Error::NothingToDo as u32);
    w.try_report(&theft, 1).unwrap().unwrap();
    assert_eq!(code(w.try_report(&theft, 1)), Error::NothingToDo as u32);
    w.try_list(0, &theft).unwrap().unwrap();
    assert_eq!(w.bridge.books().reserve, 7_090_000);
    // Coins still cover all tokens, but their holders cannot be trusted.
    assert!(w.surplus() > 0);
    let closed = Error::Closed as u32;
    assert_eq!(code(w.try_credit(0, &user, &late)), closed);
    assert_eq!(code(w.try_approve(&spare, one(&id))), closed);
    // The way back into tokens stays open, and so does the way to safety.
    w.bridge.cancel(&id, &user);
    w.rotate();
    let (id, _) = w.request(&user, 100_000);
    assert_eq!(
        code(w.try_approve(&spare, one(&id))),
        Error::WrongScript as u32
    );
    w.relocate(&spare, 1);
    // The thieves have the keys to this address, so it is worth nothing now.
    assert_eq!(
        code(w.try_credit(0, &user, &late)),
        Error::WrongScript as u32
    );
    let (_, coin) = w.funded(1_000_000);
    assert_eq!(w.state(&coin), Some(Coin::Free));
}

/// Keys that lost a coin, or that were replaced twice, may be in anybody's hands.
/// Whoever has them must not be able to be refunded and paid back, to fill up the
/// reserve on paper, or to close the bridge again.
#[test]
fn retired_keys_have_no_say() {
    let mut w = World::new();
    let left = w.capital(&[3_000_000])[0];
    let old = w.vault();
    let user = w.user();
    let before = w.deposit(&user, 1_000_000);
    w.rotate();
    // Somebody who paid to an address from just before the change loses nothing.
    w.bury(&before);
    w.try_credit(0, &user, &before).unwrap().unwrap();
    w.rotate();

    let wrong = Error::WrongScript as u32;
    let spk = w
        .bridge
        .deposit_address(&w.terms(0, &user))
        .1
        .to_array()
        .to_vec();
    let bait = Tx::new(vec![w.fresh_coin()], vec![(777, thief()), (2_000_000, spk)]);
    let gift = Tx::new(vec![w.fresh_coin()], vec![(9_000_000, old)]);
    let theft = Tx::new(vec![left], vec![(2_999_000, thief())]);
    w.mine(&[bait.clone(), gift.clone(), theft.clone()]);
    w.mine_empty(FINAL - 1);
    assert_eq!(code(w.try_credit(0, &user, &bait)), wrong);
    assert_eq!(code(w.try_refuse(0, &user, &bait)), wrong);
    assert_eq!(code(w.try_list(0, &gift)), wrong);
    // The loss is counted, and nobody who is in charge today is blamed for it.
    w.try_report(&theft, 0).unwrap().unwrap();
    let b = w.bridge.books();
    assert_eq!((b.reserve, b.stolen), (1_000_000, false));
}

/// A payout that only they could sign would burn tokens and never arrive.
#[test]
fn nobody_is_paid_from_coins_of_retired_holders() {
    let mut w = World::new();
    let coins = w.capital(&[2_000_000, 2_000_000]);
    let (user, _) = w.funded(1_000_000);
    let (id, _) = w.request(&user, 40_000);
    // After an ordinary change the predecessors still sign.
    w.rotate();
    let paid = w.approve(&coins[..1], one(&id));
    w.finish(&paid);

    let (id, _) = w.request(&user, 40_000);
    w.rotate();
    assert_eq!(
        code(w.try_approve(&coins[1..], one(&id))),
        Error::WrongScript as u32
    );
    let moved = w.relocate(&coins[1..], 1);
    w.finish(&moved);
    w.approve(&[(moved.id(), 0)], one(&id));
}

#[test]
fn a_shortfall_closes_the_register_until_somebody_covers_it() {
    let mut w = World::new();
    let (user, coin) = w.funded(5_000_000);
    let (id, _) = w.request(&user, 100_000);
    let theft = Tx::new(vec![coin], vec![(4_900_000, thief())]);
    w.bury(&theft);
    w.try_report(&theft, 0).unwrap().unwrap();
    w.rotate();
    let some = w.capital(&[4_999_999]);
    assert_eq!(w.surplus(), -1);
    assert_eq!(code(w.try_approve(&some, one(&id))), Error::Closed as u32);
    w.capital(&[MIN]);
    w.approve(&some, &[id]);
}

#[test]
fn if_a_coin_is_stolen_its_payees_get_another_transaction() {
    let mut w = World::new();
    let coins = w.capital(&[700_000, 600_000]);
    let (user, _) = w.funded(5_000_000);
    let (id, script) = w.request(&user, 100_000);
    let payout = w.approve(&coins, one(&id));
    let theft = Tx::new(vec![coins[0]], vec![(690_000, thief())]);
    w.bury(&theft);
    let owed = w.bridge.books().owed;
    w.try_report(&theft, 0).unwrap().unwrap();
    w.chain.sign(payout, 0);
    assert!(w.chain.minable().is_empty());
    assert_eq!(
        (w.state(&coins[0]), w.state(&coins[1])),
        (Some(Coin::Taken), Some(Coin::Free))
    );
    // Still owed. The tokens are gone, so there is nothing to cancel.
    assert_eq!(
        (w.stage(&id), w.bridge.books().owed, w.escrow()),
        (Stage::Unpaid, owed, 0)
    );
    assert_eq!(
        code(w.bridge.try_cancel(&id, &user)),
        Error::NotRequested as u32
    );
    w.rotate();
    let fresh = w.capital(&[2_000_000]);
    let (issued, treasury) = (w.bridge.books().issued, w.fees());
    let again = w.approve(&fresh, one(&id));
    assert_eq!(again.outputs[0], (999_000, script));
    // Nothing is burned or charged a second time.
    assert_eq!(
        (w.bridge.books().issued, w.bridge.books().owed),
        (issued, owed)
    );
    assert_eq!(w.fees(), treasury);
    w.finish(&again);
    assert_eq!((w.stage(&id), w.bridge.books().owed), (Stage::Paid, 0));
}

#[test]
fn a_recorded_transaction_is_not_a_loss() {
    let mut w = World::new();
    let (user, coin) = w.funded(5_000_000);
    let (id, _) = w.request(&user, 100_000);
    let tx = w.approve(&[coin], &[id]);
    w.bury(&tx);
    assert_eq!(code(w.try_report(&tx, 0)), Error::OnRecord as u32);
    assert_eq!(code(w.try_list(0, &tx)), Error::SpendsListed as u32);
    w.try_settle(&tx).unwrap().unwrap();
    assert_eq!(code(w.try_report(&tx, 0)), Error::OnRecord as u32);
    // Its change is listed already and does not count twice.
    assert_eq!(code(w.try_list(0, &tx)), Error::NothingToDo as u32);
}

#[test]
fn recovery_needs_no_record() {
    let mut w = World::new();
    let coins = w.capital(&[2_000_000, 3_000_000]);
    let (user, _) = w.funded(1_000_000);
    let (id, _) = w.request(&user, 50_000);
    // The holders of both locks sign nothing any more.
    w.approve(&coins[..1], one(&id));
    let old = w.vault();
    w.rotate();
    assert_ne!(old, w.vault());
    let rescue = Tx::new(coins.clone(), vec![(4_990_000, w.vault())]);
    w.chain.sign(rescue.clone(), RECOVER);
    w.mine_empty(RECOVER - FINAL - 5);
    assert!(w.chain.minable().is_empty());
    w.mine_empty(FINAL + 5);
    w.bury(&rescue);
    // Late enough for the recovery holders, so nobody is accused of anything.
    w.try_report(&rescue, 0).unwrap().unwrap();
    w.try_report(&rescue, 1).unwrap().unwrap();
    assert!(!w.bridge.books().stolen);
    assert_eq!(w.stage(&id), Stage::Unpaid);
    w.try_list(1, &rescue).unwrap().unwrap();
    let tx = w.approve(&[(rescue.id(), 0)], one(&id));
    w.finish(&tx);
    assert_eq!(w.stage(&id), Stage::Paid);
}

#[test]
fn a_late_refund_is_a_loss_but_not_a_theft() {
    let mut w = World::new();
    let (user, coin) = w.funded(5_000_000);
    let (id, _) = w.request(&user, 100_000);
    // Nobody swept it. Payouts may not rely on it any more, a move still may.
    w.mine_empty(FRESH);
    assert_eq!(code(w.try_approve(&[coin], &[id])), Error::TooOld as u32);
    let refund = Tx::new(vec![coin], vec![(4_999_000, thief())]);
    w.chain.sign(refund.clone(), REFUND);
    w.mine_empty(REFUND - FRESH - FINAL - 1);
    assert!(w.chain.minable().is_empty());
    let sweep = w.relocate(&[coin], 1);
    w.mine_empty(1);
    w.bury(&refund);
    w.try_report(&refund, 0).unwrap().unwrap();
    let b = w.bridge.books();
    assert!(!b.stolen && b.reserve == 0);
    assert_eq!(
        w.bridge
            .order(&BytesN::from_array(&w.env, &sweep.id()))
            .unwrap()
            .status,
        Status::Lost
    );
    // The depositor has bitcoin and tokens, and that is somebody's loss.
    assert_eq!(w.surplus(), -5_000_000);
}

#[test]
fn a_deposit_that_a_reorganization_erased() {
    let mut w = World::new();
    let user = w.user();
    let tx = w.deposit(&user, 5_000_000);
    w.mine(one(&tx));
    w.mine_empty(1);
    w.try_credit(0, &user, &tx).unwrap().unwrap();
    let coin = (tx.id(), 1);
    let (id, _) = w.request(&user, 100_000);
    assert_eq!(
        code(w.try_approve(&[coin], one(&id))),
        Error::TooFewConfirmations as u32
    );
    assert_eq!(
        code(w.bridge.try_discount(&w.point(&coin))),
        Error::NothingToDo as u32
    );
    w.reorg(2, |_| vec![]);
    w.bridge.discount(&w.point(&coin));
    assert_eq!(code(w.try_approve(&[coin], one(&id))), Error::Closed as u32);
    w.bury(&tx);
    // It is not a new deposit. It counts again, and creates nothing.
    let restore = |w: &World| {
        w.bridge
            .try_restore(&w.b(&tx.raw()), &1, &w.proof(&tx.id()))
    };
    restore(&w).unwrap().unwrap();
    assert_eq!(code(restore(&w)), Error::NothingToDo as u32);
    assert_eq!(
        code(w.try_credit(0, &user, &tx)),
        Error::AlreadyKnown as u32
    );
    w.approve(&[coin], &[id]);
}

#[test]
fn a_recipient_who_cannot_receive_yet_loses_nothing() {
    let mut w = World::new();
    let late = Address::generate(&w.env);
    let tx = w.deposit(&late, 5_000_000);
    w.bury(&tx);
    assert_eq!(
        code(w.try_credit(0, &late, &tx)),
        Error::BadRecipient as u32
    );
    assert_eq!(
        (w.state(&(tx.id(), 1)), w.bridge.books().reserve),
        (None, 0)
    );
    w.env.register_at(&late, Wallet, ());
    // Until the last fresh block, and not one longer.
    w.mine_empty(FRESH - FINAL);
    assert_eq!(w.chain.confirmations(&tx.id()), FRESH);
    w.try_credit(0, &late, &tx).unwrap().unwrap();
    let tx = w.deposit(&late, 5_000_000);
    w.bury(&tx);
    w.mine_empty(FRESH - FINAL + 1);
    assert_eq!(code(w.try_credit(0, &late, &tx)), Error::TooOld as u32);
}

#[test]
fn money_for_our_own_contracts_is_not_credited() {
    let mut w = World::new();
    for to in [
        &w.token.address,
        &w.bridge.address,
        &w.issuer.address,
        &w.spv.address,
        &w.registry.address,
    ]
    .map(Address::clone)
    {
        let tx = w.deposit(&to, 100_000);
        w.bury(&tx);
        assert_eq!(code(w.try_credit(0, &to, &tx)), Error::BadRecipient as u32);
    }
}

/// A signer needs nothing but the id of a record: who is paid and what the address
/// of every deposit stands for is here, even if everything else is gone.
#[test]
fn a_record_is_all_that_a_signer_needs() {
    let mut w = World::new();
    let (user, coin) = w.funded(5_000_000);
    let known = |w: &World, o: &Point| w.bridge.terms(&w.point(o));
    let same = |t: &Terms, u: &Terms| {
        (t.version, &t.to, t.salt, &t.refund) == (u.version, &u.to, u.salt, &u.refund)
    };
    assert!(same(&known(&w, &coin).unwrap(), &w.terms(0, &user)));

    let (mut a, _) = w.request(&user, 100_000);
    let (mut b, _) = w.request(&user, 100_000);
    if b < a {
        std::mem::swap(&mut a, &mut b);
    }
    let ids = [a, b];
    let tx = w.approve(&[coin], &ids);
    let order = |w: &World, tx: &Tx| {
        w.bridge
            .order(&BytesN::from_array(&w.env, &tx.id()))
            .unwrap()
    };
    assert_eq!(order(&w, &tx).withdrawals, w.ids(&ids));
    w.finish(&tx);
    let change = (tx.id(), 2);
    assert_eq!(
        (w.state(&change), known(&w, &change).is_none()),
        (Some(Coin::Free), true)
    );

    let sent_back = w.deposit(&user, 1_000_000);
    w.bury(&sent_back);
    let txid = w.try_refuse(0, &user, &sent_back).unwrap().unwrap();
    let point = (sent_back.id(), 1);
    let id = w.bridge.deposit_id(&w.point(&point));
    assert_eq!(w.bridge.order(&txid).unwrap().withdrawals, w.ids(&[id]));
    assert!(same(&known(&w, &point).unwrap(), &w.terms(0, &user)));

    let moved = w.relocate(&[change], 1);
    assert!(order(&w, &moved).withdrawals.is_empty());
}

#[test]
fn a_refused_deposit_goes_back_and_is_never_credited() {
    let mut w = World::new();
    let user = w.user();
    let tx = w.deposit(&user, 5_000_009);
    w.bury(&tx);
    // A stranger cannot refuse what can still be credited.
    w.env.set_auths(&[]);
    assert!(w.try_refuse(0, &user, &tx).is_err());
    w.env.mock_all_auths();
    let refund = w.recorded(&w.try_refuse(0, &user, &tx).unwrap().unwrap());
    // To the satoshi, and only this coin.
    let back = [&[0, 0x14][..], &REFUND_KEY].concat();
    assert_eq!(
        (&refund.inputs[..], &refund.outputs[..]),
        (&[(tx.id(), 1)][..], &[(5_000_009, back), anchor()][..])
    );
    let known = Error::AlreadyKnown as u32;
    assert_eq!(code(w.try_credit(0, &user, &tx)), known);
    assert_eq!(code(w.try_refuse(0, &user, &tx)), known);
    assert_eq!(
        code(w.bridge.try_relocate(&w.points(&refund.inputs), &1)),
        Error::CoinNotFree as u32
    );
    let b = w.bridge.books();
    assert_eq!((b.reserve, b.issued, b.owed), (5_000_009, 0, 5_000_009));
    w.finish(&refund);
    let b = w.bridge.books();
    assert_eq!((b.reserve, b.issued, b.owed), (0, 0, 0));
    let id = w.bridge.deposit_id(&w.point(&(tx.id(), 1)));
    assert_eq!(w.stage(&id), Stage::Paid);
    assert!(w.issuer.used(&id));
}

#[test]
fn anybody_can_send_back_what_nobody_can_credit() {
    let mut w = World::new();
    let user = w.user();
    let small = w.deposit(&user, MIN - 1);
    let dust = w.deposit(&user, 545);
    let old = w.deposit(&user, 5_000_000);
    w.mine(&[small.clone(), dust.clone(), old.clone()]);
    w.mine_empty(FINAL - 2);
    assert_eq!(
        code(w.try_refuse(0, &user, &small)),
        Error::TooFewConfirmations as u32
    );
    w.mine_empty(1);
    assert_eq!(
        code(w.try_credit(0, &user, &small)),
        Error::AmountTooSmall as u32
    );
    w.env.set_auths(&[]);
    w.try_refuse(0, &user, &small).unwrap().unwrap();
    assert_eq!(
        code(w.try_refuse(0, &user, &dust)),
        Error::AmountTooSmall as u32
    );
    w.mine_empty(FRESH - FINAL);
    assert!(w.try_refuse(0, &user, &old).is_err());
    w.mine_empty(1);
    w.try_refuse(0, &user, &old).unwrap().unwrap();
}

#[test]
fn a_depositor_can_overtake_the_refund() {
    let mut w = World::new();
    let user = w.user();
    let tx = w.deposit(&user, 5_000_000);
    w.bury(&tx);
    let id = w.bridge.deposit_id(&w.point(&(tx.id(), 1)));
    let ours = w.recorded(&w.try_refuse(0, &user, &tx).unwrap().unwrap());
    let own = Tx::new(vec![(tx.id(), 1)], vec![(4_999_000, thief())]);
    w.chain.sign(own.clone(), REFUND);
    w.mine_empty(REFUND);
    w.bury(&own);
    w.try_report(&own, 0).unwrap().unwrap();
    // Nothing is owed any more, so it cannot be paid again from other coins.
    let b = w.bridge.books();
    assert_eq!(
        (b.reserve, b.owed, b.stolen, w.stage(&id)),
        (0, 0, false, Stage::Paid)
    );
    w.chain.sign(ours, 0);
    assert!(w.chain.minable().is_empty());
    let coins = w.capital(&[9_000_000]);
    assert_eq!(
        code(w.try_approve(&coins, &[id])),
        Error::NotRequested as u32
    );
}

/// Replaces the last blocks by others that have the transaction in block `n`.
fn put_into(w: &mut World, tx: &Tx, n: u32) {
    let depth = w.chain.height() + 1 - n.min(w.chain.mined[&tx.id()].0);
    w.reorg(depth, |c| match c.height() + 1 == n {
        true => vec![tx.clone()],
        false => vec![],
    });
    assert_eq!(w.chain.mined[&tx.id()].0, n);
}

/// Proves a coin where it is now, which changes nothing else.
fn show(w: &World, tx: &Tx, vout: u32) {
    let coin = w.point(&(tx.id(), vout));
    let restore = || {
        w.bridge
            .try_restore(&w.b(&tx.raw()), &vout, &w.proof(&tx.id()))
    };
    let (before, books) = (w.bridge.coin(&coin).unwrap(), w.bridge.books());
    restore().unwrap().unwrap();
    let after = w.bridge.coin(&coin).unwrap();
    assert_eq!(after.height, w.chain.mined[&tx.id()].0);
    let rest = |c: &CoinRecord| (c.state, c.sats, c.deposit, c.version, c.order.clone());
    assert_eq!(rest(&after), rest(&before));
    assert!(w.bridge.books() == books);
    assert_eq!(code(restore()), Error::NothingToDo as u32);
}

/// Somebody spends the deposit when it has the given age. Only its new block
/// says who it can have been.
fn report_moved(w: &mut World, deposit: &Tx, age: u32) {
    let spend = Tx::new(vec![(deposit.id(), 1)], vec![(4_999_000, thief())]);
    let wait = w.chain.mined[&deposit.id()].0 + age - 1 - w.chain.height();
    w.mine_empty(wait);
    w.bury(&spend);
    assert_eq!(code(w.try_report(&spend, 0)), Error::Moved as u32);
    show(w, deposit, 1);
    w.try_report(&spend, 0).unwrap().unwrap();
    assert_eq!(code(w.try_report(&spend, 0)), Error::NothingToDo as u32);
}

/// One block earlier or later, and spent in the first block that is open to the
/// depositor or in the last one that is not.
const MOVES: [(bool, bool); 4] = [(true, true), (true, false), (false, true), (false, false)];

#[test]
fn a_moved_deposit_is_judged_by_its_real_age() {
    for (earlier, depositor) in MOVES {
        let mut w = World::new();
        let user = w.user();
        let tx = w.deposit(&user, 5_000_000);
        w.mine_empty(1);
        w.mine(one(&tx));
        w.mine_empty(1);
        w.try_credit(0, &user, &tx).unwrap().unwrap();
        let seen = w.chain.mined[&tx.id()].0;
        put_into(&mut w, &tx, if earlier { seen - 1 } else { seen + 1 });
        report_moved(&mut w, &tx, if depositor { REFUND } else { REFUND - 1 });
        assert_eq!(w.surplus(), -5_000_000);
        assert_eq!(w.bridge.books().stolen, !depositor);
    }
}

#[test]
fn a_refund_of_a_moved_deposit_is_owed_until_somebody_got_it() {
    for (earlier, depositor) in MOVES {
        let mut w = World::new();
        let user = w.user();
        let tx = w.deposit(&user, 5_000_000);
        w.mine_empty(1);
        w.bury(&tx);
        let id = w.bridge.deposit_id(&w.point(&(tx.id(), 1)));
        w.try_refuse(0, &user, &tx).unwrap().unwrap();
        let seen = w.chain.mined[&tx.id()].0;
        put_into(&mut w, &tx, if earlier { seen - 1 } else { seen + 1 });
        report_moved(&mut w, &tx, if depositor { REFUND } else { REFUND - 1 });
        let b = w.bridge.books();
        let expected = if depositor {
            (0, 0, false, Stage::Paid)
        } else {
            (0, 5_000_000, true, Stage::Unpaid)
        };
        assert_eq!((b.reserve, b.owed, b.stolen, w.stage(&id)), expected);
    }
}

#[test]
fn a_payout_whose_input_moved_ends_like_any_other() {
    for stolen in [true, false] {
        let mut w = World::new();
        let user = w.user();
        let tx = w.deposit(&user, 5_000_000);
        w.mine_empty(1);
        w.bury(&tx);
        w.try_credit(0, &user, &tx).unwrap().unwrap();
        // All of it, so that the change needs the second coin.
        let coins = [(tx.id(), 1), w.capital(&[3_000_000])[0]];
        let all = w.balance(&user);
        let (id, _) = w.request(&user, all);
        let payout = w.approve(&coins, one(&id));
        let seen = w.chain.mined[&tx.id()].0;
        // The other coin goes along, but only the deposit is in another block.
        let other = w.tx(&coins[1].0);
        let depth = w.chain.height() + 1 - (seen - 1);
        let mut blocks = vec![vec![], vec![other], vec![tx.clone()]];
        w.reorg(depth, |_| blocks.pop().unwrap_or_default());
        assert_eq!(w.chain.mined[&tx.id()].0, seen - 1);
        if stolen {
            report_moved(&mut w, &tx, REFUND - 1);
            assert_eq!(w.stage(&id), Stage::Unpaid);
            assert!(w.bridge.books().stolen);
        } else {
            // A proof of the payout itself asks nothing about its inputs.
            w.finish(&payout);
            assert_eq!(w.stage(&id), Stage::Paid);
            assert_eq!(w.bridge.books().owed, 0);
        }
    }
}

#[test]
fn a_vault_coin_that_moved_is_as_final_as_a_new_one() {
    let mut w = World::new();
    let coin = w.capital(&[3_000_000])[0];
    let tx = w.tx(&coin.0);
    w.reorg(FINAL, |_| vec![]);
    w.mine(one(&tx));
    let restore = |w: &World| {
        w.bridge
            .try_restore(&w.b(&tx.raw()), &coin.1, &w.proof(&tx.id()))
    };
    w.mine_empty(FINAL - 2);
    assert_eq!(code(restore(&w)), Error::TooFewConfirmations as u32);
    w.mine_empty(1);
    show(&w, &tx, coin.1);
}

#[test]
fn a_stolen_refund_is_paid_from_other_coins() {
    let mut w = World::new();
    let user = w.user();
    let tx = w.deposit(&user, 5_000_000);
    w.bury(&tx);
    let id = w.bridge.deposit_id(&w.point(&(tx.id(), 1)));
    w.try_refuse(0, &user, &tx).unwrap().unwrap();
    let theft = Tx::new(vec![(tx.id(), 1)], vec![(4_999_000, thief())]);
    w.bury(&theft);
    w.try_report(&theft, 0).unwrap().unwrap();
    assert_eq!((w.surplus(), w.stage(&id)), (-5_000_000, Stage::Unpaid));
    w.rotate();
    let coins = w.capital(&[6_000_000]);
    let again = w.approve(&coins, one(&id));
    assert_eq!(
        again.outputs[0],
        (5_000_000, [&[0, 0x14][..], &REFUND_KEY].concat())
    );
}

#[test]
fn moving_to_new_holders_is_a_recorded_transaction() {
    let mut w = World::new();
    let (user, deposit) = w.funded(5_000_001);
    let coins = w.capital(&[30_000_001, 1_500_000]);
    let old = w.vault();
    let (id, _) = w.request(&user, 100_000);
    let payout = w.approve(&coins[1..], &[id]);
    w.rotate();
    // A payout approved before the change still brings its rest to the old keys.
    w.finish(&payout);
    assert_eq!(payout.outputs[1].1, old);
    let left = (payout.id(), 1);
    assert_eq!(w.bridge.coin(&w.point(&left)).unwrap().version, 0);

    let fresh = w.capital(&[1_000_000]);
    let mixed = w.points(&[coins[0], fresh[0]]);
    assert_eq!(
        code(w.bridge.try_relocate(&mixed, &1)),
        Error::MixedVaults as u32
    );
    let reserve = w.bridge.books().reserve;
    let sweep = w.relocate(&[deposit, coins[0], left], 3);
    w.finish(&sweep);
    let each = (5_000_001 + 30_000_001 + 501_000) / 3;
    let v = w.vault();
    assert_eq!(
        sweep.outputs,
        [
            (each, v.clone()),
            (each, v.clone()),
            (each + 1, v),
            anchor()
        ]
    );
    assert_eq!(
        w.bridge.coin(&w.point(&(sweep.id(), 2))).unwrap().version,
        1
    );
    assert_eq!(w.bridge.books().reserve, reserve);
}

#[test]
fn a_move_leaves_coins_worth_spending() {
    let mut w = World::new();
    let coins = w.capital(&[25_000]);
    let i = w.points(&coins);
    assert_eq!(
        code(w.bridge.try_relocate(&i, &3)),
        Error::SmallChange as u32
    );
    assert_eq!(code(w.bridge.try_relocate(&i, &0)), Error::TooLarge as u32);
    assert_eq!(
        code(w.bridge.try_relocate(&i, &195)),
        Error::TooLarge as u32
    );

    // A small reserve needs several coins too, or payouts wait for one another.
    let tx = w.relocate(&coins, 2);
    w.finish(&tx);

    // 32 pieces are always enough for the largest payout there is.
    w.capital(&[2 * WINDOW]);
    let least = WINDOW / 32;
    let coins = w.capital(&[3 * least - 1]);
    let i = w.points(&coins);
    assert_eq!(
        code(w.bridge.try_relocate(&i, &3)),
        Error::SmallChange as u32
    );
    let tx = w.relocate(&coins, 2);
    assert!(tx.outputs[..2].iter().all(|(sats, _)| *sats >= least));
}

/// A record with a coin that no longer exists could never end, and its tokens are
/// burned.
#[test]
fn a_coin_outside_the_best_chain_is_not_used() {
    let mut w = World::new();
    let coins = w.capital(&[2_000_000]);
    let (user, _) = w.funded(1_000_000);
    let (id, _) = w.request(&user, 50_000);
    let depth = w.chain.confirmations(&coins[0].0);
    w.reorg(depth, |_| vec![]);
    let gone = Error::CoinNotFree as u32;
    assert_eq!(code(w.try_approve(&coins, one(&id))), gone);
    assert_eq!(code(w.bridge.try_relocate(&w.points(&coins), &1)), gone);
    w.bridge.discount(&w.point(&coins[0]));
}

#[test]
fn coins_have_to_be_free_and_needed() {
    let mut w = World::new();
    let coins = w.capital(&[600_000, 500_000, 1_000_000, 15_000]);
    let (user, _) = w.funded(5_000_000);
    let (a, _) = w.request(&user, 50_000);
    let (b, _) = w.request(&user, 90_000);
    let (a, b) = (one(&a), one(&b));
    let refused = |i: &[_], p: &[_], e: Error| assert_eq!(code(w.try_approve(i, p)), e as u32);
    refused(&[(coins[0].0, 9)], a, Error::CoinNotFree);
    refused(&[], a, Error::CoinNotFree);
    refused(&[coins[0], coins[0]], b, Error::CoinNotFree);
    refused(&[coins[1]], b, Error::NotEnough);
    // One coin is enough, so a second may not be locked up with it.
    refused(&[coins[0], coins[2]], a, Error::SpareCoin);
    refused(&[coins[0], coins[3]], a, Error::SpareCoin);
    // 499,000 leaves the vault. From 500,000 only 1,000 would come back.
    refused(&[coins[1]], a, Error::SmallChange);
    // So the small one is needed, although the sum is large enough without it.
    w.approve(&[coins[1], coins[3]], a);
    refused(&[coins[1], coins[2]], b, Error::CoinNotFree);
    w.approve(&[coins[2]], b);
}

#[test]
fn an_exact_match_needs_no_change() {
    let mut w = World::new();
    let coins = w.capital(&[499_000, 20_000]);
    let (user, _) = w.funded(5_000_000);
    let (id, script) = w.request(&user, 50_000);
    assert_eq!(
        code(w.try_approve(&coins, one(&id))),
        Error::SpareCoin as u32
    );
    let tx = w.approve(&coins[..1], &[id]);
    w.finish(&tx);
    assert_eq!(tx.outputs, [(499_000, script), anchor()]);
}

/// The first user of a new bridge takes everything out again. The fee is all
/// that would be left, and it is too small to be an output.
#[test]
fn the_last_owner_needs_somebody_elses_coin() {
    let mut w = World::new();
    let (user, coin) = w.funded(1_000_000);
    let all = w.balance(&user);
    let (id, _) = w.request(&user, all);
    assert_eq!(
        code(w.try_approve(&[coin], one(&id))),
        Error::SmallChange as u32
    );
    let seed = w.capital(&[MIN]);
    w.approve(&[coin, seed[0]], &[id]);
}

#[test]
fn requests_that_could_never_be_paid_are_refused() {
    let mut w = World::new();
    let (user, _) = w.funded(200_000_000);
    let (good, salt) = (w.script(), w.salt());
    let ask = |units: i64, script: &[u8]| w.bridge.try_request(&user, &salt, &units, &w.b(script));
    let small = Error::AmountTooSmall as u32;
    assert_eq!(code(ask(0, &good)), small);
    assert_eq!(code(ask(-5_000, &good)), small);
    assert_eq!(code(ask(1_099, &good)), small);
    assert_eq!(code(ask(WINDOW / 10 + 1, &good)), Error::OverLimit as u32);
    assert_eq!(code(ask(1_100, &good[..21])), Error::BadScript as u32);
    assert_eq!(code(ask(1_100, &[0x6a; 40])), Error::BadScript as u32);
    ask(1_100, &good).unwrap().unwrap();
    assert_eq!(code(ask(1_100, &good)), Error::AlreadyRequested as u32);
}

#[test]
fn every_script_form_that_can_be_paid() {
    let mut w = World::new();
    let coins = w.capital(&[9_000_000]);
    let (user, _) = w.funded(5_000_000);
    let form = |head: &[u8], n: usize, tail: &[u8]| [head, &[7; 32][..n], tail].concat();
    let forms = [
        form(&[0, 0x14], 20, &[]),
        form(&[0, 0x20], 32, &[]),
        form(&[0x51, 0x20], 32, &[]),
        form(&[0xa9, 0x14], 20, &[0x87]),
        form(&[0x76, 0xa9, 0x14], 20, &[0x88, 0xac]),
    ];
    let ids: Vec<_> = forms.iter().map(|s| (w.salt(), s)).collect();
    let ids: Vec<_> = ids
        .iter()
        .map(|(salt, s)| w.bridge.request(&user, salt, &2_000, &w.b(s)))
        .collect();
    let tx = w.approve(&coins, &ids);
    let mut paid: Vec<_> = tx.outputs[..5].iter().map(|o| o.1.clone()).collect();
    let mut want = forms.to_vec();
    paid.sort();
    want.sort();
    assert_eq!(paid, want);
    // A second version of a program, or a stray byte, could lock the coins.
    let salt = w.salt();
    for bad in [
        form(&[0x52, 0x20], 32, &[]),
        form(&[0, 0x14], 19, &[]),
        form(&[0xa9, 0x14], 20, &[0x88]),
        vec![],
    ] {
        assert_eq!(
            code(w.bridge.try_request(&user, &salt, &2_000, &w.b(&bad))),
            Error::BadScript as u32
        );
    }
}

#[test]
fn only_so_much_can_leave() {
    let mut w = World::new();
    let coins = w.capital(&[150_000_000; 4]);
    let users: Vec<_> = (0..3).map(|_| w.funded(100_000_000).0).collect();
    let ids: Vec<_> = users.iter().map(|u| w.request(u, 9_900_000).0).collect();
    // Three times 98,901,000 fits into 300,000,000, and the next one does not.
    for i in 0..3 {
        w.approve(&coins[i..i + 1], one(&ids[i]));
    }
    w.mine_empty(20);
    let (more, _) = w.funded(100_000_000);
    let (id, _) = w.request(&more, 9_900_000);
    let level = |w: &World| w.bridge.books().level;
    let full = level(&w);
    assert_eq!(full, 3 * 98_901_000);
    let drained = |w: &World| {
        (w.env.ledger().timestamp() - w.bridge.books().level_at) as i64 * WINDOW / 86_400
    };
    assert!(drained(&w) < full + 98_901_000 - WINDOW);
    assert_eq!(
        code(w.try_approve(&coins[3..], one(&id))),
        Error::WindowFull as u32
    );
    let missing = full + 98_901_000 - WINDOW - drained(&w);
    w.wait((missing * 86_400 / WINDOW) as u64 + 1);
    w.approve(&coins[3..], &[id]);
    assert!(level(&w) <= WINDOW && level(&w) > WINDOW - 10_000);
}

#[test]
fn large_amounts_wait_and_strangers_wait() {
    let mut w = World::new();
    let coins = w.capital(&[150_000_000, 2_000_000]);
    let (user, _) = w.funded(250_000_000);
    let (large, _) = w.request(&user, LARGE / 10 + fee(LARGE / 10) + 10);
    let (small, _) = w.request(&user, 100_000);
    let by = |w: &World, who: &Address, coin: usize, id: &BytesN<32>| {
        w.bridge
            .try_approve(who, &w.points(&coins[coin..coin + 1]), &w.ids(one(id)))
    };
    let early = Error::TooEarly as u32;
    let stranger = w.stranger.clone();
    assert_eq!(code(by(&w, &stranger, 1, &small)), early);
    assert_eq!(code(by(&w, &w.relayer, 0, &large)), early);
    w.wait(PATIENCE - 1);
    assert_eq!(code(by(&w, &stranger, 1, &small)), early);
    w.wait(1);
    by(&w, &stranger, 1, &small).unwrap().unwrap();
    assert_eq!(code(by(&w, &stranger, 0, &large)), early);
    w.wait(LARGE_DELAY - PATIENCE - 1);
    assert_eq!(code(by(&w, &w.relayer, 0, &large)), early);
    w.wait(1);
    by(&w, &stranger, 0, &large).unwrap().unwrap();
}

#[test]
fn roles_have_to_prove_who_they_are() {
    let mut w = World::new();
    let coins = w.capital(&[2_000_000]);
    let (user, _) = w.funded(5_000_000);
    let (id, _) = w.request(&user, 100_000);
    w.env.set_auths(&[]);
    assert!(w.try_approve(&coins, one(&id)).is_err());
    assert!(w.bridge.try_relocate(&w.points(&coins), &1).is_err());
    assert!(w.bridge.try_rotate(&keys(&w.env, 1)).is_err());
    assert!(
        w.bridge
            .try_request(&user, &id, &2_000, &w.b(&THIEF))
            .is_err()
    );
}

/// Without the relayer a credited deposit would stay where its depositor can take
/// it back in the end.
#[test]
fn anybody_can_sweep_what_the_relayer_left_behind() {
    let mut w = World::new();
    let spare = w.capital(&[2_000_000]);
    let (_, coin) = w.funded(5_000_000);
    w.env.set_auths(&[]);
    let sweep =
        |w: &World, coins: &[_], parts: u32| w.bridge.try_relocate(&w.points(coins), &parts);
    w.mine_empty(FRESH - FINAL);
    assert!(sweep(&w, &[coin], 1).is_err());
    w.mine_empty(1);
    // One by one, so that nobody can tie a stranger's coin to one of their own.
    assert!(sweep(&w, &[coin, spare[0]], 1).is_err());
    assert!(sweep(&w, &[coin], 2).is_err());
    assert!(sweep(&w, &spare, 1).is_err());
    let tx = w.recorded(&sweep(&w, &[coin], 1).unwrap().unwrap());
    w.finish(&tx);
    assert_eq!(tx.outputs[0].1, w.vault());
}

#[test]
fn a_transaction_nodes_would_not_relay_is_refused() {
    let mut w = World::new();
    // Both locks: 14 keys less than half used, 989 bytes of witness at most.
    let coins: Vec<_> = (0..2).flat_map(|_| w.capital(&[20_000; 20])).collect();
    let most = (1..40)
        .rev()
        .find(|n| w.bridge.try_relocate(&w.points(&coins[..*n]), &1).is_ok())
        .unwrap();
    assert_eq!(most, 34);
    let one_more = w.capital(&[20_000; 35]);
    assert_eq!(
        code(w.bridge.try_relocate(&w.points(&one_more), &1)),
        Error::TooLarge as u32
    );
}

#[test]
fn only_worthwhile_outputs_to_the_vault_are_listed() {
    let mut w = World::new();
    let vault = w.vault();
    let outs = vec![
        (MIN - 1, vault.clone()),
        (MIN, vault.clone()),
        (70_000, thief()),
        (80_000, vault),
    ];
    let tx = Tx::new(vec![w.fresh_coin()], outs);
    w.bury(&tx);
    let p = w.proof(&tx.id());
    let only = |i: u32| SVec::from_array(&w.env, [i]);
    for i in [0, 2, 4] {
        assert_eq!(
            code(w.bridge.try_list(&w.b(&tx.raw()), &only(i), &0, &p)),
            Error::NothingToDo as u32
        );
    }
    w.bridge.list(&w.b(&tx.raw()), &only(1), &0, &p);
    w.try_list(0, &tx).unwrap().unwrap();
    assert_eq!(w.bridge.books().reserve, MIN + 80_000);
    assert_eq!(code(w.try_list(0, &tx)), Error::NothingToDo as u32);
    assert_eq!(code(w.try_list(1, &tx)), Error::WrongScript as u32);
}

#[test]
fn deposits_are_checked() {
    let mut w = World::new();
    let (user, thief) = (w.user(), w.user());
    let tx = w.deposit(&user, 5_000_000);
    w.mine(one(&tx));
    assert_eq!(
        code(w.try_credit(0, &user, &tx)),
        Error::TooFewConfirmations as u32
    );
    w.mine_empty(1);
    assert_eq!(
        code(w.try_credit(0, &thief, &tx)),
        Error::WrongScript as u32
    );
    let raw = w.b(&tx.raw());
    let signed = w.attest(&w.seen(&user, &tx));
    let at = |vout: u32| {
        w.bridge
            .try_credit(&w.terms(0, &user), &raw, &vout, &w.proof(&tx.id()), &signed)
    };
    assert_eq!(
        (code(at(0)), code(at(2))),
        (Error::WrongScript as u32, Error::BadTransaction as u32)
    );
    w.wait(7 * 3600);
    assert_eq!(code(w.try_credit(0, &user, &tx)), Error::StaleChain as u32);
    w.mine_empty(1);
    w.try_credit(0, &user, &tx).unwrap().unwrap();
    assert_eq!(
        code(w.try_credit(0, &user, &tx)),
        Error::AlreadyKnown as u32
    );
}

/// What is larger than the limit can never be credited, only refused.
#[test]
fn the_issuer_limits_what_a_wrong_bridge_could_create() {
    let mut w = World::new();
    let user = w.user();
    let whale = w.deposit(&user, 300_000_010);
    let large = w.deposit(&user, 200_000_000);
    let next = w.deposit(&user, 200_000_000);
    w.mine(&[whale.clone(), large.clone(), next.clone()]);
    w.mine_empty(FINAL - 1);
    let fast = issuer::Error::TooFast as u32;
    assert_eq!(code(w.try_credit(0, &user, &whale)), fast);
    w.try_credit(0, &user, &large).unwrap().unwrap();
    assert_eq!(code(w.try_credit(0, &user, &next)), fast);
    // One of the two bitcoin needed comes back in just under an hour.
    w.wait(3_456);
    w.mine_empty(1);
    w.try_credit(0, &user, &next).unwrap().unwrap();
    w.try_refuse(0, &user, &whale).unwrap().unwrap();
    assert_eq!(
        w.issuer.state().issued * 10,
        w.bridge.books().issued as i128
    );
}

/// An account that lost its trustline would stop both directions, if fees were
/// paid on the way.
#[test]
fn a_treasury_that_cannot_receive_stops_nobody() {
    let account = "GAAZI4TCR3TY5OJHCTJC2A4QSY6CJWJH5IAJTGKIN2ER7LBNVKOCCWN7";
    let mut w = World::with(|env, s| s.config.treasury = Address::from_str(env, account));
    let (user, coin) = w.funded(5_000_000);
    let (id, _) = w.request(&user, 200_000);
    w.approve(&[coin], &[id]);
    assert!(
        code(w.bridge.try_pay_fees()) < 100,
        "the asset contract's error"
    );
    assert_eq!(w.fees(), 500 + 200);
}

#[test]
fn fees_wait_until_somebody_sends_them() {
    let mut w = World::new();
    let (user, _) = w.funded(5_000_000);
    let (id, _) = w.request(&user, 100_000);
    w.env.set_auths(&[]);
    w.bridge.pay_fees();
    assert_eq!((w.balance(&w.treasury), w.fees()), (500, 0));
    assert_eq!(code(w.bridge.try_pay_fees()), Error::NothingToDo as u32);
    // Tokens of open requests are not fees.
    assert_eq!(w.escrow(), 100_000);
    w.env.mock_all_auths();
    w.bridge.cancel(&id, &user);
}

#[test]
fn settings_that_cannot_work_are_refused() {
    let env = Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    });
    let good = config(&env);
    let refused = |change: &dyn Fn(&mut Config, &mut Keys)| {
        let (mut c, mut k) = (good.clone(), keys(&env, 0));
        change(&mut c, &mut k);
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            env.register(BridgeContract, (c, k))
        }))
        .is_err()
    };
    assert!(!refused(&|_, _| ()));
    assert!(refused(
        &|c, _| c.min_confirmations = c.final_confirmations + 1
    ));
    assert!(refused(
        &|c, _| c.fresh = c.refund_after - c.final_confirmations
    ));
    assert!(!refused(
        &|c, _| c.fresh = c.refund_after - c.final_confirmations - 1
    ));
    assert!(refused(&|c, _| c.refund_after = 65_536));
    assert!(refused(&|c, _| c.recover_after = 65_536));
    assert!(refused(&|c, _| c.min_coin = 545));
    assert!(refused(&|c, _| c.min_amount = 1_555));
    assert!(!refused(&|c, _| c.min_amount = 1_556));
    assert!(refused(&|c, _| c.window = 0));
    assert!(refused(&|_, k| k.quorum = 0));
    assert!(refused(&|_, k| k.quorum = 8));
    assert!(refused(&|_, k| k.cosign = 4));
    assert!(refused(&|_, k| k.recovery.push_back(1)));
    assert!(refused(&|_, k| k.recovery = Bytes::new(&env)));
    // A key that is in two places would sign twice.
    let copy = |from: &Bytes, flip: u8| {
        let mut k = from.slice(..33);
        k.set(0, k.get(0).unwrap() ^ flip);
        k
    };
    for flip in [0, 1] {
        assert!(refused(&|_, k| k
            .operators
            .append(&copy(&k.operators, flip))));
        assert!(refused(&|_, k| k
            .cosigners
            .append(&copy(&k.operators, flip))));
        assert!(refused(&|_, k| k
            .recovery
            .append(&copy(&k.operators, flip))));
    }
    assert!(refused(&|_, k| k.operators.set(0, 4)));
    // Twenty keys fit, and one more does not.
    let more = |k: &mut Keys, n: u8| {
        for i in 0..n {
            k.operators.push_back(2);
            k.operators
                .append(&Bytes::from_array(&env, &[0x80 + i; 32]));
        }
    };
    assert!(!refused(&|_, k| more(k, 7)));
    assert!(refused(&|_, k| more(k, 8)));
    assert!(refused(&|c, _| c.fee_min = 0));
    assert!(refused(&|c, _| c.fee_ppm = 1_000_000));
    assert!(refused(&|c, _| c.min_confirmations = 0));
    assert!(refused(&|c, _| c.stop_pause = c.stop_length));
    assert!(refused(&|c, _| c.cosigner_council = c.council.clone()));
}
