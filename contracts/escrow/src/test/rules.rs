use super::world::*;
use crate::*;
use soroban_sdk::testutils::{Address as _, Events, Ledger, MockAuth, MockAuthInvoke};
use soroban_sdk::{
    Bytes, ContractExecutable, Event, IntoVal, TryFromVal, Val, Vec as SVec, vec, xdr,
};

const UNITS: i128 = 5_000_000;

fn refused<T>(r: Tried<T>) {
    assert!(r.is_err(), "the call went through");
}

#[test]
fn a_lock_keeps_the_units_and_announces_them() {
    let mut w = World::new();
    let owner = w.funded(UNITS);
    let (salt, payee) = (w.unused(), w.payee());
    let sent = UNITS - fee_of(UNITS);
    let id = w.escrow.lock(&owner, &salt, &UNITS, &payee, &fee_of(UNITS));
    // What the contract on Thruput looks for in a proof, field by field. It cannot be changed there either.
    let ours = w.env.events().all().filter_by_contract(&w.escrow.address);
    let text = |s: &str| xdr::ScVal::Symbol(s.try_into().unwrap());
    let bytes = |b: &BytesN<32>| xdr::ScVal::Bytes(b.to_array().to_vec().try_into().unwrap());
    let body = xdr::ContractEventBody::V0(xdr::ContractEventV0 {
        topics: [text("locked")].try_into().unwrap(),
        data: xdr::ScVal::Map(Some(
            xdr::ScMap::sorted_from([
                (text("id"), bytes(&id)),
                (text("recipient"), bytes(&payee)),
                (
                    text("units"),
                    xdr::ScVal::I128(xdr::Int128Parts {
                        hi: 0,
                        lo: sent.try_into().unwrap(),
                    }),
                ),
            ])
            .unwrap(),
        )),
    });
    assert_eq!(ours.events().len(), 1);
    assert_eq!(ours.events()[0].body, body);

    assert_eq!(id, w.escrow.lock_id(&owner, &salt));
    let record = Lock {
        owner: owner.clone(),
        units: sent,
        fee: fee_of(UNITS),
        recipient: payee.clone(),
        at: START,
    };
    assert_eq!(w.escrow.locked(&id), Some(record));
    assert_eq!(w.escrow.state().locked, sent);
    assert_eq!(w.token.balance(&owner), 0);
    assert_eq!(w.token.balance(&w.escrow.address), UNITS);
    let again = w.escrow.try_lock(&owner, &salt, &UNITS, &payee, &UNITS);
    assert_eq!(code(again), Error::AlreadyLocked as u32);
}

#[test]
fn locks_that_make_no_sense_are_refused() {
    let mut w = World::new();
    let owner = w.funded(50_000_000);
    let (salt, payee) = (w.unused(), w.payee());
    let try_of =
        |units: i128, to: &BytesN<32>| code(w.escrow.try_lock(&owner, &salt, &units, to, &MAX));
    for units in [-1, 0, MIN + FEE_MIN - 1] {
        assert_eq!(try_of(units, &payee), Error::AmountTooSmall as u32);
    }
    assert_eq!(
        try_of(MAX + MAX / 999 + 2, &payee),
        Error::AmountTooLarge as u32
    );
    for to in [nobody(&w.env), w.escrow.config().thruput] {
        assert_eq!(try_of(UNITS, &to), Error::BadRecipient as u32);
    }
    let max_fee = fee_of(UNITS) - 1;
    let r = w.escrow.try_lock(&owner, &salt, &UNITS, &payee, &max_fee);
    assert_eq!(code(r), Error::FeeTooHigh as u32);
    w.escrow
        .lock(&owner, &salt, &(MIN + FEE_MIN), &payee, &FEE_MIN);
}

#[test]
fn no_more_is_locked_than_can_be_made_on_thruput() {
    let env = env();
    let token = env.register_stellar_asset_contract_v2(Address::generate(&env));
    let mut w = World::having(env, token.address(), |c| c.ceiling = 3 * MAX);
    for _ in 0..3 {
        w.lock(MAX);
    }
    // The fees are here too and take no room: what is locked is the ceiling to the unit.
    assert_eq!(w.escrow.state().locked, 3 * MAX);
    assert!(w.token.balance(&w.escrow.address) > 3 * MAX);
    let paid = MIN + FEE_MIN;
    let (owner, salt, payee) = (w.funded(paid), w.unused(), w.payee());
    let full = w.escrow.try_lock(&owner, &salt, &paid, &payee, &paid);
    assert_eq!(code(full), Error::TooMuch as u32);
    assert_eq!(w.token.balance(&owner), paid);
    // A release makes room for all of its units, also for those that stay as its fee.
    let (user, id) = (w.user(), w.unused());
    w.try_release(&id, &user, MIN).unwrap().unwrap();
    w.escrow.lock(&owner, &salt, &paid, &payee, &paid);
    assert_eq!(w.escrow.state().locked, 3 * MAX);
}

#[test]
fn only_the_owner_can_lock_and_only_what_is_there() {
    let mut w = World::new();
    let owner = w.funded(UNITS);
    let (salt, payee) = (w.unused(), w.payee());
    refused(w.escrow.try_lock(&owner, &salt, &(UNITS + 1), &payee, &MAX));
    w.env.set_auths(&[]);
    refused(w.escrow.try_lock(&owner, &salt, &UNITS, &payee, &MAX));
}

#[test]
fn a_quorum_of_both_groups_releases_once() {
    let mut w = World::new();
    w.lock(UNITS);
    let locked = w.escrow.state().locked;
    let had = w.token.balance(&w.escrow.address);
    let (user, id) = (w.user(), w.unused());
    assert!(!w.escrow.released(&id));
    w.try_release(&id, &user, 2_000_000).unwrap().unwrap();
    let event = Released {
        to: user.clone(),
        id: id.clone(),
        units: 2_000_000,
        fee: fee_of(2_000_000),
    };
    let ours = w.env.events().all().filter_by_contract(&w.escrow.address);
    assert_eq!(ours, std::vec![event.to_xdr(&w.env, &w.escrow.address)]);
    let paid = 2_000_000 - fee_of(2_000_000);
    assert!(w.escrow.released(&id));
    assert_eq!(w.token.balance(&user), paid);
    assert_eq!(w.token.balance(&w.escrow.address), had - paid);
    assert_eq!(w.escrow.state().locked, locked - 2_000_000);
    let again = w.try_release(&id, &user, 2_000_000);
    assert_eq!(code(again), Error::AlreadyReleased as u32);
}

#[test]
fn either_group_alone_releases_nothing() {
    let mut w = World::new();
    w.lock(UNITS);
    let (user, id) = (w.user(), w.unused());
    let seen = w.seen(&id, &user, 20_000);
    let (operators, cosigners) = (w.operators.attest(&seen), w.cosigners.attest(&seen));
    let try_with = |a: &Attestation, b: &Attestation| {
        refused(w.escrow.try_release(&id, &user, &20_000, a, b));
    };
    try_with(&operators, &operators);
    try_with(&cosigners, &cosigners);
    try_with(&cosigners, &operators);
    let few = w.operators.signed_by(&seen, &w.operators.keys[..4]);
    try_with(&few, &cosigners);
    let few = w.cosigners.signed_by(&seen, &w.cosigners.keys[..1]);
    try_with(&operators, &few);
    let borrowed = w.cosigners.signed_by(&seen, &w.operators.keys[..2]);
    try_with(&operators, &borrowed);
    assert!(!w.escrow.released(&id));
    w.escrow
        .release(&id, &user, &20_000, &operators, &cosigners);
}

#[test]
fn what_was_attested_cannot_be_changed() {
    let mut w = World::new();
    w.lock(UNITS);
    let (user, id, other) = (w.user(), w.unused(), w.unused());
    let seen = w.seen(&id, &user, 20_000);
    refused(w.try_release_as(&id, &user, 20_001, &seen));
    refused(w.try_release_as(&id, &w.user(), 20_000, &seen));
    refused(w.try_release_as(&other, &user, 20_000, &seen));
    // Another contract on Thruput, Thruput after a reset, another asset, another kind of event.
    let changes: [fn(&mut guardian_registry::Transfer, BytesN<32>); 4] = [
        |t, other| t.source.emitter = other,
        |t, other| t.source.network = other,
        |t, other| t.asset = other,
        |t, _| t.source.index = 1,
    ];
    for change in changes {
        let mut changed = seen.clone();
        change(&mut changed, other.clone());
        refused(w.try_release_as(&id, &user, 20_000, &changed));
    }
    w.try_release_as(&id, &user, 20_000, &seen)
        .unwrap()
        .unwrap();
}

#[test]
fn releases_that_make_no_sense_are_refused() {
    let mut w = World::new();
    w.lock(UNITS);
    let (user, id) = (w.user(), w.unused());
    for units in [-20_000, 0, FEE_MIN] {
        let r = w.try_release(&id, &user, units);
        assert_eq!(code(r), Error::AmountTooSmall as u32);
    }
    let cfg = w.escrow.config();
    for to in [
        w.escrow.address.clone(),
        cfg.token,
        cfg.operators,
        cfg.cosigners,
        Address::generate(&w.env),
    ] {
        let r = w.try_release(&id, &to, 20_000);
        assert_eq!(code(r), Error::BadRecipient as u32);
    }
}

/// Even if both quorums sign anything, and even if there are fees to take.
#[test]
fn it_never_pays_more_than_it_took_in() {
    let mut w = World::new();
    w.lock(UNITS);
    let locked = w.escrow.state().locked;
    assert!(w.token.balance(&w.escrow.address) > locked);
    let (user, id) = (w.user(), w.unused());
    let r = w.try_release(&id, &user, locked + 1);
    assert_eq!(code(r), Error::NotHeld as u32);
    w.try_release(&id, &user, locked).unwrap().unwrap();
    assert_eq!(w.escrow.state().locked, 0);
    assert_eq!(w.escrow.available(), 0);
    let id = w.unused();
    let r = w.try_release(&id, &user, FEE_MIN + 1);
    assert_eq!(code(r), Error::NotHeld as u32);
}

#[test]
fn releases_are_limited_and_the_limit_comes_back() {
    let mut w = World::new();
    for _ in 0..4 {
        w.lock(MAX);
    }
    let user = w.user();
    let (first, second) = (w.unused(), w.unused());
    assert_eq!(w.escrow.available(), BURST);
    let r = w.try_release(&first, &user, BURST + 1);
    assert_eq!(code(r), Error::TooFast as u32);
    w.try_release(&first, &user, BURST).unwrap().unwrap();
    assert_eq!(w.escrow.available(), 0);
    // A hundred units come back per second.
    w.wait(200);
    assert_eq!(w.escrow.available(), 20_000);
    let r = w.try_release(&second, &user, 20_001);
    assert_eq!(code(r), Error::TooFast as u32);
    w.try_release(&second, &user, 20_000).unwrap().unwrap();
    // It never grows above the burst, and a lock does not fill it.
    w.lock(MAX);
    assert_eq!(w.escrow.available(), 0);
    w.wait(100 * 86_400);
    assert_eq!(w.escrow.available(), BURST);
}

#[test]
fn only_the_fees_go_to_the_treasury() {
    let mut w = World::new();
    assert_eq!(code(w.escrow.try_collect()), Error::NothingToDo as u32);
    w.lock(UNITS);
    let locked = w.escrow.state().locked;
    let fees = w.token.balance(&w.escrow.address) - locked;
    w.env.set_auths(&[]);
    w.escrow.collect();
    let treasury = w.escrow.config().treasury;
    assert_eq!(w.token.balance(&treasury), fees);
    assert_eq!(w.token.balance(&w.escrow.address), locked);
    assert_eq!(code(w.escrow.try_collect()), Error::NothingToDo as u32);
}

#[test]
fn a_stop_closes_one_direction_until_it_ends() {
    let mut w = World::new();
    w.lock(UNITS);
    let watchers = w.escrow.config().watchers;
    let (first, second) = (watchers.get_unchecked(0), watchers.get_unchecked(1));
    let (user, owner, payee) = (w.user(), w.funded(UNITS), w.payee());
    let stopped = Error::Stopped as u32;
    let not_a_watcher = Error::NotAWatcher as u32;
    assert_eq!(code(w.escrow.try_stop_locks(&user)), not_a_watcher);
    assert_eq!(code(w.escrow.try_stop_releases(&user)), not_a_watcher);

    w.escrow.stop_locks(&first);
    w.wait(STOP_PAUSE);
    let salt = w.unused();
    let r = w.escrow.try_lock(&owner, &salt, &20_000, &payee, &MAX);
    assert_eq!(code(r), stopped);
    let id = w.unused();
    w.try_release(&id, &user, 20_000).unwrap().unwrap();
    w.escrow.resume_locks();
    w.escrow.lock(&owner, &salt, &20_000, &payee, &MAX);

    w.escrow.stop_releases(&first);
    let salt = w.unused();
    w.escrow.lock(&owner, &salt, &20_000, &payee, &MAX);
    let id = w.unused();
    assert_eq!(code(w.try_release(&id, &user, 20_000)), stopped);
    w.wait(STOP_LENGTH - 1);
    assert_eq!(code(w.try_release(&id, &user, 20_000)), stopped);
    w.wait(1);
    w.try_release(&id, &user, 20_000).unwrap().unwrap();

    let r = w.escrow.try_stop_releases(&first);
    assert_eq!(code(r), Error::StoppedRecently as u32);
    w.escrow.stop_releases(&second);
    w.escrow.resume_releases();
    let id = w.unused();
    w.try_release(&id, &user, 20_000).unwrap().unwrap();
    w.wait(STOP_PAUSE);
    w.escrow.stop_releases(&first);
}

#[test]
fn only_the_council_governs() {
    let w = World::new();
    let cfg = w.escrow.config();
    let (stolen, stays) = (cfg.watchers.get_unchecked(0), cfg.watchers.get_unchecked(1));
    w.escrow.stop_releases(&stays);
    let new = w.user();
    let named = vec![&w.env, new.clone(), stays.clone()];
    let calls: [(&str, SVec<Val>); 4] = [
        ("resume_locks", ().into_val(&w.env)),
        ("resume_releases", ().into_val(&w.env)),
        ("set_fees", (1i128, 1i128).into_val(&w.env)),
        ("appoint", (named.clone(),).into_val(&w.env)),
    ];
    for (fn_name, args) in calls {
        let invoke = MockAuthInvoke {
            contract: &w.escrow.address,
            fn_name,
            args: args.clone(),
            sub_invokes: &[],
        };
        let works_for = |address| {
            w.env.mock_auths(&[MockAuth {
                address,
                invoke: &invoke,
            }]);
            let name = soroban_sdk::Symbol::new(&w.env, fn_name);
            w.env
                .try_invoke_contract::<(), soroban_sdk::Error>(
                    &w.escrow.address,
                    &name,
                    args.clone(),
                )
                .is_ok()
        };
        for other in [&stolen, &cfg.treasury] {
            assert!(!works_for(other), "{fn_name}");
        }
        assert!(works_for(&cfg.council), "{fn_name}");
    }

    w.env.mock_all_auths();
    let r = w.escrow.try_stop_locks(&stolen);
    assert_eq!(code(r), Error::NotAWatcher as u32);
    // Who stays does not get another stop by that, who is new can use theirs.
    let r = w.escrow.try_stop_releases(&stays);
    assert_eq!(code(r), Error::StoppedRecently as u32);
    w.escrow.stop_releases(&new);
    let now = w.escrow.config();
    assert_eq!((now.council, now.thruput), (cfg.council, cfg.thruput));
}

#[test]
fn a_higher_fee_waits_and_a_lower_one_does_not() {
    let mut w = World::new();
    w.lock(UNITS);
    for (min_in, min_out) in [(0, 1), (1, 0), (FEE_CEILING + 1, 1), (1, FEE_CEILING + 1)] {
        let r = w.escrow.try_set_fees(&min_in, &min_out);
        assert_eq!(code(r), Error::BadFees as u32);
    }
    let (user, owner, payee) = (w.user(), w.funded(UNITS), w.payee());
    w.escrow.set_fees(&3_000, &500);
    let plan = w.escrow.fees();
    assert_eq!((plan.current.min_in, plan.current.min_out), (FEE_MIN, 500));
    assert_eq!((plan.next.min_in, plan.from), (3_000, START + FEE_DELAY));
    let salt = w.unused();
    let id = w.escrow.lock(&owner, &salt, &20_000, &payee, &500);
    assert_eq!(w.escrow.locked(&id).unwrap().fee, 500);
    w.wait(FEE_DELAY - 1);
    let id = w.unused();
    w.try_release(&id, &user, 20_000).unwrap().unwrap();
    assert_eq!(w.token.balance(&user), 19_000);
    w.wait(1);
    let id = w.unused();
    w.try_release(&id, &user, 20_000).unwrap().unwrap();
    assert_eq!(w.token.balance(&user), 19_000 + 17_000);
}

#[test]
fn settings_that_break_a_rule_are_refused() {
    let bad: [fn(&mut Config, &mut Fees); 15] = [
        |c, _| c.minimum = c.fee_ceiling,
        |c, _| c.maximum = c.minimum - 1,
        |c, _| c.burst = c.maximum - 1,
        |c, _| c.ceiling = c.burst - 1,
        |c, _| c.per_day = 0,
        |_, f| f.min_in = 0,
        |_, f| f.min_out = 0,
        |c, f| f.min_in = c.fee_ceiling + 1,
        |c, f| f.min_out = c.fee_ceiling + 1,
        |c, _| c.fee_delay = 0,
        |c, _| c.fee_ppm = -1,
        |c, _| c.fee_ppm = 1_000_000,
        |c, _| c.stop_pause = c.stop_length,
        |c, _| c.cosigners = c.operators.clone(),
        |c, _| c.thruput = BytesN::from_array(c.thruput.env(), &[0; 32]),
    ];
    for change in bad {
        let env = env();
        let (mut cfg, mut fees) = (config(&env), fees());
        change(&mut cfg, &mut fees);
        let at = Address::generate(&env);
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            env.register_at(&at, Escrow, (cfg, fees));
        }));
        assert!(made.is_err());
    }
    let env = env();
    env.register(Escrow, (config(&env), fees()));
}

/// The first asset is XLM, which accounts hold without a trust line.
#[test]
fn it_works_with_the_native_coin() {
    let env = env();
    let create = xdr::HostFunction::CreateContract(xdr::CreateContractArgs {
        contract_id_preimage: xdr::ContractIdPreimage::Asset(xdr::Asset::Native),
        executable: xdr::ContractExecutable::StellarAsset,
    });
    let made = env.host().invoke_function(create).unwrap();
    let token = Address::try_from_val(&env, &made).unwrap();
    let owner = account(&env, [9; 32]);
    let mut w = World::with(env, token);
    let had = w.token.balance(&owner);
    let (salt, payee) = (w.unused(), w.payee());
    w.escrow.lock(&owner, &salt, &UNITS, &payee, &MAX);
    assert_eq!(w.token.balance(&owner), had - UNITS);
    let id = w.unused();
    w.try_release(&id, &owner, 20_000).unwrap().unwrap();
    assert_eq!(w.token.balance(&owner), had - UNITS + 19_000);
}

/// A WebAssembly module whose constructor takes one argument and does nothing.
const ANY_CONTRACT: &[u8] = &[
    0, b'a', b's', b'm', 1, 0, 0, 0, // magic and version
    1, 6, 1, 0x60, 1, 0x7e, 1, 0x7e, // one type: i64 to i64
    3, 2, 1, 0, // one function of it
    7, 17, 1, 13, b'_', b'_', b'c', b'o', b'n', b's', b't', b'r', b'u', b'c', b't', b'o', b'r', 0,
    0, // its name
    10, 6, 1, 4, 0, 0x42, 2, 0x0b, // it returns the value for nothing
    0, 30, 17, b'c', b'o', b'n', b't', b'r', b'a', b'c', b't', b'e', b'n', b'v', b'm', b'e', b't',
    b'a', b'v', b'0', 0, 0, 0, 0, 0, 0, 0, 23, 0, 0, 0, 0, // for protocol 23
];

/// Each of the two contracts has the other's address for good, and nobody is trusted to fill one in later. That works
/// because the address of a contract on Stellar is known before its settings are.
#[test]
fn the_address_is_known_before_the_settings() {
    let places: std::vec::Vec<_> = [1u32, 2]
        .into_iter()
        .map(|setting| {
            let env = env();
            env.ledger().set_network_id([5; 32]);
            let creator = Address::from_str(
                &env,
                "CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD2KM",
            );
            env.register_at(&creator, Wallet, ());
            let wasm = env
                .deployer()
                .upload_contract_wasm(Bytes::from_slice(&env, ANY_CONTRACT));
            let salt = BytesN::from_array(&env, &[3; 32]);
            let deployer = env.deployer().with_address(creator, salt);
            let before = deployer.deployed_address();
            let made = deployer.deploy_contract(ContractExecutable::Wasm(wasm), (setting,));
            assert_eq!(made, before);
            xdr::ScAddress::from(&made)
        })
        .collect();
    assert_eq!(places[0], places[1]);
}
