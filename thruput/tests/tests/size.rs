//! How much fits into one call of a guest. Needs `THRUPUT_GUEST=1`, because native code has all the memory it wants.
#![allow(clippy::unwrap_used)]

use thruput_sdk::TransactResult;
use toketoke_thruput_tests::stellar::{
    self, ESCROW, decide, externalize, header, lock, network, sha256, sign, validators, value,
};
use toketoke_thruput_tests::{Locked, World, XLM, guest, who};

/// The same as in `builder/src/calls.ts`. The transaction set or the results, with all that comes with them.
const PIECE: usize = 40_000;
/// What `.cargo/config.toml` gives the guests. Below it is nothing that would notice an overflow.
const STACK: u32 = 0x2000;

/// The largest size for which `call` succeeds, in steps, and the most stack that any of them took.
fn most(call: impl Fn(usize) -> TransactResult) -> usize {
    let mut most = 0;
    for size in (PIECE / 2..65_000).step_by(500) {
        let result = call(size);
        if !result.is_success() {
            break;
        }
        let stack = result
            .rv32_stack_usage_records()
            .iter()
            .filter_map(|used| used.bytes_used())
            .max()
            .unwrap();
        assert!(stack <= STACK * 3 / 4, "{stack} bytes of stack for {size}");
        if most == 0 {
            println!("{stack} bytes of stack");
        }
        most = size;
    }
    most
}

#[test]
fn a_piece_of_a_set_fits() {
    if !guest() {
        return;
    }
    let submitted = |world: &World, set: usize, length: usize| {
        let mut d = decide(10, header(10, [6; 32], b"results"));
        d.set = stellar::set(&d.header, set);
        let pledges = externalize(&value(sha256(&d.set)));
        d.statements = validators()
            .iter()
            .map(|key| sign(key, network(), 11, pledges.clone()))
            .collect();
        let client = world.stellar();
        world.alone("relayer", move || {
            let statements: Vec<&[u8]> = d.statements.iter().map(Vec::as_slice).collect();
            client.submit(&d.header, &statements, &d.set[..length], length == set);
        })
    };
    let whole = most(|size| submitted(&World::new(), size, size));
    let first = most(|size| submitted(&World::new(), size + 1, size));
    let next = most(|size| {
        let world = World::new();
        submitted(&world, size + 100, 36).assert_success();
        let client = world.stellar();
        world.run("relayer", move || {
            client.resume(10, 36, &vec![0xab; size], false)
        })
    });
    println!("a set: {whole} at once, {first} as the first piece, {next} as another one");
    assert!(whole.min(first).min(next) >= PIECE + 2_000);
}

#[test]
fn results_fit() {
    if !guest() {
        return;
    }
    let locked = |size: usize| {
        let outcome = stellar::outcome(&[lock(ESCROW, [1; 32], *who("alice"), 5 * XLM)]);
        let mut results: Vec<_> = (0..(size - outcome.len()) / 92)
            .map(|i| stellar::succeeded(sha256(&i.to_be_bytes()), b"another"))
            .collect();
        results.push(stellar::succeeded([2; 32], &outcome));
        Locked {
            sequence: 10,
            transaction: [2; 32],
            results: stellar::results(&results),
            outcome,
        }
    };
    let whole = most(|size| {
        let (world, locked) = (World::new(), locked(size));
        world.know(10, &locked.results);
        let bridge = world.bridge();
        world.run("anybody", move || locked.mint(&bridge, 0))
    });
    let piece = most(|size| {
        let (world, locked) = (World::new(), locked(size));
        world.know(10, &locked.results);
        let bridge = world.bridge();
        world.run("anybody", move || {
            bridge.begin(10, &locked.transaction, &locked.results, true)
        })
    });
    println!("results: {whole} at once with the outcome, {piece} as a piece");
    assert!(whole.min(piece) >= PIECE + 2_000);
}
