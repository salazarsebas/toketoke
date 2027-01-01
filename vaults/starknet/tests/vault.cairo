use snforge_std::signature::secp256k1_curve::{Secp256k1CurveKeyPairImpl, Secp256k1CurveSignerImpl};
use snforge_std::signature::{KeyPair, KeyPairTrait, SignerTrait};
use snforge_std::{
    ContractClass, ContractClassTrait, DeclareResultTrait, EventSpyAssertionsTrait, declare,
    replace_bytecode, spy_events, start_cheat_block_timestamp_global, start_cheat_caller_address,
    start_cheat_chain_id_global, stop_cheat_caller_address,
};
use starknet::eth_signature::is_eth_signature_valid;
use starknet::secp256_trait::Signature as Ecdsa;
use starknet::secp256k1::Secp256k1Point;
use starknet::{ContractAddress, EthAddress};
use toketoke_vault::coin::{ICoinDispatcher, ICoinDispatcherTrait};
use toketoke_vault::deposit_address::{IDepositAddressDispatcher, IDepositAddressDispatcherTrait};
use toketoke_vault::digest::{
    Action, Order, Release, commit, groups_hash, order_digest, release_digest,
};
use toketoke_vault::vault::{
    Guardians, IVaultDispatcher, IVaultDispatcherTrait, IVaultSafeDispatcher,
    IVaultSafeDispatcherTrait, Settings, Signature, Signers, Vault,
};
use crate::coin::{IMockDispatcher, IMockDispatcherTrait};
use crate::vectors;

const UNIT: u256 = 100_000_000_000;
const DAY: u64 = 86_400;
const START: u64 = vectors::NOW;
const QUIET: u64 = 182 * DAY;
const DELAY: u64 = 14 * DAY;
const ORDER: u256 = 0xfffffffffffffffffffffffffffffffebaaedce6af48a03bbfd25e8cd0364141;
const COMMIT: u256 = 0xf000000000000000000000000000000100000000000000000000000000000002;

#[derive(Drop, Copy)]
struct Setup {
    vault: IVaultDispatcher,
    coin: ContractAddress,
}

fn address(word: u256) -> ContractAddress {
    let felt: felt252 = word.try_into().unwrap();
    felt.try_into().unwrap()
}

fn recipient() -> ContractAddress {
    address(vectors::RECIPIENT)
}

fn names(words: Array<felt252>) -> Array<EthAddress> {
    let mut names = array![];
    for word in words {
        names.append(word.try_into().unwrap());
    }
    names
}

fn class(name: ByteArray) -> ContractClass {
    *declare(name).unwrap().contract_class()
}

/// The settings of the vault in the vectors, with room for its release.
fn settings() -> Settings {
    Settings {
        coin: address(vectors::COIN),
        deposit_class: class("DepositAddress").class_hash,
        stellar: vectors::STELLAR,
        gateway: vectors::GATEWAY,
        minimum: 10_000,
        maximum: 20_000_000,
        burst: 20_000_000,
        per_day: 86_400_000,
        quiet: QUIET,
        delay: DELAY,
    }
}

/// The first guardians of the vectors.
fn ours() -> Guardians {
    Guardians {
        operators: names(vectors::operators()),
        operator_quorum: 5,
        cosigners: names(vectors::cosigners()),
        cosigner_quorum: 2,
        recovery: names(vectors::recovery()),
        recovery_quorum: 3,
    }
}

/// And the ones after them.
fn theirs() -> Guardians {
    Guardians {
        operators: names(vectors::next_operators()),
        operator_quorum: 3,
        cosigners: names(vectors::next_cosigners()),
        cosigner_quorum: 3,
        recovery: names(vectors::next_recovery()),
        recovery_quorum: 2,
    }
}

fn calldata(settings: Settings, guardians: Guardians) -> Array<felt252> {
    let mut calldata = array![];
    settings.serialize(ref calldata);
    guardians.serialize(ref calldata);
    calldata
}

fn deploy_at(at: ContractAddress, settings: Settings) -> IVaultDispatcher {
    let calldata = calldata(settings, ours());
    class("Vault").deploy_at(@calldata, at).unwrap();
    IVaultDispatcher { contract_address: at }
}

fn setup() -> Setup {
    setup_at(vectors::VAULT)
}

fn setup_at(vault: u256) -> Setup {
    start_cheat_block_timestamp_global(START);
    let coin = address(vectors::COIN);
    // The test network has STRK already, so the mock takes its place.
    replace_bytecode(coin, class("MockCoin").class_hash).unwrap();
    Setup { vault: deploy_at(address(vault), settings()), coin }
}

fn mint(setup: Setup, to: ContractAddress, units: u128) {
    IMockDispatcher { contract_address: setup.coin }.mint(to, units.into() * UNIT);
}

fn balance(setup: Setup, owner: ContractAddress) -> u256 {
    ICoinDispatcher { contract_address: setup.coin }.balance_of(owner)
}

/// Coins in the vault, without a deposit.
fn fill(setup: Setup, units: u128) {
    mint(setup, setup.vault.contract_address, units);
}

/// The first `count` signatures of a group.
fn first(signatures: Array<Signature>, count: u32) -> Array<Signature> {
    let mut some = array![];
    for i in 0..count {
        some.append(*signatures[i]);
    }
    some
}

#[derive(Drop)]
struct Call {
    id: u256,
    recipient: ContractAddress,
    units: u128,
    operators: u32,
    operator_signatures: Array<Signature>,
    cosigners: u32,
    cosigner_signatures: Array<Signature>,
}

/// The release of the vectors, signed by the first guardians of each group.
fn vector_call() -> Call {
    Call {
        id: vectors::ID,
        recipient: recipient(),
        units: vectors::UNITS,
        operators: 0b11111,
        operator_signatures: first(vectors::operator_signatures(), 5),
        cosigners: 0b11,
        cosigner_signatures: first(vectors::cosigner_signatures(), 2),
    }
}

fn release(setup: Setup, call: Call) {
    let Call {
        id, recipient, units, operators, operator_signatures, cosigners, cosigner_signatures,
    } = call;
    setup
        .vault
        .release(
            id,
            recipient,
            units,
            Signers { bitmap: operators, signatures: operator_signatures },
            Signers { bitmap: cosigners, signatures: cosigner_signatures },
        );
}

#[feature("safe_dispatcher")]
fn refused(setup: Setup, call: Call, reason: felt252) {
    let Call {
        id, recipient, units, operators, operator_signatures, cosigners, cosigner_signatures,
    } = call;
    let vault = IVaultSafeDispatcher { contract_address: setup.vault.contract_address };
    let result = vault
        .release(
            id,
            recipient,
            units,
            Signers { bitmap: operators, signatures: operator_signatures },
            Signers { bitmap: cosigners, signatures: cosigner_signatures },
        );
    assert_eq!(*result.expect_err('it went through')[0], reason);
}

fn sign(key: u256, digest: u256) -> Signature {
    let pair: KeyPair<u256, Secp256k1Point> = KeyPairTrait::from_secret_key(key);
    let (r, mut s) = pair.sign(digest).unwrap();
    if s > ORDER / 2 {
        s = ORDER - s;
    }
    let point = pair.public_key;
    let name = starknet::eth_signature::public_key_point_to_eth_address(point);
    let even = is_eth_signature_valid(digest, Ecdsa { r, s, y_parity: false }, name).is_ok();
    Signature { r, s, v: if even {
        27
    } else {
        28
    } }
}

/// A release that guardians signed just now.
fn signed(setup: Setup, id: u256, units: u128) -> Call {
    signed_for(setup, id, units, setup.vault.guardian_set())
}

fn signed_for(setup: Setup, id: u256, units: u128, guardian_set: u32) -> Call {
    let digest = release_digest(
        Release {
            stellar: vectors::STELLAR,
            gateway: vectors::GATEWAY,
            network: vectors::NETWORK,
            vault: {
                let vault: felt252 = setup.vault.contract_address.into();
                vault.into()
            },
            coin: vectors::COIN,
            id,
            recipient: vectors::RECIPIENT,
            units,
            guardian_set,
        },
    );
    let mut operator_signatures = array![];
    let keys = vectors::operator_keys();
    for i in 0..5_u32 {
        operator_signatures.append(sign(*keys[i], digest));
    }
    let keys = vectors::cosigner_keys();
    let cosigner_signatures = array![sign(*keys[0], digest), sign(*keys[1], digest)];
    Call {
        id,
        recipient: recipient(),
        units,
        operators: 0b11111,
        operator_signatures,
        cosigners: 0b11,
        cosigner_signatures,
    }
}

#[test]
fn the_digest_is_that_of_the_vectors() {
    let digest = release_digest(
        Release {
            stellar: vectors::STELLAR,
            gateway: vectors::GATEWAY,
            network: vectors::NETWORK,
            vault: vectors::VAULT,
            coin: vectors::COIN,
            id: vectors::ID,
            recipient: vectors::RECIPIENT,
            units: vectors::UNITS,
            guardian_set: 1,
        },
    );
    assert_eq!(digest, vectors::DIGEST);
}

#[test]
fn the_release_of_the_vectors_pays_once() {
    let setup = setup();
    fill(setup, 20_000_000);
    let mut spy = spy_events();
    release(setup, vector_call());

    assert_eq!(balance(setup, recipient()), vectors::UNITS.into() * UNIT);
    assert!(setup.vault.is_released(vectors::ID));
    assert_eq!(setup.vault.available(), 20_000_000 - vectors::UNITS);
    let paid = Vault::Released { id: vectors::ID, recipient: recipient(), units: vectors::UNITS };
    spy.assert_emitted(@array![(setup.vault.contract_address, Vault::Event::Released(paid))]);
    refused(setup, vector_call(), 'already released');
}

#[test]
fn any_guardians_of_a_group_will_do() {
    let setup = setup();
    fill(setup, 20_000_000);
    let mut call = vector_call();
    let all = vectors::operator_signatures();
    call.operators = 0b1110110;
    call.operator_signatures = array![*all[1], *all[2], *all[4], *all[5], *all[6]];
    let all = vectors::cosigner_signatures();
    call.cosigners = 0b101;
    call.cosigner_signatures = array![*all[0], *all[2]];
    release(setup, call);
    assert!(setup.vault.is_released(vectors::ID));
}

#[test]
fn one_signature_too_few_or_too_many() {
    let setup = setup();
    fill(setup, 20_000_000);
    let mut call = vector_call();
    call.operators = 0b1111;
    call.operator_signatures = first(vectors::operator_signatures(), 4);
    refused(setup, call, 'not a quorum');

    let mut call = vector_call();
    call.operators = 0b111111;
    call.operator_signatures = first(vectors::operator_signatures(), 6);
    refused(setup, call, 'not a quorum');

    let mut call = vector_call();
    call.cosigners = 0b1;
    call.cosigner_signatures = first(vectors::cosigner_signatures(), 1);
    refused(setup, call, 'not a quorum');

    let mut call = vector_call();
    call.operators = 0b111111;
    refused(setup, call, 'too many signers');

    let mut call = vector_call();
    call.operators = 0b1111;
    refused(setup, call, 'not a quorum');

    // Nobody has the eighth bit.
    let mut call = vector_call();
    call.operators = 0b10011111;
    refused(setup, call, 'too many signers');
}

#[test]
fn a_signature_of_somebody_else() {
    let setup = setup();
    fill(setup, 20_000_000);
    let digest = vectors::DIGEST;
    let mut call = signed(setup, vectors::ID, vectors::UNITS);
    let cosigner = *call.cosigner_signatures[1];
    call.cosigner_signatures = array![sign(0x1234, digest), cosigner];
    refused(setup, call, 'bad signature');

    // A co-signer is an outsider among the operators.
    let mut call = vector_call();
    let ours = vectors::operator_signatures();
    let theirs = *vectors::cosigner_signatures()[0];
    call.operator_signatures = array![theirs, *ours[1], *ours[2], *ours[3], *ours[4]];
    refused(setup, call, 'bad signature');
}

#[test]
fn the_same_guardian_twice() {
    let setup = setup();
    fill(setup, 20_000_000);
    let mut call = vector_call();
    let all = vectors::operator_signatures();
    call.operator_signatures = array![*all[0], *all[0], *all[2], *all[3], *all[4]];
    refused(setup, call, 'bad signature');
}

#[test]
fn only_the_low_s_and_the_two_v() {
    let setup = setup();
    fill(setup, 20_000_000);
    let all = vectors::operator_signatures();
    let Signature { r, s, v } = *all[0];

    let mut call = vector_call();
    let twin = Signature { r, s: ORDER - s, v: 55 - v };
    call.operator_signatures = array![twin, *all[1], *all[2], *all[3], *all[4]];
    refused(setup, call, 'high s');

    let mut call = vector_call();
    let odd = Signature { r, s, v: v - 27 };
    call.operator_signatures = array![odd, *all[1], *all[2], *all[3], *all[4]];
    refused(setup, call, 'bad v');
}

#[test]
fn a_changed_release() {
    let setup = setup();
    fill(setup, 20_000_000);
    let mut call = vector_call();
    call.id += 1;
    refused(setup, call, 'bad signature');

    let mut call = vector_call();
    call.recipient = address(0xbad);
    refused(setup, call, 'bad signature');

    let mut call = vector_call();
    call.units += 1;
    refused(setup, call, 'bad signature');

    let mut call = vector_call();
    call.recipient = address(0);
    refused(setup, call, 'no recipient');
}

#[test]
fn another_gateway_or_vault_or_network() {
    let at = address(vectors::VAULT + 1);
    // Same settings, another address.
    let other = Setup { vault: deploy_at(at, settings()), ..setup_at(vectors::VAULT + 2) };
    refused(other, vector_call(), 'bad signature');

    let gateway = vectors::GATEWAY + 1;
    let other = deploy_at(address(vectors::VAULT), Settings { gateway, ..settings() });
    refused(Setup { vault: other, ..setup_at(vectors::VAULT + 3) }, vector_call(), 'bad signature');

    let vault = deploy_at(address(vectors::VAULT + 4), settings());
    start_cheat_chain_id_global('SN_MAIN');
    refused(Setup { vault, coin: address(vectors::COIN) }, vector_call(), 'bad signature');
}

#[test]
fn a_coin_that_refuses() {
    let setup = setup();
    IMockDispatcher { contract_address: setup.coin }.refuse(setup.vault.contract_address);
    refused(setup, vector_call(), 'transfer failed');
}

#[test]
fn the_bucket_empties_and_refills() {
    let setup = setup();
    fill(setup, 100_000_000);
    release(setup, signed(setup, 1, 20_000_000));
    assert_eq!(setup.vault.available(), 0);
    refused(setup, signed(setup, 2, 1), 'too fast');

    // 86_400_000 a day are 1000 a second.
    start_cheat_block_timestamp_global(START + 3);
    assert_eq!(setup.vault.available(), 3_000);
    refused(setup, signed(setup, 2, 3_001), 'too fast');
    release(setup, signed(setup, 2, 3_000));
    assert_eq!(setup.vault.available(), 0);
    // A call again in the same second finds nothing.
    refused(setup, signed(setup, 3, 1), 'too fast');

    start_cheat_block_timestamp_global(START + DAY);
    assert_eq!(setup.vault.available(), 20_000_000);
}

fn deposited(setup: Setup, number: u256, units: u128) -> (ContractAddress, Vault::Event) {
    let deposit = Vault::Deposit { number, commit: COMMIT, units };
    (setup.vault.contract_address, Vault::Event::Deposit(deposit))
}

#[test]
fn a_sweep_and_a_second_one() {
    let setup = setup();
    let at = setup.vault.deposit_address(COMMIT);
    mint(setup, at, 50_000);
    // Less than a unit on top, which stays in the vault.
    IMockDispatcher { contract_address: setup.coin }.mint(at, 7);
    assert_eq!(setup.vault.waiting(array![COMMIT, COMMIT + 1]), array![50_000, 0]);

    let mut spy = spy_events();
    sweep(setup, COMMIT).unwrap();
    spy.assert_emitted(@array![deposited(setup, 0, 50_000)]);
    assert_eq!(balance(setup, at), 0);
    assert_eq!(balance(setup, setup.vault.contract_address), 50_000 * UNIT + 7);

    mint(setup, at, 10_000);
    sweep(setup, COMMIT).unwrap();
    spy.assert_emitted(@array![deposited(setup, 1, 10_000)]);
    assert_eq!(balance(setup, at), 0);
}

#[test]
fn a_large_amount_becomes_several_deposits() {
    let setup = setup();
    mint(setup, setup.vault.deposit_address(COMMIT), 40_005_000);
    let mut spy = spy_events();
    sweep(setup, COMMIT).unwrap();
    // The last part would have been below the minimum, so the one before it leaves more.
    spy
        .assert_emitted(
            @array![
                deposited(setup, 0, 20_000_000), deposited(setup, 1, 19_995_000),
                deposited(setup, 2, 10_000),
            ],
        );
}

#[test]
fn a_sweep_below_the_minimum() {
    let setup = setup();
    mint(setup, setup.vault.deposit_address(COMMIT), 9_999);
    fails(sweep(setup, COMMIT), 'below minimum');
}

#[test]
#[should_panic(expected: 'not the vault')]
fn only_the_vault_flushes() {
    let setup = setup();
    let at = setup.vault.deposit_address(COMMIT);
    mint(setup, at, 10_000);
    sweep(setup, COMMIT).unwrap();
    start_cheat_caller_address(at, address(0xbad));
    IDepositAddressDispatcher { contract_address: at }.flush();
    stop_cheat_caller_address(at);
}

// Refunds.

#[feature("safe_dispatcher")]
fn refund(setup: Setup, who: ContractAddress, inner: u256, to: u256) -> Done {
    start_cheat_caller_address(setup.vault.contract_address, who);
    let done = safe(setup).refund(inner, to);
    stop_cheat_caller_address(setup.vault.contract_address);
    done
}

#[test]
fn a_refund_gives_all_of_it_back() {
    let setup = setup();
    fill(setup, 50_000);
    start_cheat_block_timestamp_global(START + 1000 * DAY);
    let me = address(0xcafe);
    let commit = commit(7, 0xcafe);
    let at = setup.vault.deposit_address(commit);
    let coin = IMockDispatcher { contract_address: setup.coin };
    let mut spy = spy_events();

    // Below the minimum and not a whole unit, at an address without its contract.
    coin.mint(at, 9);
    refund(setup, me, 7, 0xcafe).unwrap();
    assert_eq!(balance(setup, me), 9);
    // The contract is there now, and more than the maximum.
    coin.mint(at, 20_000_001 * UNIT + 3);
    refund(setup, me, 7, 0xcafe).unwrap();
    assert_eq!(balance(setup, me), 20_000_001 * UNIT + 12);
    assert_eq!(balance(setup, at), 0);
    let paid = Vault::Refunded { commit, to: me, amount: 9 };
    spy.assert_emitted(@array![(setup.vault.contract_address, Vault::Event::Refunded(paid))]);

    // The vault is as before: nothing out of it or its bucket, and no sign of life.
    assert_eq!(balance(setup, setup.vault.contract_address), 50_000 * UNIT);
    assert_eq!(setup.vault.available(), 20_000_000);
    assert_eq!(setup.vault.active(), START);
    fails(refund(setup, me, 7, 0xcafe), 'nothing there');
    // Nor at an address that never had anything.
    fails(refund(setup, me, 8, 0xcafe), 'nothing there');

    // It made no deposit: the next one is the first.
    mint(setup, at, 10_000);
    sweep(setup, commit).unwrap();
    let deposit = Vault::Deposit { number: 0, commit, units: 10_000 };
    spy.assert_emitted(@array![(setup.vault.contract_address, Vault::Event::Deposit(deposit))]);
    // And a refund also works after a sweep made the contract.
    mint(setup, at, 1);
    refund(setup, me, 7, 0xcafe).unwrap();
    assert_eq!(balance(setup, me), 20_000_002 * UNIT + 12);
}

#[test]
fn nobody_else_gets_a_refund() {
    let setup = setup();
    mint(setup, setup.vault.deposit_address(commit(7, 0xcafe)), 10_000);
    fails(refund(setup, address(0xbad), 7, 0xcafe), 'not yours');
    fails(refund(setup, address(0xbad), 7, 0xbad), 'nothing there');
    // A felt leaves room in 32 bytes, and only one way to write an address is right.
    let prime = 0x800000000000011000000000000000000000000000000000000000000000001;
    fails(refund(setup, address(0xcafe), 7, prime + 0xcafe), 'not yours');
    IMockDispatcher { contract_address: setup.coin }.refuse(setup.vault.contract_address);
    fails(refund(setup, address(0xcafe), 7, 0xcafe), 'transfer failed');
}

// Guardians.

type Done = Result<(), Array<felt252>>;

/// The secret keys of three groups, and how many of each have to sign.
#[derive(Drop)]
struct Keys {
    operators: Array<u256>,
    operator_quorum: u32,
    cosigners: Array<u256>,
    cosigner_quorum: u32,
    recovery: Array<u256>,
    recovery_quorum: u32,
}

fn our_keys() -> Keys {
    Keys {
        operators: vectors::operator_keys(),
        operator_quorum: 5,
        cosigners: vectors::cosigner_keys(),
        cosigner_quorum: 2,
        recovery: vectors::recovery_keys(),
        recovery_quorum: 3,
    }
}

fn their_keys() -> Keys {
    Keys {
        operators: vectors::next_operator_keys(),
        operator_quorum: 3,
        cosigners: vectors::next_cosigner_keys(),
        cosigner_quorum: 3,
        recovery: vectors::next_recovery_keys(),
        recovery_quorum: 2,
    }
}

#[feature("safe_dispatcher")]
fn safe(setup: Setup) -> IVaultSafeDispatcher {
    IVaultSafeDispatcher { contract_address: setup.vault.contract_address }
}

fn fails(done: Done, reason: felt252) {
    assert_eq!(*done.expect_err('it went through')[0], reason);
}

/// Signatures of the first `count` of a group.
fn signers(keys: @Array<u256>, count: u32, digest: u256) -> Signers {
    let mut signatures = array![];
    let mut bitmap = 0;
    for i in 0..count {
        signatures.append(sign(*keys[i], digest));
        bitmap = bitmap * 2 + 1;
    }
    Signers { bitmap, signatures }
}

fn taken(signatures: Array<Signature>) -> Signers {
    let mut bitmap = 0;
    for _ in 0..signatures.len() {
        bitmap = bitmap * 2 + 1;
    }
    Signers { bitmap, signatures }
}

/// As the guardians would sign it now, good for a day.
fn order(setup: Setup, action: Action, id: u256) -> Order {
    let vault: felt252 = setup.vault.contract_address.into();
    let next = if action == Action::Accept {
        1
    } else {
        0
    };
    Order {
        action,
        network: vectors::NETWORK,
        vault: vault.into(),
        coin: vectors::COIN,
        id,
        guardian_set: setup.vault.guardian_set() + next,
        expiry: starknet::get_block_timestamp() + DAY,
    }
}

/// Calls the vault for `action` and `expiry` with the signatures of `keys` under `digest`. `commit`
/// is only for a sweep, `guardians` only for a proposal and a recovery.
#[feature("safe_dispatcher")]
fn bring(
    setup: Setup,
    action: Action,
    commit: u256,
    guardians: Guardians,
    expiry: u64,
    keys: @Keys,
    digest: u256,
) -> Done {
    if action == Action::Recover {
        let holders = signers(keys.recovery, *keys.recovery_quorum, digest);
        return safe(setup).recover(guardians, expiry, holders);
    }
    let operators = signers(keys.operators, *keys.operator_quorum, digest);
    let cosigners = signers(keys.cosigners, *keys.cosigner_quorum, digest);
    match action {
        Action::Sweep => safe(setup).sweep(commit, expiry, operators, cosigners),
        Action::Propose => safe(setup).propose(guardians, expiry, operators, cosigners),
        _ => safe(setup).accept(expiry, operators, cosigners),
    }
}

fn sweep(setup: Setup, commit: u256) -> Done {
    let order = order(setup, Action::Sweep, commit);
    bring(setup, order.action, commit, ours(), order.expiry, @our_keys(), order_digest(order))
}

/// The first guardians of the vectors name others.
fn propose(setup: Setup, guardians: Guardians) -> Done {
    let order = order(setup, Action::Propose, groups_hash(@guardians));
    bring(setup, order.action, 0, guardians, order.expiry, @our_keys(), order_digest(order))
}

fn recover(setup: Setup, guardians: Guardians) -> Done {
    let order = order(setup, Action::Recover, groups_hash(@guardians));
    bring(setup, order.action, 0, guardians, order.expiry, @our_keys(), order_digest(order))
}

fn accept(setup: Setup, guardians: Guardians, keys: Keys) -> Done {
    let order = order(setup, Action::Accept, groups_hash(@guardians));
    bring(setup, order.action, 0, guardians, order.expiry, @keys, order_digest(order))
}

fn is_pending(setup: Setup, guardians: Guardians, since: u64, recovery: bool) {
    let pending = setup.vault.pending().expect('nothing pending');
    assert!(pending.guardians == guardians);
    assert_eq!(pending.since, since);
    assert_eq!(pending.recovery, recovery);
}

fn is_current(setup: Setup, guardians: Guardians, set: u32) {
    assert!(setup.vault.guardians() == guardians);
    assert_eq!(setup.vault.guardian_set(), set);
}

fn at(time: u64) {
    start_cheat_block_timestamp_global(time);
}

#[test]
fn the_orders_of_the_vectors() {
    assert_eq!(groups_hash(@ours()), vectors::GROUPS_HASH);
    assert_eq!(groups_hash(@theirs()), vectors::NEXT_GROUPS_HASH);
    for (inner, refund, both) in vectors::deposits() {
        assert_eq!(commit(inner, refund), both);
    }
    let (_, _, commit) = *vectors::deposits()[0];
    let setup = setup();
    let digests = array![
        (Action::Sweep, commit, vectors::SWEEP_DIGEST),
        (Action::Propose, vectors::NEXT_GROUPS_HASH, vectors::PROPOSE_DIGEST),
        (Action::Accept, vectors::NEXT_GROUPS_HASH, vectors::ACCEPT_DIGEST),
        (Action::Recover, vectors::NEXT_GROUPS_HASH, vectors::RECOVER_DIGEST),
    ];
    for (action, id, digest) in digests {
        let order = Order { expiry: vectors::EXPIRY, ..order(setup, action, id) };
        assert_eq!(order_digest(order), digest);
    }

    mint(setup, setup.vault.deposit_address(commit), 10_000);
    let vault = setup.vault;
    vault
        .sweep(
            commit,
            vectors::EXPIRY,
            taken(vectors::sweep_operator_signatures()),
            taken(vectors::sweep_cosigner_signatures()),
        );
    vault
        .propose(
            theirs(),
            vectors::EXPIRY,
            taken(vectors::propose_operator_signatures()),
            taken(vectors::propose_cosigner_signatures()),
        );
    vault
        .accept(
            vectors::EXPIRY,
            taken(vectors::accept_operator_signatures()),
            taken(vectors::accept_cosigner_signatures()),
        );
    is_current(setup, theirs(), 2);
}

#[test]
fn the_recovery_of_the_vectors() {
    at(START - QUIET);
    // Not `setup`, which starts at the time of the vectors.
    let vault = deploy_at(address(vectors::VAULT), settings());
    at(START);
    vault.recover(theirs(), vectors::EXPIRY, taken(vectors::recovery_signatures()));
    is_pending(Setup { vault, coin: address(vectors::COIN) }, theirs(), START, true);
}

fn all_actions() -> Array<Action> {
    // A recovery is only possible before a sign of life, and after an acceptance nothing is
    // pending.
    array![Action::Recover, Action::Sweep, Action::Propose, Action::Accept]
}

fn keys_for(action: Action) -> Keys {
    if action == Action::Accept {
        their_keys()
    } else {
        our_keys()
    }
}

/// A vault where each action could be next, if it is signed for `theirs`.
fn ready() -> (Setup, u256) {
    let setup = setup();
    propose(setup, theirs()).unwrap();
    at(START + QUIET);
    let hash = groups_hash(@theirs());
    mint(setup, setup.vault.deposit_address(hash), 10_000);
    (setup, hash)
}

#[test]
fn an_order_is_good_for_nothing_else() {
    let (setup, hash) = ready();
    for action in all_actions() {
        let keys = keys_for(action);
        let good = order(setup, action, hash);
        let mut wrong = array![
            Order { network: 'SN_MAIN', ..good }, Order { vault: 0xabc, ..good },
            Order { coin: 1, ..good }, Order { id: 1, ..good },
            Order { guardian_set: good.guardian_set + 1, ..good },
            Order { guardian_set: good.guardian_set - 1, ..good },
            Order { expiry: good.expiry + 1, ..good },
        ];
        for other in all_actions() {
            if other != action {
                wrong.append(Order { action: other, ..good });
            }
        }
        for order in wrong {
            let digest = order_digest(order);
            let done = bring(setup, action, hash, theirs(), good.expiry, @keys, digest);
            fails(done, 'bad signature');
        }
    }
    for action in all_actions() {
        let good = order(setup, action, hash);
        bring(setup, action, hash, theirs(), good.expiry, @keys_for(action), order_digest(good))
            .unwrap();
    }
}

#[test]
fn a_release_is_no_order() {
    let (setup, hash) = ready();
    for action in all_actions() {
        // The same fields as far as a release has them.
        let digest = release_digest(
            Release {
                stellar: vectors::NETWORK,
                gateway: vectors::VAULT,
                network: vectors::NETWORK,
                vault: vectors::VAULT,
                coin: vectors::COIN,
                id: hash,
                recipient: 0,
                units: 0,
                guardian_set: order(setup, action, hash).guardian_set,
            },
        );
        let expiry = START + QUIET + DAY;
        let done = bring(setup, action, hash, theirs(), expiry, @keys_for(action), digest);
        fails(done, 'bad signature');
    }
}

#[test]
fn the_expiry_has_bounds() {
    let (setup, hash) = ready();
    let now = START + QUIET;
    let mut last = now;
    for action in all_actions() {
        let keys = keys_for(action);
        let good = order(setup, action, hash);
        let late = order_digest(Order { expiry: now - 1, ..good });
        fails(bring(setup, action, hash, theirs(), now - 1, @keys, late), 'expired');
        let far = now + 7 * DAY + 1;
        let early = order_digest(Order { expiry: far, ..good });
        fails(bring(setup, action, hash, theirs(), far, @keys, early), 'expiry too far');
        // Both ends are good.
        let digest = order_digest(Order { expiry: last, ..good });
        bring(setup, action, hash, theirs(), last, @keys, digest).unwrap();
        last = if last == now {
            now + 7 * DAY
        } else {
            now
        };
    }
    is_current(setup, theirs(), 2);
}

#[test]
fn a_sweep_and_a_proposal_need_both_groups() {
    let setup = setup();
    mint(setup, setup.vault.deposit_address(COMMIT), 10_000);
    let keys = our_keys();
    let few = Keys { operator_quorum: 4, ..our_keys() };
    let alone = Keys { cosigner_quorum: 1, ..our_keys() };
    // Recovery holders are outsiders in either group.
    let holders = Keys { operators: vectors::recovery_keys(), ..our_keys() };
    let others = Keys { cosigners: vectors::recovery_keys(), ..our_keys() };
    let hash = groups_hash(@theirs());
    for (action, id) in array![(Action::Sweep, COMMIT), (Action::Propose, hash)] {
        let order = order(setup, action, id);
        let digest = order_digest(order);
        let cases = array![
            (@few, 'not a quorum'), (@alone, 'not a quorum'), (@holders, 'bad signature'),
            (@others, 'bad signature'),
        ];
        for (keys, reason) in cases {
            fails(bring(setup, action, COMMIT, theirs(), order.expiry, keys, digest), reason);
        }
        bring(setup, action, COMMIT, theirs(), order.expiry, @keys, digest).unwrap();
    }
}

#[test]
fn new_guardians_take_over() {
    let setup = setup();
    fill(setup, 20_000_000);
    release(setup, signed(setup, 1, 20_000_000));
    propose(setup, theirs()).unwrap();
    is_pending(setup, theirs(), START, false);
    is_current(setup, ours(), 1);

    // Neither the old ones nor too few of the new ones can accept.
    fails(accept(setup, theirs(), our_keys()), 'not a quorum');
    fails(accept(setup, theirs(), Keys { operator_quorum: 2, ..their_keys() }), 'not a quorum');
    fails(accept(setup, theirs(), Keys { cosigner_quorum: 2, ..their_keys() }), 'not a quorum');
    let holders = Keys { operators: vectors::next_recovery_keys(), ..their_keys() };
    fails(accept(setup, theirs(), holders), 'bad signature');

    at(START + 1);
    let order = order(setup, Action::Accept, groups_hash(@theirs()));
    let digest = order_digest(order);
    let accept = || bring(setup, order.action, 0, ours(), order.expiry, @their_keys(), digest);
    accept().unwrap();
    is_current(setup, theirs(), 2);
    assert!(setup.vault.pending().is_none());
    assert_eq!(setup.vault.active(), START + 1);
    // The bucket goes on as it was.
    assert_eq!(setup.vault.available(), 1000);
    fails(accept(), 'nothing pending');
    refused(setup, signed(setup, 2, 1), 'not a quorum');
}

#[test]
fn old_signatures_are_worth_nothing() {
    let setup = setup();
    fill(setup, 20_000_000);
    let hash = groups_hash(@ours());
    mint(setup, setup.vault.deposit_address(hash), 10_000);
    // The same guardians again, so that only the number of the set tells them apart.
    propose(setup, ours()).unwrap();
    accept(setup, ours(), our_keys()).unwrap();
    is_current(setup, ours(), 2);

    refused(setup, vector_call(), 'bad signature');
    refused(setup, signed_for(setup, 9, 1, 1), 'bad signature');
    release(setup, signed_for(setup, 9, 1, 2));
    // An acceptance does not come back either when the same groups are proposed again.
    propose(setup, ours()).unwrap();
    let expiry = START + DAY;
    for (action, set) in array![(Action::Sweep, 1), (Action::Propose, 1), (Action::Accept, 2)] {
        let old = order_digest(Order { guardian_set: set, ..order(setup, action, hash) });
        fails(bring(setup, action, hash, ours(), expiry, @our_keys(), old), 'bad signature');
    }
    accept(setup, ours(), our_keys()).unwrap();
    is_current(setup, ours(), 3);
}

#[test]
fn a_later_proposal_replaces_the_first() {
    let setup = setup();
    propose(setup, ours()).unwrap();
    at(START + 5);
    propose(setup, theirs()).unwrap();
    is_pending(setup, theirs(), START + 5, false);
    fails(accept(setup, ours(), our_keys()), 'not a quorum');
    accept(setup, theirs(), their_keys()).unwrap();
}

#[test]
fn a_recovery_after_quiet_and_delay() {
    let setup = setup();
    fill(setup, 10);
    at(START + 9);
    // A release does not put it off.
    release(setup, signed(setup, 1, 10));
    let quiet = START + QUIET;
    at(quiet - 1);
    fails(recover(setup, theirs()), 'not quiet');
    at(quiet);
    recover(setup, theirs()).unwrap();
    is_pending(setup, theirs(), quiet, true);
    assert_eq!(setup.vault.active(), START);

    at(quiet + DELAY - 1);
    fails(accept(setup, theirs(), their_keys()), 'too early');
    at(quiet + DELAY);
    accept(setup, theirs(), their_keys()).unwrap();
    is_current(setup, theirs(), 2);
    assert!(setup.vault.pending().is_none());
    fails(recover(setup, ours()), 'not quiet');
}

#[test]
fn only_recovery_holders_recover() {
    let setup = setup();
    at(START + QUIET);
    let order = order(setup, Action::Recover, groups_hash(@theirs()));
    let digest = order_digest(order);
    let cases = array![
        (Keys { recovery_quorum: 2, ..our_keys() }, 'not a quorum'),
        (Keys { recovery: vectors::operator_keys(), ..our_keys() }, 'bad signature'),
        (Keys { recovery: vectors::cosigner_keys(), ..our_keys() }, 'bad signature'),
    ];
    for (keys, reason) in cases {
        fails(bring(setup, order.action, 0, theirs(), order.expiry, @keys, digest), reason);
    }
}

#[test]
fn any_sign_of_the_guardians_stops_a_recovery() {
    let setup = setup();
    let mut spy = spy_events();
    let mut time = START;
    // Also at an address that has its contract.
    for _ in 0..2_u8 {
        time += QUIET;
        at(time);
        recover(setup, theirs()).unwrap();
        // Also at the last moment.
        time += DELAY;
        at(time);
        mint(setup, setup.vault.deposit_address(COMMIT), 10_000);
        sweep(setup, COMMIT).unwrap();
        assert_eq!(setup.vault.active(), time);
        assert!(setup.vault.pending().is_none());
        fails(accept(setup, theirs(), their_keys()), 'nothing pending');
        fails(recover(setup, theirs()), 'not quiet');
    }
    let stopped = Vault::Event::RecoveryStopped(Vault::RecoveryStopped {});
    spy.assert_emitted(@array![(setup.vault.contract_address, stopped)]);

    time += QUIET;
    at(time);
    recover(setup, theirs()).unwrap();
    propose(setup, ours()).unwrap();
    // This one is of the guardians, so it waits for nothing.
    is_pending(setup, ours(), time, false);
    assert_eq!(setup.vault.active(), time);
    accept(setup, ours(), our_keys()).unwrap();
}

#[test]
fn a_release_leaves_a_recovery_in_place() {
    let setup = setup();
    fill(setup, 20);
    let quiet = START + QUIET;
    at(quiet);
    recover(setup, theirs()).unwrap();
    at(quiet + DELAY - 1);
    release(setup, signed(setup, 1, 10));
    assert!(setup.vault.is_released(1));
    assert_eq!(setup.vault.active(), START);
    is_pending(setup, theirs(), quiet, true);
    fails(accept(setup, theirs(), their_keys()), 'too early');
    at(quiet + DELAY);
    release(setup, signed(setup, 2, 10));
    accept(setup, theirs(), their_keys()).unwrap();
    is_current(setup, theirs(), 2);
}

#[test]
fn a_sign_leaves_what_the_guardians_named() {
    let setup = setup();
    fill(setup, 10);
    propose(setup, theirs()).unwrap();
    at(START + 9);
    mint(setup, setup.vault.deposit_address(COMMIT), 10_000);
    sweep(setup, COMMIT).unwrap();
    release(setup, signed(setup, 1, 10));
    is_pending(setup, theirs(), START, false);
    accept(setup, theirs(), their_keys()).unwrap();
}

#[test]
fn the_same_recovery_does_not_start_anew() {
    let setup = setup();
    // It takes the place of what the guardians left behind.
    propose(setup, theirs()).unwrap();
    at(START + QUIET);
    recover(setup, theirs()).unwrap();
    is_pending(setup, theirs(), START + QUIET, true);
    at(START + QUIET + 9);
    fails(recover(setup, theirs()), 'already pending');
    // Another one does.
    recover(setup, ours()).unwrap();
    is_pending(setup, ours(), START + QUIET + 9, true);
}

// Settings.

/// Neither the constructor nor the guardians nor the recovery holders can bring these.
fn bad_guardians(setup: Setup, guardians: Guardians, reason: felt252) {
    let calldata = calldata(settings(), guardians);
    let error = class("Vault").deploy(@calldata).expect_err('it was made');
    assert_eq!(*error[0], reason);

    let named = || {
        let mut all = calldata.span();
        let _: Settings = Serde::deserialize(ref all).unwrap();
        Serde::<Guardians>::deserialize(ref all).unwrap()
    };
    fails(propose(setup, named()), reason);
    fails(recover(setup, named()), reason);
}

/// One operator, one co-signer, two recovery holders.
fn small(names_: Array<felt252>) -> Guardians {
    let all = names(names_);
    Guardians {
        operators: array![*all[0]],
        operator_quorum: 1,
        cosigners: array![*all[1]],
        cosigner_quorum: 1,
        recovery: array![*all[2], *all[3]],
        recovery_quorum: 2,
    }
}

#[test]
fn bad_quorums() {
    let setup = setup();
    at(START + QUIET);
    bad_guardians(
        setup, Guardians { recovery_quorum: 1, ..small(array![1, 2, 3, 4]) }, 'bad quorum',
    );
    bad_guardians(
        setup, Guardians { recovery_quorum: 3, ..small(array![1, 2, 3, 4]) }, 'bad quorum',
    );
    bad_guardians(
        setup, Guardians { operator_quorum: 2, ..small(array![1, 2, 3, 4]) }, 'bad quorum',
    );
    bad_guardians(
        setup, Guardians { cosigner_quorum: 0, ..small(array![1, 2, 3, 4]) }, 'bad quorum',
    );
    let nobody = Guardians { recovery: array![], recovery_quorum: 0, ..small(array![1, 2, 3, 4]) };
    bad_guardians(setup, nobody, 'bad quorum');
}

#[test]
fn names_out_of_order_or_twice() {
    let setup = setup();
    at(START + QUIET);
    bad_guardians(setup, small(array![1, 2, 4, 3]), 'guardians not ascending');
    bad_guardians(setup, small(array![1, 2, 3, 3]), 'guardians not ascending');
    bad_guardians(setup, small(array![0, 2, 3, 4]), 'guardians not ascending');
    bad_guardians(setup, small(array![1, 1, 3, 4]), 'guardian in two groups');
    bad_guardians(setup, small(array![1, 2, 1, 4]), 'guardian in two groups');
    bad_guardians(setup, small(array![1, 2, 2, 4]), 'guardian in two groups');
}

#[test]
fn a_group_that_no_bitmap_names() {
    let setup = setup();
    at(START + QUIET);
    let mut recovery = array![];
    for i in 100..133_u32 {
        let name: felt252 = i.into();
        recovery.append(name.try_into().unwrap());
    }
    let guardians = Guardians { recovery, recovery_quorum: 17, ..small(array![1, 2, 3, 4]) };
    bad_guardians(setup, guardians, 'group too large');
}

#[test]
fn bad_settings() {
    let good = settings();
    let bad = array![
        (Settings { minimum: 0, ..good }, 'bad minimum'),
        (Settings { maximum: 2 * good.minimum - 1, ..good }, 'bad maximum'),
        (Settings { burst: good.maximum - 1, ..good }, 'bad burst'),
        (Settings { per_day: 0, ..good }, 'bad per day'),
        (Settings { quiet: 0, ..good }, 'bad quiet'), (Settings { delay: 0, ..good }, 'bad delay'),
    ];
    for (settings, reason) in bad {
        let error = class("Vault").deploy(@calldata(settings, ours())).expect_err('it was made');
        assert_eq!(*error[0], reason);
    }
}
