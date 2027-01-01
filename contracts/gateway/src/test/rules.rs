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
        memo: None,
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
        refused(w.gateway.try_credit(&id, &user, &None, &UNITS, a, b));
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
    let id = w
        .gateway
        .withdraw(&user, &salt, &units, &payee, &fee_of(units));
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
                .try_withdraw(&user, &salt, &MIN.max(20_000), &payee, &UNITS)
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
        |units: i128, to: &BytesN<32>| code(w.gateway.try_withdraw(&user, &salt, &units, to, &MAX));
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
        .withdraw(&user, &salt, &(MIN + FEE_MIN), &cfg.last_address, &FEE_MIN);
}

#[test]
fn only_the_owner_can_withdraw_and_only_what_is_there() {
    let mut w = World::new();
    let user = w.funded(UNITS);
    let (salt, payee) = (w.unused(), w.payee());
    assert!(
        w.gateway
            .try_withdraw(&user, &salt, &UNITS, &payee, &MAX)
            .is_err()
    );
    w.env.set_auths(&[]);
    assert!(
        w.gateway
            .try_withdraw(&user, &salt, &(MIN * 2), &payee, &MAX)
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
    w.gateway.withdraw(&user, &salt, &20_000, &payee, &MAX);
    w.gateway.resume_credits();
    w.try_credit(&id, &user, UNITS).unwrap().unwrap();

    w.gateway.stop_withdrawals(&first);
    let salt = w.unused();
    let stopped = |w: &World| {
        let r = w.gateway.try_withdraw(&user, &salt, &20_000, &payee, &MAX);
        matches!(r, Err(Ok(e)) if e.get_code() == Error::Stopped as u32)
    };
    assert!(stopped(&w));
    let next = w.unused();
    w.try_credit(&next, &user, UNITS).unwrap().unwrap();
    w.wait(STOP_LENGTH - 1);
    assert!(stopped(&w));
    w.wait(1);
    w.gateway.withdraw(&user, &salt, &20_000, &payee, &MAX);

    assert_eq!(
        code(w.gateway.try_stop_withdrawals(&first)),
        Error::StoppedRecently as u32
    );
    w.gateway.stop_withdrawals(&second);
    w.gateway.resume_withdrawals();
    let salt = w.unused();
    w.gateway.withdraw(&user, &salt, &20_000, &payee, &MAX);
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
    let bad: [fn(&mut Config, &mut Fees); 12] = [
        |c, _| c.minimum = c.fee_ceiling,
        |c, _| c.maximum = c.minimum - 1,
        |_, f| f.min_in = 0,
        |_, f| f.min_out = 0,
        |c, f| f.min_in = c.fee_ceiling + 1,
        |c, f| f.min_out = c.fee_ceiling + 1,
        |c, _| c.fee_delay = 0,
        |c, _| c.fee_ppm = -1,
        |c, _| c.fee_ppm = 1_000_000,
        |c, _| c.stop_pause = c.stop_length,
        |c, _| c.cosigners = c.operators.clone(),
        |c, _| c.vault = BytesN::from_array(c.vault.env(), &[0xff; 32]),
    ];
    for change in bad {
        let env = env();
        let (mut cfg, mut fees) = (config(&env), fees());
        change(&mut cfg, &mut fees);
        let at = Address::generate(&env);
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            env.register_at(&at, Gateway, (cfg, fees));
        }));
        assert!(made.is_err());
    }
    let env = env();
    env.register(Gateway, (config(&env), fees()));
}

/// The amount and the memo of the only transfer in the events of the last call, which has to be to `to`.
fn transferred(w: &World, to: &Address) -> (i128, Option<u64>) {
    use soroban_sdk::xdr::{ContractEventBody, ScVal};
    let text = |s: &str| ScVal::Symbol(s.try_into().unwrap());
    let events = w.env.events().all().filter_by_contract(&w.token.address);
    let transfers: std::vec::Vec<_> = events
        .events()
        .iter()
        .map(|e| {
            let ContractEventBody::V0(body) = &e.body;
            body
        })
        .filter(|body| body.topics[0] == text("transfer"))
        .collect();
    assert_eq!(transfers.len(), 1);
    assert_eq!(transfers[0].topics[2], ScVal::from(to));
    let ScVal::Map(Some(fields)) = &transfers[0].data else {
        panic!("no memo in this event")
    };
    let field = |name| &fields.iter().find(|f| f.key == text(name)).unwrap().val;
    let (ScVal::I128(amount), ScVal::U64(memo)) = (field("amount"), field("to_muxed_id")) else {
        panic!("not a number")
    };
    (i128::from(amount), Some(*memo))
}

#[test]
fn a_memo_is_in_the_event_of_the_token() {
    let mut w = World::new();
    let exchange = w.exchange();
    let issued = w.issuer.state().issued;
    for (n, memo) in [0, 7, u64::MAX].into_iter().enumerate() {
        let id = w.unused();
        let seen = w.seen_with(&id, &exchange, memo, UNITS);
        w.try_credit_with(&id, &exchange, Some(memo), UNITS, &seen)
            .unwrap()
            .unwrap();
        assert_eq!(
            transferred(&w, &exchange),
            (UNITS - fee_of(UNITS), Some(memo))
        );
        let event = Credited {
            to: exchange.clone(),
            id: id.clone(),
            memo: Some(memo),
            units: UNITS,
            fee: fee_of(UNITS),
        };
        let ours = w.env.events().all().filter_by_contract(&w.gateway.address);
        assert_eq!(ours, std::vec![event.to_xdr(&w.env, &w.gateway.address)]);
        assert!(w.gateway.credited(&id));
        let times = i128::try_from(n).unwrap() + 1;
        assert_eq!(w.token.balance(&exchange), times * (UNITS - fee_of(UNITS)));
        assert_eq!(w.token.balance(&w.gateway.address), times * fee_of(UNITS));
        assert_eq!(w.issuer.state().issued, issued + times * UNITS);
        // The issuer's error.
        let again = w.try_credit_with(&id, &exchange, Some(memo), UNITS, &seen);
        assert_eq!(code(again), 201);
    }
}

/// Signatures for one kind of deposit are worth nothing for the other, or they would create the tokens twice.
#[test]
fn a_memo_cannot_be_added_removed_or_changed() {
    let mut w = World::new();
    let exchange = w.exchange();
    let (id, plain_id) = (w.unused(), w.unused());
    let seen = w.seen_with(&id, &exchange, 7, UNITS);
    let hidden = seen.source.id.clone();
    let plain = w.seen(&plain_id, &exchange, UNITS);
    let before = w.issuer.state().issued;
    let attack = |w: &World| {
        refused(w.try_credit_with(&id, &exchange, None, UNITS, &seen));
        refused(w.try_credit_with(&hidden, &exchange, None, UNITS, &seen));
        refused(w.try_credit_with(&id, &exchange, Some(8), UNITS, &seen));
        refused(w.try_credit_with(&hidden, &exchange, Some(7), UNITS, &seen));
        refused(w.try_credit_with(&plain_id, &exchange, Some(7), UNITS, &plain));
        refused(w.try_credit_with(&plain_id, &exchange, Some(0), UNITS, &plain));
    };
    attack(&w);
    assert_eq!(w.issuer.state().issued, before);
    w.try_credit_with(&id, &exchange, Some(7), UNITS, &seen)
        .unwrap()
        .unwrap();
    w.try_credit_with(&plain_id, &exchange, None, UNITS, &plain)
        .unwrap()
        .unwrap();
    attack(&w);
    assert_eq!(w.issuer.state().issued, before + 2 * UNITS);
}

#[test]
fn a_contract_gets_no_memo() {
    let mut w = World::new();
    let (user, id) = (w.user(), w.unused());
    let seen = w.seen_with(&id, &user, 7, UNITS);
    let r = w.try_credit_with(&id, &user, Some(7), UNITS, &seen);
    assert_eq!(code(r), Error::MemoNotAllowed as u32);
}

/// The same bytes as the guardians off chain.
#[test]
fn the_vectors_are_what_the_registry_checks() {
    use soroban_sdk::{testutils::Ledger, xdr::FromXdr};
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("../../../../crates/chains/vectors/vault.json")).unwrap();
    let w = World::new();
    let bytes = |v: &serde_json::Value| hex::decode(v.as_str().unwrap()).unwrap();
    let word = |v| BytesN::from_array(&w.env, &bytes(v).try_into().unwrap());
    let address = |scaddress: &[u8]| {
        // SCV_ADDRESS goes in front.
        let xdr = [&[0, 0, 0, 18], scaddress].concat();
        Address::from_xdr(&w.env, &Bytes::from_slice(&w.env, &xdr)).unwrap()
    };
    for case in vectors["cases"].as_array().unwrap() {
        w.env
            .ledger()
            .set_network_id(word(&case["stellar_network"]).to_array());
        let credits = case["credits"].as_array().unwrap();
        assert_eq!(credits.len(), 2);
        for credit in credits {
            let registry = address(&[&[0, 0, 0, 1], &bytes(&credit["registry"])[..]].concat());
            if !registry.exists() {
                let config = guardian_registry::Config {
                    council: Address::generate(&w.env),
                    max_validity: 1,
                    recovery_delay: 1,
                };
                let keys = vec![&w.env, BytesN::from_array(&w.env, &[1; 32])];
                w.env.register_at(
                    &registry,
                    guardian_registry::GuardianRegistry,
                    (config, keys, 1u32),
                );
            }
            let id = word(&credit["id"]);
            // What the gateway makes of id and memo.
            let (source_id, index) = match credit["memo"].as_str() {
                Some(memo) => (memo_id(&w.env, &id, memo.parse().unwrap()), 1),
                None => (id, 0),
            };
            assert_eq!(source_id, word(&credit["source_id"]));
            assert_eq!(credit["source_index"], index);
            let transfer = guardian_registry::Transfer {
                source: guardian_registry::SourceEvent {
                    network: word(&case["network"]),
                    emitter: word(&case["vault"]),
                    id: source_id,
                    index,
                },
                asset: word(&case["asset"]),
                amount: credit["units"].as_u64().unwrap().into(),
                recipient: address(&bytes(&credit["recipient"])),
                guardian_set: 1,
                expiry: credit["expiry"].as_u64().unwrap(),
            };
            let registry = guardian_registry::GuardianRegistryClient::new(&w.env, &registry);
            assert_eq!(registry.digest(&transfer), word(&credit["digest"]));
        }
    }
}

#[test]
fn a_higher_fee_waits_and_a_lower_one_does_not() {
    let mut w = World::new();
    let user = w.funded(UNITS);
    let payee = w.payee();
    let fee_now = |w: &mut World, units: i128| {
        let salt = w.unused();
        let id = w.gateway.withdraw(&user, &salt, &units, &payee, &MAX);
        w.gateway.withdrawal(&id).unwrap().fee
    };
    w.gateway.set_fees(&500, &3_000);
    let plan = FeePlan {
        current: Fees {
            min_in: 500,
            min_out: FEE_MIN,
        },
        next: Fees {
            min_in: 500,
            min_out: 3_000,
        },
        from: START + FEE_DELAY,
    };
    let event = FeesSet {
        current: plan.current.clone(),
        next: plan.next.clone(),
        from: plan.from,
    };
    let ours = w.env.events().all().filter_by_contract(&w.gateway.address);
    assert_eq!(ours, std::vec![event.to_xdr(&w.env, &w.gateway.address)]);
    assert_eq!(w.gateway.fees(), plan);
    let id = w.unused();
    let had = w.token.balance(&user);
    w.try_credit(&id, &user, 20_000).unwrap().unwrap();
    assert_eq!(w.token.balance(&user), had + 20_000 - 500);
    w.wait(FEE_DELAY - 1);
    assert_eq!(fee_now(&mut w, 20_000), FEE_MIN);
    w.wait(1);
    assert_eq!(fee_now(&mut w, 20_000), 3_000);
    assert_eq!(w.gateway.fees().from, 0);
    // Raising both only counts together with the delay, for what arrives as well.
    w.gateway.set_fees(&FEE_CEILING, &FEE_CEILING);
    let id = w.unused();
    let had = w.token.balance(&user);
    w.try_credit(&id, &user, 20_000).unwrap().unwrap();
    assert_eq!(w.token.balance(&user), had + 20_000 - 500);
}

#[test]
fn the_owner_says_how_much_fee_is_too_much() {
    let mut w = World::new();
    let user = w.funded(UNITS);
    let (salt, payee) = (w.unused(), w.payee());
    let units = 2_000_000;
    let max_fee = fee_of(units) - 1;
    let r = w
        .gateway
        .try_withdraw(&user, &salt, &units, &payee, &max_fee);
    assert_eq!(code(r), Error::FeeTooHigh as u32);
    w.gateway
        .withdraw(&user, &salt, &units, &payee, &fee_of(units));
}

#[test]
fn only_the_council_sets_fees_and_only_within_the_ceiling() {
    let w = World::new();
    for (min_in, min_out) in [
        (0, 1),
        (1, 0),
        (-1, 1),
        (FEE_CEILING + 1, 1),
        (1, FEE_CEILING + 1),
    ] {
        let r = w.gateway.try_set_fees(&min_in, &min_out);
        assert_eq!(code(r), Error::BadFees as u32);
    }
    let cfg = w.gateway.config();
    let invoke = MockAuthInvoke {
        contract: &w.gateway.address,
        fn_name: "set_fees",
        args: (1i128, 1i128).into_val(&w.env),
        sub_invokes: &[],
    };
    let by = |address| MockAuth {
        address,
        invoke: &invoke,
    };
    let watcher = cfg.watchers.get_unchecked(0);
    for other in [&cfg.treasury, &watcher] {
        let r = w.gateway.mock_auths(&[by(other)]).try_set_fees(&1, &1);
        assert!(r.is_err());
    }
    w.gateway.mock_auths(&[by(&cfg.council)]).set_fees(&1, &1);
}
