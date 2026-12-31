//! Every reason not to sign, against a bridge and a Bitcoin that only exist in memory.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

use ed25519_dalek::{Signature, SigningKey, Verifier};
use toketoke_attestation::ed25519_message;
use toketoke_bitcoin::{
    hash::{Native, Sha256},
    payout as writer,
    script::{self, Group, Locks, Party},
};
use toketoke_chains::{
    bridge::{
        Books, CoinRecord, CoinState, Config, GuardianSet, IssuerState, Keys, Order, Stage, Status,
        Stops, Terms, Vault, Withdrawal,
    },
    btc::{
        self, Chain, Received, Tip,
        bitcoin::{
            Amount, BlockHash, OutPoint, ScriptBuf, Transaction, TxIn, TxOut, Txid,
            absolute::LockTime, consensus, hashes::Hash, secp256k1::SecretKey,
            transaction::Version,
        },
        payout,
    },
    stellar::Network,
};
use toketoke_guardian::{
    Identity, Journal, Ledger, Policy, Refusal, Role, check_own_clock,
    deposit::{self, Home},
    journal::{Payee, Payment},
    payout as payouts,
    view::Answer,
};

const NOW: u64 = 1_800_000_000;
const TIP: u32 = 5_000;
const BRIDGE: [u8; 32] = [1; 32];
const REGISTRY: [u8; 32] = [2; 32];
const PASSPHRASE: &str = "Test SDF Network ; September 2015";

/// What a pair of sources knows. Each of the two gets a copy, so a test can make one of them differ.
#[derive(Clone)]
struct World {
    down: bool,
    now: u64,
    config: Config,
    stops: Stops,
    books: Books,
    issued: i128,
    set: GuardianSet,
    vault: Vault,
    order: BTreeMap<[u8; 32], Order>,
    withdrawals: BTreeMap<[u8; 32], Withdrawal>,
    coins: BTreeMap<[u8; 36], CoinRecord>,
    terms: BTreeMap<[u8; 36], Terms>,
    txs: BTreeMap<Txid, (Transaction, Option<u32>)>,
    /// Spent by a transaction in a block.
    spent: Vec<OutPoint>,
    /// Spent by one that only waits.
    waiting: Vec<OutPoint>,
    /// Vaults of other versions than the one in `vault`.
    others: BTreeMap<u32, Vault>,
}

impl World {
    fn get<T>(&self, value: T) -> Answer<T> {
        match self.down {
            true => Err("connection refused".into()),
            false => Ok(value),
        }
    }
}

impl Ledger for World {
    async fn now(&self) -> Answer<u64> {
        self.get(self.now)
    }
    async fn config(&self) -> Answer<Config> {
        self.get(self.config.clone())
    }
    async fn stops(&self) -> Answer<Stops> {
        self.get(self.stops.clone())
    }
    async fn books(&self) -> Answer<Books> {
        self.get(self.books.clone())
    }
    async fn issuer(&self, _: &str) -> Answer<IssuerState> {
        self.get(IssuerState {
            issued: self.issued,
            available: 0,
            at: NOW,
        })
    }
    async fn current_set(&self, _: &str) -> Answer<u32> {
        self.get(0)
    }
    async fn guardian_set(&self, _: &str, _: u32) -> Answer<GuardianSet> {
        self.get(self.set.clone())
    }
    async fn vault(&self, version: u32) -> Answer<Vault> {
        if let Some(other) = self.others.get(&version) {
            return self.get(other.clone());
        }
        self.get(self.vault.clone())
    }
    async fn order(&self, txid: &[u8; 32]) -> Answer<Option<Order>> {
        self.get(self.order.get(txid).cloned())
    }
    async fn withdrawal(&self, id: &[u8; 32]) -> Answer<Option<Withdrawal>> {
        self.get(self.withdrawals.get(id).cloned())
    }
    async fn coin(&self, outpoint: &[u8; 36]) -> Answer<Option<CoinRecord>> {
        self.get(self.coins.get(outpoint).cloned())
    }
    async fn terms(&self, outpoint: &[u8; 36]) -> Answer<Option<Terms>> {
        self.get(self.terms.get(outpoint).cloned())
    }
}

impl Chain for World {
    async fn tip(&self) -> btc::Result<Tip> {
        Ok(Tip {
            height: TIP,
            hash: BlockHash::all_zeros(),
        })
    }
    async fn block_hash(&self, _: u32) -> btc::Result<BlockHash> {
        unimplemented!()
    }
    async fn header(&self, _: &BlockHash) -> btc::Result<[u8; 80]> {
        unimplemented!()
    }
    async fn raw_block(&self, _: &BlockHash) -> btc::Result<Vec<u8>> {
        unimplemented!()
    }
    async fn raw_tx(&self, txid: &Txid) -> btc::Result<Option<Vec<u8>>> {
        Ok(self.txs.get(txid).map(|(tx, _)| consensus::serialize(tx)))
    }
    async fn tx_height(&self, txid: &Txid) -> btc::Result<Option<Option<u32>>> {
        if self.down {
            return Err(btc::Error::Unanswered {
                what: "tx".into(),
                reason: "connection refused".into(),
            });
        }
        Ok(self.txs.get(txid).map(|(_, height)| *height))
    }
    async fn is_unspent(&self, at: &OutPoint) -> btc::Result<bool> {
        Ok(!self.spent.contains(at) && !self.waiting.contains(at))
    }
    async fn is_spent_in_block(&self, at: &OutPoint) -> btc::Result<bool> {
        Ok(self.spent.contains(at))
    }
    async fn history(&self, _: &ScriptBuf) -> btc::Result<Vec<Received>> {
        unimplemented!()
    }
    async fn broadcast(&self, _: &[u8]) -> btc::Result<Txid> {
        unimplemented!()
    }
    async fn broadcast_package(&self, _: &[u8], _: &[u8]) -> btc::Result<()> {
        unimplemented!()
    }
}

fn address(account: u8) -> String {
    let id = toketoke_chains::stellar::xdr::ContractId(toketoke_chains::stellar::xdr::Hash(
        [account; 32],
    ));
    id.to_string()
}

fn operator(i: u8) -> Identity {
    Identity::new(Role::Operator, [10 + i; 32], Some([30 + i; 32])).unwrap()
}

fn cosigner(i: u8) -> Identity {
    Identity::new(Role::Cosigner, [50 + i; 32], None).unwrap()
}

fn keys(identities: impl Iterator<Item = Identity>) -> Vec<u8> {
    identities.flat_map(|i| i.bitcoin_public()).collect()
}

fn pinned() -> [u8; 34] {
    world().vault.script_pubkey
}

fn home() -> Home {
    Home {
        bridge: address(BRIDGE[0]),
        stellar: Network::new(PASSPHRASE),
        bitcoin: [9; 32],
        vaults: vec![pinned()],
    }
}

fn terms() -> Terms {
    Terms {
        version: 0,
        to: address(7),
        salt: 1,
        refund: [3; 20],
    }
}

fn locks(vault: &Vault) -> Locks<'_> {
    Locks {
        operators: Group {
            need: vault.keys.quorum,
            keys: &vault.keys.operators,
        },
        cosigners: Group {
            need: vault.keys.cosign,
            keys: &vault.keys.cosigners,
        },
    }
}

fn vault_script(vault: &Vault) -> ScriptBuf {
    let recovery = Group {
        need: vault.keys.recover,
        keys: &vault.keys.recovery,
    };
    ScriptBuf::from_bytes(
        script::vault_script(&locks(vault), &recovery, 26_280)
            .as_slice()
            .to_vec(),
    )
}

fn deposit_script(vault: &Vault, terms: &Terms) -> ScriptBuf {
    // The recipient of `terms` is the contract whose id is all sevens.
    let to = Party::Contract([7; 32]);
    let commit = script::deposit_commit(
        &Native,
        &Network::new(PASSPHRASE).0,
        terms.salt,
        &Party::Contract(BRIDGE),
        &to,
    );
    let script = script::deposit_script(&locks(vault), &commit, &terms.refund, 4_320);
    ScriptBuf::from_bytes(script.as_slice().to_vec())
}

fn paying(script_pubkey: ScriptBuf, sats: u64, seed: u8) -> Transaction {
    let from = OutPoint {
        txid: Txid::from_byte_array([seed; 32]),
        vout: 0,
    };
    Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: vec![TxIn {
            previous_output: from,
            ..TxIn::default()
        }],
        output: vec![TxOut {
            value: Amount::from_sat(sats),
            script_pubkey,
        }],
    }
}

fn world() -> World {
    let recovery = keys((0..3).map(|i| Identity::new(Role::Cosigner, [70 + i; 32], None).unwrap()));
    let vault_keys = Keys {
        quorum: 5,
        operators: keys((0..7).map(operator)),
        cosign: 2,
        cosigners: keys((0..3).map(cosigner)),
        recover: 2,
        recovery,
    };
    let mut vault = Vault {
        keys: vault_keys,
        script_pubkey: [0; 34],
        witness: 0,
        deposit_witness: 0,
    };
    vault.script_pubkey = vault_script(&vault)
        .to_p2wsh()
        .as_bytes()
        .try_into()
        .unwrap();
    let config = Config {
        spv: address(4),
        token: address(5),
        issuer: address(6),
        registry: address(REGISTRY[0]),
        treasury: address(8),
        relayer: address(8),
        council: address(8),
        cosigner_council: address(8),
        bitcoin_network: [9; 32],
        min_confirmations: 3,
        final_confirmations: 3,
        fresh: 1_008,
        refund_after: 4_320,
        recover_after: 26_280,
        max_lag: 14_400,
        min_amount: 5_000,
        min_coin: 5_000,
        fee_ppm: 1_000,
        fee_min: 50,
        window_sats: 300_000_000,
        window: 10_368,
        large_sats: 100_000_000,
        large_delay: 21_600,
        patience: 7_200,
    };
    let set = GuardianSet {
        keys: (0..7)
            .map(|i| {
                SigningKey::from_bytes(&[30 + i; 32])
                    .verifying_key()
                    .to_bytes()
            })
            .collect(),
        threshold: 5,
        revoked: 0,
        valid_until: u64::MAX,
    };
    World {
        down: false,
        now: NOW,
        config,
        stops: Stops {
            credits: false,
            payouts_until: 0,
        },
        books: Books {
            reserve: 1_000_000,
            issued: 900_000,
            owed: 100_000,
            level: 0,
            level_at: 0,
            stolen: false,
        },
        issued: 90_000,
        set,
        vault,
        order: BTreeMap::new(),
        withdrawals: BTreeMap::new(),
        coins: BTreeMap::new(),
        terms: BTreeMap::new(),
        txs: BTreeMap::new(),
        spent: Vec::new(),
        waiting: Vec::new(),
        others: BTreeMap::new(),
    }
}

fn journal() -> (Journal, PathBuf) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        "guardian-{}-{}.json",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&path);
    (Journal::open(&path).unwrap(), path)
}

// Deposits

fn with_deposit(sats: u64, height: u32) -> (World, OutPoint) {
    let mut w = world();
    let tx = paying(deposit_script(&w.vault, &terms()).to_p2wsh(), sats, 200);
    let at = OutPoint {
        txid: tx.compute_txid(),
        vout: 0,
    };
    w.txs.insert(at.txid, (tx, Some(height)));
    (w, at)
}

async fn look(a: &World, b: &World, at: OutPoint) -> Result<deposit::Facts, Refusal> {
    let pair = [a.clone(), b.clone()];
    deposit::agreed(&pair, &pair, &home(), &Policy::default(), at, &terms())
        .await
        .map(|f| f.0)
}

#[tokio::test]
async fn a_good_deposit_is_signed_over_the_right_message() {
    let (w, at) = with_deposit(100_000, TIP - 2);
    let facts = look(&w, &w, at).await.unwrap();
    let identity = operator(0);
    let signed = deposit::sign(
        &identity,
        &mut journal().0,
        &home(),
        &Policy::default(),
        &facts,
        NOW,
    )
    .unwrap();
    let transfer = deposit::transfer(&home(), &facts, NOW).unwrap();
    assert_eq!(transfer.destination_contract, REGISTRY);
    assert_eq!(
        transfer.source.emitter,
        Native.sha256(deposit_script(&w.vault, &terms()).to_p2wsh().as_bytes())
    );
    assert_eq!(signed.expiry, (NOW / 43_200 + 2) * 43_200);
    let key = identity.attestation.unwrap().verifying_key();
    let message = ed25519_message(&transfer.digest());
    key.verify(&message, &Signature::from_bytes(&signed.signature))
        .unwrap();
}

#[tokio::test]
async fn deposits_that_are_refused() {
    let (good, at) = with_deposit(100_000, TIP - 2);
    type Change = fn(&mut World);
    let cases: [(Change, Refusal); 10] = [
        (
            |w| w.config.bitcoin_network = [0; 32],
            Refusal::WrongNetwork,
        ),
        (|w| w.stops.credits = true, Refusal::CreditsStopped),
        (|w| w.books.stolen = true, Refusal::VaultLost),
        (|w| w.books.reserve = 999_999, Refusal::BooksShort),
        (|w| w.issued = 90_001, Refusal::BooksShort),
        (|w| w.vault.keys.quorum = 4, Refusal::WeakVault(0)),
        (
            |w| w.vault.keys.operators = keys((1..8).map(operator)),
            Refusal::WrongCoin,
        ),
        (
            |w| {
                w.txs.clear();
            },
            Refusal::UnknownTransaction,
        ),
        (
            |w| {
                w.spent
                    .extend(w.txs.keys().map(|t| OutPoint { txid: *t, vout: 0 }))
            },
            Refusal::Spent,
        ),
        (
            |w| {
                let record = CoinRecord {
                    state: CoinState::Free,
                    sats: 100_000,
                    height: 1,
                    block: [0; 32],
                    deposit: true,
                    version: 0,
                    order: None,
                };
                let at = w.txs.keys().next().unwrap();
                let mut point = [0; 36];
                point[..32].copy_from_slice(&at.to_byte_array());
                w.coins.insert(point, record);
            },
            Refusal::AlreadyKnown,
        ),
    ];
    for (change, refusal) in cases {
        let mut bad = good.clone();
        change(&mut bad);
        assert_eq!(look(&bad, &bad, at).await, Err(refusal.clone()));
        // One source that sees it is enough to hold the signature back.
        assert_eq!(look(&good, &bad, at).await, Err(refusal));
    }

    let mut down = good.clone();
    down.down = true;
    assert!(matches!(
        look(&good, &down, at).await,
        Err(Refusal::Unreachable(_))
    ));
    let mut other = good.clone();
    other.set.keys.pop();
    assert_eq!(look(&good, &other, at).await, Err(Refusal::SourcesDisagree));

    for (sats, height, refusal) in [
        (
            4_999,
            TIP - 2,
            Refusal::TooSmall {
                sats: 4_999,
                min: 5_000,
            },
        ),
        (
            300_000_001,
            TIP - 2,
            Refusal::TooLarge {
                sats: 300_000_001,
                max: 300_000_000,
            },
        ),
        (100_000, TIP - 1, Refusal::Unconfirmed { have: 2, need: 3 }),
        (
            100_000,
            TIP - 1_008,
            Refusal::TooOld {
                age: 1_009,
                max: 1_008,
            },
        ),
    ] {
        let (w, at) = with_deposit(sats, height);
        assert_eq!(look(&w, &w, at).await, Err(refusal));
    }
}

#[tokio::test]
async fn a_block_reward_waits_for_a_hundred_blocks() {
    let need = 100;
    for (height, expected) in [
        (TIP - 98, Err(Refusal::Unconfirmed { have: 99, need })),
        (TIP - 99, Ok(())),
    ] {
        let (mut w, at) = with_deposit(100_000, height);
        let (mut tx, _) = w.txs[&at.txid].clone();
        tx.input[0].previous_output = OutPoint::null();
        let reward = OutPoint {
            txid: tx.compute_txid(),
            vout: at.vout,
        };
        w.txs.insert(reward.txid, (tx, Some(height)));
        assert_eq!(look(&w, &w, reward).await.map(|_| ()), expected);
    }
}

#[tokio::test]
async fn a_key_signs_one_story_about_a_deposit_also_after_a_restart() {
    let (w, at) = with_deposit(100_000, TIP - 2);
    let facts = look(&w, &w, at).await.unwrap();
    let policy = Policy::default();
    let (mut kept, path) = journal();
    let identity = operator(0);
    deposit::sign(&identity, &mut kept, &home(), &policy, &facts, NOW).unwrap();

    let mut restarted = Journal::open(&path).unwrap();
    deposit::sign(
        &identity,
        &mut restarted,
        &home(),
        &policy,
        &facts,
        NOW + 43_200,
    )
    .unwrap();
    let mut other = facts.clone();
    other.recipient = address(99);
    let refused = deposit::sign(&identity, &mut restarted, &home(), &policy, &other, NOW);
    assert_eq!(refused.unwrap_err(), Refusal::Contradiction);

    let stranger = operator(9);
    let refused = deposit::sign(&stranger, &mut restarted, &home(), &policy, &facts, NOW);
    assert_eq!(refused.unwrap_err(), Refusal::NotMyKey("operators"));

    let tight = Policy {
        max_day_sats: 150_000,
        ..Policy::default()
    };
    let mut second = facts.clone();
    second.outpoint.vout = 1;
    let refused = deposit::sign(&identity, &mut restarted, &home(), &tight, &second, NOW);
    assert_eq!(refused.unwrap_err(), Refusal::OverWindow);

    std::fs::write(&path, "half a file").unwrap();
    assert!(Journal::open(&path).is_err());
}

// Payouts

const PAYEE: [u8; 22] = [0; 22];

/// Signs as the program does: what this key signed before is looked up in both pairs of sources.
async fn sign(
    identity: &Identity,
    journal: &mut Journal,
    policy: &Policy,
    plan: &payouts::Plan,
    a: &World,
    b: &World,
) -> Result<Vec<Vec<u8>>, Refusal> {
    let pair = [a.clone(), b.clone()];
    let dead = payouts::dead(&pair, &pair, &payouts::earlier(journal, plan)).await;
    payouts::sign(identity, journal, policy, plan, NOW, &dead)
}

fn outpoint(at: OutPoint) -> [u8; 36] {
    let mut point = [0; 36];
    point[..32].copy_from_slice(&at.txid.to_byte_array());
    point[32..].copy_from_slice(&at.vout.to_le_bytes());
    point
}

/// One withdrawal of 100,000 units paid from one coin, with the transaction written as the bridge writes it.
fn with_payout(coin_sats: u64, units: i64, seed: u8) -> (World, Txid) {
    let funding = paying(vault_script(&world().vault).to_p2wsh(), coin_sats, seed);
    with_payout_of(funding, units)
}

/// The same from the first output of this transaction.
fn with_payout_of(funding: Transaction, units: i64) -> (World, Txid) {
    let mut w = world();
    let fee = w.config.fee(units);
    let sats = (units - fee) * 10;
    let coin_sats = funding.output[0].value.to_sat();
    let coin = OutPoint {
        txid: funding.compute_txid(),
        vout: 0,
    };
    w.txs.insert(coin.txid, (funding, Some(TIP - 10)));
    let mut point = [0; 36];
    point[..32].copy_from_slice(&coin.txid.to_byte_array());

    let mut payees = writer::Outputs::new();
    writer::put_output(&mut payees, sats, &PAYEE);
    let back = i64::try_from(coin_sats).unwrap() - sats;
    let vault: [u8; 34] = w.vault.script_pubkey;
    let raw = writer::write(&point, payees.as_slice(), 1, &vault, back, 1);
    let tx: Transaction = consensus::deserialize(raw.as_slice()).unwrap();
    let txid = tx.compute_txid();
    let order = Order {
        status: Status::Open,
        raw: raw.as_slice().to_vec(),
        version: 0,
        to: 0,
        payees: 1,
        parts: 1,
        total: i64::try_from(coin_sats).unwrap(),
        pays: sats,
        refund: false,
        withdrawals: [5; 32].to_vec(),
    };
    w.order.insert(txid.to_byte_array(), order);
    w.coins.insert(
        point,
        CoinRecord {
            state: CoinState::Reserved,
            sats: i64::try_from(coin_sats).unwrap(),
            height: TIP - 10,
            block: [0; 32],
            deposit: false,
            version: 0,
            order: Some(txid.to_byte_array()),
        },
    );
    let withdrawal = Withdrawal {
        owner: address(7),
        units,
        fee,
        sats,
        script: PAYEE.to_vec(),
        at: NOW - 100,
        stage: Stage::Approved,
        order: Some(txid.to_byte_array()),
    };
    w.withdrawals.insert([5; 32], withdrawal);
    (w, txid)
}

/// The same record for a withdrawal with another id.
fn renamed(mut w: World, id: u8) -> World {
    w.withdrawals = w.withdrawals.into_values().map(|x| ([id; 32], x)).collect();
    w.order
        .values_mut()
        .for_each(|o| o.withdrawals = vec![id; 32]);
    w
}

async fn build(a: &World, b: &World, txid: Txid) -> Result<payouts::Plan, Refusal> {
    let pair = [a.clone(), b.clone()];
    payouts::agreed(&pair, &pair, &home(), &Policy::default(), txid)
        .await
        .map(|p| p.0)
}

#[tokio::test]
async fn five_operators_and_two_cosigners_finish_a_payout() {
    let (w, txid) = with_payout(1_000_000, 10_000, 100);
    let plan = build(&w, &w, txid).await.unwrap();
    assert_eq!(plan.transaction.compute_txid(), txid);

    let mut collected = BTreeMap::new();
    for identity in (0..5).map(operator).chain((0..2).map(cosigner)) {
        let signatures = sign(
            &identity,
            &mut journal().0,
            &Policy::default(),
            &plan,
            &w,
            &w,
        )
        .await
        .unwrap();
        assert!(payout::verify(
            &plan.transaction,
            &plan.spends,
            &identity.bitcoin_public(),
            &signatures
        ));
        collected.insert(identity.bitcoin_public(), signatures);
    }
    let signed = payout::finish(&plan.transaction, &plan.spends, &collected).unwrap();
    assert_eq!(signed.compute_txid(), txid);
    assert_eq!(signed.input[0].witness.len(), 11);

    collected.remove(&operator(0).bitcoin_public());
    let short = payout::finish(&plan.transaction, &plan.spends, &collected);
    assert_eq!(
        short.unwrap_err().to_string(),
        "the operators have 4 of 5 signatures"
    );

    let fee_key = SecretKey::from_slice(&[42; 32]).unwrap();
    let coin = payout::FeeCoin {
        outpoint: OutPoint { txid, vout: 9 },
        sats: 100_000,
    };
    let child = payout::pay_for_parent(&signed, &[coin], &fee_key, 5).unwrap();
    let paid = 100_000 - child.output[0].value.to_sat();
    assert!(paid >= 5 * u64::try_from(signed.vsize() + child.vsize()).unwrap());
}

#[tokio::test]
async fn a_payout_does_not_spend_a_young_block_reward() {
    let mut reward = paying(vault_script(&world().vault).to_p2wsh(), 1_000_000, 100);
    reward.input[0].previous_output = OutPoint::null();
    let (w, txid) = with_payout_of(reward, 10_000);
    let refusal = Refusal::Unconfirmed {
        have: 11,
        need: 100,
    };
    assert_eq!(build(&w, &w, txid).await.err(), Some(refusal));
}

#[tokio::test]
async fn payouts_that_are_refused() {
    let (good, txid) = with_payout(1_000_000, 10_000, 100);
    type Change = fn(&mut World);
    let cases: [(Change, Refusal); 13] = [
        (|w| w.stops.payouts_until = NOW + 1, Refusal::PayoutsStopped),
        (|w| w.books.stolen = true, Refusal::VaultLost),
        (|w| w.issued = 100_000, Refusal::BooksShort),
        (
            |w| w.order.values_mut().for_each(|o| o.status = Status::Done),
            Refusal::NoOrder,
        ),
        (
            |w| {
                w.withdrawals
                    .values_mut()
                    .for_each(|x| x.stage = Stage::Requested)
            },
            Refusal::WrongPayee,
        ),
        (
            |w| w.withdrawals.values_mut().for_each(|x| x.order = None),
            Refusal::WrongPayee,
        ),
        (
            |w| w.withdrawals.values_mut().for_each(|x| x.sats += 10),
            Refusal::WrongPayee,
        ),
        (
            |w| {
                w.withdrawals
                    .values_mut()
                    .for_each(|x| (x.units, x.fee) = (x.units + 1_000, x.fee + 1_000))
            },
            Refusal::FeeTooHigh,
        ),
        (
            |w| w.coins.values_mut().for_each(|c| c.state = CoinState::Free),
            Refusal::NotReserved,
        ),
        (
            |w| w.coins.values_mut().for_each(|c| c.sats += 1),
            Refusal::WrongCoin,
        ),
        (
            |w| w.txs.values_mut().for_each(|t| t.1 = Some(TIP - 1)),
            Refusal::Unconfirmed { have: 2, need: 3 },
        ),
        (
            |w| {
                w.withdrawals
                    .values_mut()
                    .for_each(|x| x.script = vec![1; 22])
            },
            Refusal::WrongTransaction,
        ),
        (|w| w.vault.script_pubkey = [0; 34], Refusal::WrongCoin),
    ];
    for (change, refusal) in cases {
        let mut bad = good.clone();
        change(&mut bad);
        assert_eq!(build(&bad, &bad, txid).await, Err(refusal.clone()));
        assert_eq!(build(&good, &bad, txid).await, Err(refusal));
    }
    let mut unnamed = good.clone();
    unnamed
        .order
        .values_mut()
        .for_each(|o| o.withdrawals.clear());
    assert_eq!(
        build(&unnamed, &unnamed, txid).await,
        Err(Refusal::WrongPayee)
    );

    // More in one record than fits into the window: waiting would not help.
    let (w, txid) = with_payout(1_000_000, 10_000, 100);
    let tight = Policy {
        max_window_sats: 99_000,
        ..Policy::default()
    };
    let pair = [w.clone(), w];
    let refused = payouts::agreed(&pair, &pair, &home(), &tight, txid).await;
    let (sats, max) = (99_500, 99_000);
    assert_eq!(refused.err(), Some(Refusal::TooLarge { sats, max }));

    let (large, txid) = with_payout(200_000_000, 10_100_000, 100);
    let held = build(&large, &large, txid).await;
    assert_eq!(held, Err(Refusal::HeldUntil(NOW - 100 + 21_600)));
}

#[tokio::test]
async fn a_key_never_pays_one_withdrawal_twice() {
    let policy = Policy::default();
    let (first, txid) = with_payout(1_000_000, 10_000, 100);
    let plan = build(&first, &first, txid).await.unwrap();
    let (mut kept, path) = journal();
    let key = operator(0);
    sign(&key, &mut kept, &policy, &plan, &first, &first)
        .await
        .unwrap();

    // The same withdrawal from another coin: both transactions could confirm.
    let (mut second, txid) = with_payout(1_000_000, 10_000, 101);
    second.txs.extend(first.txs.clone());
    second.order.extend(first.order.clone());
    let other = build(&second, &second, txid).await.unwrap();
    let mut restarted = Journal::open(&path).unwrap();
    sign(&key, &mut restarted, &policy, &plan, &first, &first)
        .await
        .unwrap();
    let refused = sign(&key, &mut restarted, &policy, &other, &second, &second).await;
    assert_eq!(refused.unwrap_err(), Refusal::Contradiction);

    let tight = Policy {
        max_window_sats: 99_000,
        ..Policy::default()
    };
    let refused = sign(&key, &mut journal().0, &tight, &plan, &first, &first).await;
    assert_eq!(refused.unwrap_err(), Refusal::OverWindow);

    let refused = sign(
        &operator(9),
        &mut journal().0,
        &policy,
        &plan,
        &first,
        &first,
    )
    .await;
    assert_eq!(refused.unwrap_err(), Refusal::NotMyKey("operators"));
}

#[tokio::test]
async fn a_refund_returns_one_deposit_whole_to_the_depositor() {
    let mut w = world();
    let tx = paying(deposit_script(&w.vault, &terms()).to_p2wsh(), 100_000, 200);
    let coin = OutPoint {
        txid: tx.compute_txid(),
        vout: 0,
    };
    w.txs.insert(coin.txid, (tx, Some(TIP - 10)));
    let mut point = [0; 36];
    point[..32].copy_from_slice(&coin.txid.to_byte_array());

    let order = |w: &mut World, to: [u8; 22]| {
        let mut payees = writer::Outputs::new();
        writer::put_output(&mut payees, 100_000, &to);
        let raw = writer::write(&point, payees.as_slice(), 1, &w.vault.script_pubkey, 0, 0);
        let tx: Transaction = consensus::deserialize(raw.as_slice()).unwrap();
        let txid = tx.compute_txid();
        let id = txid.to_byte_array();
        let order = Order {
            status: Status::Open,
            raw: raw.as_slice().to_vec(),
            version: 0,
            to: 0,
            payees: 1,
            parts: 0,
            total: 100_000,
            pays: 100_000,
            refund: true,
            withdrawals: [6; 32].to_vec(),
        };
        w.order.insert(id, order);
        let record = CoinRecord {
            state: CoinState::Reserved,
            sats: 100_000,
            height: TIP - 10,
            block: [0; 32],
            deposit: true,
            version: 0,
            order: Some(id),
        };
        w.coins.insert(point, record);
        let withdrawal = Withdrawal {
            owner: address(7),
            units: 0,
            fee: 0,
            sats: 100_000,
            script: to.to_vec(),
            at: NOW,
            stage: Stage::Approved,
            order: Some(id),
        };
        w.withdrawals.insert([6; 32], withdrawal);
        txid
    };
    w.terms.insert(point, terms());

    let txid = order(&mut w, script::p2wpkh(&terms().refund));
    let plan = build(&w, &w, txid).await.unwrap();
    assert!(plan.refund);
    assert_eq!(
        plan.spends[0].witness_script,
        deposit_script(&w.vault, &terms())
    );
    let mut blind = w.clone();
    blind.terms.clear();
    assert_eq!(build(&w, &blind, txid).await, Err(Refusal::WrongCoin));

    let txid = order(&mut w, script::p2wpkh(&[8; 20]));
    assert_eq!(build(&w, &w, txid).await, Err(Refusal::WrongPayee));
}

// What locks money if it is refused, and what must not get through.

/// One withdrawal of 100,000 units paid from one deposit of `age` blocks.
fn from_deposit(age: u32) -> (World, Txid) {
    let (mut w, old) = with_payout(1_000_000, 10_000, 100);
    let tx = paying(
        deposit_script(&w.vault, &terms()).to_p2wsh(),
        1_000_000,
        200,
    );
    let coin = OutPoint {
        txid: tx.compute_txid(),
        vout: 0,
    };
    let height = TIP + 1 - age;
    w.txs.insert(coin.txid, (tx, Some(height)));
    let point = outpoint(coin);
    let mut x = w.withdrawals[&[5; 32]].clone();
    let mut payees = writer::Outputs::new();
    writer::put_output(&mut payees, x.sats, &PAYEE);
    let raw = writer::write(
        &point,
        payees.as_slice(),
        1,
        &w.vault.script_pubkey,
        1_000_000 - x.sats,
        1,
    );
    let tx: Transaction = consensus::deserialize(raw.as_slice()).unwrap();
    let txid = tx.compute_txid();
    let id = txid.to_byte_array();
    let mut order = w.order.remove(&old.to_byte_array()).unwrap();
    order.raw = raw.as_slice().to_vec();
    w.order = BTreeMap::from([(id, order)]);
    let mut record = w.coins.values().next().unwrap().clone();
    (record.deposit, record.height, record.order) = (true, height, Some(id));
    w.coins = BTreeMap::from([(point, record)]);
    w.terms.insert(point, terms());
    x.order = Some(id);
    w.withdrawals.insert([5; 32], x);
    (w, txid)
}

/// The record that returns a deposit of `sats` to its depositor.
fn with_refund(sats: u64) -> (World, Txid) {
    let mut w = world();
    let tx = paying(deposit_script(&w.vault, &terms()).to_p2wsh(), sats, 201);
    let coin = OutPoint {
        txid: tx.compute_txid(),
        vout: 0,
    };
    w.txs.insert(coin.txid, (tx, Some(TIP - 10)));
    let point = outpoint(coin);
    let back = script::p2wpkh(&terms().refund);
    let sats = i64::try_from(sats).unwrap();
    let mut payees = writer::Outputs::new();
    writer::put_output(&mut payees, sats, &back);
    let raw = writer::write(&point, payees.as_slice(), 1, &w.vault.script_pubkey, 0, 0);
    let tx: Transaction = consensus::deserialize(raw.as_slice()).unwrap();
    let txid = tx.compute_txid();
    let id = txid.to_byte_array();
    let order = Order {
        status: Status::Open,
        raw: raw.as_slice().to_vec(),
        version: 0,
        to: 0,
        payees: 1,
        parts: 0,
        total: sats,
        pays: sats,
        refund: true,
        withdrawals: [6; 32].to_vec(),
    };
    w.order.insert(id, order);
    let record = CoinRecord {
        state: CoinState::Reserved,
        sats,
        height: TIP - 10,
        block: [0; 32],
        deposit: true,
        version: 0,
        order: Some(id),
    };
    w.coins.insert(point, record);
    w.terms.insert(point, terms());
    let withdrawal = Withdrawal {
        owner: address(7),
        units: 0,
        fee: 0,
        sats,
        script: back.to_vec(),
        at: NOW,
        stage: Stage::Approved,
        order: Some(id),
    };
    w.withdrawals.insert([6; 32], withdrawal);
    (w, txid)
}

#[tokio::test]
async fn a_recorded_payout_is_signed_when_its_deposit_has_aged_since() {
    for age in [1_008, 1_009, 3_000] {
        let (w, txid) = from_deposit(age);
        assert_eq!(build(&w, &w, txid).await.err(), None);
    }
}

/// The bridge pays a refund whose coin was stolen from other coins, in an ordinary record.
#[tokio::test]
async fn a_stolen_refund_is_paid_from_another_coin() {
    let (mut w, txid) = with_payout(1_000_000, 10_000, 100);
    w.withdrawals
        .values_mut()
        .for_each(|x| (x.units, x.fee) = (0, 0));
    assert_eq!(build(&w, &w, txid).await.err(), None);
}

#[tokio::test]
async fn one_source_cannot_choose_the_time() {
    let (honest, txid) = with_payout(1_000_000, 10_000, 100);
    for now in [0, NOW + 61, NOW + 100 * 365 * 86_400] {
        let mut liar = honest.clone();
        liar.now = now;
        for (a, b) in [(&liar, &honest), (&honest, &liar)] {
            assert_eq!(build(a, b, txid).await, Err(Refusal::SourcesDisagree));
        }
    }
    let mut ahead = honest.clone();
    ahead.now = NOW + 60;
    let pair = [ahead, honest];
    let got = payouts::agreed(&pair, &pair, &home(), &Policy::default(), txid).await;
    assert_eq!(got.unwrap().1, NOW);
}

#[tokio::test]
async fn a_refund_does_not_use_up_the_payout_window() {
    let policy = Policy::default();
    let (refund, back) = with_refund(600_000_000);
    let (w, txid) = with_payout(1_000_000, 10_000, 100);
    let (mut kept, _) = journal();
    for (world, txid) in [(&refund, back), (&w, txid)] {
        let plan = build(world, world, txid).await.unwrap();
        let signed = sign(&operator(0), &mut kept, &policy, &plan, world, world).await;
        assert_eq!(signed.err(), None);
    }
}

#[tokio::test]
async fn a_returned_deposit_frees_its_share_of_the_day_but_only_once_over() {
    let policy = Policy {
        max_day_sats: 100_000,
        ..Policy::default()
    };
    let (refund, back) = with_refund(100_000);
    let plan = build(&refund, &refund, back).await.unwrap();
    let returned = plan.transaction.input[0].previous_output;
    let (w, at) = with_deposit(100_000, TIP - 2);
    let mut facts = look(&w, &w, at).await.unwrap();
    let (mut kept, _) = journal();
    let key = operator(0);
    let mut attest = |kept: &mut Journal, outpoint: OutPoint| {
        facts.outpoint = outpoint;
        deposit::sign(&key, kept, &home(), &policy, &facts, NOW).err()
    };
    assert_eq!(attest(&mut kept, returned), None);
    assert_eq!(attest(&mut kept, at), Some(Refusal::OverWindow));
    sign(&key, &mut kept, &policy, &plan, &refund, &refund)
        .await
        .unwrap();
    assert_eq!(attest(&mut kept, at), None);
    // Twice the limit is attested within this day now.
    let third = OutPoint { vout: 7, ..at };
    assert_eq!(attest(&mut kept, third), Some(Refusal::OverWindow));
}

#[tokio::test]
async fn refunds_and_sweeps_are_signed_during_a_stop_a_shortage_and_a_loss() {
    let (refund, back) = with_refund(100_000);
    // A sweep: the coin goes back to the vault, nothing is paid.
    let (mut sweep, old) = with_payout(1_000_000, 10_000, 100);
    let point = *sweep.coins.keys().next().unwrap();
    let raw = writer::write(&point, &[], 0, &sweep.vault.script_pubkey, 1_000_000, 2);
    let tx: Transaction = consensus::deserialize(raw.as_slice()).unwrap();
    let id = tx.compute_txid().to_byte_array();
    let mut order = sweep.order.remove(&old.to_byte_array()).unwrap();
    order.raw = raw.as_slice().to_vec();
    (order.payees, order.parts, order.pays) = (0, 2, 0);
    order.withdrawals.clear();
    sweep.order.insert(id, order);
    sweep.coins.get_mut(&point).unwrap().order = Some(id);

    for (w, txid) in [(refund, back), (sweep, tx.compute_txid())] {
        let mut bad = w.clone();
        bad.stops.payouts_until = NOW + 1;
        bad.books.reserve = 0;
        bad.books.stolen = true;
        assert_eq!(build(&bad, &bad, txid).await.err(), None);
    }
}

/// The record of the first payout is lost because its coin was taken, and the next one shares no coin with it.
#[tokio::test]
async fn a_lost_payout_is_signed_again_from_another_coin_once_the_old_one_is_dead() {
    let policy = Policy::default();
    let key = operator(0);
    let (first, txid) = with_payout(1_000_000, 10_000, 100);
    let plan = build(&first, &first, txid).await.unwrap();
    let (mut kept, path) = journal();
    sign(&key, &mut kept, &policy, &plan, &first, &first)
        .await
        .unwrap();
    let coin = plan.transaction.input[0].previous_output;
    let (mut second, next) = with_payout(1_000_000, 10_000, 101);
    second.txs.extend(first.txs.clone());
    second.spent.push(coin);
    let mut order = first.order[&txid.to_byte_array()].clone();
    order.status = Status::Lost;
    second.order.insert(txid.to_byte_array(), order);
    let other = build(&second, &second, next).await.unwrap();

    type Change = fn(&mut World, Txid);
    let alive: [Change; 5] = [
        |w, old| w.order.get_mut(&old.to_byte_array()).unwrap().status = Status::Open,
        |w, _| w.spent.clear(),
        // Whoever wrote the waiting transaction can replace it.
        |w, _| w.waiting = std::mem::take(&mut w.spent),
        |w, old| {
            let tx = paying(ScriptBuf::new(), 1, 9);
            w.txs.insert(old, (tx, None));
        },
        |w, _| w.down = true,
    ];
    for change in alive {
        let mut bad = second.clone();
        change(&mut bad, txid);
        for (a, b) in [(&bad, &second), (&second, &bad)] {
            let refused = sign(&key, &mut kept, &policy, &other, a, b).await;
            assert_eq!(refused.unwrap_err(), Refusal::Contradiction);
        }
    }
    // Its only coin is gone with the block it was in: nobody will ever see that coin spent.
    let mut gone = second.clone();
    gone.spent.clear();
    gone.txs.remove(&coin.txid);
    let (mut other_key, _) = journal();
    sign(&key, &mut other_key, &policy, &plan, &first, &first)
        .await
        .unwrap();
    sign(&key, &mut other_key, &policy, &other, &gone, &gone)
        .await
        .unwrap();

    sign(&key, &mut kept, &policy, &other, &second, &second)
        .await
        .unwrap();
    // From now on it is the new transaction that the next one has to share a coin with.
    let mut restarted = Journal::open(&path).unwrap();
    let (third, last) = with_payout(1_000_000, 10_000, 102);
    let again = build(&third, &third, last).await.unwrap();
    let refused = sign(&key, &mut restarted, &policy, &again, &second, &second).await;
    assert_eq!(refused.unwrap_err(), Refusal::Contradiction);
}

/// Three records for one withdrawal: the second shares a coin with the first, the third with neither.
#[tokio::test]
async fn every_earlier_transaction_is_judged_by_its_own_coins() {
    let policy = Policy::default();
    let coins: Vec<OutPoint> = (1..=4)
        .map(|i| OutPoint::new(Txid::from_byte_array([i; 32]), 0))
        .collect();
    let payment = |n: u8, inputs: [usize; 2]| {
        let payee = Payee {
            id: "w".into(),
            script: "s".into(),
            sats: 1_000,
        };
        let payment = Payment {
            payees: vec![payee],
            inputs: inputs.iter().map(|&i| coins[i].to_string()).collect(),
            refund: false,
        };
        (Txid::from_byte_array([n; 32]).to_string(), payment)
    };
    let (first, second, third) = (
        payment(11, [0, 1]),
        payment(12, [1, 2]),
        payment(13, [3, 3]),
    );
    let (mut kept, _) = journal();
    let mut pay = |(txid, payment): &(String, Payment), dead: &BTreeSet<String>| {
        kept.pay(txid.clone(), payment.clone(), dead, NOW, &policy)
            .is_ok()
    };
    assert!(pay(&first, &BTreeSet::new()));
    assert!(pay(&second, &BTreeSet::new()));

    let (mut w, old) = with_payout(1_000_000, 10_000, 100);
    let mut lost = w.order[&old.to_byte_array()].clone();
    lost.status = Status::Lost;
    w.order
        .extend([[11; 32], [12; 32]].map(|id| (id, lost.clone())));
    for coin in &coins {
        w.txs
            .insert(coin.txid, (paying(ScriptBuf::new(), 1, 9), Some(1)));
    }
    // The coin that both share is still there. The first one lost its own, then the second one.
    for (spent, all) in [(vec![coins[0]], false), (vec![coins[0], coins[2]], true)] {
        w.spent = spent;
        let pair = [w.clone(), w.clone()];
        let earlier = [&first, &second].map(|(txid, p)| (txid.clone(), p.inputs.clone()));
        let dead = payouts::dead(&pair, &pair, &BTreeMap::from(earlier)).await;
        assert_eq!(dead.len(), if all { 2 } else { 1 });
        assert_eq!(pay(&third, &dead), all);
    }
}

#[tokio::test]
async fn refunds_have_a_limit_of_their_own() {
    let policy = Policy {
        max_window_sats: 250_000,
        ..Policy::default()
    };
    // A co-signer attests nothing, so it cannot know which deposits became tokens. The limit is the same for both.
    for key in [operator(0), cosigner(0)] {
        let (mut kept, _) = journal();
        let mut refused = Vec::new();
        for (id, sats) in [(1, 100_000), (2, 100_001), (3, 100_002)] {
            let (refund, txid) = with_refund(sats);
            let refund = renamed(refund, id);
            let plan = build(&refund, &refund, txid).await.unwrap();
            for _ in 0..2 {
                let signed = sign(&key, &mut kept, &policy, &plan, &refund, &refund).await;
                refused.push(signed.err());
            }
        }
        let over = Some(Refusal::OverWindow);
        assert_eq!(refused, [None, None, None, None, over.clone(), over]);

        // Somebody who deposits and refuses again and again does not hold up the payouts of others.
        let (payout, txid) = with_payout(1_000_000, 10_000, 100);
        let plan = build(&payout, &payout, txid).await.unwrap();
        let signed = sign(&key, &mut kept, &policy, &plan, &payout, &payout).await;
        assert_eq!(signed.err(), None);

        // No tokens are ever created for a deposit above the window, so this one takes nothing from the reserve.
        let (large, txid) = with_refund(600_000_000);
        let plan = build(&large, &large, txid).await.unwrap();
        let signed = sign(&key, &mut kept, &policy, &plan, &large, &large).await;
        assert_eq!(signed.err(), None);
    }
}

#[tokio::test]
async fn a_deposit_whose_refund_was_signed_is_not_attested_any_more() {
    let policy = Policy::default();
    let key = operator(0);
    let (refund, txid) = with_refund(100_000);
    let plan = build(&refund, &refund, txid).await.unwrap();
    let (w, at) = with_deposit(100_000, TIP - 2);
    let mut facts = look(&w, &w, at).await.unwrap();
    facts.outpoint = plan.transaction.input[0].previous_output;
    for attested_before in [false, true] {
        let (mut kept, _) = journal();
        if attested_before {
            deposit::sign(&key, &mut kept, &home(), &policy, &facts, NOW).unwrap();
        }
        sign(&key, &mut kept, &policy, &plan, &refund, &refund)
            .await
            .unwrap();
        let refused = deposit::sign(&key, &mut kept, &home(), &policy, &facts, NOW);
        assert_eq!(refused.unwrap_err(), Refusal::Contradiction);
    }
}

/// Both Stellar sources lied for a while and named the withdrawal of somebody else in a record of their own, with
/// another script, another amount, or a perfect copy that spends a coin which nobody will ever touch.
#[tokio::test]
async fn a_past_lie_does_not_block_the_real_withdrawal() {
    let policy = Policy::default();
    let (honest, last) = with_payout(1_000_000, 10_000, 100);
    let (refund, first) = with_refund(100_000);
    let lies = [
        with_payout(1_000_000, 10_000, 102),
        (renamed(refund, 5), first),
        with_payout(1_000_000, 9_000, 101),
    ];
    for (lie, txid) in lies {
        let mut real = honest.clone();
        real.txs.extend(lie.txs.clone());
        let (mut kept, _) = journal();
        for (w, txid) in [(&lie, txid), (&real, last)] {
            let plan = build(w, w, txid).await.unwrap();
            let signed = sign(&operator(0), &mut kept, &policy, &plan, w, w).await;
            assert_eq!(signed.err(), None);
        }
    }
}

#[tokio::test]
async fn nothing_goes_back_to_holders_who_were_replaced() {
    // The coin is in the vault of version 1, and the record sends it to the vault of version 0.
    let (mut w, old) = with_payout(1_000_000, 10_000, 100);
    let mut before = w.vault.clone();
    before.keys.operators = keys((20..27).map(operator));
    before.script_pubkey = vault_script(&before)
        .to_p2wsh()
        .as_bytes()
        .try_into()
        .unwrap();
    let point = *w.coins.keys().next().unwrap();
    let raw = writer::write(&point, &[], 0, &before.script_pubkey, 1_000_000, 1);
    let tx: Transaction = consensus::deserialize(raw.as_slice()).unwrap();
    let id = tx.compute_txid().to_byte_array();
    let mut order = w.order.remove(&old.to_byte_array()).unwrap();
    order.raw = raw.as_slice().to_vec();
    (order.payees, order.pays, order.version) = (0, 0, 1);
    order.withdrawals.clear();
    w.order.insert(id, order);
    let coin = w.coins.get_mut(&point).unwrap();
    (coin.order, coin.version) = (Some(id), 1);
    w.others.insert(0, before.clone());

    // The operator's list decides what is older, not the version that a source gives.
    let now = w.vault.script_pubkey;
    let pair = [w.clone(), w];
    for (vaults, expected) in [
        ([before.script_pubkey, now], Some(Refusal::OldVault(0))),
        ([now, before.script_pubkey], None),
    ] {
        let home = Home {
            vaults: vaults.to_vec(),
            ..home()
        };
        let policy = Policy::default();
        let got = payouts::agreed(&pair, &pair, &home, &policy, tx.compute_txid()).await;
        assert_eq!(got.err(), expected);
    }
}

#[tokio::test]
async fn a_record_larger_than_the_bridge_writes_is_refused_before_it_is_built() {
    let (good, txid) = with_payout(1_000_000, 10_000, 100);
    for (payees, parts) in [(1, u32::MAX), (u32::MAX, 1), (1, 194)] {
        let mut bad = good.clone();
        bad.order
            .values_mut()
            .for_each(|o| (o.payees, o.parts) = (payees, parts));
        assert_eq!(build(&bad, &bad, txid).await, Err(Refusal::TooMany));
    }
}

#[tokio::test]
async fn an_attestation_that_cannot_be_written_down_is_never_signed() {
    let (w, at) = with_deposit(100_000, TIP - 2);
    let facts = look(&w, &w, at).await.unwrap();
    let dir = std::env::temp_dir().join(format!("guardian-gone-{}", std::process::id()));
    let mut kept = Journal::open(&dir.join("journal.json")).unwrap();
    for _ in 0..2 {
        let refused = deposit::sign(
            &operator(0),
            &mut kept,
            &home(),
            &Policy::default(),
            &facts,
            NOW,
        );
        assert!(matches!(refused, Err(Refusal::Journal(_))));
    }
}

#[tokio::test]
async fn a_vault_the_operator_did_not_name_gets_and_gives_nothing() {
    let other = Home {
        vaults: vec![[0; 34]],
        ..home()
    };
    let policy = Policy::default();
    let (w, at) = with_deposit(100_000, TIP - 2);
    let pair = [w.clone(), w];
    let got = deposit::agreed(&pair, &pair, &other, &policy, at, &terms()).await;
    assert_eq!(got.err(), Some(Refusal::UnknownVault(0)));

    for (w, txid) in [with_payout(1_000_000, 10_000, 100), with_refund(100_000)] {
        let pair = [w.clone(), w];
        let got = payouts::agreed(&pair, &pair, &other, &policy, txid).await;
        assert_eq!(got.err(), Some(Refusal::UnknownVault(0)));
    }
}

/// Both Stellar sources lie together. Bitcoin and the operator's settings are what is left.
#[tokio::test]
async fn two_lying_stellar_sources_get_nothing_beyond_the_limits() {
    let policy = Policy::default();
    let key = operator(0);
    // Other holders for the reserve: a vault of their own, which is consistent in itself.
    let (mut w, txid) = with_payout(1_000_000, 10_000, 100);
    let mine = w.vault.clone();
    w.vault.keys.operators = keys((20..27).map(operator));
    w.vault.script_pubkey = vault_script(&w.vault)
        .to_p2wsh()
        .as_bytes()
        .try_into()
        .unwrap();
    assert_eq!(build(&w, &w, txid).await, Err(Refusal::UnknownVault(0)));
    w.vault = mine;

    // Withdrawals that nobody asked for: without tokens or a fee, and above the size of a payout.
    let (mut free, txid) = with_payout(400_000_000, 30_100_000, 100);
    free.withdrawals.values_mut().for_each(|x| {
        (x.units, x.fee, x.at) = (0, 0, 0);
    });
    assert!(matches!(
        build(&free, &free, txid).await,
        Err(Refusal::TooLarge { .. })
    ));

    // One after the other they stop at the window, with tokens or without.
    let (mut kept, _) = journal();
    let mut signed = 0;
    for seed in 100..110 {
        let (mut w, txid) = with_payout(200_000_000, 9_000_000, seed);
        let mut x = w.withdrawals.remove(&[5; 32]).unwrap();
        (x.units, x.fee) = (0, 0);
        w.withdrawals.insert([seed; 32], x);
        w.order
            .values_mut()
            .for_each(|o| o.withdrawals = vec![seed; 32]);
        let plan = build(&w, &w, txid).await.unwrap();
        if sign(&key, &mut kept, &policy, &plan, &w, &w).await.is_ok() {
            signed += plan.payees[0].1;
        }
    }
    assert!(signed > 0 && signed <= policy.max_window_sats);

    // Neither does one withdrawal that they show again and again, each time with the record before it as lost.
    let (mut kept, _) = journal();
    let (mut signed, mut past) = (0, world());
    for seed in 100..110 {
        let (mut w, txid) = with_payout(200_000_000, 9_000_000, seed);
        w.txs.extend(past.txs);
        w.order.extend(past.order);
        w.spent = past.spent;
        let plan = build(&w, &w, txid).await.unwrap();
        // Once more for the same transaction costs nothing.
        for _ in 0..2 {
            if sign(&key, &mut kept, &policy, &plan, &w, &w).await.is_ok() {
                signed += plan.payees[0].1;
            }
        }
        w.order.values_mut().for_each(|o| o.status = Status::Lost);
        w.spent.push(plan.transaction.input[0].previous_output);
        past = w;
    }
    assert_eq!(signed / 2, 6 * 89_910_000);

    // The same withdrawal with a larger amount counts in full, also on the same coin.
    let (small, first) = with_payout(400_000_000, 1_000_000, 100);
    let (mut large, second) = with_payout(400_000_000, 29_000_000, 100);
    large.withdrawals.values_mut().for_each(|x| x.at = 0);
    let tight = Policy {
        max_window_sats: 100_000_000,
        ..Policy::default()
    };
    let (mut kept, _) = journal();
    let plan = build(&small, &small, first).await.unwrap();
    sign(&key, &mut kept, &tight, &plan, &small, &small)
        .await
        .unwrap();
    let plan = build(&large, &large, second).await.unwrap();
    let refused = sign(&key, &mut kept, &tight, &plan, &large, &large).await;
    assert_eq!(refused.unwrap_err(), Refusal::OverWindow);

    // A clock of their own would empty the windows.
    let own = NOW;
    assert_eq!(check_own_clock(NOW + 10_368, own), Err(Refusal::ClockOff));
    assert_eq!(check_own_clock(NOW + 600, own), Ok(()));
}
