use super::world::*;
use crate::*;
use soroban_sdk::Event;
use soroban_sdk::testutils::{Address as _, Events, MockAuth, MockAuthInvoke};

const UNITS: i128 = 5_000_000;

fn refused(r: Tried<()>) {
    assert!(r.is_err(), "the call went through");
}

#[test]
fn a_quorum_of_both_groups_creates_tokens_once() {
    let mut w = World::new();
    let (user, id) = (w.user(), w.unused());
    assert!(!w.gateway.credited(&id));
    w.try_credit(&id, &user, UNITS).unwrap().unwrap();
    let event = Credited {
        to: user.clone(),
        id: id.clone(),
        units: UNITS,
        fee: fee_of(UNITS),
    };
    let ours = w.env.events().all().filter_by_contract(&w.gateway.address);
    assert_eq!(ours, std::vec![event.to_xdr(&w.env, &w.gateway.address)]);
    assert!(w.gateway.credited(&id));
    assert_eq!(w.token.balance(&user), UNITS - fee_of(UNITS));
    assert_eq!(w.token.balance(&w.gateway.address), fee_of(UNITS));
    assert_eq!(w.issuer.state().issued, UNITS);
    // The issuer's error.
    assert_eq!(code(w.try_credit(&id, &user, UNITS)), 201);
}

#[test]
fn either_group_alone_creates_nothing() {
    let mut w = World::new();
    let (user, id) = (w.user(), w.unused());
    let seen = w.seen(&id, &user, UNITS);
    let (operators, cosigners) = (w.operators.attest(&seen), w.cosigners.attest(&seen));
    let try_with = |a: &Attestation, b: &Attestation| {
        refused(w.gateway.try_credit(&id, &user, &UNITS, a, b));
    };
    try_with(&operators, &operators);
    try_with(&cosigners, &cosigners);
    try_with(&cosigners, &operators);
    let few = w.operators.signed_by(&seen, &w.operators.keys[..4]);
    try_with(&few, &cosigners);
    let few = w.cosigners.signed_by(&seen, &w.cosigners.keys[..1]);
    try_with(&operators, &few);
    // The operators' signatures for the co-signers' registry.
    let borrowed = w.cosigners.signed_by(&seen, &w.operators.keys[..2]);
    try_with(&operators, &borrowed);
    assert!(!w.gateway.credited(&id));
}

#[test]
fn what_was_attested_cannot_be_changed() {
    let mut w = World::new();
    let (user, id, other) = (w.user(), w.unused(), w.unused());
    let seen = w.seen(&id, &user, UNITS);
    refused(w.try_credit_as(&id, &user, UNITS + 1, &seen));
    refused(w.try_credit_as(&id, &w.user(), UNITS, &seen));
    refused(w.try_credit_as(&other, &user, UNITS, &seen));
    let mut vault = seen.clone();
    vault.source.emitter = other.clone();
    refused(w.try_credit_as(&id, &user, UNITS, &vault));
    let mut network = seen.clone();
    network.source.network = other.clone();
    refused(w.try_credit_as(&id, &user, UNITS, &network));
    let mut asset = seen.clone();
    asset.asset = other;
    refused(w.try_credit_as(&id, &user, UNITS, &asset));
    w.try_credit_as(&id, &user, UNITS, &seen).unwrap().unwrap();
}

#[test]
fn credits_that_make_no_sense_are_refused() {
    let mut w = World::new();
    let (user, id) = (w.user(), w.unused());
    for units in [-UNITS, 0, FEE_MIN] {
        assert_eq!(
            code(w.try_credit(&id, &user, units)),
            Error::AmountTooSmall as u32
        );
    }
    let cfg = w.gateway.config();
    let gateway = w.gateway.address.clone();
    for to in [
        gateway,
        cfg.token,
        cfg.issuer,
        cfg.operators,
        cfg.cosigners,
        Address::generate(&w.env),
    ] {
        assert_eq!(
            code(w.try_credit(&id, &to, UNITS)),
            Error::BadRecipient as u32
        );
    }
}

#[test]
fn a_withdrawal_burns_the_payout_and_keeps_the_fee() {
    let mut w = World::new();
    let user = w.funded(UNITS);
    let (salt, payee) = (w.unused(), w.payee());
    let had = w.token.balance(&user);
    let fees = w.token.balance(&w.gateway.address);
    let issued = w.issuer.state().issued;
    let units = 2_000_000;
    let id = w.gateway.withdraw(&user, &salt, &units, &payee);
    let event = Withdrawn {
        owner: user.clone(),
        id: id.clone(),
    };
    let ours = w.env.events().all().filter_by_contract(&w.gateway.address);
    assert_eq!(ours, std::vec![event.to_xdr(&w.env, &w.gateway.address)]);
    assert_eq!(id, w.gateway.withdrawal_id(&user, &salt));
    assert_eq!(w.token.balance(&user), had - units);
    assert_eq!(w.token.balance(&w.gateway.address), fees + fee_of(units));
    assert_eq!(w.issuer.state().issued, issued - (units - fee_of(units)));
    let record = Withdrawal {
        owner: user.clone(),
        units: units - fee_of(units),
        fee: fee_of(units),
        recipient: payee.clone(),
        at: START,
    };
    assert_eq!(w.gateway.withdrawal(&id), Some(record));
    assert_eq!(
        code(
            w.gateway
                .try_withdraw(&user, &salt, &MIN.max(20_000), &payee)
        ),
        Error::AlreadyRequested as u32
    );
}

#[test]
fn a_withdrawal_that_the_vault_cannot_pay_is_refused() {
    let mut w = World::new();
    let user = w.funded(50_000_000);
    let (salt, payee) = (w.unused(), w.payee());
    let try_of =
        |units: i128, to: &BytesN<32>| code(w.gateway.try_withdraw(&user, &salt, &units, to));
    assert_eq!(try_of(-1, &payee), Error::AmountTooSmall as u32);
    assert_eq!(
        try_of(MIN + FEE_MIN - 1, &payee),
        Error::AmountTooSmall as u32
    );
    // The fee of this amount is a thousandth.
    assert_eq!(
        try_of(MAX + MAX / 999 + 2, &payee),
        Error::AmountTooLarge as u32
    );
    let cfg = w.gateway.config();
    let mut above = [0; 32];
    above[11] = 1;
    for to in [
        BytesN::from_array(&w.env, &[0; 32]),
        BytesN::from_array(&w.env, &above),
        cfg.vault,
    ] {
        assert_eq!(try_of(UNITS, &to), Error::BadRecipient as u32);
    }
    w.gateway
        .withdraw(&user, &salt, &(MIN + FEE_MIN), &cfg.last_address);
}

#[test]
fn only_the_owner_can_withdraw_and_only_what_is_there() {
    let mut w = World::new();
    let user = w.funded(UNITS);
    let (salt, payee) = (w.unused(), w.payee());
    assert!(
        w.gateway
            .try_withdraw(&user, &salt, &UNITS, &payee)
            .is_err()
    );
    w.env.set_auths(&[]);
    assert!(
        w.gateway
            .try_withdraw(&user, &salt, &(MIN * 2), &payee)
            .is_err()
    );
}

#[test]
fn a_stop_closes_one_direction_until_it_ends() {
    let mut w = World::new();
    let user = w.funded(UNITS);
    let watchers = w.gateway.config().watchers;
    let (first, second) = (watchers.get_unchecked(0), watchers.get_unchecked(1));
    let stranger = w.user();
    let payee = w.payee();
    let not_a_watcher = Error::NotAWatcher as u32;
    assert_eq!(code(w.gateway.try_stop_credits(&stranger)), not_a_watcher);
    assert_eq!(
        code(w.gateway.try_stop_withdrawals(&stranger)),
        not_a_watcher
    );

    w.gateway.stop_credits(&first);
    let id = w.unused();
    w.wait(STOP_PAUSE);
    assert_eq!(code(w.try_credit(&id, &user, UNITS)), Error::Stopped as u32);
    let salt = w.unused();
    w.gateway.withdraw(&user, &salt, &20_000, &payee);
    w.gateway.resume_credits();
    w.try_credit(&id, &user, UNITS).unwrap().unwrap();

    w.gateway.stop_withdrawals(&first);
    let salt = w.unused();
    let stopped = |w: &World| {
        let r = w.gateway.try_withdraw(&user, &salt, &20_000, &payee);
        matches!(r, Err(Ok(e)) if e.get_code() == Error::Stopped as u32)
    };
    assert!(stopped(&w));
    let next = w.unused();
    w.try_credit(&next, &user, UNITS).unwrap().unwrap();
    w.wait(STOP_LENGTH - 1);
    assert!(stopped(&w));
    w.wait(1);
    w.gateway.withdraw(&user, &salt, &20_000, &payee);

    assert_eq!(
        code(w.gateway.try_stop_withdrawals(&first)),
        Error::StoppedRecently as u32
    );
    w.gateway.stop_withdrawals(&second);
    w.gateway.resume_withdrawals();
    let salt = w.unused();
    w.gateway.withdraw(&user, &salt, &20_000, &payee);
    w.wait(STOP_PAUSE);
    w.gateway.stop_withdrawals(&first);
}

#[test]
fn only_the_council_ends_a_stop() {
    let w = World::new();
    let first = w.gateway.config().watchers.get_unchecked(0);
    w.gateway.stop_credits(&first);
    w.env.set_auths(&[]);
    assert!(w.gateway.try_resume_credits().is_err());
    assert!(w.gateway.try_resume_withdrawals().is_err());
    assert!(w.gateway.try_stop_withdrawals(&first).is_err());
    assert!(w.gateway.stops().credits);
}

#[test]
fn the_council_names_the_watchers_anew() {
    let w = World::new();
    let old = w.gateway.config();
    let (stolen, stays) = (old.watchers.get_unchecked(0), old.watchers.get_unchecked(1));
    w.gateway.stop_withdrawals(&stays);
    let new = w.user();
    let named = vec![&w.env, new.clone(), stays.clone()];
    let invoke = MockAuthInvoke {
        contract: &w.gateway.address,
        fn_name: "appoint",
        args: (named.clone(),).into_val(&w.env),
        sub_invokes: &[],
    };
    let by = |address| MockAuth {
        address,
        invoke: &invoke,
    };
    for other in [&stolen, &old.treasury] {
        assert!(
            w.gateway
                .mock_auths(&[by(other)])
                .try_appoint(&named)
                .is_err()
        );
    }
    w.gateway.mock_auths(&[by(&old.council)]).appoint(&named);

    w.env.mock_all_auths();
    assert_eq!(
        code(w.gateway.try_stop_credits(&stolen)),
        Error::NotAWatcher as u32
    );
    // Who stays does not get another stop by that, who is new can use theirs.
    assert_eq!(
        code(w.gateway.try_stop_withdrawals(&stays)),
        Error::StoppedRecently as u32
    );
    w.gateway.stop_withdrawals(&new);
    assert_eq!(w.gateway.stops().last.len(), named.len());
    let now = w.gateway.config();
    assert_eq!((now.council, now.vault), (old.council, old.vault));
}

#[test]
fn anybody_can_send_the_fees_to_the_treasury() {
    let mut w = World::new();
    assert_eq!(code(w.gateway.try_collect()), Error::NothingToDo as u32);
    w.funded(UNITS);
    w.env.set_auths(&[]);
    w.gateway.collect();
    let treasury = w.gateway.config().treasury;
    assert_eq!(w.token.balance(&treasury), fee_of(UNITS));
    assert_eq!(w.token.balance(&w.gateway.address), 0);
}

#[test]
fn settings_that_break_a_rule_are_refused() {
    let bad: [fn(&mut Config); 8] = [
        |c| c.minimum = c.fee_min,
        |c| c.maximum = c.minimum - 1,
        |c| c.fee_min = 0,
        |c| c.fee_ppm = -1,
        |c| c.fee_ppm = 1_000_000,
        |c| c.stop_pause = c.stop_length,
        |c| c.cosigners = c.operators.clone(),
        |c| c.vault = BytesN::from_array(c.vault.env(), &[0xff; 32]),
    ];
    for change in bad {
        let env = env();
        let mut cfg = config(&env);
        change(&mut cfg);
        let at = Address::generate(&env);
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            env.register_at(&at, Gateway, (cfg,));
        }));
        assert!(made.is_err());
    }
    let env = env();
    env.register(Gateway, (config(&env),));
}
