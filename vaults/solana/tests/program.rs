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
const STRANGER: Address = Address::new_from_array([8; 32]);
const BUDGET: Address = Address::from_str_const("ComputeBudget111111111111111111111111111111");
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
const EXPIRED: u32 = 10;
const NOTHING_PENDING: u32 = 11;
const TOO_EARLY: u32 = 12;
const ALREADY_PENDING: u32 = 13;

const DAY: u64 = 86_400;
/// Bytes that one transaction may have.
const PACKET: usize = 1_232;
/// What the tests ask for. The program needs more than the 200 000 that an instruction gets by itself.
const LIMIT: u32 = 400_000;

/// Places in the account of a vault.
const ACTIVE: usize = 17;
const SET: usize = 25;
const PENDING: usize = 29;
const GROUPS: usize = 182;
const NEXT: usize = 548;
const SIZE: usize = 914;

type Name = [u8; 20];

/// Who signs for a vault, with their keys.
#[derive(Clone)]
struct Guardians {
    quorums: [usize; 3],
    /// Operators, co-signers and recovery holders.
    keys: [Vec<(SecretKey, Name)>; 3],
}

impl Guardians {
    fn of(value: &Value) -> Self {
        let keys = |group: &str| {
            let keys = value[group].as_array().unwrap().iter();
            keys.map(|g| {
                let key = SecretKey::from_slice(&bytes::<32>(&g["key"])).unwrap();
                (key, bytes(&g["address"]))
            })
            .collect()
        };
        let quorum = |name: &str| usize::try_from(value[name].as_u64().unwrap()).unwrap();
        Self {
            quorums: ["operator_quorum", "cosigner_quorum", "recovery_quorum"].map(quorum),
            keys: ["operators", "cosigners", "recovery"].map(keys),
        }
    }

    /// The ones of the vectors, and the ones that follow them.
    fn first() -> Self {
        Self::of(&vectors())
    }

    fn next() -> Self {
        Self::of(&vectors()["next"])
    }

    /// Others, as many as wanted.
    fn made(quorums: [usize; 3], sizes: [usize; 3]) -> Self {
        let mut seed = 100;
        let keys = sizes.map(|size| {
            let mut keys: Vec<_> = (0..size)
                .map(|_| {
                    seed += 1;
                    let key = SecretKey::from_slice(&[seed; 32]).unwrap();
                    (key, name(&key))
                })
                .collect();
            keys.sort_by_key(|k| k.1);
            keys
        });
        Self { quorums, keys }
    }

    fn groups(&self) -> Groups {
        Groups {
            quorums: self.quorums.map(|n| u8::try_from(n).unwrap()),
            names: self
                .keys
                .each_ref()
                .map(|g| g.iter().map(|k| k.1).collect()),
        }
    }

    /// The first of each of these groups sign.
    fn sign(&self, groups: std::ops::Range<usize>, digest: &Word) -> Signed {
        let mut signed = Signed::default();
        for group in groups {
            let quorum = self.quorums[group];
            signed.bitmaps.push((1 << quorum) - 1);
            let keys = self.keys[group][..quorum].iter();
            signed.signatures.extend(keys.map(|k| sign(&k.0, digest)));
        }
        signed
    }
}

#[derive(Clone, Default)]
struct Signed {
    bitmaps: Vec<u16>,
    signatures: Vec<[u8; 65]>,
}

#[derive(Clone)]
struct Groups {
    quorums: [u8; 3],
    names: [Vec<Name>; 3],
}

impl Groups {
    fn bytes(&self) -> Vec<u8> {
        let mut bytes = self.quorums.to_vec();
        bytes.extend(
            self.names
                .each_ref()
                .map(|g| u8::try_from(g.len()).unwrap()),
        );
        bytes.extend(self.names.concat().concat());
        bytes
    }

    fn hash(&self) -> Word {
        Keccak256::digest(self.bytes()).into()
    }
}

#[derive(Clone)]
struct Settings {
    network: Word,
    stellar: Word,
    gateway: Word,
    minimum: u64,
    maximum: u64,
    burst: u64,
    per_day: u64,
    quiet: u64,
    delay: u64,
    groups: Groups,
}

impl Settings {
    fn bytes(&self) -> Vec<u8> {
        let mut bytes = [self.network, self.stellar, self.gateway].concat();
        for n in [
            self.minimum,
            self.maximum,
            self.burst,
            self.per_day,
            self.quiet,
            self.delay,
        ] {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend(self.groups.bytes());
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
        quiet: 182 * DAY,
        delay: 14 * DAY,
        groups: Guardians::first().groups(),
    }
}

/// The time of the vectors, at which the tests start.
fn start() -> u64 {
    vectors()["now"].as_u64().unwrap()
}

#[derive(Clone)]
struct Release {
    id: Word,
    recipient: Word,
    units: u64,
    signed: Signed,
}

impl Release {
    fn message(settings: &Settings, vault: Address, id: Word, to: Word, units: u64) -> Transfer {
        Transfer {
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
        }
    }

    fn signed(settings: &Settings, vault: Address, id: Word, to: Word, units: u64) -> Self {
        let message = Self::message(settings, vault, id, to, units);
        Self {
            id,
            recipient: to,
            units,
            signed: Guardians::first().sign(0..2, &message.digest()),
        }
    }

    fn data(&self) -> Vec<u8> {
        let mut data = vec![2];
        data.extend(self.id);
        data.extend(self.recipient);
        data.extend(self.units.to_le_bytes());
        put(&mut data, &self.signed);
        data
    }
}

/// The bitmaps and then the signatures.
fn put(data: &mut Vec<u8>, signed: &Signed) {
    data.extend(signed.bitmaps.iter().flat_map(|b| b.to_le_bytes()));
    data.extend(signed.signatures.concat());
}

/// What the guardians tell the vault itself: to sweep, or to change them.
#[derive(Clone)]
struct Order {
    action: Action,
    set: u32,
    expiry: u64,
    commit: Word,
    number: u32,
    groups: Groups,
}

impl Order {
    /// Of the first set, for the second one where it takes groups.
    fn new(action: Action, expiry: u64) -> Self {
        Self {
            action,
            set: if action == Action::Accept { 2 } else { 1 },
            expiry,
            commit: [3; 32],
            number: 0,
            groups: Guardians::next().groups(),
        }
    }

    fn message(&self, vault: Address) -> Transfer {
        let network = settings().network;
        Transfer {
            action: self.action,
            source: SourceEvent {
                network,
                emitter: vault.to_bytes(),
                id: match self.action {
                    Action::Sweep => self.commit,
                    _ => self.groups.hash(),
                },
                index: 0,
            },
            destination_network: network,
            destination_contract: vault.to_bytes(),
            asset: asset_id(network, &[]),
            amount: word(0),
            recipient: Vec::new(),
            guardian_set: self.set,
            expiry: self.expiry,
        }
    }

    /// Signed by those who have to.
    fn sign(&self, message: &Transfer) -> Signed {
        let digest = message.digest();
        match self.action {
            Action::Accept => Guardians::next().sign(0..2, &digest),
            Action::Recover => Guardians::first().sign(2..3, &digest),
            _ => Guardians::first().sign(0..2, &digest),
        }
    }

    fn data(&self, signed: &Signed) -> Vec<u8> {
        let expiry = self.expiry.to_le_bytes();
        if matches!(self.action, Action::Propose | Action::Recover) {
            let which = if self.action == Action::Propose { 4 } else { 6 };
            let mut data = [&[which][..], &expiry].concat();
            data.extend(signed.bitmaps.iter().flat_map(|b| b.to_le_bytes()));
            data.extend(self.groups.bytes());
            data.extend(signed.signatures.concat());
            return data;
        }
        let mut data = match self.action {
            Action::Sweep => [&[1][..], &self.commit, &self.number.to_le_bytes(), &expiry].concat(),
            _ => [&[5][..], &expiry].concat(),
        };
        put(&mut data, signed);
        data
    }
}

fn word(n: u64) -> Word {
    let mut word = [0; 32];
    word[24..].copy_from_slice(&n.to_be_bytes());
    word
}

fn deposit_address(vault: Address, commit: &Word) -> Address {
    pda(&[b"deposit", vault.as_ref(), commit])
}

fn record(vault: Address, commit: &Word, number: u32) -> Address {
    pda(&[b"record", vault.as_ref(), commit, &number.to_le_bytes()])
}

/// The commit of a deposit that `refund` may take back.
fn commit(inner: &Word, refund: &Address) -> Word {
    Keccak256::digest([&inner[..], refund.as_ref()].concat()).into()
}

struct Chain {
    svm: LiteSVM,
    payer: Keypair,
    /// Bytes of the transaction that was sent last.
    size: usize,
}

impl Chain {
    fn new() -> Self {
        Self::with(LiteSVM::new())
    }

    fn with(mut svm: LiteSVM) -> Self {
        // The one that gets deployed, or the one that test.sh has just built.
        let program = std::env::var("VAULT_SO")
            .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/vault.so").into());
        svm.add_program_from_file(PROGRAM, program).unwrap();
        let payer = Keypair::new();
        svm.airdrop(&payer.pubkey(), 100_000_000_000).unwrap();
        let size = 0;
        let mut chain = Self { svm, payer, size };
        chain.at(start());
        chain
    }

    /// Sends one instruction. `Ok` has the compute units, `Err` the program's code.
    fn run(&mut self, accounts: Vec<AccountMeta>, data: Vec<u8>) -> Result<u64, InstructionError> {
        self.run_signed(accounts, data, &[])
    }

    /// With the two instructions of a real transaction, which say how many compute units it takes and what it pays.
    fn run_signed(
        &mut self,
        accounts: Vec<AccountMeta>,
        data: Vec<u8>,
        others: &[&Keypair],
    ) -> Result<u64, InstructionError> {
        self.svm.expire_blockhash();
        let limit = [&[2][..], &LIMIT.to_le_bytes()].concat();
        let price = [&[3][..], &1_000_u64.to_le_bytes()].concat();
        let instructions = [
            Instruction::new_with_bytes(BUDGET, &limit, Vec::new()),
            Instruction::new_with_bytes(BUDGET, &price, Vec::new()),
            Instruction::new_with_bytes(PROGRAM, &data, accounts),
        ];
        let message = Message::new(&instructions, Some(&self.payer.pubkey()));
        let signers = [&[&self.payer], others].concat();
        let mut transaction = Transaction::new_unsigned(message);
        transaction.partial_sign(&signers, self.svm.latest_blockhash());
        self.size = 1 + 64 * transaction.signatures.len() + transaction.message_data().len();
        assert!(self.size <= PACKET, "{} bytes", self.size);
        match self.svm.send_transaction(transaction) {
            Ok(done) => Ok(done.compute_units_consumed),
            Err(failed) => match failed.err {
                TransactionError::InstructionError(2, error) => Err(error),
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

    fn order_accounts(&self, vault: Address, order: &Order) -> Vec<AccountMeta> {
        if order.action != Action::Sweep {
            return vec![AccountMeta::new(vault, false)];
        }
        let (commit, number) = (&order.commit, order.number);
        let deposit = deposit_address(vault, commit);
        let mut accounts = self.accounts(&[vault, deposit, record(vault, commit, number)]);
        if let Some(previous) = number.checked_sub(1) {
            let previous = record(vault, commit, previous);
            accounts.push(AccountMeta::new_readonly(previous, false));
        }
        accounts
    }

    /// Brings an order with these signatures.
    fn bring(
        &mut self,
        vault: Address,
        order: &Order,
        signed: &Signed,
    ) -> Result<u64, InstructionError> {
        self.run(self.order_accounts(vault, order), order.data(signed))
    }

    /// Signs an order as it should be, and brings it.
    fn order(&mut self, vault: Address, order: &Order) -> Result<u64, InstructionError> {
        self.bring(vault, order, &order.sign(&order.message(vault)))
    }

    /// An order that is good for another day.
    fn today(&self, action: Action) -> Order {
        Order::new(action, self.now() + DAY)
    }

    fn sweep(
        &mut self,
        vault: Address,
        commit: Word,
        number: u32,
    ) -> Result<u64, InstructionError> {
        let order = Order {
            commit,
            number,
            ..self.today(Action::Sweep)
        };
        self.order(vault, &order)
    }

    fn release(&mut self, vault: Address, release: &Release) -> Result<u64, InstructionError> {
        let mark = pda(&[b"paid", vault.as_ref(), &release.id]);
        let recipient = Address::new_from_array(release.recipient);
        self.run(self.accounts(&[vault, recipient, mark]), release.data())
    }

    /// The payer takes back what it sent.
    fn refund(&mut self, vault: Address, inner: Word) -> Result<u64, InstructionError> {
        let commit = commit(&inner, &self.payer.pubkey());
        let deposit = deposit_address(vault, &commit);
        let data = [&[3][..], &inner].concat();
        self.run(self.accounts(&[vault, deposit]), data)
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

    fn now(&self) -> u64 {
        let clock: Clock = self.svm.get_sysvar();
        clock.unix_timestamp.try_into().unwrap()
    }

    fn at(&mut self, time: u64) {
        let mut clock: Clock = self.svm.get_sysvar();
        clock.unix_timestamp = time.try_into().unwrap();
        self.svm.set_sysvar(&clock);
    }

    fn pass(&mut self, seconds: u64) {
        self.at(self.now() + seconds);
    }

    fn data(&self, vault: Address) -> Vec<u8> {
        self.svm.get_account(&vault).unwrap().data
    }

    /// Number of the set, its groups, kind of the pending ones, since when, and those.
    fn keys(&self, vault: Address) -> (u32, Groups, u8, u64, Option<Groups>) {
        let data = self.data(vault);
        let groups = |at: usize| {
            let counts = [data[at + 3], data[at + 4], data[at + 5]];
            let mut from = at + 6;
            let names = counts.map(|n| {
                let names = data[from..from + 20 * usize::from(n)]
                    .as_chunks()
                    .0
                    .to_vec();
                from += 20 * usize::from(n);
                names
            });
            let quorums = [data[at], data[at + 1], data[at + 2]];
            // Nothing is left behind them from groups that were larger.
            assert!(data[from..at + 366].iter().all(|b| *b == 0));
            Groups { quorums, names }
        };
        let pending = groups(NEXT);
        (
            u32::from_le_bytes(data[SET..SET + 4].try_into().unwrap()),
            groups(GROUPS),
            data[PENDING],
            number(&data, PENDING + 1),
            (pending.quorums != [0; 3]).then_some(pending),
        )
    }

    fn active(&self, vault: Address) -> u64 {
        number(&self.data(vault), ACTIVE)
    }

    /// A vault of these guardians with coins, and its address.
    fn vault(&mut self, settings: &Settings) -> Address {
        self.create(settings).unwrap();
        let vault = settings.vault();
        let mut account = self.svm.get_account(&vault).unwrap();
        account.lamports += 100_000_000_000;
        self.svm.set_account(vault, account).unwrap();
        vault
    }

    /// The vault of the vectors. Its address comes from no settings, so it is put there by hand.
    fn vector_vault(&mut self) -> Address {
        let made = self.vault(&settings());
        let account = self.svm.get_account(&made).unwrap();
        let vault = Address::new_from_array(bytes(&case()["vault"]));
        self.svm.set_account(vault, account).unwrap();
        vault
    }
}

fn number(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().unwrap())
}

fn refused(code: u32) -> Result<u64, InstructionError> {
    Err(InstructionError::Custom(code))
}

/// The signatures of a message of the vectors.
fn of_vector(value: &Value, groups: &[&str]) -> Signed {
    let mut signed = Signed::default();
    for group in groups {
        let signatures = value[group].as_array().unwrap();
        signed.bitmaps.push((1 << signatures.len()) - 1);
        signed.signatures.extend(signatures.iter().map(bytes::<65>));
    }
    signed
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
        signed: Signed {
            bitmaps: vec![0b111_1100, 0b110],
            signatures: operators[2..]
                .iter()
                .chain(&cosigners[1..])
                .map(bytes)
                .collect(),
        },
    };
    let recipient = Address::new_from_array(release.recipient);
    chain.release(vault, &release).unwrap();
    assert_eq!(chain.lamports(recipient), release.units * 100);
    assert_eq!(chain.release(vault, &release), refused(USED));
}

#[test]
fn refuses_what_was_not_signed() {
    let mut chain = Chain::new();
    let vault = chain.vector_vault();
    let good = Release::signed(&settings(), vault, [1; 32], [9; 32], 50_000);

    let mut few = good.clone();
    few.signed.bitmaps[0] = 0b1111;
    few.signed.signatures.remove(4);
    assert_eq!(chain.release(vault, &few), refused(QUORUM));

    let mut many = good.clone();
    many.signed.bitmaps[0] = 0b11_1111;
    let sixth = many.signed.signatures[4];
    many.signed.signatures.insert(5, sixth);
    assert_eq!(chain.release(vault, &many), refused(QUORUM));

    let mut outsider = good.clone();
    let key = SecretKey::from_slice(&[5; 32]).unwrap();
    assert!(!settings().groups.names.concat().contains(&name(&key)));
    outsider.signed.signatures[0] = sign(&key, &[0; 32]);
    assert_eq!(chain.release(vault, &outsider), refused(BAD_SIGNATURE));

    let mut twice = good.clone();
    twice.signed.signatures[1] = twice.signed.signatures[0];
    assert_eq!(chain.release(vault, &twice), refused(BAD_SIGNATURE));

    // Of the co-signers: one too few, one that is not in the group, one that signed nothing.
    let mut alone = good.clone();
    alone.signed.bitmaps[1] = 0b1;
    alone.signed.signatures.pop();
    assert_eq!(chain.release(vault, &alone), refused(QUORUM));
    let mut fourth = good.clone();
    fourth.signed.bitmaps[1] = 0b1001;
    assert_eq!(chain.release(vault, &fourth), refused(QUORUM));
    let mut operator = good.clone();
    operator.signed.signatures[6] = operator.signed.signatures[0];
    assert_eq!(chain.release(vault, &operator), refused(BAD_SIGNATURE));

    // The same signature with s in the upper half.
    let mut high = good.clone();
    let order = secp256k1::constants::CURVE_ORDER;
    let mut borrow = 0;
    for i in (0..32).rev() {
        let s = i16::from(order[i]) - i16::from(high.signed.signatures[0][32 + i]) - borrow;
        borrow = i16::from(s < 0);
        high.signed.signatures[0][32 + i] = u8::try_from(s.rem_euclid(256)).unwrap();
    }
    high.signed.signatures[0][64] ^= 27 ^ 28;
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
            0 if accounts.len() > 1 && !other.is_signer => {
                Err(InstructionError::MissingRequiredSignature)
            }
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
    let stranger = STRANGER;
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
    let (commit, stranger) = ([3; 32], STRANGER);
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
    let order = Order {
        number: 1,
        ..chain.today(Action::Sweep)
    };
    let data = order.data(&order.sign(&order.message(vault)));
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
    chain.sweep(vault, commit, 0).unwrap();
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
    let changes: [fn(&mut Settings); 7] = [
        |s: &mut Settings| s.minimum = 0,
        |s: &mut Settings| s.maximum = 2 * s.minimum - 1,
        |s: &mut Settings| s.burst = s.maximum - 1,
        |s: &mut Settings| s.burst = u64::MAX,
        |s: &mut Settings| s.per_day = 0,
        |s: &mut Settings| s.quiet = 0,
        |s: &mut Settings| s.delay = 0,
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

/// Groups that no vault may have.
fn bad_groups() -> Vec<Groups> {
    let changes: [fn(&mut Groups); 18] = [
        |g| g.quorums[0] = 3,
        |g| g.quorums[0] = 8,
        |g| g.quorums[1] = 1,
        |g| g.quorums[1] = 4,
        |g| g.quorums[2] = 2,
        |g| g.quorums[2] = 6,
        |g| g.names[0].swap(0, 1),
        |g| g.names[1].swap(0, 1),
        |g| g.names[2].swap(0, 1),
        |g| g.names[0][1] = g.names[0][0],
        |g| g.names[1][1] = g.names[1][0],
        |g| g.names[2][1] = g.names[2][0],
        // One name in two groups, in a place that keeps the order.
        |g| g.names = [vec![[1; 20]], vec![[1; 20]], vec![[2; 20]]],
        |g| g.names = [vec![[1; 20]], vec![[2; 20]], vec![[1; 20]]],
        |g| g.names = [vec![[1; 20]], vec![[2; 20]], vec![[2; 20]]],
        // Nobody.
        |g| (g.quorums[2], g.names[2]) = (0, Vec::new()),
        // One more than there is room for, and more signatures than fit next to those.
        |g| *g = Guardians::made([5, 2, 4], [9, 3, 7]).groups(),
        |g| *g = Guardians::made([8, 2, 1], [10, 3, 1]).groups(),
    ];
    let bad = changes.map(|change| {
        let mut groups = Guardians::first().groups();
        change(&mut groups);
        if groups.names[0].len() == 1 {
            groups.quorums = [1; 3];
        }
        groups
    });
    let recovery = Guardians::made([1, 1, 10], [1, 1, 15]).groups();
    bad.into_iter().chain([recovery]).collect()
}

#[test]
fn refuses_bad_groups_wherever_they_come_in() {
    let mut chain = Chain::new();
    let vault = chain.vault(&settings());
    chain.pass(settings().quiet);
    for (i, groups) in bad_groups().into_iter().enumerate() {
        let mut settings = settings();
        settings.groups = groups.clone();
        assert_eq!(chain.create(&settings), refused(BAD_SETTINGS), "{i}");
        for action in [Action::Propose, Action::Recover] {
            let mut order = chain.today(action);
            order.groups = groups.clone();
            // Without signatures, which would not fit next to the largest ones. Good groups get further.
            let signed = Signed {
                bitmaps: vec![0; if action == Action::Propose { 2 } else { 1 }],
                signatures: vec![],
            };
            let found = chain.bring(vault, &order, &signed);
            assert_eq!(found, refused(BAD_SETTINGS), "{i} {action:?}");
        }
    }
    for (action, n) in [(Action::Propose, 2), (Action::Recover, 1)] {
        let order = chain.today(action);
        let signed = Signed {
            bitmaps: vec![0; n],
            signatures: vec![],
        };
        assert_eq!(chain.bring(vault, &order, &signed), refused(QUORUM));
    }
    // What is above the last name is no part of the settings.
    let mut long = [vec![0], settings().bytes(), vec![0]].concat();
    let accounts = chain.accounts(&[pda(&[b"vault", &Sha256::digest(&long[1..])])]);
    assert_eq!(
        chain.run(accounts.clone(), long.clone()),
        refused(BAD_SETTINGS)
    );
    long.truncate(long.len() - 2);
    assert_eq!(chain.run(accounts, long), refused(BAD_SETTINGS));
}

#[test]
fn accepts_the_vectors_of_every_order() {
    // Nobody has the key of the refund address in the vectors.
    let mut chain = Chain::with(LiteSVM::new().with_sigverify(false));
    let vault = chain.vector_vault();
    let case = case();
    let both = ["operator_signatures", "cosigner_signatures"];
    let bring = |chain: &mut Chain, action: Action, name: &str, groups: &[&str]| {
        let vector = &case[name];
        let order = Order {
            commit: bytes(&vector["id"]),
            ..Order::new(action, vector["expiry"].as_u64().unwrap())
        };
        let message = order.message(vault);
        assert_eq!(message.source.id, bytes::<32>(&vector["id"]), "{name}");
        assert_eq!(
            u64::from(order.set),
            vector["guardian_set"].as_u64().unwrap()
        );
        assert_eq!(message.digest(), bytes::<32>(&vector["digest"]), "{name}");
        chain
            .bring(vault, &order, &of_vector(vector, groups))
            .unwrap();
    };
    let first = &case["deposits"][0];
    assert_eq!(case["sweep"]["id"], first["commit"]);
    chain.give(deposit_address(vault, &bytes(&first["commit"])), 1_000_000);
    bring(&mut chain, Action::Sweep, "sweep", &both);
    for deposit in case["deposits"].as_array().unwrap() {
        let address = deposit_address(vault, &bytes(&deposit["commit"]));
        let refund = Address::new_from_array(bytes(&deposit["refund"]));
        chain.give(address, 1_234_567);
        let before = chain.lamports(refund);
        let accounts = vec![
            AccountMeta::new(refund, true),
            AccountMeta::new_readonly(vault, false),
            AccountMeta::new(address, false),
            AccountMeta::new_readonly(SYSTEM, false),
        ];
        let data = [&[3][..], &bytes::<32>(&deposit["inner"])].concat();
        chain.run(accounts, data).unwrap();
        assert_eq!(chain.lamports(refund), before + 1_234_567);
    }
    let before = chain.svm.get_account(&vault).unwrap();
    bring(&mut chain, Action::Propose, "propose", &both);
    bring(&mut chain, Action::Accept, "accept", &both);
    let (set, groups, ..) = chain.keys(vault);
    assert_eq!(set, 2);
    assert_eq!(hex::encode(groups.bytes()), vectors()["next"]["groups"]);

    let mut quiet = before;
    let long_ago = start() - settings().quiet;
    quiet.data[ACTIVE..ACTIVE + 8].copy_from_slice(&long_ago.to_le_bytes());
    chain.svm.set_account(vault, quiet).unwrap();
    bring(
        &mut chain,
        Action::Recover,
        "recover",
        &["recovery_signatures"],
    );
    assert_eq!(chain.keys(vault).2, 2);
}

const ORDERS: [Action; 4] = [
    Action::Sweep,
    Action::Propose,
    Action::Accept,
    Action::Recover,
];

/// A vault where this order would be taken now.
fn ready_for(chain: &mut Chain, action: Action) -> Address {
    let vault = chain.vault(&settings());
    chain.give(deposit_address(vault, &[3; 32]), 1_000_000);
    if action == Action::Accept {
        let propose = chain.today(Action::Propose);
        chain.order(vault, &propose).unwrap();
    }
    if action == Action::Recover {
        chain.pass(settings().quiet);
    }
    vault
}

#[test]
fn signatures_are_for_one_thing_only() {
    for action in ORDERS {
        let mut chain = Chain::new();
        let vault = ready_for(&mut chain, action);
        let order = chain.today(action);
        let good = order.message(vault);
        let mut others = Vec::new();
        for other in [
            Action::Mint,
            Action::Release,
            Action::Sweep,
            Action::Propose,
            Action::Accept,
            Action::Recover,
        ] {
            if other != action {
                others.push(Transfer {
                    action: other,
                    ..good.clone()
                });
            }
        }
        let changes: [fn(&mut Transfer); 13] = [
            |m| m.source.network[0] ^= 1,
            |m| m.source.emitter[0] ^= 1,
            |m| m.source.id[0] ^= 1,
            |m| m.source.index = 1,
            |m| m.destination_network[0] ^= 1,
            |m| m.destination_contract[0] ^= 1,
            |m| (m.source.emitter, m.destination_contract) = ([6; 32], [6; 32]),
            |m| m.asset[0] ^= 1,
            |m| m.amount[31] = 1,
            |m| m.recipient = vec![0; 32],
            |m| m.guardian_set -= 1,
            |m| m.guardian_set += 1,
            |m| m.expiry += 1,
        ];
        for change in changes {
            let mut message = good.clone();
            change(&mut message);
            others.push(message);
        }
        for message in others {
            let found = chain.bring(vault, &order, &order.sign(&message));
            assert_eq!(found, refused(BAD_SIGNATURE), "{action:?} with {message:?}");
        }
        assert!(chain.order(vault, &order).is_ok());
    }
}

#[test]
fn orders_need_the_quorums_of_the_right_groups() {
    for action in ORDERS {
        let mut chain = Chain::new();
        let vault = ready_for(&mut chain, action);
        let order = chain.today(action);
        let digest = order.message(vault).digest();
        let good = order.sign(&order.message(vault));

        for group in 0..good.bitmaps.len() {
            let mut few = good.clone();
            few.bitmaps[group] >>= 1;
            few.signatures.remove(if group == 0 {
                0
            } else {
                good.signatures.len() - 1
            });
            assert_eq!(
                chain.bring(vault, &order, &few),
                refused(QUORUM),
                "{action:?}"
            );
            // Counted, but not there, and there, but not counted.
            let mut missing = good.clone();
            missing.signatures.pop();
            assert_eq!(chain.bring(vault, &order, &missing), refused(QUORUM));
            let mut fewer = good.clone();
            fewer.bitmaps[group] >>= 1;
            assert_eq!(chain.bring(vault, &order, &fewer), refused(QUORUM));
            let mut beyond = good.clone();
            beyond.bitmaps[group] = (beyond.bitmaps[group] >> 1) | 1 << 15;
            assert_eq!(chain.bring(vault, &order, &beyond), refused(QUORUM));
        }
        for at in 0..good.signatures.len() {
            let mut outsider = good.clone();
            outsider.signatures[at] = sign(&SecretKey::from_slice(&[5; 32]).unwrap(), &digest);
            assert_eq!(
                chain.bring(vault, &order, &outsider),
                refused(BAD_SIGNATURE)
            );
        }
        // The other set, in every way that has the right number of signatures.
        let (first, next) = (Guardians::first(), Guardians::next());
        let mut wrong = match action {
            Action::Accept => first.sign(0..2, &digest),
            Action::Recover => first.sign(0..1, &digest),
            _ => next.sign(0..2, &digest),
        };
        wrong
            .signatures
            .resize(good.signatures.len(), wrong.signatures[0]);
        wrong.bitmaps.clone_from(&good.bitmaps);
        assert_eq!(
            chain.bring(vault, &order, &wrong),
            refused(BAD_SIGNATURE),
            "{action:?}"
        );
        assert!(chain.bring(vault, &order, &good).is_ok());
    }
}

#[test]
fn recovery_holders_never_move_a_coin() {
    let mut chain = Chain::new();
    let vault = chain.vault(&settings());
    chain.give(deposit_address(vault, &[3; 32]), 1_000_000);
    chain.pass(10 * settings().quiet);
    // All five of them, in the places of the five operators and of nobody, and of both groups.
    let mut holders = Guardians::first();
    holders.quorums[2] = 5;
    let (mut pay, order) = (
        Release::signed(&settings(), vault, [1; 32], [9; 32], 50_000),
        chain.today(Action::Sweep),
    );
    let message = Release::message(&settings(), vault, [1; 32], [9; 32], 50_000);
    let paying = holders.sign(2..3, &message.digest()).signatures;
    let sweeping = holders
        .sign(2..3, &order.message(vault).digest())
        .signatures;
    pay.signed = Signed {
        bitmaps: vec![0b1_1111, 0],
        signatures: paying.clone(),
    };
    assert_eq!(chain.release(vault, &pay), refused(QUORUM));
    pay.signed = Signed {
        bitmaps: vec![0b1_1111, 0b11],
        signatures: [&paying[..], &paying[..2]].concat(),
    };
    assert_eq!(chain.release(vault, &pay), refused(BAD_SIGNATURE));
    let signatures = [&sweeping[..], &sweeping[..2]].concat();
    let signed = Signed {
        bitmaps: vec![0b1_1111, 0b11],
        signatures,
    };
    assert_eq!(chain.bring(vault, &order, &signed), refused(BAD_SIGNATURE));
}

#[test]
fn orders_expire_and_a_release_does_not() {
    for action in ORDERS {
        let mut chain = Chain::new();
        let vault = ready_for(&mut chain, action);
        let now = chain.now();
        for expiry in [0, now - 1, now + 7 * DAY + 1, u64::MAX] {
            let order = Order::new(action, expiry);
            assert_eq!(chain.order(vault, &order), refused(EXPIRED), "{action:?}");
        }
        let saved = chain.svm.get_account(&vault).unwrap();
        for expiry in [now, now + 7 * DAY] {
            chain.svm.set_account(vault, saved.clone()).unwrap();
            chain.give(record(vault, &[3; 32], 0), 0);
            chain.give(deposit_address(vault, &[3; 32]), 1_000_000);
            assert!(
                chain.order(vault, &Order::new(action, expiry)).is_ok(),
                "{action:?}"
            );
        }
    }
    let mut chain = Chain::new();
    let vault = chain.vault(&settings());
    let release = Release::signed(&settings(), vault, [1; 32], [9; 32], 50_000);
    chain.pass(1_000 * DAY);
    assert!(chain.release(vault, &release).is_ok());
}

#[test]
fn old_signatures_are_worth_nothing_after_a_change() {
    let mut chain = Chain::new();
    let vault = chain.vault(&settings());
    let commit = [3; 32];
    chain.give(deposit_address(vault, &commit), 1_000_000);
    // Signed before, brought after.
    let release = Release::signed(&settings(), vault, [1; 32], [9; 32], 50_000);
    let old = ORDERS.map(|action| {
        let order = chain.today(action);
        let signed = order.sign(&order.message(vault));
        (order, signed)
    });
    let [(_, _), (propose, proposed), (accept, accepted), _] = &old;
    assert_eq!(
        chain.bring(vault, accept, accepted),
        refused(NOTHING_PENDING)
    );
    chain.bring(vault, propose, proposed).unwrap();
    assert_eq!(chain.keys(vault).0, 1);
    chain.pass(5);
    chain.bring(vault, accept, accepted).unwrap();

    let (set, groups, kind, since, pending) = chain.keys(vault);
    assert_eq!((set, kind, since), (2, 0, 0));
    assert!(pending.is_none());
    assert_eq!(groups.bytes(), Guardians::next().groups().bytes());
    assert_eq!(chain.active(vault), start() + 5);
    assert_eq!(chain.data(vault).len(), SIZE);

    assert_eq!(
        chain.release(vault, &release).unwrap_err(),
        InstructionError::Custom(QUORUM)
    );
    assert_eq!(
        chain.bring(vault, accept, accepted),
        refused(NOTHING_PENDING)
    );
    for (order, signed) in [&old[0], &old[1]] {
        assert_eq!(chain.bring(vault, order, signed), refused(QUORUM));
    }

    // The new ones, with the old number and then with the new one.
    let next = Guardians::next();
    for set in [1, 2] {
        let mut order = chain.today(Action::Sweep);
        order.set = set;
        let signed = next.sign(0..2, &order.message(vault).digest());
        let mut message = Release::message(&settings(), vault, [1; 32], [9; 32], 50_000);
        message.guardian_set = set;
        let release = Release {
            signed: next.sign(0..2, &message.digest()),
            ..release.clone()
        };
        let expected = |found: Result<u64, _>| {
            if set == 1 {
                assert_eq!(found, refused(BAD_SIGNATURE));
            } else {
                found.unwrap();
            }
        };
        expected(chain.bring(vault, &order, &signed));
        expected(chain.release(vault, &release));
    }
    // The same groups a second time: what they signed to take over is not good for that.
    let mut again = chain.today(Action::Propose);
    again.set = 2;
    let signed = next.sign(0..2, &again.message(vault).digest());
    chain.bring(vault, &again, &signed).unwrap();
    assert_eq!(chain.bring(vault, accept, accepted), refused(BAD_SIGNATURE));
}

#[test]
fn guardians_stay_signed_out_when_the_same_ones_follow() {
    let mut chain = Chain::new();
    let vault = chain.vault(&settings());
    let first = Guardians::first();
    let release = Release::signed(&settings(), vault, [1; 32], [9; 32], 50_000);
    let mut order = chain.today(Action::Propose);
    order.groups = first.groups();
    chain.order(vault, &order).unwrap();
    let old = order.sign(&order.message(vault));
    let mut accept = chain.today(Action::Accept);
    accept.groups = first.groups();
    let signed = first.sign(0..2, &accept.message(vault).digest());
    chain.bring(vault, &accept, &signed).unwrap();
    // Nothing but the number tells these from good ones.
    assert_eq!(chain.release(vault, &release), refused(BAD_SIGNATURE));
    assert_eq!(chain.bring(vault, &order, &old), refused(BAD_SIGNATURE));
}

#[test]
fn a_later_proposal_replaces_the_first() {
    let mut chain = Chain::new();
    let vault = chain.vault(&settings());
    let propose = chain.today(Action::Propose);
    chain.order(vault, &propose).unwrap();
    let small = Guardians::made([1, 1, 1], [1, 1, 1]);
    let mut other = propose.clone();
    other.groups = small.groups();
    chain.order(vault, &other).unwrap();
    assert_eq!(chain.keys(vault).4.unwrap().bytes(), small.groups().bytes());
    let accept = chain.today(Action::Accept);
    assert_eq!(chain.order(vault, &accept), refused(QUORUM));
    let mut accept = accept;
    accept.groups = small.groups();
    let signed = small.sign(0..2, &accept.message(vault).digest());
    chain.bring(vault, &accept, &signed).unwrap();
    assert_eq!(chain.keys(vault).1.bytes(), small.groups().bytes());
}

#[test]
fn recovery_waits_for_quiet_and_then_for_the_delay() {
    let mut chain = Chain::new();
    let settings = settings();
    let vault = chain.vault(&settings);
    // A change that the guardians began does not stop it, and began their last sign of life.
    chain.pass(100);
    let propose = chain.today(Action::Propose);
    chain.order(vault, &propose).unwrap();
    let active = start() + 100;
    assert_eq!(chain.active(vault), active);

    chain.at(active + settings.quiet - 1);
    let recover = chain.today(Action::Recover);
    assert_eq!(chain.order(vault, &recover), refused(TOO_EARLY));
    chain.pass(1);
    chain.order(vault, &recover).unwrap();
    let since = active + settings.quiet;
    let (set, _, kind, found, pending) = chain.keys(vault);
    assert_eq!((set, kind, found), (1, 2, since));
    assert_eq!(pending.unwrap().bytes(), recover.groups.bytes());
    assert_eq!(chain.active(vault), active);

    // Again, the same signatures would start the delay anew. Others may, if the first ones were wrong.
    chain.pass(10);
    assert_eq!(chain.order(vault, &recover), refused(ALREADY_PENDING));
    assert_eq!(chain.keys(vault).3, since);
    let mut other = recover.clone();
    other.groups = Guardians::made([1, 1, 1], [1, 1, 1]).groups();
    chain.order(vault, &other).unwrap();
    assert_eq!(chain.keys(vault).3, since + 10);
    chain.order(vault, &recover).unwrap();

    chain.at(since + 10 + settings.delay - 1);
    let accept = chain.today(Action::Accept);
    assert_eq!(chain.order(vault, &accept), refused(TOO_EARLY));
    chain.pass(1);
    chain.order(vault, &accept).unwrap();
    assert_eq!(chain.keys(vault).0, 2);
    assert_eq!(chain.active(vault), chain.now());
    assert_eq!(
        chain.keys(vault).1.bytes(),
        Guardians::next().groups().bytes()
    );
}

#[test]
fn a_recovery_that_waits_for_ever_never_comes() {
    let mut chain = Chain::new();
    let mut settings = settings();
    settings.delay = u64::MAX;
    let vault = chain.vault(&settings);
    chain.pass(settings.quiet);
    let recover = chain.today(Action::Recover);
    chain.order(vault, &recover).unwrap();
    chain.pass(100_000 * DAY);
    let accept = chain.today(Action::Accept);
    assert_eq!(chain.order(vault, &accept), refused(TOO_EARLY));

    settings.quiet = u64::MAX;
    let vault = chain.vault(&settings);
    chain.pass(100_000 * DAY);
    let recover = chain.today(Action::Recover);
    assert_eq!(chain.order(vault, &recover), refused(TOO_EARLY));
}

/// The calls that both groups sign and that expire, apart from `accept`.
fn signs(chain: &mut Chain, vault: Address, which: usize) -> Result<u64, InstructionError> {
    chain.give(deposit_address(vault, &[3; 32]), 1_000_000);
    match which {
        0 => chain.sweep(vault, [3; 32], 0),
        _ => {
            let mut propose = chain.today(Action::Propose);
            propose.groups = Guardians::made([1, 1, 1], [1, 1, 1]).groups();
            chain.order(vault, &propose)
        }
    }
}

#[test]
fn a_sign_of_life_ends_a_recovery_and_nothing_else() {
    for which in 0..2 {
        let mut chain = Chain::new();
        let settings = settings();
        let vault = chain.vault(&settings);
        chain.pass(settings.quiet);
        let recover = chain.today(Action::Recover);
        chain.order(vault, &recover).unwrap();
        // Also when it is ready.
        chain.pass(settings.delay);
        // What nobody signed, or what fails, is no sign.
        assert_eq!(chain.sweep(vault, [4; 32], 0), refused(TOO_LITTLE));
        let inner = [5; 32];
        let payer = chain.payer.pubkey();
        chain.give(deposit_address(vault, &commit(&inner, &payer)), 1_000_000);
        chain.refund(vault, inner).unwrap();
        assert_eq!((chain.keys(vault).2, chain.active(vault)), (2, start()));

        signs(&mut chain, vault, which).unwrap();
        assert_eq!(chain.active(vault), chain.now());
        let (set, _, kind, since, _) = chain.keys(vault);
        assert_eq!(set, 1);
        let accept = chain.today(Action::Accept);
        if which == 1 {
            // Their own takes its place, and the signatures for the other one are not for this one.
            assert_eq!((kind, since), (1, chain.now()));
            assert_eq!(chain.order(vault, &accept), refused(QUORUM));
        } else {
            assert_eq!((kind, since), (0, 0));
            assert_eq!(chain.order(vault, &accept), refused(NOTHING_PENDING));
        }
        // And quiet starts anew.
        chain.pass(settings.quiet - 1);
        let recover = chain.today(Action::Recover);
        assert_eq!(chain.order(vault, &recover), refused(TOO_EARLY));
    }
}

#[test]
fn a_sign_of_life_keeps_a_change_of_the_guardians() {
    let mut chain = Chain::new();
    let vault = chain.vault(&settings());
    let propose = chain.today(Action::Propose);
    chain.order(vault, &propose).unwrap();
    let before = chain.keys(vault);
    chain.pass(60);
    signs(&mut chain, vault, 0).unwrap();
    let after = chain.keys(vault);
    assert_eq!((after.2, after.3), (1, before.3));
    assert_eq!(chain.active(vault), start() + 60);
    let accept = chain.today(Action::Accept);
    assert!(chain.order(vault, &accept).is_ok());
}

/// It never expires, so anybody may have kept one from before the guardians were gone.
#[test]
fn a_release_pays_during_a_recovery_and_does_not_end_it() {
    let mut chain = Chain::new();
    let settings = settings();
    let vault = chain.vault(&settings);
    let pay = |id: u8| Release::signed(&settings, vault, [id; 32], [9; 32], 50_000);
    chain.pass(settings.quiet);
    chain.release(vault, &pay(1)).unwrap();
    assert_eq!(chain.active(vault), start());
    let recover = chain.today(Action::Recover);
    chain.order(vault, &recover).unwrap();
    let before = chain.keys(vault);
    chain.pass(settings.delay);
    chain.release(vault, &pay(2)).unwrap();
    let after = chain.keys(vault);
    assert_eq!((after.2, after.3), (2, before.3));
    assert_eq!(chain.active(vault), start());
    let accept = chain.today(Action::Accept);
    chain.order(vault, &accept).unwrap();
}

/// The time of a cluster is an estimate and may step back.
#[test]
fn a_clock_that_steps_back_gives_nothing_away() {
    for which in 0..2 {
        let mut chain = Chain::new();
        let settings = settings();
        let vault = chain.vault(&settings);
        chain.at(start() - 1_000);
        signs(&mut chain, vault, which).unwrap();
        assert_eq!(chain.active(vault), start());
        chain.at(start() + settings.quiet - 1);
        let recover = chain.today(Action::Recover);
        assert_eq!(chain.order(vault, &recover), refused(TOO_EARLY));
    }
    // Nor does `accept`, and what is ready at once is ready then too.
    let mut chain = Chain::new();
    let settings = settings();
    let vault = chain.vault(&settings);
    let propose = chain.today(Action::Propose);
    chain.order(vault, &propose).unwrap();
    chain.at(start() - 1_000);
    let accept = chain.today(Action::Accept);
    chain.order(vault, &accept).unwrap();
    assert_eq!(chain.active(vault), start());

    // The seconds between the two times fill the bucket once.
    let mut chain = Chain::new();
    let vault = chain.vault(&settings);
    let pay = |id: u8, units| Release::signed(&settings, vault, [id; 32], [9; 32], units);
    chain
        .release(vault, &pay(1, settings.burst - 10_000))
        .unwrap();
    chain.at(start() - 20_000);
    chain.release(vault, &pay(2, 10_000)).unwrap();
    chain.at(start() + 9_999);
    assert_eq!(chain.release(vault, &pay(3, 10_000)), refused(TOO_FAST));
    chain.pass(1);
    chain.release(vault, &pay(3, 10_000)).unwrap();
}

#[test]
fn refunds_to_the_one_that_the_commit_names() {
    let mut chain = Chain::new();
    let settings = settings();
    let vault = settings.vault();
    let payer = chain.payer.pubkey();
    let inner = [5; 32];
    let commit = commit(&inner, &payer);
    let deposit = deposit_address(vault, &commit);
    let fee = 5_000 + u64::from(LIMIT) / 1_000;
    assert_eq!(chain.refund(vault, inner), refused(TOO_LITTLE));

    // Before the vault is even there, and less than one unit more than a whole number of them.
    for sent in [
        MARK_RENT,
        MARK_RENT + 7,
        settings.minimum * 100 - 1,
        90_000_000_099,
    ] {
        chain.give(deposit, sent);
        let before = chain.lamports(payer);
        chain.refund(vault, inner).unwrap();
        assert_eq!(chain.lamports(deposit), 0);
        assert_eq!(chain.lamports(payer), before + sent - fee);
        assert!(chain.svm.get_account(&vault).is_none());
    }
    // Less than an account may have, which a cluster would not let anybody send.
    chain.give(deposit, 99);
    chain.refund(vault, inner).unwrap();

    chain.vault(&settings);
    let untouched = chain.svm.get_account(&vault).unwrap();
    chain.give(deposit, 1_000_000);
    chain.refund(vault, inner).unwrap();
    let after = chain.svm.get_account(&vault).unwrap();
    assert_eq!(
        (after.lamports, after.data),
        (untouched.lamports, untouched.data)
    );
    assert!(chain.svm.get_account(&record(vault, &commit, 0)).is_none());

    // What a sweep leaves is not credited yet, so it can go back too, and the next deposit is as good as ever.
    chain.give(deposit, settings.maximum * 100 + 5_000_000);
    chain.sweep(vault, commit, 0).unwrap();
    let held = chain.lamports(vault);
    chain.refund(vault, inner).unwrap();
    assert_eq!((chain.lamports(deposit), chain.lamports(vault)), (0, held));
    chain.give(deposit, 1_000_000);
    chain.sweep(vault, commit, 1).unwrap();
    assert_eq!(chain.refund(vault, inner), refused(TOO_LITTLE));
}

#[test]
fn refunds_only_with_the_accounts_that_belong_to_it() {
    let mut chain = Chain::new();
    let vault = chain.vault(&settings());
    let owner = Keypair::new();
    let inner = [5; 32];
    let commit = commit(&inner, &owner.pubkey());
    let deposit = deposit_address(vault, &commit);
    let another = deposit_address(vault, &[4; 32]);
    for address in [deposit, another] {
        chain.give(address, 1_000_000);
    }
    let data = [&[3][..], &inner].concat();
    let right = vec![
        AccountMeta::new(owner.pubkey(), true),
        AccountMeta::new_readonly(vault, false),
        AccountMeta::new(deposit, false),
        AccountMeta::new_readonly(SYSTEM, false),
    ];
    let not_signed = Err(InstructionError::MissingRequiredSignature);
    let others = [
        (0, AccountMeta::new(owner.pubkey(), false), not_signed),
        // Somebody else who signs.
        (
            0,
            AccountMeta::new(chain.payer.pubkey(), true),
            refused(BAD_ACCOUNT),
        ),
        (
            0,
            AccountMeta::new_readonly(owner.pubkey(), true),
            refused(BAD_ACCOUNT),
        ),
        (
            1,
            AccountMeta::new_readonly(STRANGER, false),
            refused(BAD_ACCOUNT),
        ),
        (2, AccountMeta::new(another, false), refused(BAD_ACCOUNT)),
        (2, AccountMeta::new(vault, false), refused(BAD_ACCOUNT)),
        (
            2,
            AccountMeta::new_readonly(deposit, false),
            refused(BAD_ACCOUNT),
        ),
        (
            3,
            AccountMeta::new_readonly(STRANGER, false),
            refused(BAD_ACCOUNT),
        ),
    ];
    for (at, other, expected) in others {
        let mut accounts = right.clone();
        accounts[at] = other.clone();
        let signers: &[&Keypair] = if accounts[0].is_signer && accounts[0].pubkey == owner.pubkey()
        {
            &[&owner]
        } else {
            &[]
        };
        let found = chain.run_signed(accounts, data.clone(), signers);
        assert_eq!(found, expected, "account {at} as {other:?}");
    }
    // Another one pays the fee, so the owner needs nothing but the key.
    chain.run_signed(right, data, &[&owner]).unwrap();
    assert_eq!(chain.lamports(owner.pubkey()), 1_000_000);
    println!("refund with another payer: {} bytes", chain.size);
}

#[test]
fn changes_keys_only_of_the_vault_that_is_meant() {
    for action in [Action::Propose, Action::Accept, Action::Recover] {
        let mut chain = Chain::new();
        let mut other = settings();
        other.gateway[0] ^= 1;
        let twin = chain.vault(&other);
        if action == Action::Accept {
            let propose = chain.today(Action::Propose);
            chain.order(twin, &propose).unwrap();
        }
        let vault = ready_for(&mut chain, action);
        let order = chain.today(action);
        let data = order.data(&order.sign(&order.message(vault)));
        // The same guardians hold both, and the signatures name one.
        let accounts = vec![AccountMeta::new(twin, false)];
        assert_eq!(
            chain.run(accounts, data.clone()),
            refused(BAD_SIGNATURE),
            "{action:?}"
        );

        let mut fake = chain.svm.get_account(&vault).unwrap();
        fake.owner = PROGRAM_OF_ANOTHER;
        chain.svm.set_account(STRANGER, fake).unwrap();
        // All of a vault, but marked as something else.
        let marked = Address::new_from_array([9; 32]);
        let mut account = chain.svm.get_account(&vault).unwrap();
        account.data[0] = 2;
        chain.svm.set_account(marked, account).unwrap();
        // A record is an account of the program too.
        chain.give(deposit_address(twin, &[3; 32]), 1_000_000);
        let now = chain.now();
        chain.at(start());
        chain.sweep(twin, [3; 32], 0).unwrap();
        chain.at(now);
        swapped(
            &mut chain,
            &[AccountMeta::new(vault, false)],
            &data,
            &[
                (0, AccountMeta::new_readonly(vault, false)),
                (0, AccountMeta::new(STRANGER, false)),
                (0, AccountMeta::new(marked, false)),
                (0, AccountMeta::new(record(twin, &[3; 32], 0), false)),
            ],
        );
        assert!(
            chain
                .run(vec![AccountMeta::new(vault, false)], data)
                .is_ok()
        );
    }
}

#[test]
fn creates_only_with_the_accounts_that_belong_to_it() {
    let mut chain = Chain::new();
    let (settings, mut other) = (settings(), settings());
    other.groups = Guardians::next().groups();
    let data = [vec![0], settings.bytes()].concat();
    let right = chain.accounts(&[settings.vault()]);
    swapped(
        &mut chain,
        &right,
        &data,
        &[
            (0, AccountMeta::new(STRANGER, false)),
            (1, AccountMeta::new_readonly(settings.vault(), false)),
            // Other keys give another address.
            (1, AccountMeta::new(other.vault(), false)),
            (2, AccountMeta::new_readonly(STRANGER, false)),
        ],
    );
    chain.run(right, data).unwrap();
    let data = chain.data(settings.vault());
    assert_eq!(chain.active(settings.vault()), start());
    assert_eq!(chain.keys(settings.vault()).0, 1);
    assert_eq!(number(&data, 1), settings.burst);
    assert_eq!(number(&data, 9), start());
    assert_eq!(data[38..38 + settings.bytes().len()], settings.bytes());
    assert_eq!((data.len(), chain.keys(settings.vault()).2), (SIZE, 0));
}

/// What each call costs. `run` refuses a transaction that is too large.
fn measure(what: &str, settings: &Settings, now: &Guardians, next: &Guardians) {
    println!("{what}: bytes, compute units");
    let mut chain = Chain::new();
    let rent = chain.lamports(chain.payer.pubkey());
    let done = chain.create(settings).unwrap();
    println!("  create   {:5} {done:7}", chain.size);
    let vault = settings.vault();
    println!("  rent of the vault {}", chain.lamports(vault));
    assert!(chain.lamports(vault) < rent);
    chain.vault(&Settings {
        gateway: [1; 32],
        ..settings.clone()
    });
    let mut account = chain.svm.get_account(&vault).unwrap();
    account.lamports += 1_000_000_000;
    chain.svm.set_account(vault, account).unwrap();
    for number in 0..2 {
        chain.give(deposit_address(vault, &[3; 32]), 1_000_000);
        let order = Order {
            number,
            ..chain.today(Action::Sweep)
        };
        let signed = now.sign(0..2, &order.message(vault).digest());
        let done = chain.bring(vault, &order, &signed).unwrap();
        println!("  sweep {number}  {:5} {done:7}", chain.size);
    }
    let message = Release::message(settings, vault, [1; 32], [9; 32], 50_000);
    let signed = now.sign(0..2, &message.digest());
    let release = Release {
        id: [1; 32],
        recipient: [9; 32],
        units: 50_000,
        signed,
    };
    let done = chain.release(vault, &release).unwrap();
    println!("  release  {:5} {done:7}", chain.size);
    let payer = chain.payer.pubkey();
    chain.give(deposit_address(vault, &commit(&[5; 32], &payer)), 1_000_000);
    let done = chain.refund(vault, [5; 32]).unwrap();
    println!("  refund   {:5} {done:7}", chain.size);
    chain.pass(settings.quiet);
    for (action, by, groups) in [
        (Action::Recover, now, 2..3),
        (Action::Propose, now, 0..2),
        (Action::Accept, next, 0..2),
    ] {
        let order = Order {
            groups: next.groups(),
            ..chain.today(action)
        };
        let signed = by.sign(groups, &order.message(vault).digest());
        let done = chain.bring(vault, &order, &signed).unwrap();
        println!("  {action:?} {:5} {done:7}", chain.size);
    }
}

#[test]
fn every_call_fits_into_a_transaction() {
    let (first, next) = (Guardians::first(), Guardians::next());
    measure("test groups", &settings(), &first, &next);
    let large = Guardians::made([5, 2, 3], [7, 3, 5]);
    measure("as large again", &settings(), &first, &large);
    // The largest that a vault may have, which change to others as large.
    let largest = Guardians::made([6, 3, 3], [9, 4, 5]);
    let mut settings = settings();
    settings.groups = largest.groups();
    measure("largest", &settings, &largest, &largest);
}
