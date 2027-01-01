//! Who pays for what the contracts keep, who gets it back, and how small a balance can be.
#![allow(clippy::unwrap_used)]

use thruput_erc20_if::ERC20Client;
use thruput_sdk::*;
use toketoke_thruput_bridge::{ACCOUNT, Error, KEPT, Minted, StellarAddress};
use toketoke_thruput_tests::stellar::{Decision, decide, header, set, sha256};
use toketoke_thruput_tests::{
    COINS, DAY, Locked, World, XLM, bridge_settings, client_settings, coin, who,
};

const HOME: StellarAddress = StellarAddress {
    kind: ACCOUNT,
    key: [5; 32],
};

#[track_caller]
fn too_small(result: &TransactResult) {
    let error: Error = result.assert_abort_as();
    assert!(matches!(error, Error::TooSmall), "{error:?}");
}

fn submit(world: &World, units: i64, decision: &Decision, last: bool) -> TransactResult {
    let (client, d) = (world.stellar(), decision.clone());
    let end = if last { d.set.len() } else { 36 };
    world.paying("relayer", world.client, units, move || {
        let statements: Vec<&[u8]> = d.statements.iter().map(Vec::as_slice).collect();
        client.submit(&d.header, &statements, &d.set[..end], last);
    })
}

fn mint(world: &World, units: i64, locked: &Locked) -> TransactResult {
    let (bridge, locked) = (world.bridge(), locked.clone());
    world.paying("relayer", world.bridge, units, move || {
        locked.mint(&bridge, 0)
    })
}

fn burn(world: &World, name: &str, units: i64, amount: i128) -> TransactResult {
    let bridge = world.bridge();
    world.paying(name, world.bridge, units, move || {
        bridge.burn(amount, &HOME)
    })
}

fn adjust(world: &World, units: i64, spender: u32, difference: i128) -> TransactResult {
    let token = ERC20Client::new(&world.bridge);
    world.paying("stranger", world.bridge, units, move || {
        token.adjust_allowance(&numbered(spender), difference)
    })
}

fn numbered(n: u32) -> ContractAddress {
    let mut address = [0x77; 32];
    address[..4].copy_from_slice(&n.to_be_bytes());
    ContractAddress::new(address)
}

fn send(world: &World, from: &str, to: ContractAddress, amount: i128) -> TransactResult {
    let token = ERC20Client::new(&world.bridge);
    world.exactly(from, move || token.transfer(&to, amount))
}

/// A world with the largest lock of Alice, which her relayer paid for.
fn rich(world: World) -> World {
    let locked = Locked::one_of(10, 1, who("alice"), 1_000 * XLM);
    let decision = decide(10, header(10, [6; 32], &locked.results));
    submit(&world, client_settings().ledger, &decision, true).assert_success();
    world.pass(0);
    let prices = bridge_settings(world.client).deposits;
    mint(&world, prices.paid + prices.balance, &locked).assert_success();
    world.pass(DAY);
    world
}

/// Each call that stores something, on contracts that have nothing to spare. None makes them poorer, and each takes exactly
/// what the settings say: with one unit less it does not happen.
#[test]
fn every_entry_is_paid_for_by_who_creates_it() {
    let world = rich(World::priced(0));
    let (client, bridge) = (world.client, world.bridge);
    let (c, b) = (client_settings(), bridge_settings(client).deposits);
    let step = |name: &str, contract, price: i64, call: &dyn Fn(i64) -> TransactResult| {
        let before = world.coins(contract);
        call(price - 1).assert_abort();
        call(price).assert_success();
        world.pass(0);
        let more = world.coins(contract) - before;
        println!(
            "{name}: takes {price}, the deposit is {}",
            i128::from(price) - more
        );
        // About half of it stays, for prices that go up.
        assert!(more >= i128::from(price) * 2 / 5, "{name} leaves {more}");
    };

    let before = header(29, [6; 32], b"before");
    let locked = Locked::one_of(30, 2, who("bob"), 5 * XLM);
    let mut decision = decide(30, header(30, sha256(&before), &locked.results));
    step("a ledger", client, c.ledger, &|units| {
        submit(&world, units, &decision, true)
    });
    step("a ledger before it", client, c.ledger, &|units| {
        let (stellar, before) = (world.stellar(), before.clone());
        world.paying("relayer", client, units, move || stellar.link(&before))
    });
    decision = decide(31, header(31, [6; 32], b"after"));
    decision.set = set(&decision.header, 200);
    step("a set in pieces", client, c.reading, &|units| {
        submit(&world, units, &decision, false)
    });
    // The last piece gives back what the first one took, and pays for the ledger.
    let before = world.coins(client) - i128::from(c.reading);
    let end = |units| {
        let (stellar, rest) = (world.stellar(), decision.set[36..].to_vec());
        world.paying("relayer", client, units, move || {
            stellar.resume(31, 36, &rest, true)
        })
    };
    end(c.ledger - 1).assert_abort();
    end(c.ledger).assert_success();
    world.pass(0);
    assert!(world.coins(client) > before);

    let begin = |units| {
        let (bridge_client, l) = (world.bridge(), locked.clone());
        world.paying("relayer", bridge, units, move || {
            bridge_client.begin(30, &l.transaction, &l.results, true)
        })
    };
    step("results in pieces", bridge, b.reading, &begin);
    // The same entry again costs nothing.
    begin(0).assert_success();
    world.pass(0);
    step("a lock", bridge, b.paid + b.balance, &|units| {
        mint(&world, units, &locked)
    });
    step("a burn", bridge, b.burn, &|units| {
        burn(&world, "alice", units, 2 * XLM)
    });
    step("an allowance", bridge, b.allowance, &|units| {
        adjust(&world, units, 1, 5)
    });
    adjust(&world, 0, 1, 5).assert_success();

    // To somebody who has tokens a lock costs less.
    world.pass(DAY);
    let more = Locked::one_of(32, 3, who("bob"), 5 * XLM);
    let decision = decide(32, header(32, [6; 32], &more.results));
    submit(&world, c.ledger, &decision, true).assert_success();
    world.pass(0);
    step("a second lock", bridge, b.paid, &|units| {
        mint(&world, units, &more)
    });
}

/// Entries without end, by somebody who has no tokens. Here the contracts have room for two.
#[test]
fn a_stranger_cannot_use_up_the_contracts() {
    let world = World::priced(30_000);
    let mut headers = vec![];
    let mut previous = [0; 32];
    for sequence in 100..110 {
        let header = header(sequence, previous, b"old");
        previous = sha256(&header);
        headers.push(header);
    }
    let last = decide(110, header(110, previous, b"old"));
    submit(&world, client_settings().ledger, &last, true).assert_success();
    world.pass(0);
    for header in headers.into_iter().rev() {
        let client = world.stellar();
        world
            .paying(
                "stranger",
                world.client,
                client_settings().ledger,
                move || client.link(&header),
            )
            .assert_success();
        world.pass(0);
    }
    let price = bridge_settings(world.client).deposits.allowance;
    for n in 0..10 {
        adjust(&world, 0, n, 1).assert_abort();
        adjust(&world, price, n, 1).assert_success();
        world.pass(0);
    }
    let world = rich(world);
    let price = bridge_settings(world.client).deposits.burn;
    burn(&world, "alice", price, 2 * XLM).assert_success();
}

/// Exactly what was paid, to whoever deletes it, and once. All calls of a block see the entry, so without exclusive writes
/// each of them would be paid.
#[test]
fn a_deposit_comes_back_once() {
    let world = World::priced(1_000_000);
    let c = client_settings();
    let paid = |name: &str, units: i64, result: &dyn Fn(&str) -> TransactResult| {
        let before = world.coins(who(name));
        result(name).assert_success();
        result("late").assert_commit_failed_nondeterministically();
        world.pass(0);
        result("late").assert_abort();
        assert_eq!(world.coins(who(name)) - before, i128::from(units));
    };
    // So that they have a balance to compare.
    for name in ["finder", "late", "relayer"] {
        world.paying(name, world.bridge, 1, || ()).assert_success();
    }
    world.pass(0);

    let ten = decide(10, header(10, [6; 32], b"ten"));
    submit(&world, c.ledger, &ten, true).assert_success();
    world.pass(0);
    submit(
        &world,
        c.reading,
        &decide(11, header(11, [6; 32], b"eleven")),
        false,
    )
    .assert_success();
    world.pass(KEPT);
    paid("finder", c.ledger, &|name| {
        let client = world.stellar();
        world.exactly(name, move || client.forget(10))
    });
    paid("finder", c.reading, &|name| {
        let client = world.stellar();
        world.exactly(name, move || client.abandon(&who("relayer")))
    });

    // Results on the bridge, in a ledger that the client has again.
    let locked = Locked::one_of(13, 1, who("alice"), 5 * XLM);
    let thirteen = decide(13, header(13, [6; 32], &locked.results));
    submit(&world, c.ledger, &thirteen, true).assert_success();
    world.pass(0);
    let price = bridge_settings(world.client).deposits.reading;
    let bridge = world.bridge();
    world
        .paying("relayer", world.bridge, price, move || {
            bridge.begin(13, &locked.transaction, &locked.results, true)
        })
        .assert_success();
    world.pass(KEPT);
    paid("finder", price, &|name| {
        let bridge = world.bridge();
        world.exactly(name, move || bridge.abandon(&who("relayer")))
    });

    // The last piece deletes what the first one paid for. Of two in a block, one.
    let twelve = decide(12, header(12, [6; 32], b"twelve"));
    let before = world.coins(who("relayer"));
    submit(&world, c.reading, &twelve, false).assert_success();
    world.pass(0);
    let end = || {
        let (client, rest) = (world.stellar(), twelve.set[36..].to_vec());
        world.paying("relayer", world.client, c.ledger, move || {
            client.resume(12, 36, &rest, true)
        })
    };
    end().assert_success();
    end().assert_commit_failed_nondeterministically();
    world.pass(0);
    end().assert_abort();
    let spent = before - world.coins(who("relayer"));
    assert_eq!(spent, i128::from(c.ledger));
}

#[test]
fn the_deposit_of_an_allowance_comes_back_once() {
    let world = World::priced(1_000_000);
    let price = bridge_settings(world.client).deposits.allowance;
    let delete = |spender: u32| {
        let token = ERC20Client::new(&world.bridge);
        world.exactly("stranger", move || {
            token.delete_allowance(&numbered(spender))
        })
    };
    adjust(&world, 0, 1, 0).assert_success();
    world.pass(0);
    let before = world.coins(who("stranger"));
    // Nothing was paid for these.
    delete(1).assert_success();
    world.pass(0);
    adjust(&world, 0, 1, -1).assert_abort();
    assert_eq!(world.coins(who("stranger")), before);

    adjust(&world, price, 1, 5).assert_success();
    world.pass(0);
    // Down to nothing it is still there, and still paid for.
    adjust(&world, 0, 1, -5).assert_success();
    world.pass(0);
    adjust(&world, 0, 1, 7).assert_success();
    world.pass(0);
    assert_eq!(before - world.coins(who("stranger")), i128::from(price));
    delete(1).assert_success();
    delete(1).assert_commit_failed_nondeterministically();
    // It sees the entry and would pay nothing, and the entry would stay.
    adjust(&world, 0, 1, 5).assert_commit_failed_nondeterministically();
    world.pass(0);
    delete(1).assert_success();
    world.pass(0);
    assert_eq!(world.coins(who("stranger")), before);

    // Made and deleted in one transaction.
    let token = ERC20Client::new(&world.bridge);
    world
        .paying("stranger", world.bridge, price, move || {
            token.adjust_allowance(&numbered(2), 5);
            token.delete_allowance(&numbered(2));
            token.delete_allowance(&numbered(2));
        })
        .assert_success();
    world.pass(0);
    assert_eq!(world.coins(who("stranger")), before);
}

/// Who spends nothing of an allowance that does not exist opens no entry.
#[test]
fn a_transfer_of_nothing_opens_nothing() {
    let world = rich(World::priced(0));
    let before = world.coins(world.bridge);
    send(&world, "alice", who("bob"), 0).assert_success();
    send(&world, "bob", who("carol"), 0).assert_success();
    let token = ERC20Client::new(&world.bridge);
    world
        .exactly("bob", move || {
            token.transfer_from(&who("alice"), &who("bob"), 0)
        })
        .assert_success();
    // To oneself: all, a part that would leave too little, and too much.
    for amount in [1, 1_000 * XLM - 1, 1_000 * XLM] {
        send(&world, "alice", who("alice"), amount).assert_success();
        world.pass(0);
    }
    send(&world, "alice", who("alice"), 1_000 * XLM + 1).assert_abort();
    send(&world, "bob", who("bob"), 1).assert_abort();
    assert_eq!(world.coins(world.bridge), before);
    assert_eq!(world.balance(who("alice")), 1_000 * XLM);
    assert_eq!(world.balance(who("bob")), 0);
}

#[test]
fn an_address_holds_nothing_or_enough() {
    let world = rich(World::new());
    too_small(&send(&world, "alice", who("bob"), XLM - 1));
    send(&world, "alice", who("bob"), XLM).assert_success();
    world.pass(0);
    // Any amount more is fine, and can go on to somebody who has enough.
    send(&world, "alice", who("bob"), 1).assert_success();
    world.pass(0);
    send(&world, "bob", who("alice"), 1).assert_success();
    world.pass(0);
    too_small(&send(&world, "bob", who("alice"), 1));
    too_small(&send(&world, "bob", who("alice"), XLM - 1));
    let token = ERC20Client::new(&world.bridge);
    world
        .run("bob", move || token.adjust_allowance(&who("carol"), XLM))
        .assert_success();
    world.pass(0);
    let spend = |amount| {
        let token = ERC20Client::new(&world.bridge);
        world.exactly("carol", move || {
            token.transfer_from(&who("bob"), &who("carol"), amount)
        })
    };
    too_small(&spend(1));
    spend(XLM).assert_success();
    world.pass(0);
    assert_eq!(world.balance(who("bob")), 0);
    assert_eq!(world.balance(who("carol")), XLM);
}

/// Each of these alone would leave enough. Together they would leave one unit, in an entry that nobody paid for.
#[test]
fn transfers_of_one_block_leave_enough_together() {
    let world = rich(World::new());
    send(&world, "alice", who("bob"), 3 * XLM).assert_success();
    world.pass(0);
    send(&world, "bob", who("alice"), XLM + XLM / 2).assert_success();
    send(&world, "bob", who("alice"), XLM + XLM / 2 - 1)
        .assert_commit_failed_nondeterministically();
    // Another one that leaves enough is included, and so is a credit.
    send(&world, "bob", who("alice"), XLM / 2).assert_success();
    send(&world, "alice", who("bob"), 7).assert_success();
    world.pass(0);
    assert_eq!(world.balance(who("bob")), XLM + 7);
    // Two first credits do not add up. One has to come again, also if both are the same, or it would be lost.
    send(&world, "alice", who("carol"), 2 * XLM).assert_success();
    for amount in [2 * XLM, 3 * XLM] {
        send(&world, "alice", who("carol"), amount).assert_commit_failed_nondeterministically();
    }
    world.pass(0);
    assert_eq!(world.balance(who("carol")), 2 * XLM);
    // All of a balance can go to one only, and a credit that comes meanwhile is not lost.
    send(&world, "carol", who("alice"), 2 * XLM).assert_success();
    send(&world, "carol", who("bob"), 2 * XLM).assert_commit_failed_nondeterministically();
    send(&world, "alice", who("carol"), 9).assert_commit_failed_nondeterministically();
    world.pass(0);
    assert_eq!(world.balance(who("carol")), 0);
}

/// Nobody has to stay because of a remainder, and who has one can do with it what others can.
#[test]
fn a_burn_can_leave_a_remainder() {
    let world = rich(World::new());
    send(&world, "alice", who("bob"), 2 * XLM + 3).assert_success();
    world.pass(0);
    let price = bridge_settings(world.client).deposits.burn;
    burn(&world, "bob", price, 2 * XLM).assert_success();
    world.pass(0);
    assert_eq!(world.balance(who("bob")), 3);
    too_small(&send(&world, "bob", who("alice"), 1));
    // Whoever sends something has to make it enough, in one transfer.
    for amount in [1, XLM - 4] {
        too_small(&send(&world, "alice", who("bob"), amount));
    }
    for (amount, balance) in [(XLM - 3, XLM), (5, XLM + 5)] {
        send(&world, "alice", who("bob"), amount).assert_success();
        world.pass(0);
        assert_eq!(world.balance(who("bob")), balance);
    }
    send(&world, "bob", who("alice"), 5).assert_success();
    world.pass(0);
    send(&world, "bob", who("alice"), XLM).assert_success();
    world.pass(0);
    assert_eq!(world.balance(who("bob")), 0);

    // All of it ends in nothing, and with a remainder everything can go on.
    send(&world, "alice", who("bob"), 2 * XLM + 3).assert_success();
    world.pass(0);
    burn(&world, "bob", price, 2 * XLM).assert_success();
    world.pass(0);
    send(&world, "bob", who("alice"), 3).assert_success();
    world.pass(0);
    assert_eq!(world.balance(who("bob")), 0);
    let token = ERC20Client::new(&world.bridge);
    let supply = world.view(move || token.total_supply());
    assert_eq!(world.balance(who("alice")), supply);
}

/// Credits to a remainder do not add up in one block. So a stranger must not be able to send one unit in each.
#[test]
fn nobody_keeps_a_lock_from_a_holder_with_a_remainder() {
    let world = rich(World::new());
    send(&world, "alice", who("bob"), 2 * XLM + 3).assert_success();
    world.pass(0);
    let prices = bridge_settings(world.client).deposits;
    burn(&world, "bob", prices.burn, 2 * XLM).assert_success();
    world.pass(0);
    let locked = Locked::one_of(20, 2, who("bob"), 5 * XLM);
    let decision = decide(20, header(20, [6; 32], &locked.results));
    submit(&world, client_settings().ledger, &decision, true).assert_success();
    world.pass(0);
    too_small(&send(&world, "alice", who("bob"), 1));
    mint(&world, prices.paid, &locked).assert_success();
    world.pass(0);
    assert_eq!(world.balance(who("bob")), 5 * XLM + 3);
}

/// Two relays that bring one ledger in the same block. One entry, which is paid once and comes back once.
#[test]
fn one_relay_pays_for_a_ledger() {
    let world = World::priced(0);
    let price = client_settings().ledger;
    let ten = decide(10, header(10, [6; 32], b"ten"));
    let bring = |name: &str| {
        let (client, d) = (world.stellar(), ten.clone());
        world.paying(name, world.client, price, move || {
            let statements: Vec<&[u8]> = d.statements.iter().map(Vec::as_slice).collect();
            client.submit(&d.header, &statements, &d.set, true);
        })
    };
    // So that it has a balance to compare.
    world
        .paying("late", world.bridge, 1, || ())
        .assert_success();
    world.pass(0);
    let before = world.coins(who("late"));
    bring("first").assert_success();
    bring("late").assert_commit_failed_nondeterministically();
    world.pass(0);
    // Again it works, and costs nothing because the ledger is there.
    bring("late").assert_success();
    world.pass(0);
    assert_eq!(world.coins(who("late")), before);
}

/// A lock that is smaller than `smallest` is paid too, because nobody could change it any more.
#[test]
fn a_small_lock_is_paid() {
    let world = World::new();
    let locked = Locked::one(&world, 10, 1, who("bob"), 1);
    let prices = bridge_settings(world.client).deposits;
    let result = mint(&world, prices.paid + prices.balance, &locked);
    result.assert_success();
    result.assert_emitted(&world.bridge, |e: &TypedEvent<Minted>| {
        e.payload().units == 1
    });
    world.pass(0);
    assert_eq!(world.balance(who("bob")), 1);
}

/// An allowance from before is gone afterwards, and nothing of it is taken. Two calls of one account do not get into each
/// other's way for longer than a block.
#[test]
fn the_allowance_of_the_coin_ends_with_the_call() {
    let world = rich(World::new());
    let bridge = world.bridge;
    let price = bridge_settings(world.client).deposits.burn;
    let allowed = || world.view(move || coin().allowance(&who("alice"), &bridge));
    world
        .paying("alice", who("somebody"), 0, move || {
            coin().adjust_allowance(&bridge, 777)
        })
        .assert_success();
    world.pass(0);
    assert_eq!(allowed(), 777);
    let before = world.coins(who("alice"));
    burn(&world, "alice", price, 2 * XLM).assert_success();
    burn(&world, "alice", price, 3 * XLM).assert_commit_failed_nondeterministically();
    world.pass(0);
    assert_eq!(allowed(), 0);
    burn(&world, "alice", price, 3 * XLM).assert_success();
    world.pass(0);
    assert_eq!(allowed(), 0);
    assert_eq!(before - world.coins(who("alice")), 2 * i128::from(price));
    assert!(before <= i128::from(COINS));
}

/// The known limit: a holder opens balances that nobody pays for, until the bridge has nothing left. Both directions stay
/// open, because they pay for themselves. Transfers to new addresses stop, until anybody sends coins.
#[test]
fn what_holders_use_up_can_be_refilled() {
    let world = rich(World::priced(0));
    let mut opened = 0;
    while send(&world, "alice", numbered(opened), XLM).is_success() {
        world.pass(0);
        opened += 1;
        assert!(opened < 100);
    }
    println!(
        "{opened} balances, {} coins left",
        world.coins(world.bridge)
    );
    let prices = bridge_settings(world.client).deposits;
    let next = |sequence: u32, name: &str| {
        let locked = Locked::one_of(sequence, sequence as u8, who(name), 5 * XLM);
        let decision = decide(sequence, header(sequence, [6; 32], &locked.results));
        submit(&world, client_settings().ledger, &decision, true).assert_success();
        world.pass(0);
        mint(&world, prices.paid + prices.balance, &locked).assert_success();
        world.pass(0);
        burn(&world, name, prices.burn, 2 * XLM).assert_success();
        world.pass(0);
    };
    next(11, "bob");
    // Who pays leaves a little more than the entry needs, and that is used up as well.
    while send(&world, "alice", numbered(opened), XLM).is_success() {
        world.pass(0);
        opened += 1;
        assert!(opened < 100);
    }
    let bridge = world.bridge;
    world
        .paying("anybody", bridge, 0, move || {
            coin().transfer(&bridge, 1_000_000)
        })
        .assert_success();
    world.pass(0);
    send(&world, "alice", numbered(opened), XLM).assert_success();
    next(12, "carol");
}
