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
use toketoke_vault::digest::{Release, release_digest};
use toketoke_vault::vault::{
    IVaultDispatcher, IVaultDispatcherTrait, IVaultSafeDispatcher, IVaultSafeDispatcherTrait,
    Settings, Signature, Vault,
};
use crate::coin::{IMockDispatcher, IMockDispatcherTrait};
use crate::vectors;

const UNIT: u256 = 100_000_000_000;
const DAY: u64 = 86_400;
const START: u64 = 1_000_000;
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
    }
}

fn calldata(
    settings: Settings,
    operators: Array<EthAddress>,
    operator_quorum: u32,
    cosigners: Array<EthAddress>,
    cosigner_quorum: u32,
) -> Array<felt252> {
    let mut calldata = array![];
    settings.serialize(ref calldata);
    operators.serialize(ref calldata);
    operator_quorum.serialize(ref calldata);
    cosigners.serialize(ref calldata);
    cosigner_quorum.serialize(ref calldata);
    calldata
}

fn deploy_at(at: ContractAddress, settings: Settings) -> IVaultDispatcher {
    let calldata = calldata(
        settings, names(vectors::operators()), 5, names(vectors::cosigners()), 2,
    );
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
            id, recipient, units, operators, operator_signatures, cosigners, cosigner_signatures,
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
            id, recipient, units, operators, operator_signatures, cosigners, cosigner_signatures,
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
    IMockDispatcher { contract_address: setup.coin }.refuse();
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
    setup.vault.sweep(COMMIT);
    spy.assert_emitted(@array![deposited(setup, 0, 50_000)]);
    assert_eq!(balance(setup, at), 0);
    assert_eq!(balance(setup, setup.vault.contract_address), 50_000 * UNIT + 7);

    mint(setup, at, 10_000);
    setup.vault.sweep(COMMIT);
    spy.assert_emitted(@array![deposited(setup, 1, 10_000)]);
    assert_eq!(balance(setup, at), 0);
}

#[test]
fn a_large_amount_becomes_several_deposits() {
    let setup = setup();
    mint(setup, setup.vault.deposit_address(COMMIT), 40_005_000);
    let mut spy = spy_events();
    setup.vault.sweep(COMMIT);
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
#[should_panic(expected: 'below minimum')]
fn a_sweep_below_the_minimum() {
    let setup = setup();
    mint(setup, setup.vault.deposit_address(COMMIT), 9_999);
    setup.vault.sweep(COMMIT);
}

#[test]
#[should_panic(expected: 'not the vault')]
fn only_the_vault_flushes() {
    let setup = setup();
    let at = setup.vault.deposit_address(COMMIT);
    mint(setup, at, 10_000);
    setup.vault.sweep(COMMIT);
    start_cheat_caller_address(at, address(0xbad));
    IDepositAddressDispatcher { contract_address: at }.flush();
    stop_cheat_caller_address(at);
}

fn refuses_to_be_made(
    settings: Settings,
    operators: Array<EthAddress>,
    operator_quorum: u32,
    cosigners: Array<EthAddress>,
    cosigner_quorum: u32,
    reason: felt252,
) {
    let calldata = calldata(settings, operators, operator_quorum, cosigners, cosigner_quorum);
    let error = class("Vault").deploy(@calldata).expect_err('it was made');
    assert_eq!(*error[0], reason);
}

#[test]
fn bad_settings() {
    let ops = || names(vectors::operators());
    let cos = || names(vectors::cosigners());
    let good = settings();
    let bad = array![
        (Settings { minimum: 0, ..good }, 'bad minimum'),
        (Settings { maximum: 2 * good.minimum - 1, ..good }, 'bad maximum'),
        (Settings { burst: good.maximum - 1, ..good }, 'bad burst'),
        (Settings { per_day: 0, ..good }, 'bad per day'),
    ];
    for (settings, reason) in bad {
        refuses_to_be_made(settings, ops(), 5, cos(), 2, reason);
    }
    refuses_to_be_made(good, ops(), 3, cos(), 2, 'bad quorum');
    refuses_to_be_made(good, ops(), 8, cos(), 2, 'bad quorum');
    refuses_to_be_made(good, ops(), 5, cos(), 1, 'bad quorum');
    refuses_to_be_made(good, array![], 0, cos(), 2, 'bad quorum');

    let all = ops();
    let unsorted = array![*all[1], *all[0], *all[2]];
    refuses_to_be_made(good, unsorted, 2, cos(), 2, 'guardians not ascending');
    let twice = array![*all[0], *all[0], *all[2]];
    refuses_to_be_made(good, twice, 2, cos(), 2, 'guardians not ascending');
    refuses_to_be_made(good, ops(), 5, ops(), 5, 'guardian in both groups');
}
