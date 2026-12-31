//! The built program in a small virtual machine. `test.sh` builds it first.

use litesvm::LiteSVM;
use secp256k1::{Message as Digest, PublicKey, Secp256k1, SecretKey};
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use sha3::Keccak256;
use solana_account::Account;
use solana_address::Address;
use solana_clock::Clock;
use solana_instruction::{AccountMeta, Instruction, error::InstructionError};
use solana_keypair::Keypair;
use solana_message::Message;
use solana_signer::Signer;
use solana_transaction::{Transaction, TransactionError};
use toketoke_attestation::{Action, SourceEvent, Transfer, Word, asset_id};

const PROGRAM: Address = Address::new_from_array([7; 32]);
const PROGRAM_OF_ANOTHER: Address = Address::new_from_array([6; 32]);
const SYSTEM: Address = Address::new_from_array([0; 32]);
const MARK_RENT: u64 = 890_880;

const BAD_SETTINGS: u32 = 1;
const BAD_ACCOUNT: u32 = 2;
const TOO_LITTLE: u32 = 3;
const USED: u32 = 4;
const QUORUM: u32 = 5;
const BAD_SIGNATURE: u32 = 6;
const TOO_FAST: u32 = 7;
const NOT_HELD: u32 = 8;
const GAP: u32 = 9;

#[derive(Clone)]
struct Settings {
    network: Word,
    stellar: Word,
    gateway: Word,
    minimum: u64,
    maximum: u64,
    burst: u64,
    per_day: u64,
    quorums: [u8; 2],
    operators: Vec<[u8; 20]>,
    cosigners: Vec<[u8; 20]>,
}

impl Settings {
    fn bytes(&self) -> Vec<u8> {
        let mut bytes = [self.network, self.stellar, self.gateway].concat();
        for n in [self.minimum, self.maximum, self.burst, self.per_day] {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend(self.quorums);
        bytes.push(u8::try_from(self.operators.len()).unwrap());
        bytes.push(u8::try_from(self.cosigners.len()).unwrap());
        bytes.extend(self.operators.concat());
        bytes.extend(self.cosigners.concat());
        bytes
    }

    fn vault(&self) -> Address {
        pda(&[b"vault", &Sha256::digest(self.bytes())])
    }
}

fn pda(seeds: &[&[u8]]) -> Address {
    Address::find_program_address(seeds, &PROGRAM).0
}

fn vectors() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/chains/vectors/vault.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn bytes<const N: usize>(value: &Value) -> [u8; N] {
    hex::decode(value.as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap()
}

fn case() -> Value {
    let cases = vectors()["cases"].as_array().unwrap().clone();
    cases.into_iter().find(|c| c["name"] == "solana").unwrap()
}

/// The test keys of a group, in the order of their names.
fn keys(group: &str) -> Vec<(SecretKey, [u8; 20])> {
    let guardians = vectors()[group].as_array().unwrap().clone();
    guardians
        .iter()
        .map(|g| {
            let key = SecretKey::from_slice(&bytes::<32>(&g["key"])).unwrap();
            (key, bytes(&g["address"]))
        })
        .collect()
}

fn name(key: &SecretKey) -> [u8; 20] {
    let key = PublicKey::from_secret_key(&Secp256k1::new(), key);
    let hash = Keccak256::digest(&key.serialize_uncompressed()[1..]);
    hash[12..].try_into().unwrap()
}

fn sign(key: &SecretKey, digest: &Word) -> [u8; 65] {
    let (v, rs) = Secp256k1::new()
        .sign_ecdsa_recoverable(&Digest::from_digest(*digest), key)
        .serialize_compact();
    let mut out = [27 + u8::try_from(v.to_i32()).unwrap(); 65];
    out[..64].copy_from_slice(&rs);
    out
}

fn settings() -> Settings {
    let case = case();
    Settings {
        network: bytes(&case["network"]),
        stellar: bytes(&case["stellar_network"]),
        gateway: bytes(&case["gateway"]),
        minimum: 10_000,
        maximum: 20_000_000,
        burst: 30_000_000,
        per_day: 86_400,
        quorums: [5, 2],
        operators: keys("operators").iter().map(|k| k.1).collect(),
        cosigners: keys("cosigners").iter().map(|k| k.1).collect(),
    }
}

#[derive(Clone)]
struct Release {
    id: Word,
    recipient: Word,
    units: u64,
    bitmaps: [u16; 2],
    signatures: Vec<[u8; 65]>,
}

impl Release {
    fn signed(settings: &Settings, vault: Address, id: Word, to: Word, units: u64) -> Self {
        let message = Transfer {
            action: Action::Release,
            source: SourceEvent {
                network: settings.stellar,
                emitter: settings.gateway,
                id,
                index: 0,
            },
            destination_network: settings.network,
            destination_contract: vault.to_bytes(),
            asset: asset_id(settings.network, &[]),
            amount: word(units),
            recipient: to.to_vec(),
            guardian_set: 1,
            expiry: u64::MAX,
        };
        let digest = message.digest();
        let signatures = |group: &str, n: usize| -> Vec<_> {
            keys(group)[..n]
                .iter()
                .map(|k| sign(&k.0, &digest))
                .collect()
        };
        Self {
            id,
            recipient: to,
            units,
            bitmaps: [0b1_1111, 0b11],
            signatures: [signatures("operators", 5), signatures("cosigners", 2)].concat(),
        }
    }

    fn data(&self) -> Vec<u8> {
        let mut data = vec![2];
        data.extend(self.id);
        data.extend(self.recipient);
        data.extend(self.units.to_le_bytes());
        data.extend(self.bitmaps.map(u16::to_le_bytes).concat());
        data.extend(self.signatures.concat());
        data
    }
}

fn word(n: u64) -> Word {
    let mut word = [0; 32];
    word[24..].copy_from_slice(&n.to_be_bytes());
    word
}

struct Chain {
    svm: LiteSVM,
    payer: Keypair,
}

impl Chain {
    fn new() -> Self {
        let mut svm = LiteSVM::new();
        // The one that gets deployed, or the one that test.sh has just built.
        let program = std::env::var("VAULT_SO")
            .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/vault.so").into());
        svm.add_program_from_file(PROGRAM, program).unwrap();
        let payer = Keypair::new();
        svm.airdrop(&payer.pubkey(), 100_000_000_000).unwrap();
        Self { svm, payer }
    }

    /// Sends one instruction. `Ok` has the compute units, `Err` the program's code.
    fn run(&mut self, accounts: Vec<AccountMeta>, data: Vec<u8>) -> Result<u64, InstructionError> {
        self.run_signed(accounts, data, &[])
    }

    fn run_signed(
        &mut self,
        accounts: Vec<AccountMeta>,
        data: Vec<u8>,
        others: &[&Keypair],
    ) -> Result<u64, InstructionError> {
        self.svm.expire_blockhash();
        let instruction = Instruction::new_with_bytes(PROGRAM, &data, accounts);
        let message = Message::new(&[instruction], Some(&self.payer.pubkey()));
        let signers = [&[&self.payer], others].concat();
        let transaction = Transaction::new(&signers, message, self.svm.latest_blockhash());
        match self.svm.send_transaction(transaction) {
            Ok(done) => Ok(done.compute_units_consumed),
            Err(failed) => match failed.err {
                TransactionError::InstructionError(_, error) => Err(error),
                other => panic!("{other:?}"),
            },
        }
    }

    fn accounts(&self, others: &[Address]) -> Vec<AccountMeta> {
        let mut accounts = vec![AccountMeta::new(self.payer.pubkey(), true)];
        accounts.extend(others.iter().map(|a| AccountMeta::new(*a, false)));
        accounts.push(AccountMeta::new_readonly(SYSTEM, false));
        accounts
    }

    fn create(&mut self, settings: &Settings) -> Result<u64, InstructionError> {
        let data = [vec![0], settings.bytes()].concat();
        self.run(self.accounts(&[settings.vault()]), data)
    }

    fn sweep(
        &mut self,
        vault: Address,
        commit: Word,
        number: u32,
    ) -> Result<u64, InstructionError> {
        let number = number.to_le_bytes();
        let deposit = pda(&[b"deposit", vault.as_ref(), &commit]);
        let record = pda(&[b"record", vault.as_ref(), &commit, &number]);
        let data = [&[1][..], &commit, &number].concat();
        let mut accounts = self.accounts(&[vault, deposit, record]);
        if let Some(previous) = u32::from_le_bytes(number).checked_sub(1) {
            let number = previous.to_le_bytes();
            let previous = pda(&[b"record", vault.as_ref(), &commit, &number]);
            accounts.push(AccountMeta::new_readonly(previous, false));
        }
        self.run(accounts, data)
    }

    fn release(&mut self, vault: Address, release: &Release) -> Result<u64, InstructionError> {
        let mark = pda(&[b"paid", vault.as_ref(), &release.id]);
        let recipient = Address::new_from_array(release.recipient);
        self.run(self.accounts(&[vault, recipient, mark]), release.data())
    }

    fn lamports(&self, address: Address) -> u64 {
        self.svm.get_account(&address).map_or(0, |a| a.lamports)
    }

    fn give(&mut self, address: Address, lamports: u64) {
        let account = Account {
            lamports,
            ..Account::default()
        };
        self.svm.set_account(address, account).unwrap();
    }

    fn pass(&mut self, seconds: i64) {
        let mut clock: Clock = self.svm.get_sysvar();
        clock.unix_timestamp += seconds;
        self.svm.set_sysvar(&clock);
    }

    /// The vault of the vectors. Its address comes from no settings, so it is put there by hand.
    fn vector_vault(&mut self) -> Address {
        let settings = settings();
        let vault = Address::new_from_array(bytes(&case()["vault"]));
        let mut data = vec![1];
        data.extend(settings.burst.to_le_bytes());
        data.extend(0_i64.to_le_bytes());
        data.extend(settings.bytes());
        let account = Account {
            lamports: 100_000_000_000,
            data,
            owner: PROGRAM,
            ..Account::default()
        };
        self.svm.set_account(vault, account).unwrap();
        vault
    }
}

fn refused(code: u32) -> Result<u64, InstructionError> {
    Err(InstructionError::Custom(code))
}

#[test]
fn accepts_the_vectors_and_pays_once() {
    let mut chain = Chain::new();
    let vault = chain.vector_vault();
    let case = case();
    let signatures = |group: &str| case[group].as_array().unwrap().clone();
    let operators = signatures("operator_signatures");
    let cosigners = signatures("cosigner_signatures");
    // Any quorum of each group, here the last ones.
    let release = Release {
        id: bytes(&case["release"]["id"]),
        recipient: bytes(&case["release"]["recipient"]),
        units: case["release"]["units"].as_u64().unwrap(),
        bitmaps: [0b111_1100, 0b110],
        signatures: operators[2..]
            .iter()
            .chain(&cosigners[1..])
            .map(bytes)
            .collect(),
    };
    let recipient = Address::new_from_array(release.recipient);
    let units = chain.release(vault, &release).unwrap();
    println!("release: {units} compute units");
    assert_eq!(chain.lamports(recipient), release.units * 100);
    assert_eq!(chain.release(vault, &release), refused(USED));
}

#[test]
fn refuses_what_was_not_signed() {
    let mut chain = Chain::new();
    let vault = chain.vector_vault();
    let good = Release::signed(&settings(), vault, [1; 32], [9; 32], 50_000);

    let mut few = good.clone();
    few.bitmaps[0] = 0b1111;
    few.signatures.remove(4);
    assert_eq!(chain.release(vault, &few), refused(QUORUM));

    let mut many = good.clone();
    many.bitmaps[0] = 0b11_1111;
    let sixth = many.signatures[4];
    many.signatures.insert(5, sixth);
    assert_eq!(chain.release(vault, &many), refused(QUORUM));

    let mut outsider = good.clone();
    let key = SecretKey::from_slice(&[5; 32]).unwrap();
    assert!(!settings().operators.contains(&name(&key)));
    outsider.signatures[0] = sign(&key, &[0; 32]);
    assert_eq!(chain.release(vault, &outsider), refused(BAD_SIGNATURE));

    let mut twice = good.clone();
    twice.signatures[1] = twice.signatures[0];
    assert_eq!(chain.release(vault, &twice), refused(BAD_SIGNATURE));

    // Of the co-signers: one too few, one that is not in the group, one that signed nothing.
    let mut alone = good.clone();
    alone.bitmaps[1] = 0b1;
    alone.signatures.pop();
    assert_eq!(chain.release(vault, &alone), refused(QUORUM));
    let mut fourth = good.clone();
    fourth.bitmaps[1] = 0b1001;
    assert_eq!(chain.release(vault, &fourth), refused(QUORUM));
    let mut operator = good.clone();
    operator.signatures[6] = operator.signatures[0];
    assert_eq!(chain.release(vault, &operator), refused(BAD_SIGNATURE));

    // The same signature with s in the upper half.
    let mut high = good.clone();
    let order = secp256k1::constants::CURVE_ORDER;
    let mut borrow = 0;
    for i in (0..32).rev() {
        let s = i16::from(order[i]) - i16::from(high.signatures[0][32 + i]) - borrow;
        borrow = i16::from(s < 0);
        high.signatures[0][32 + i] = u8::try_from(s.rem_euclid(256)).unwrap();
    }
    high.signatures[0][64] ^= 27 ^ 28;
    assert_eq!(chain.release(vault, &high), refused(BAD_SIGNATURE));

    for change in [
        |r: &mut Release| r.id[0] ^= 1,
        |r: &mut Release| r.recipient[0] ^= 1,
        |r: &mut Release| r.units += 1,
    ] {
        let mut changed = good.clone();
        change(&mut changed);
        assert_eq!(chain.release(vault, &changed), refused(BAD_SIGNATURE));
    }
    for change in [
        |s: &mut Settings| s.gateway[0] ^= 1,
        |s: &mut Settings| s.network[0] ^= 1,
        |s: &mut Settings| s.stellar[0] ^= 1,
    ] {
        let mut other = settings();
        change(&mut other);
        let elsewhere = Release::signed(&other, vault, [1; 32], [9; 32], 50_000);
        assert_eq!(chain.release(vault, &elsewhere), refused(BAD_SIGNATURE));
    }
    let elsewhere = Release::signed(&settings(), PROGRAM, [1; 32], [9; 32], 50_000);
    assert_eq!(chain.release(vault, &elsewhere), refused(BAD_SIGNATURE));

    let itself = Release::signed(&settings(), vault, [1; 32], vault.to_bytes(), 50_000);
    assert_eq!(chain.release(vault, &itself), refused(BAD_ACCOUNT));

    // A vault that another program owns.
    let mut fake = chain.svm.get_account(&vault).unwrap();
    fake.owner = Address::new_from_array([8; 32]);
    let real = chain.svm.get_account(&vault).unwrap();
    chain.svm.set_account(vault, fake).unwrap();
    assert_eq!(chain.release(vault, &good), refused(BAD_ACCOUNT));
    chain.svm.set_account(vault, real).unwrap();

    assert!(chain.release(vault, &good).is_ok());
}

/// Runs `data` with one of its accounts replaced at a time.
fn swapped(
    chain: &mut Chain,
    accounts: &[AccountMeta],
    data: &[u8],
    others: &[(usize, AccountMeta)],
) {
    for (at, other) in others {
        let mut accounts = accounts.to_vec();
        accounts[*at] = other.clone();
        let expected = match at {
            0 => Err(InstructionError::MissingRequiredSignature),
            5 => refused(GAP),
            _ => refused(BAD_ACCOUNT),
        };
        let found = chain.run(accounts, data.to_vec());
        assert_eq!(found, expected, "account {at} as {other:?}");
    }
}

#[test]
fn releases_only_with_the_accounts_that_belong_to_it() {
    let mut chain = Chain::new();
    let vault = chain.vector_vault();
    let stranger = Address::new_from_array([8; 32]);
    let good = Release::signed(&settings(), vault, [1; 32], [9; 32], 50_000);
    let recipient = Address::new_from_array(good.recipient);
    let mark = pda(&[b"paid", vault.as_ref(), &good.id]);
    let another = pda(&[b"paid", vault.as_ref(), &[2; 32]]);
    let right = chain.accounts(&[vault, recipient, mark]);

    swapped(
        &mut chain,
        &right,
        &good.data(),
        &[
            (0, AccountMeta::new(stranger, false)),
            (1, AccountMeta::new_readonly(vault, false)),
            (2, AccountMeta::new(stranger, false)),
            (2, AccountMeta::new_readonly(recipient, false)),
            (3, AccountMeta::new_readonly(mark, false)),
            (4, AccountMeta::new_readonly(stranger, false)),
        ],
    );
    let itself = Release::signed(&settings(), vault, [1; 32], mark.to_bytes(), 50_000);
    assert_eq!(chain.release(vault, &itself), refused(BAD_ACCOUNT));

    // A mark of the caller's choice would pay the same withdrawal again.
    let marks = [stranger, another].map(|mark| (3, AccountMeta::new(mark, false)));
    swapped(&mut chain, &right, &good.data(), &marks);
    assert!(chain.release(vault, &good).is_ok());
    swapped(&mut chain, &right, &good.data(), &marks);
    // One that signs would even let the program take it over.
    let own = Keypair::new();
    let mut accounts = right.clone();
    accounts[3] = AccountMeta::new(own.pubkey(), true);
    let again = chain.run_signed(accounts, good.data(), &[&own]);
    assert_eq!(again, refused(BAD_ACCOUNT));
    assert_eq!(chain.lamports(recipient), 5_000_000);
}

#[test]
fn sweeps_only_with_the_accounts_that_belong_to_it() {
    let mut chain = Chain::new();
    let settings = settings();
    chain.create(&settings).unwrap();
    let vault = settings.vault();
    let (commit, stranger) = ([3; 32], Address::new_from_array([8; 32]));
    let deposit = |commit: &Word| pda(&[b"deposit", vault.as_ref(), commit]);
    let record = |commit: &Word, number: u32| {
        pda(&[b"record", vault.as_ref(), commit, &number.to_le_bytes()])
    };
    for commit in [commit, [4; 32]] {
        chain.give(deposit(&commit), 1_000_000);
        chain.sweep(vault, commit, 0).unwrap();
        chain.give(deposit(&commit), 1_000_000);
    }
    let mut fake = chain.svm.get_account(&vault).unwrap();
    fake.owner = PROGRAM_OF_ANOTHER;
    chain.svm.set_account(stranger, fake).unwrap();

    let mut right = chain.accounts(&[vault, deposit(&commit), record(&commit, 1)]);
    right.push(AccountMeta::new_readonly(record(&commit, 0), false));
    let data = [&[1][..], &commit, &1_u32.to_le_bytes()].concat();
    swapped(
        &mut chain,
        &right,
        &data,
        &[
            (0, AccountMeta::new(stranger, false)),
            (1, AccountMeta::new_readonly(vault, false)),
            (1, AccountMeta::new(stranger, false)),
            (2, AccountMeta::new(deposit(&[4; 32]), false)),
            (2, AccountMeta::new_readonly(deposit(&commit), false)),
            (3, AccountMeta::new(record(&commit, 2), false)),
            (3, AccountMeta::new(record(&[4; 32], 1), false)),
            (3, AccountMeta::new_readonly(record(&commit, 1), false)),
            (4, AccountMeta::new_readonly(stranger, false)),
            // The first record of another address.
            (5, AccountMeta::new_readonly(record(&[4; 32], 0), false)),
        ],
    );
    assert!(chain.run(right, data).is_ok());
}

#[test]
fn pays_no_faster_than_the_bucket_refills() {
    let mut chain = Chain::new();
    let settings = settings();
    let vault = chain.vector_vault();
    let pay = |id: u8, units| Release::signed(&settings, vault, [id; 32], [9; 32], units);
    assert!(chain.release(vault, &pay(1, settings.burst)).is_ok());
    assert_eq!(chain.release(vault, &pay(2, 10_000)), refused(TOO_FAST));
    // `per_day` is one unit a second.
    chain.pass(9_999);
    assert_eq!(chain.release(vault, &pay(2, 10_000)), refused(TOO_FAST));
    chain.pass(1);
    assert!(chain.release(vault, &pay(2, 10_000)).is_ok());
}

#[test]
fn never_pays_its_own_rent() {
    let mut chain = Chain::new();
    let settings = settings();
    chain.create(&settings).unwrap();
    let release = Release::signed(&settings, settings.vault(), [1; 32], [9; 32], 10_000);
    assert_eq!(chain.release(settings.vault(), &release), refused(NOT_HELD));
}

#[test]
fn takes_deposits() {
    let mut chain = Chain::new();
    let settings = settings();
    chain.create(&settings).unwrap();
    let vault = settings.vault();
    let commit = [3; 32];
    let deposit = pda(&[b"deposit", vault.as_ref(), &commit]);
    let record = pda(&[b"record", vault.as_ref(), &commit, &0_u32.to_le_bytes()]);
    let before = chain.lamports(vault);

    chain.give(deposit, settings.minimum * 100 - 1);
    assert_eq!(chain.sweep(vault, commit, 0), refused(TOO_LITTLE));

    chain.give(deposit, 5_000_099);
    let units = chain.sweep(vault, commit, 0).unwrap();
    println!("sweep: {units} compute units");
    assert_eq!(chain.lamports(deposit), 0);
    assert_eq!(chain.lamports(vault), before + 5_000_099);
    let data = chain.svm.get_account(&record).unwrap().data;
    let expected = [&[2][..], vault.as_ref(), &commit, &50_000_u64.to_le_bytes()];
    assert_eq!(data, expected.concat());

    // A second deposit to the same address.
    chain.give(deposit, 1_000_000);
    assert_eq!(chain.sweep(vault, commit, 0), refused(USED));
    // No number can be left out.
    assert_eq!(chain.sweep(vault, commit, 7), refused(GAP));
    assert!(chain.sweep(vault, commit, 1).is_ok());
}

#[test]
fn splits_what_is_above_the_maximum() {
    let mut chain = Chain::new();
    let mut settings = settings();
    // 0.01 SOL, more than what 50.005 SOL leave above the maximum.
    settings.minimum = 100_000;
    settings.maximum = 500_000_000;
    settings.burst = 500_000_000;
    chain.create(&settings).unwrap();
    let vault = settings.vault();
    let (minimum, maximum) = (settings.minimum, settings.maximum);
    // What arrives, and what each deposit of it records.
    let cases = [
        // 50.005 SOL.
        (
            50_005_000_000,
            vec![500_000_000 - minimum + 50_000, minimum],
        ),
        (maximum * 100, vec![maximum]),
        (maximum * 100 + 99, vec![maximum]),
        ((maximum + 1) * 100, vec![maximum + 1 - minimum, minimum]),
        ((maximum + minimum) * 100 + 7, vec![maximum, minimum]),
    ];
    for (n, (sent, parts)) in (0..).zip(cases) {
        let commit = [n; 32];
        let deposit = pda(&[b"deposit", vault.as_ref(), &commit]);
        let before = chain.lamports(vault);
        chain.give(deposit, sent);
        let mut recorded = Vec::new();
        for number in (0..).take(parts.len()) {
            chain.sweep(vault, commit, number).unwrap();
            let number = number.to_le_bytes();
            let record = pda(&[b"record", vault.as_ref(), &commit, &number]);
            let data = chain.svm.get_account(&record).unwrap().data;
            recorded.push(u64::from_le_bytes(data[65..].try_into().unwrap()));
        }
        assert_eq!(recorded, parts);
        assert_eq!(recorded.iter().sum::<u64>(), sent / 100);
        assert_eq!(chain.lamports(deposit), 0);
        assert_eq!(chain.lamports(vault), before + sent);
    }
}

#[test]
fn coins_sent_in_advance_block_nothing() {
    let mut chain = Chain::new();
    let settings = settings();
    let vault = settings.vault();
    let commit = [3; 32];
    let record = pda(&[b"record", vault.as_ref(), &commit, &0_u32.to_le_bytes()]);
    let release = Release::signed(&settings, vault, [1; 32], [9; 32], 10_000);
    let mark = pda(&[b"paid", vault.as_ref(), &release.id]);
    for address in [vault, record, mark] {
        chain.give(address, MARK_RENT);
    }
    chain.create(&settings).unwrap();
    chain.give(pda(&[b"deposit", vault.as_ref(), &commit]), 5_000_000);
    chain.sweep(vault, commit, 0).unwrap();
    chain.release(vault, &release).unwrap();
}

#[test]
fn refuses_bad_settings_and_bad_addresses() {
    let mut chain = Chain::new();
    let changes: [fn(&mut Settings); 11] = [
        |s: &mut Settings| s.minimum = 0,
        |s: &mut Settings| s.maximum = 2 * s.minimum - 1,
        |s: &mut Settings| s.burst = s.maximum - 1,
        |s: &mut Settings| s.burst = u64::MAX,
        |s: &mut Settings| s.per_day = 0,
        |s: &mut Settings| s.quorums[0] = 3,
        |s: &mut Settings| s.quorums[0] = 8,
        |s: &mut Settings| s.quorums[1] = 1,
        |s: &mut Settings| s.operators.swap(0, 1),
        |s: &mut Settings| s.operators[1] = s.operators[0],
        |s: &mut Settings| s.cosigners[0] = s.operators[0],
    ];
    for change in changes {
        let mut bad = settings();
        change(&mut bad);
        assert_eq!(chain.create(&bad), refused(BAD_SETTINGS));
    }
    // The smallest `minimum` pays the rent of an empty account, whatever the cluster asks for that.
    let rent = chain.svm.minimum_balance_for_rent_exemption(0);
    let mut least = settings();
    least.minimum = rent.div_ceil(100) - 1;
    assert_eq!(chain.create(&least), refused(BAD_SETTINGS));
    least.minimum += 1;
    assert!(chain.create(&least).is_ok());
    let settings = settings();
    let data = [vec![0], settings.bytes()].concat();
    let accounts = chain.accounts(&[Address::new_from_array([9; 32])]);
    assert_eq!(chain.run(accounts, data), refused(BAD_ACCOUNT));
    assert!(chain.create(&settings).is_ok());
    assert_eq!(chain.create(&settings), refused(USED));
}
