//! What creates tokens, what destroys them, and what does neither.
#![allow(clippy::unwrap_used)]

use thruput_erc20_if::{ERC20Client, ERC20Error, MintEvent};
use thruput_erc20_metadata_if::ERC20MetadataClient;
use thruput_sdk::*;
use toketoke_stellar_proof::results::Walk;
use toketoke_stellar_proof::xdr::Reader;
use toketoke_thruput_bridge::{
    ACCOUNT, BridgeClient, Burn, Burned, CONTRACT, Error, KEPT, Minted, Settings, StellarAddress,
};
use toketoke_thruput_tests::stellar::{
    self, ESCROW, event, failed, lock, outcome, results, succeeded,
};
use toketoke_thruput_tests::{DAY, Locked, World, XLM, bridge_settings, client_settings, who};

fn mint(world: &World, name: &str, locked: &Locked, index: u32) -> TransactResult {
    let (bridge, locked) = (world.bridge(), locked.clone());
    world.run(name, move || locked.mint(&bridge, index))
}

#[track_caller]
fn refused(result: &TransactResult, error: Error) {
    assert_eq!(
        format!("{:?}", result.assert_abort_as::<Error>()),
        format!("{error:?}")
    );
}

fn supply(world: &World) -> i128 {
    let token = ERC20Client::new(&world.bridge);
    world.view(move || token.total_supply())
}

fn available(world: &World) -> i128 {
    let bridge = world.bridge();
    world.view(move || bridge.available())
}

/// A world in which `name` has this much.
fn rich(name: &str, units: i128) -> World {
    let world = World::new();
    mint(
        &world,
        "anybody",
        &Locked::one(&world, 10, 1, who(name), units),
        0,
    )
    .assert_success();
    world.pass(DAY);
    world
}

#[test]
fn a_lock_is_paid_to_its_recipient() {
    let world = World::new();
    let locked = Locked::one(&world, 10, 1, who("alice"), 5 * XLM);
    let result = mint(&world, "anybody", &locked, 0);
    result.assert_success();
    // Two of the coin for what the test allows, one for what the bridge takes, and two of the bridge.
    result.assert_event_count(5);
    result.assert_emitted(&world.bridge, |e: &TypedEvent<MintEvent>| {
        *e.topic(1).unwrap() == *who("alice") && e.payload().amount == 5 * XLM
    });
    result.assert_emitted(&world.bridge, |e: &TypedEvent<Minted>| {
        *e.topic(1).unwrap() == [1; 32]
            && *e.topic(2).unwrap() == *who("alice")
            && e.payload().units == 5 * XLM
    });
    world.pass(0);
    assert_eq!(world.balance(who("alice")), 5 * XLM);
    assert_eq!(world.balance(who("anybody")), 0);
    assert_eq!(supply(&world), 5 * XLM);
    let bridge = world.bridge();
    assert!(world.view(move || bridge.paid(&[1; 32])));
    let bridge = world.bridge();
    assert!(!world.view(move || bridge.paid(&[2; 32])));
}

#[test]
fn a_proof_works_once() {
    let world = World::new();
    let locked = Locked::one(&world, 10, 1, who("alice"), 5 * XLM);
    mint(&world, "anybody", &locked, 0).assert_success();
    world.pass(0);
    refused(&mint(&world, "anybody", &locked, 0), Error::AlreadyPaid);
    world.pass(100 * DAY);
    refused(&mint(&world, "another", &locked, 0), Error::AlreadyPaid);
    assert_eq!(supply(&world), 5 * XLM);
}

/// Both transactions read the state before the block, where nothing was paid. Without exclusive writes both are included
/// and the lock is paid twice.
#[test]
fn a_proof_works_once_in_a_block_too() {
    let world = World::new();
    let locked = Locked::one(&world, 10, 1, who("alice"), 5 * XLM);
    mint(&world, "anybody", &locked, 0).assert_success();
    mint(&world, "another", &locked, 0).assert_commit_failed_nondeterministically();
    world.pass(0);
    assert_eq!(world.balance(who("alice")), 5 * XLM);
    assert_eq!(supply(&world), 5 * XLM);
    refused(&mint(&world, "another", &locked, 0), Error::AlreadyPaid);
}

/// One by one, so that each knows what is left of the limit. Who is not included can try again.
#[test]
fn two_mints_in_a_block_cannot_exceed_the_limit() {
    let world = World::new();
    let first = Locked::one(&world, 10, 1, who("alice"), 600 * XLM);
    let second = Locked::one(&world, 11, 2, who("bob"), 600 * XLM);
    mint(&world, "anybody", &first, 0).assert_success();
    mint(&world, "another", &second, 0).assert_commit_failed_nondeterministically();
    world.pass(0);
    refused(&mint(&world, "another", &second, 0), Error::TooFast);
    world.pass(DAY);
    mint(&world, "another", &second, 0).assert_success();
}

#[test]
fn every_lock_of_a_transaction_is_paid() {
    let world = World::new();
    let noise = event([1; 32], "transfer", stellar_xdr::ScVal::Void);
    let locked = Locked::new(
        10,
        &[
            noise.clone(),
            lock(ESCROW, [1; 32], *who("alice"), 5 * XLM),
            noise,
            lock(ESCROW, [2; 32], *who("alice"), 5 * XLM),
            lock([7; 32], [3; 32], *who("alice"), 5 * XLM),
        ],
    );
    world.know(10, &locked.results);
    for index in [0, 2, 4, 5] {
        refused(&mint(&world, "anybody", &locked, index), Error::Malformed);
    }
    for index in [3, 1] {
        mint(&world, "anybody", &locked, index).assert_success();
        world.pass(0);
        refused(&mint(&world, "anybody", &locked, index), Error::AlreadyPaid);
    }
    assert_eq!(supply(&world), 10 * XLM);
}

#[test]
fn another_contract_can_lock_nothing() {
    let world = World::new();
    let locked = Locked::new(10, &[lock([7; 32], [1; 32], *who("alice"), 5 * XLM)]);
    world.know(10, &locked.results);
    refused(&mint(&world, "anybody", &locked, 0), Error::Malformed);
}

#[test]
fn a_failed_transaction_locked_nothing() {
    let world = World::new();
    let outcome = outcome(&[lock(ESCROW, [1; 32], *who("alice"), 5 * XLM)]);
    let results = results(&[failed([1; 32], &outcome)]);
    world.know(10, &results);
    let mut locked = Locked {
        sequence: 10,
        transaction: [1; 32],
        results,
        outcome,
    };
    refused(&mint(&world, "anybody", &locked, 0), Error::Failed);
    locked.transaction = [2; 32];
    refused(&mint(&world, "anybody", &locked, 0), Error::NotThere);
}

#[test]
fn nothing_can_be_changed_on_the_way() {
    let world = World::new();
    let good = Locked::one(&world, 10, 1, who("alice"), 5 * XLM);
    let bad = Locked::new(10, &[lock(ESCROW, [1; 32], *who("mallory"), 50 * XLM)]);
    let mut changed = good.clone();
    changed.outcome = bad.outcome.clone();
    refused(&mint(&world, "mallory", &changed, 0), Error::WrongOutcome);
    changed.results = bad.results;
    refused(&mint(&world, "mallory", &changed, 0), Error::WrongResults);
    changed = good.clone();
    changed.sequence = 11;
    refused(&mint(&world, "mallory", &changed, 0), Error::UnknownLedger);
    changed = good.clone();
    changed.transaction = [0xfe; 32];
    refused(&mint(&world, "mallory", &changed, 0), Error::WrongOutcome);
    mint(&world, "mallory", &good, 0).assert_success();
}

#[test]
fn amounts_have_bounds() {
    let world = World::new();
    for (sequence, units, error) in [
        (10, 0, Error::BadAmount),
        (11, -1, Error::BadAmount),
        (12, i128::MIN, Error::BadAmount),
        (13, 1_000 * XLM + 1, Error::TooFast),
        (14, 10_000 * XLM + 1, Error::TooMuch),
        (15, i128::MAX, Error::TooMuch),
    ] {
        let locked = Locked::one(&world, sequence, 1, who("alice"), units);
        refused(&mint(&world, "anybody", &locked, 0), error);
    }
    let locked = Locked::one(&world, 16, 1, who("alice"), 1);
    mint(&world, "anybody", &locked, 0).assert_success();
}

/// 2,400 a day is 100 an hour, and never more than 1,000 at once.
#[test]
fn the_limit_comes_back_slowly() {
    let world = World::new();
    assert_eq!(available(&world), 1_000 * XLM);
    let pay = |sequence: u8, units| {
        let locked = Locked::one(&world, sequence.into(), sequence, who("alice"), units);
        let result = mint(&world, "anybody", &locked, 0);
        world.pass(0);
        result
    };
    pay(10, 1_000 * XLM).assert_success();
    assert_eq!(available(&world), 0);
    refused(&pay(11, 1), Error::TooFast);
    world.pass(DAY / 24);
    assert_eq!(available(&world), 100 * XLM);
    refused(&pay(12, 100 * XLM + 1), Error::TooFast);
    pay(13, 100 * XLM).assert_success();
    world.pass(300 * DAY);
    assert_eq!(available(&world), 1_000 * XLM);
}

#[test]
fn there_is_never_more_than_the_ceiling() {
    let world = World::with(client_settings(), |settings| settings.ceiling = 1_500 * XLM);
    for (sequence, units) in [(10, 1_000 * XLM), (11, 500 * XLM)] {
        let locked = Locked::one(&world, sequence, sequence as u8, who("alice"), units);
        mint(&world, "anybody", &locked, 0).assert_success();
        world.pass(DAY);
    }
    assert_eq!(available(&world), 0);
    let locked = Locked::one(&world, 12, 12, who("alice"), 2 * XLM);
    refused(&mint(&world, "anybody", &locked, 0), Error::TooMuch);
    // What is burned makes room.
    burn(&world, "alice", 2 * XLM, to(ACCOUNT, 5)).assert_success();
    world.pass(0);
    mint(&world, "anybody", &locked, 0).assert_success();
}

/// Results that come in pieces, cut at every place where the builder may cut them.
#[test]
fn results_can_come_in_pieces() {
    let world = World::new();
    let events = [
        lock(ESCROW, [1; 32], *who("alice"), 5 * XLM),
        lock(ESCROW, [2; 32], *who("bob"), 5 * XLM),
    ];
    let locked = Locked::new(10, &events);
    world.know(10, &locked.results);
    let mut cuts = Vec::new();
    let (mut r, mut walk) = (Reader::new(&locked.results), Walk::new(locked.transaction));
    while !r.is_empty() {
        walk.step(&mut r).unwrap();
        cuts.push(locked.results.len() - left(&r));
    }

    let mut start = 0;
    for end in cuts.iter().copied() {
        let last = end == locked.results.len();
        bring(&world, "carol", &locked, start, end, last).assert_success();
        world.pass(0);
        if !last {
            refused(&resumed(&world, "carol", &locked, 0), Error::WrongPiece);
        }
        start = end;
    }
    refused(&resumed(&world, "dave", &locked, 0), Error::WrongPiece);
    for index in [0, 1] {
        resumed(&world, "carol", &locked, index).assert_success();
        world.pass(0);
        refused(
            &resumed(&world, "carol", &locked, index),
            Error::AlreadyPaid,
        );
    }
    refused(&mint(&world, "anybody", &locked, 0), Error::AlreadyPaid);
    assert_eq!(supply(&world), 10 * XLM);
}

/// How many bytes the reader still has.
fn left(r: &Reader) -> usize {
    let mut r = r.clone();
    std::iter::from_fn(|| r.take(1).ok()).count()
}

fn bring(
    world: &World,
    name: &str,
    locked: &Locked,
    start: usize,
    end: usize,
    last: bool,
) -> TransactResult {
    let (bridge, locked) = (world.bridge(), locked.clone());
    world.run(name, move || {
        let piece = &locked.results[start..end];
        if start == 0 {
            bridge.begin(locked.sequence, &locked.transaction, piece, last);
        } else {
            bridge.resume(locked.sequence, start as u64, piece, last);
        }
    })
}

fn resumed(world: &World, name: &str, locked: &Locked, index: u32) -> TransactResult {
    let (bridge, outcome) = (world.bridge(), locked.outcome.clone());
    world.run(name, move || bridge.mint_resumed(&outcome, index))
}

#[test]
fn pieces_of_results_have_to_be_the_right_ones() {
    let world = World::new();
    let good = Locked::one(&world, 10, 1, who("alice"), 5 * XLM);
    let bad = Locked::new(10, &[lock(ESCROW, [1; 32], *who("mallory"), 50 * XLM)]);
    let end = good.results.len();
    refused(
        &bring(&world, "mallory", &bad, 0, end, true),
        Error::WrongResults,
    );
    refused(
        &bring(&world, "mallory", &good, 0, 30, false),
        Error::Malformed,
    );
    refused(
        &bring(&world, "mallory", &good, 0, 4, true),
        Error::WrongResults,
    );
    refused(
        &bring(&world, "mallory", &good, 4, end, true),
        Error::WrongPiece,
    );
    bring(&world, "mallory", &good, 0, 4, false).assert_success();
    world.pass(0);
    refused(
        &bring(&world, "mallory", &bad, 4, end, true),
        Error::WrongResults,
    );
    refused(
        &bring(&world, "alice", &good, 4, end, true),
        Error::WrongPiece,
    );
    bring(&world, "mallory", &good, 4, end, true).assert_success();
    world.pass(0);
    refused(
        &bring(&world, "mallory", &good, end, end, true),
        Error::WrongPiece,
    );
    refused(&resumed(&world, "mallory", &bad, 0), Error::WrongOutcome);

    let abandon = || {
        let bridge = world.bridge();
        world.run("anybody", move || bridge.abandon(&who("mallory")))
    };
    world.pass(KEPT - 1);
    refused(&abandon(), Error::TooEarly);
    world.pass(1);
    abandon().assert_success();
    world.pass(0);
    refused(&resumed(&world, "mallory", &good, 0), Error::WrongPiece);
}

fn to(kind: u32, key: u8) -> StellarAddress {
    StellarAddress {
        kind,
        key: [key; 32],
    }
}

fn burn(world: &World, name: &str, units: i128, recipient: StellarAddress) -> TransactResult {
    let bridge = world.bridge();
    world.run(name, move || bridge.burn(units, &recipient))
}

#[test]
fn a_burn_leaves_a_record() {
    let world = rich("alice", 100 * XLM);
    for number in 0..3 {
        let result = burn(&world, "alice", 2 * XLM, to(CONTRACT, 5));
        result.assert_success();
        assert_eq!(result.assert_return_as::<u64>(), number);
        result.assert_emitted(&world.bridge, |e: &TypedEvent<Burned>| {
            // The number as 32 bytes, the last of them the lowest. Guardians name the burn with it on Stellar.
            let mut id = [0; 32];
            id[24..].copy_from_slice(&number.to_be_bytes());
            let payload = e.payload();
            *e.topic(1).unwrap() == id
                && *e.topic(2).unwrap() == *who("alice")
                && payload.units == 2 * XLM
                && payload.recipient == to(CONTRACT, 5)
        });
        world.pass(0);
    }
    assert_eq!(supply(&world), 94 * XLM);
    assert_eq!(world.balance(who("alice")), 94 * XLM);
    let bridge = world.bridge();
    let record = world.view(move || bridge.burned(2)).unwrap();
    let Burn {
        owner,
        units,
        recipient,
        ..
    } = record;
    assert_eq!(
        (owner, units, recipient),
        (who("alice"), 2 * XLM, to(CONTRACT, 5))
    );
    let bridge = world.bridge();
    assert_eq!(
        world.view(move || (bridge.burns(), bridge.burned(3))),
        (3, None)
    );
}

/// Two burns under one number would be one release on Stellar.
#[test]
fn two_burns_in_a_block_get_no_common_number() {
    let world = rich("alice", 100 * XLM);
    burn(&world, "alice", 2 * XLM, to(ACCOUNT, 5)).assert_success();
    // The same once more writes the same record. Without exclusive writes both would count as one, and both would be
    // taken from Alice.
    burn(&world, "alice", 2 * XLM, to(ACCOUNT, 5)).assert_commit_failed_nondeterministically();
    burn(&world, "alice", 3 * XLM, to(ACCOUNT, 5)).assert_commit_failed_nondeterministically();
    world.pass(0);
    assert_eq!(supply(&world), 98 * XLM);
    let bridge = world.bridge();
    assert_eq!(world.view(move || bridge.burns()), 1);
}

/// The escrow could never pay any of these, and the tokens would be gone.
#[test]
fn a_burn_that_cannot_be_paid_is_refused() {
    let world = rich("alice", 1_000 * XLM);
    for units in [i128::MIN, -1, 0, 1, 2 * XLM - 1, 1_000 * XLM + 1, i128::MAX] {
        refused(
            &burn(&world, "alice", units, to(ACCOUNT, 5)),
            Error::BadAmount,
        );
    }
    for recipient in [
        to(ACCOUNT, 0),
        to(CONTRACT, 0),
        to(2, 5),
        to(u32::MAX, 5),
        StellarAddress {
            kind: CONTRACT,
            key: ESCROW,
        },
        to(CONTRACT, 0xa1),
        to(CONTRACT, 0xa2),
    ] {
        refused(
            &burn(&world, "alice", 2 * XLM, recipient),
            Error::BadRecipient,
        );
    }
    // An account may have the same 32 bytes as a contract. They are not the same address.
    burn(&world, "alice", 2 * XLM, to(ACCOUNT, 0xa1)).assert_success();
    world.pass(0);
    let result = burn(&world, "bob", 2 * XLM, to(ACCOUNT, 5));
    assert!(matches!(
        result.assert_abort_as::<ERC20Error>(),
        ERC20Error::TooLarge
    ));
    burn(&world, "alice", 998 * XLM, to(ACCOUNT, 5)).assert_success();
}

fn deploy(world: &World, settings: Settings) -> TransactResult {
    let code = world.bridge_code;
    world.run("other", move || {
        let address = deploy_contract(&SHA256Hash::new([3; 32]), &code);
        BridgeClient::new(&address).set_up(&settings);
    })
}

#[test]
fn settings_have_to_make_sense() {
    let world = World::new();
    let bad: [fn(&mut Settings); 20] = [
        |s| s.minimum = 0,
        |s| s.minimum = -1,
        |s| s.maximum = s.minimum - 1,
        |s| s.burst = s.maximum - 1,
        |s| s.ceiling = s.burst - 1,
        |s| s.ceiling = i128::from(i64::MAX) + 1,
        |s| s.per_day = 0,
        |s| s.per_day = i128::from(i64::MAX) + 1,
        |s| s.per_day = i128::MIN,
        |s| s.smallest = 0,
        |s| s.smallest = s.minimum + 1,
        |s| s.deposits.paid = 0,
        |s| s.deposits.balance = 0,
        |s| s.deposits.burn = -1,
        |s| s.deposits.reading = 0,
        |s| s.deposits.allowance = i64::MIN,
        |s| s.escrow = [0; 32],
        |s| s.unpayable.reverse(),
        |s| s.unpayable[1] = s.unpayable[0],
        |s| s.unpayable = (0..17).map(|i| [i; 32]).collect(),
    ];
    for change in bad {
        let mut settings = bridge_settings(world.client);
        change(&mut settings);
        refused(&deploy(&world, settings), Error::BadSettings);
    }
    deploy(&world, bridge_settings(world.client)).assert_success();
}

/// The largest settings there can be, after the longest time. Nothing overflows.
#[test]
fn the_largest_numbers_work() {
    let most = i128::from(i64::MAX);
    let world = World::with(client_settings(), |s| {
        (s.maximum, s.burst, s.per_day, s.ceiling) = (most, most, most, most);
    });
    world.pass(50 * 365 * DAY);
    assert_eq!(available(&world), most);
    let locked = Locked::one(&world, 10, 1, who("alice"), most);
    mint(&world, "anybody", &locked, 0).assert_success();
    world.pass(DAY);
    assert_eq!(available(&world), 0);
    burn(&world, "alice", most, to(ACCOUNT, 5)).assert_success();
}

#[test]
fn settings_are_final() {
    let world = World::new();
    let (bridge, client) = (world.bridge(), world.client);
    let again = world.run("deployer", move || bridge.set_up(&bridge_settings(client)));
    refused(&again, Error::AlreadySetUp);
    let bridge = world.bridge();
    assert_eq!(
        world.view(move || bridge.settings()),
        bridge_settings(client)
    );
}

/// Why the set-up has to be in the transaction of the deployment.
#[test]
fn without_an_atomic_set_up_a_stranger_can_be_first() {
    let world = World::new();
    let (code, client) = (world.bridge_code, world.client);
    let result = world.alone("deployer", move || {
        deploy_contract(&SHA256Hash::new([4; 32]), &code)
    });
    result.assert_success();
    let address: ContractAddress = result.assert_return_as();
    let set_up = |name: &str, escrow: u8| {
        let mut settings = bridge_settings(client);
        settings.escrow = [escrow; 32];
        world.run(name, move || BridgeClient::new(&address).set_up(&settings))
    };
    set_up("stranger", 66).assert_success();
    set_up("deployer", 1).assert_commit_failed_nondeterministically();
    world.pass(0);
    refused(&set_up("deployer", 1), Error::AlreadySetUp);
}

/// The interface of the token has two methods that could create tokens or an owner.
#[test]
fn nobody_owns_the_token() {
    let world = World::new();
    for name in ["deployer", "anybody"] {
        let token = ERC20Client::new(&world.bridge);
        let result = world.run(name, move || token.mint(&who("mallory"), XLM));
        assert!(matches!(
            result.assert_abort_as(),
            ERC20Error::MustBeContractOwner
        ));
        let token = ERC20Client::new(&world.bridge);
        let result = world.run(name, move || token.initialize(&who("mallory")));
        assert!(matches!(
            result.assert_abort_as(),
            ERC20Error::AlreadyInitialized
        ));
        let token = ERC20MetadataClient::new(&world.bridge);
        let result = world.run(name, move || {
            token.initialize(&who("mallory"), None, None, None)
        });
        assert!(matches!(
            result.assert_abort_as(),
            ERC20Error::AlreadyInitialized
        ));
    }
    assert_eq!(supply(&world), 0);
    let token = ERC20MetadataClient::new(&world.bridge);
    world
        .run("anybody", move || {
            assert_eq!(token.name().unwrap().to_string(), "toketoke XLM");
            assert_eq!(token.symbol().unwrap().to_string(), "tkXLM");
            assert_eq!(token.decimals(), Some(7));
        })
        .assert_success();
}

#[test]
fn tokens_move_and_none_appear() {
    // So that the amounts are as small as they can be.
    let world = World::with(client_settings(), |s| s.smallest = 1);
    let locked = Locked::one(&world, 10, 1, who("alice"), 100);
    mint(&world, "anybody", &locked, 0).assert_success();
    world.pass(0);
    let send = |from: &str, to: &str, amount: i128| {
        let (token, to) = (ERC20Client::new(&world.bridge), who(to));
        world.run(from, move || token.transfer(&to, amount))
    };
    let spend = |by: &str, from: &str, amount: i128| {
        let (token, from, to) = (ERC20Client::new(&world.bridge), who(from), who(by));
        world.run(by, move || token.transfer_from(&from, &to, amount))
    };
    for amount in [-1, i128::MIN, 101, i128::MAX] {
        send("alice", "bob", amount).assert_abort();
        spend("bob", "alice", amount).assert_abort();
    }
    spend("bob", "alice", 1).assert_abort();
    // Two transfers of one block add up, and cannot spend more than there is.
    send("alice", "bob", 60).assert_success();
    send("alice", "carol", 60).assert_commit_failed_nondeterministically();
    // What ends a balance has to be alone, or a credit of the same block would be lost.
    send("alice", "carol", 40).assert_commit_failed_nondeterministically();
    send("alice", "carol", 39).assert_success();
    world.pass(0);
    send("alice", "carol", 1).assert_success();
    world.pass(0);
    send("bob", "bob", 60).assert_success();
    let token = ERC20Client::new(&world.bridge);
    world
        .run("bob", move || token.adjust_allowance(&who("dave"), 50))
        .assert_success();
    world.pass(0);
    spend("dave", "bob", 30).assert_success();
    spend("dave", "bob", 30).assert_commit_failed_nondeterministically();
    world.pass(0);
    spend("dave", "bob", 21).assert_abort();
    let balances = ["alice", "bob", "carol", "dave"].map(|name| world.balance(who(name)));
    assert_eq!(balances, [0, 30, 40, 30]);
    assert_eq!(supply(&world), 100);
    let token = ERC20Client::new(&world.bridge);
    world
        .run("bob", move || token.delete_allowance(&who("dave")))
        .assert_success();
    let token = ERC20Client::new(&world.bridge);
    world
        .run("alice", move || token.delete_balance())
        .assert_success();
    let token = ERC20Client::new(&world.bridge);
    world
        .run("carol", move || token.delete_balance())
        .assert_abort();
    world.pass(0);
    spend("dave", "bob", 1).assert_abort();
}

/// A transaction on Stellar that did not call the escrow at all, next to one that did.
#[test]
fn the_right_transaction_has_to_be_named() {
    let world = World::new();
    let ours = outcome(&[lock(ESCROW, [1; 32], *who("alice"), 5 * XLM)]);
    let all = results(&[succeeded([1; 32], b"nothing"), succeeded([2; 32], &ours)]);
    world.know(10, &all);
    let locked = |transaction| Locked {
        sequence: 10,
        transaction: [transaction; 32],
        results: all.clone(),
        outcome: ours.clone(),
    };
    refused(&mint(&world, "anybody", &locked(1), 0), Error::WrongOutcome);
    mint(&world, "anybody", &locked(2), 0).assert_success();
    assert_eq!(stellar::sha256(&all), stellar::sha256(&locked(1).results));
}
