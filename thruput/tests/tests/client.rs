//! What the client believes, and what it does not.
#![allow(clippy::unwrap_used)]

use stellar_xdr::{
    ScpBallot, ScpNomination, ScpStatementConfirm, ScpStatementPledges, ScpStatementPrepare, Value,
};
use thruput_sdk::*;
use toketoke_thruput_client::{Error, KEPT, Ledger, StellarClient};
use toketoke_thruput_tests::stellar::{
    self, Decision, decide, dropped, externalize, header, network, public, sha256, sign,
    validators, value,
};
use toketoke_thruput_tests::{START, World, client_settings, who};

/// What testnet signed. `builder/test/record.ts` fetched it.
macro_rules! recorded {
    ($name:literal) => {
        Decision {
            sequence: 0,
            header: include_bytes!(concat!("../../fixtures/", $name, "/header.xdr")).to_vec(),
            statements: vec![
                include_bytes!(concat!("../../fixtures/", $name, "/statement-0.xdr")).to_vec(),
                include_bytes!(concat!("../../fixtures/", $name, "/statement-1.xdr")).to_vec(),
                include_bytes!(concat!("../../fixtures/", $name, "/statement-2.xdr")).to_vec(),
            ],
            set: include_bytes!(concat!("../../fixtures/", $name, "/set.xdr")).to_vec(),
        }
    };
}

const REAL: u32 = 6_547_442;
const LARGE: u32 = 6_547_412;

/// A client that believes the validators of testnet.
fn testnet() -> World {
    let mut settings = client_settings();
    settings.network = sha256(b"Test SDF Network ; September 2015");
    // The key is in a statement after its type.
    settings.validators = recorded!("real")
        .statements
        .iter()
        .map(|s| s[4..36].try_into().unwrap())
        .collect();
    settings.validators.sort();
    settings.since = 1_798_000_000;
    World::with(settings, |_| {})
}

fn known(world: &World, sequence: u32) -> Option<Ledger> {
    let client = world.stellar();
    world.view(move || client.ledger(sequence))
}

fn refused(world: &World, decision: &Decision, error: Error) {
    let found: Error = world.submit(decision).assert_abort_as();
    assert_eq!(format!("{found:?}"), format!("{error:?}"));
}

fn honest(sequence: u32) -> Decision {
    decide(sequence, header(sequence, [6; 32], b"results"))
}

#[test]
fn believes_testnet() {
    let world = testnet();
    for statements in [0..2, 1..3, 0..3] {
        let mut decision = recorded!("real");
        decision.statements = decision.statements[statements].to_vec();
        world.submit(&decision).assert_success();
    }
    let decision = recorded!("real");
    let ledger = known(&world, REAL).unwrap();
    assert_eq!(ledger.hash, sha256(&decision.header));
    assert_eq!(
        ledger.results,
        sha256(include_bytes!("../../fixtures/real/results.xdr"))
    );
    assert_eq!(ledger.at, START);
}

/// The largest set that we found: 105,944 bytes, in pieces.
#[test]
fn believes_a_set_that_fits_into_no_call() {
    let world = testnet();
    let decision = recorded!("large");
    assert_eq!(decision.set.len(), 105_944);
    bring(&world, "relayer", &decision, LARGE, 40_000);
    assert_eq!(known(&world, LARGE).unwrap().hash, sha256(&decision.header));
    let client = world.stellar();
    assert_eq!(world.view(move || client.progress(&who("relayer"))), None);
}

fn first(world: &World, name: &str, decision: &Decision, length: usize) -> TransactResult {
    let (client, decision) = (world.stellar(), decision.clone());
    world.alone(name, move || {
        let statements: Vec<&[u8]> = decision.statements.iter().map(Vec::as_slice).collect();
        client.submit(
            &decision.header,
            &statements,
            &decision.set[..length],
            false,
        );
    })
}

fn next(
    world: &World,
    name: &str,
    sequence: u32,
    at: usize,
    piece: &[u8],
    last: bool,
) -> TransactResult {
    let (client, piece) = (world.stellar(), piece.to_vec());
    world.alone(name, move || {
        client.resume(sequence, at as u64, &piece, last)
    })
}

fn bring(world: &World, name: &str, decision: &Decision, sequence: u32, piece: usize) {
    first(world, name, decision, piece).assert_success();
    for (i, part) in decision.set.chunks(piece).enumerate().skip(1) {
        let at = i * piece;
        next(
            world,
            name,
            sequence,
            at,
            part,
            at + part.len() == decision.set.len(),
        )
        .assert_success();
    }
}

#[test]
fn one_of_three_is_not_enough() {
    let world = World::new();
    let mut decision = honest(10);
    decision.statements.truncate(1);
    refused(&world, &decision, Error::TooFewSignatures);
    decision.statements.clear();
    refused(&world, &decision, Error::TooFewSignatures);
    assert_eq!(known(&world, 10), None);
}

#[test]
fn a_validator_counts_once() {
    let world = World::new();
    let mut decision = honest(10);
    decision.statements[1] = decision.statements[0].clone();
    refused(&world, &decision, Error::NotAValidator);
}

#[test]
fn a_stranger_does_not_count() {
    let world = World::new();
    let mut decision = honest(10);
    let stranger = ed25519_dalek::SigningKey::from_bytes(&[99; 32]);
    assert!(
        !validators()
            .iter()
            .any(|key| public(key) == public(&stranger))
    );
    decision.statements[1] = sign(
        &stranger,
        network(),
        11,
        externalize(&value(sha256(&decision.set))),
    );
    refused(&world, &decision, Error::NotAValidator);
}

#[test]
fn another_network_does_not_count() {
    let world = World::new();
    let mut decision = honest(10);
    let pledges = externalize(&value(sha256(&decision.set)));
    decision.statements = validators()
        .iter()
        .map(|key| sign(key, sha256(b"mainnet"), 11, pledges.clone()))
        .collect();
    refused(&world, &decision, Error::BadSignature);
}

#[test]
fn a_bad_signature_spoils_all() {
    let world = World::new();
    let mut decision = honest(10);
    let last = decision.statements[2].len() - 1;
    decision.statements[2][last] ^= 1;
    refused(&world, &decision, Error::BadSignature);
}

/// Before a decision validators sign that they would accept it. That is no decision, and there can be two of them.
#[test]
fn a_prepare_is_no_decision() {
    let world = World::new();
    let honest = honest(10);
    let ScpStatementPledges::Externalize(pledge) = externalize(&value(sha256(&honest.set))) else {
        panic!()
    };
    let ballot: ScpBallot = pledge.commit;
    let quorum_set_hash = pledge.commit_quorum_set_hash;
    let value: Value = ballot.value.clone();
    for pledges in [
        ScpStatementPledges::Prepare(ScpStatementPrepare {
            quorum_set_hash: quorum_set_hash.clone(),
            ballot: ballot.clone(),
            prepared: Some(ballot.clone()),
            prepared_prime: None,
            n_c: 1,
            n_h: 1,
        }),
        ScpStatementPledges::Confirm(ScpStatementConfirm {
            ballot,
            n_prepared: 1,
            n_commit: 1,
            n_h: 1,
            quorum_set_hash: quorum_set_hash.clone(),
        }),
        ScpStatementPledges::Nominate(ScpNomination {
            quorum_set_hash,
            votes: [value.clone()].try_into().unwrap(),
            accepted: [value].try_into().unwrap(),
        }),
    ] {
        let mut decision = honest.clone();
        decision.statements = validators()
            .iter()
            .map(|key| sign(key, network(), 11, pledges.clone()))
            .collect();
        refused(&world, &decision, Error::Malformed);
    }
}

#[test]
fn statements_have_to_agree() {
    let world = World::new();
    let mut decision = honest(10);
    decision.statements[1] = sign(
        &validators()[1],
        network(),
        11,
        externalize(&value([7; 32])),
    );
    refused(&world, &decision, Error::Disagreement);
    decision.statements[1] = sign(
        &validators()[1],
        network(),
        12,
        externalize(&value(sha256(&decision.set))),
    );
    refused(&world, &decision, Error::Disagreement);
}

#[test]
fn a_changed_set_is_refused() {
    let world = World::new();
    let mut decision = honest(10);
    *decision.set.last_mut().unwrap() ^= 1;
    refused(&world, &decision, Error::WrongSet);
    decision.set.push(0);
    refused(&world, &decision, Error::WrongSet);
    decision.set.clear();
    refused(&world, &decision, Error::Malformed);
}

#[test]
fn a_changed_header_is_refused() {
    let world = World::new();
    let mut decision = honest(10);
    decision.header = header(10, [6; 32], b"better results");
    refused(&world, &decision, Error::WrongHeader);
    // The set can name it too, but then it is another set.
    decision.set = stellar::set(&decision.header, 200);
    refused(&world, &decision, Error::WrongSet);
}

/// The set names a header of our choice only if the validators made it, but the sequence is checked too.
#[test]
fn the_decision_is_about_the_ledger_after() {
    let world = World::new();
    let mut decision = honest(10);
    let pledges = externalize(&value(sha256(&decision.set)));
    decision.statements = validators()
        .iter()
        .map(|key| sign(key, network(), 10, pledges.clone()))
        .collect();
    refused(&world, &decision, Error::WrongHeader);
}

#[test]
fn a_dropped_set_needs_none() {
    let world = World::new();
    let mut decision = honest(10);
    let statements = |previous| -> Vec<_> {
        validators()
            .iter()
            .map(|key| sign(key, network(), 11, externalize(&dropped(previous))))
            .collect()
    };
    decision.statements = statements(sha256(&decision.header));
    refused(&world, &decision, Error::WrongSet);
    decision.set.clear();
    world.submit(&decision).assert_success();
    assert!(known(&world, 10).is_some());
    decision.statements = statements([7; 32]);
    refused(&world, &decision, Error::WrongHeader);
}

#[test]
fn pieces_come_in_order_and_from_one_caller() {
    let world = World::new();
    let mut decision = honest(10);
    decision.set = stellar::set(&decision.header, 1000);
    let pledges = externalize(&value(sha256(&decision.set)));
    decision.statements = validators()
        .iter()
        .map(|key| sign(key, network(), 11, pledges.clone()))
        .collect();
    let set = decision.set.clone();
    let wrong = |result: TransactResult, error: Error| {
        assert_eq!(
            format!("{:?}", result.assert_abort_as::<Error>()),
            format!("{error:?}")
        );
    };
    wrong(next(&world, "alice", 10, 0, &set, true), Error::WrongPiece);
    first(&world, "alice", &decision, 300).assert_success();
    wrong(
        next(&world, "bob", 10, 300, &set[300..], true),
        Error::WrongPiece,
    );
    wrong(
        next(&world, "alice", 11, 300, &set[300..], true),
        Error::WrongPiece,
    );
    wrong(
        next(&world, "alice", 10, 299, &set[299..], true),
        Error::WrongPiece,
    );
    wrong(
        next(&world, "alice", 10, 300, &set[301..], true),
        Error::WrongSet,
    );
    wrong(
        next(&world, "alice", 10, 300, &set[300..999], true),
        Error::WrongSet,
    );
    assert_eq!(known(&world, 10), None);
    // Bob does not disturb Alice, and can do it with other pieces.
    first(&world, "bob", &decision, 36).assert_success();
    next(&world, "alice", 10, 300, &set[300..], true).assert_success();
    next(&world, "bob", 10, 36, &set[36..], true).assert_success();
    assert!(known(&world, 10).is_some());
    wrong(
        next(&world, "alice", 10, 1000, &[], true),
        Error::WrongPiece,
    );
}

/// Two pieces in one block both follow the same one. If both counted, the second would be lost and the hash wrong.
#[test]
fn two_next_pieces_in_one_block_do_no_harm() {
    let world = World::new();
    let mut decision = honest(10);
    decision.set = stellar::set(&decision.header, 1000);
    let pledges = externalize(&value(sha256(&decision.set)));
    decision.statements = validators()
        .iter()
        .map(|key| sign(key, network(), 11, pledges.clone()))
        .collect();
    first(&world, "alice", &decision, 300).assert_success();
    for piece in [300..500, 300..600] {
        let (client, set, at) = (world.stellar(), decision.set.clone(), piece.start as u64);
        let _ = world.run("alice", move || client.resume(10, at, &set[piece], false));
    }
    world.pass(0);
    let client = world.stellar();
    let (_, at) = world.view(move || client.progress(&who("alice"))).unwrap();
    next(
        &world,
        "alice",
        10,
        at as usize,
        &decision.set[at as usize..],
        true,
    )
    .assert_success();
    assert!(known(&world, 10).is_some());
}

/// From a known ledger back, with nothing but headers.
#[test]
fn a_known_ledger_leads_to_those_before() {
    let world = World::new();
    let eight = header(8, [6; 32], b"eight");
    let nine = header(9, sha256(&eight), b"nine");
    let link = |header: &[u8]| {
        let (client, header) = (world.stellar(), header.to_vec());
        world.alone("relayer", move || client.link(&header))
    };
    assert!(matches!(
        link(&nine).assert_abort_as(),
        Error::UnknownLedger
    ));
    world
        .submit(&decide(10, header(10, sha256(&nine), b"ten")))
        .assert_success();
    assert!(matches!(
        link(&eight).assert_abort_as(),
        Error::UnknownLedger
    ));
    assert!(matches!(
        link(&header(9, sha256(&eight), b"other")).assert_abort_as(),
        Error::WrongHeader
    ));
    link(&nine).assert_success();
    link(&eight).assert_success();
    assert_eq!(known(&world, 8).unwrap().results, sha256(b"eight"));
}

/// A test network that starts again has the same passphrase and the same validators, and what they signed before is still
/// signed. Without `since` whoever kept it could put it where a new ledger goes, and no lock in that could be proven.
#[test]
fn what_was_signed_before_a_reset_does_not_count() {
    let world = World::new();
    let at = |closed: u64, results: &[u8]| {
        let mut decision = decide(10, header(10, [6; 32], results));
        let pledges = externalize(&stellar::closed(sha256(&decision.set), closed));
        decision.statements = validators()
            .iter()
            .map(|key| sign(key, network(), 11, pledges.clone()))
            .collect();
        decision
    };
    for closed in [0, stellar::CLOSED - 1] {
        refused(&world, &at(closed, b"before the reset"), Error::TooOld);
    }
    assert_eq!(known(&world, 10), None);
    world
        .submit(&at(stellar::CLOSED, b"after it"))
        .assert_success();
    assert_eq!(known(&world, 10).unwrap().results, sha256(b"after it"));
}

/// If the validators sign two histories, the first one stays.
#[test]
fn a_fork_changes_nothing() {
    let world = World::new();
    world.submit(&honest(10)).assert_success();
    let before = known(&world, 10);
    refused(
        &world,
        &decide(10, header(10, [6; 32], b"another history")),
        Error::Conflict,
    );
    assert_eq!(known(&world, 10), before);
    // The same one again is fine.
    world.submit(&honest(10)).assert_success();
}

/// Of two relayers that bring the same ledger in the same block one has to come again. Both would pay for it otherwise.
#[test]
fn the_same_ledger_twice_in_one_block() {
    let world = World::new();
    let submit = |name: &str| {
        let (client, d) = (world.stellar(), honest(10));
        world.run(name, move || {
            let statements: Vec<&[u8]> = d.statements.iter().map(Vec::as_slice).collect();
            client.submit(&d.header, &statements, &d.set, true);
        })
    };
    submit("alice").assert_success();
    submit("bob").assert_commit_failed_nondeterministically();
    world.pass(0);
    assert!(known(&world, 10).is_some());
    submit("bob").assert_success();
}

#[test]
fn old_things_can_be_deleted_by_anybody() {
    let world = World::new();
    world.submit(&honest(10)).assert_success();
    first(&world, "alice", &honest(11), 50).assert_success();
    let forget = || {
        let client = world.stellar();
        world.alone("anybody", move || client.forget(10))
    };
    let abandon = || {
        let client = world.stellar();
        world.alone("anybody", move || client.abandon(&who("alice")))
    };
    world.pass(KEPT - 1);
    assert!(matches!(forget().assert_abort_as(), Error::TooEarly));
    assert!(matches!(abandon().assert_abort_as(), Error::TooEarly));
    world.pass(1);
    forget().assert_success();
    abandon().assert_success();
    assert_eq!(known(&world, 10), None);
    world.submit(&honest(10)).assert_success();
}

fn deploy(
    world: &World,
    change: impl FnOnce(&mut toketoke_thruput_client::Settings),
) -> TransactResult {
    let (code, mut settings) = (world.client_code, client_settings());
    change(&mut settings);
    world.alone("other", move || {
        let address = deploy_contract(&SHA256Hash::new([3; 32]), &code);
        StellarClient::new(&address).set_up(&settings);
    })
}

#[test]
fn settings_have_to_make_sense() {
    let world = World::new();
    let bad: [fn(&mut toketoke_thruput_client::Settings); 8] = [
        |s| s.quorum = 1,
        |s| s.quorum = 4,
        |s| s.quorum = 0,
        |s| s.validators.reverse(),
        |s| s.validators[1] = s.validators[0],
        |s| s.validators = (0..31).map(|i| [i; 32]).collect(),
        |s| s.ledger = 0,
        |s| s.reading = -1,
    ];
    for change in bad {
        assert!(matches!(
            deploy(&world, change).assert_abort_as(),
            Error::BadSettings
        ));
    }
    deploy(&world, |_| {}).assert_success();
}

/// A method can return 1,024 bytes.
#[test]
fn the_longest_settings_can_be_read() {
    let mut settings = client_settings();
    settings.validators = (0..30).map(|i| [i; 32]).collect();
    settings.quorum = 16;
    let world = World::with(settings.clone(), |_| {});
    let client = world.stellar();
    assert_eq!(world.view(move || client.settings()), settings);
}

#[test]
fn settings_are_final() {
    let world = World::new();
    let client = world.stellar();
    let result = world.alone("deployer", move || client.set_up(&client_settings()));
    assert!(matches!(result.assert_abort_as(), Error::AlreadySetUp));
    let client = world.stellar();
    assert_eq!(world.view(move || client.settings()), client_settings());
}

/// Why the set-up has to be in the transaction of the deployment: whoever comes first wins. Of two in the same block,
/// which both see no settings, one is included.
#[test]
fn without_an_atomic_set_up_a_stranger_can_be_first() {
    let world = World::empty();
    let code = world.client_code;
    let result = world.alone("deployer", move || {
        deploy_contract(&SHA256Hash::new([1; 32]), &code)
    });
    result.assert_success();
    let address: ContractAddress = result.assert_return_as();
    let set_up = |name: &str, key: u8| {
        let mut settings = client_settings();
        settings.validators = vec![[key; 32]];
        settings.quorum = 1;
        world.run(name, move || StellarClient::new(&address).set_up(&settings))
    };
    set_up("stranger", 66).assert_success();
    set_up("deployer", 1).assert_commit_failed_nondeterministically();
    world.pass(0);
    assert!(matches!(
        set_up("deployer", 1).assert_abort_as(),
        Error::AlreadySetUp
    ));
}
