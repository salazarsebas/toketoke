//! Vaults on other networks: what is signed for them and every reason not to, against a gateway and a vault that only
//! exist in memory.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

use async_trait::async_trait;
use ed25519_dalek::{Signature, SigningKey, Verifier};
use toketoke_attestation::{Word, ed25519_message};
use toketoke_bitcoin::script::Party;
use toketoke_chains::{
    bridge::{GuardianSet, IssuerState},
    btc::bitcoin::secp256k1::SecretKey,
    gateway::{Config, Stops, Withdrawal},
    stellar::{
        Network,
        xdr::{
            AccountId, ContractId, Hash, Limits as XdrLimits, PublicKey, ScAddress, Uint256,
            WriteXdr,
        },
    },
    vault::{
        self, Call, Deposit, Group, Groups, Guardians, Keys, Kind, Pending, Release, Result, Route,
        Vault, refundable,
    },
};
use toketoke_guardian::{
    Gate, Identity, Journal, Policy, Refusal, Role,
    deposit::{self, Home},
    keys::{self, Order, Step},
    relay,
    route::{self, Limits, Overrides, Payout, Served, Sweep, Terms, Wanted},
    view::Answer,
};

const NOW: u64 = 1_800_000_000;
const PASSPHRASE: &str = "Test SDF Network ; September 2015";
const ID: Word = [5; 32];
const SALT: u32 = 7;
const DAY: u64 = 86_400;
/// Who sent the coins.
const REFUND: Word = [33; 32];

fn address(n: u8) -> String {
    ContractId(Hash([n; 32])).to_string()
}

fn served() -> Served {
    Served {
        gateway: address(1),
        route: Route {
            stellar: Network::new(PASSPHRASE).0,
            gateway: [1; 32],
            network: [2; 32],
            vault: [3; 32],
            coin: Vec::new(),
        },
        limits: Limits::new(Kind::Ethereum, Overrides::default()),
        groups: groups().hash(),
        recovery: Vec::new(),
    }
}

/// An account, which unlike a contract can be shared.
fn account() -> String {
    AccountId(PublicKey::PublicKeyTypeEd25519(Uint256([9; 32]))).to_string()
}

fn terms(to: &str, memo: Option<u64>) -> Terms<'_> {
    Terms {
        to,
        salt: SALT,
        memo,
        refund: REFUND,
    }
}

fn commit(to: &Party, memo: Option<u64>) -> Word {
    refundable(&served().route.inner(SALT, to, memo), &REFUND)
}

fn holder() -> SecretKey {
    SecretKey::from_slice(&[80; 32]).unwrap()
}

/// One key in each group.
fn groups_of(keys: [&SecretKey; 3]) -> Groups {
    let [operators, cosigners, recovery] = keys.map(|key| Group {
        names: vec![vault::guardian(key)],
        quorum: 1,
    });
    Groups {
        operators,
        cosigners,
        recovery,
    }
}

fn groups() -> Groups {
    let (operator, cosigner) = (operator().message.unwrap(), cosigner().message.unwrap());
    groups_of([&operator, &cosigner, &holder()])
}

/// Groups in which nobody of the first ones is left.
fn strangers() -> ([SecretKey; 3], Groups) {
    let keys = [90, 91, 92].map(|n| SecretKey::from_slice(&[n; 32]).unwrap());
    let groups = groups_of(keys.each_ref());
    (keys, groups)
}

fn operator() -> Identity {
    let id = Identity::new(Role::Operator, [10; 32], Some([30; 32])).unwrap();
    id.with_message_key([40; 32]).unwrap()
}

fn cosigner() -> Identity {
    let id = Identity::new(Role::Cosigner, [50; 32], Some([60; 32])).unwrap();
    id.with_message_key([70; 32]).unwrap()
}

/// What a pair of sources knows. Each of the two gets a copy, so a test can make one of them differ.
#[derive(Clone)]
struct World {
    now: u64,
    route: Route,
    network: Word,
    config: Config,
    stops: Stops,
    record: Option<Withdrawal>,
    credited: bool,
    issued: i128,
    threshold: u32,
    deposit: Option<Deposit>,
    released: bool,
    held: u64,
    waiting: u64,
    receives: bool,
    keys: Keys,
}

fn world() -> World {
    let route = served().route;
    let units = 2_500_000;
    World {
        now: NOW,
        network: route.network,
        config: Config {
            network: route.network,
            vault: route.vault,
            asset: route.asset(),
            last_address: [0xff; 32],
            token: address(4),
            issuer: address(5),
            operators: address(6),
            cosigners: address(7),
            treasury: address(8),
            council: address(8),
            watchers: Vec::new(),
            minimum: 10_000,
            maximum: 2_500_000,
            fee_ppm: 1_000,
            fee_ceiling: 5_000,
            fee_delay: DAY,
            stop_length: 86_400,
            stop_pause: 7 * 86_400,
        },
        stops: Stops {
            credits: false,
            withdrawals_until: 0,
            last: Vec::new(),
        },
        record: Some(Withdrawal {
            owner: address(9),
            units: 2_000_000,
            fee: 2_000,
            recipient: [12; 32],
            at: NOW - 60,
        }),
        credited: false,
        issued: 3_500_000,
        threshold: 5,
        deposit: Some(Deposit {
            id: ID,
            commit: commit(&Party::Contract([9; 32]), None),
            units,
            tx: "0xab".into(),
        }),
        released: false,
        held: 6_000_000,
        waiting: 2_000_000,
        receives: true,
        keys: Keys {
            guardians: Guardians {
                set: 4,
                groups: groups(),
            },
            pending: None,
            active: NOW - DAY,
            quiet: 182 * DAY,
            delay: 14 * DAY,
        },
        route,
    }
}

impl Gate for World {
    async fn now(&self) -> Answer<u64> {
        Ok(self.now)
    }
    async fn config(&self) -> Answer<Config> {
        Ok(self.config.clone())
    }
    async fn stops(&self) -> Answer<Stops> {
        Ok(self.stops.clone())
    }
    async fn withdrawal(&self, _: &Word) -> Answer<Option<Withdrawal>> {
        Ok(self.record.clone())
    }
    async fn credited(&self, _: &Word) -> Answer<bool> {
        Ok(self.credited)
    }
    async fn receives(&self, token: &str, _: &str, units: i128) -> Answer<bool> {
        assert_eq!(token, self.config.token);
        assert_eq!(units, i128::from(self.waiting));
        Ok(self.receives)
    }
    async fn issuer(&self, _: &str) -> Answer<IssuerState> {
        Ok(IssuerState {
            issued: self.issued,
            available: 0,
            at: NOW,
        })
    }
    async fn current_set(&self, _: &str) -> Answer<u32> {
        Ok(1)
    }
    async fn guardian_set(&self, registry: &str, _: u32) -> Answer<GuardianSet> {
        let operators = registry == self.config.operators;
        let identity = if operators { operator() } else { cosigner() };
        let key = identity.attestation.unwrap().verifying_key().to_bytes();
        Ok(GuardianSet {
            keys: vec![key],
            threshold: if operators { self.threshold } else { 2 },
            revoked: 0,
            valid_until: u64::MAX,
        })
    }
}

#[async_trait]
impl Vault for World {
    fn route(&self) -> &Route {
        &self.route
    }
    async fn network(&self) -> Result<Word> {
        Ok(self.network)
    }
    fn parse_address(&self, _: &str) -> Option<Word> {
        unimplemented!()
    }
    fn show_address(&self, _: &Word) -> String {
        unimplemented!()
    }
    fn deposit_address(&self, _: &Word) -> Word {
        unimplemented!()
    }
    fn refund(&self, _: &Word, _: &Word) -> serde_json::Value {
        unimplemented!()
    }
    async fn guardians(&self) -> Result<Guardians> {
        Ok(self.keys.guardians.clone())
    }
    async fn keys(&self) -> Result<Keys> {
        Ok(self.keys.clone())
    }
    async fn deposit(&self, _: &Word, _: &str) -> Result<Option<Deposit>> {
        Ok(self.deposit.clone())
    }
    async fn released(&self, _: &Word) -> Result<bool> {
        Ok(self.released)
    }
    async fn held(&self) -> Result<u64> {
        Ok(self.held)
    }
    async fn tip(&self) -> Result<(u64, u64)> {
        unimplemented!()
    }
    async fn waiting(&self, commits: &[Word]) -> Result<Vec<u64>> {
        Ok(vec![self.waiting; commits.len()])
    }
    async fn deposits(&self, _: &[(Word, u32)], _: Option<&str>) -> Result<(Vec<Deposit>, String)> {
        unimplemented!()
    }
}

fn journal() -> (Journal, PathBuf) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = format!(
        "routes-{}-{}.json",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&path);
    (Journal::open(&path).unwrap(), path)
}

async fn look(a: &World, b: &World) -> std::result::Result<route::Credit, Refusal> {
    let gates = [a.clone(), b.clone()];
    let to = address(9);
    let wanted = Wanted {
        id: ID,
        tx: "0xab",
        terms: terms(&to, None),
    };
    let vaults = [a, b];
    route::credit(&gates, vaults, &served(), &Policy::default(), wanted)
        .await
        .map(|f| f.0)
}

async fn record(a: &World, b: &World) -> std::result::Result<Payout, Refusal> {
    let gates = [a.clone(), b.clone()];
    route::release(&gates, [a, b], &served(), ID)
        .await
        .map(|f| f.0)
}

/// How to spoil what one pair of sources says, and what the guardian then says.
type Case = (fn(&mut World), Refusal);

fn changed(change: impl FnOnce(&mut World)) -> World {
    let mut w = world();
    change(&mut w);
    w
}

#[tokio::test]
async fn each_role_attests_to_its_own_registry() {
    let facts = look(&world(), &world()).await.unwrap();
    for (identity, registry) in [(operator(), [6; 32]), (cosigner(), [7; 32])] {
        let signed = route::attest(&identity, &mut journal().0, &served(), &facts, NOW).unwrap();
        assert_eq!(signed.expiry, (NOW / 43_200 + 2) * 43_200);
        let to = ScAddress::Contract(ContractId(Hash([9; 32])));
        let to = to.to_xdr(XdrLimits::none()).unwrap();
        let route = served().route;
        let transfer = route.credit(&facts.deposit, to, None, registry, 1, signed.expiry);
        let key = identity.attestation.unwrap().verifying_key();
        key.verify(
            &ed25519_message(&transfer.digest()),
            &Signature::from_bytes(&signed.signature),
        )
        .unwrap();
    }
}

#[tokio::test]
async fn deposits_that_are_refused() {
    let cases: [Case; 12] = [
        (|w| w.network = [0; 32], Refusal::WrongChain),
        (|w| w.config.network = [0; 32], Refusal::WrongGateway),
        (|w| w.config.vault = [0; 32], Refusal::WrongGateway),
        (|w| w.config.asset = [0; 32], Refusal::WrongGateway),
        (|w| w.stops.credits = true, Refusal::CreditsStopped),
        (|w| w.deposit = None, Refusal::NoDeposit),
        (
            |w| w.deposit.as_mut().unwrap().id = [6; 32],
            Refusal::NoDeposit,
        ),
        (
            |w| w.deposit.as_mut().unwrap().commit = [0; 32],
            Refusal::WrongRecipient,
        ),
        (|w| w.credited = true, Refusal::Credited),
        (
            |w| w.deposit.as_mut().unwrap().units = 2_500_001,
            Refusal::TooManyUnits {
                units: 2_500_001,
                max: 2_500_000,
            },
        ),
        (|w| w.issued = 3_500_001, Refusal::Uncovered),
        (|w| w.threshold = 4, Refusal::WeakRegistry),
    ];
    for (change, refusal) in cases {
        let bad = changed(change);
        assert_eq!(look(&bad, &world()).await, Err(refusal.clone()));
        assert_eq!(look(&world(), &bad).await, Err(refusal));
    }
    let other = changed(|w| w.deposit.as_mut().unwrap().units -= 1);
    assert_eq!(look(&world(), &other).await, Err(Refusal::SourcesDisagree));
}

#[tokio::test]
async fn a_key_attests_one_thing_per_deposit_and_so_much_a_day() {
    let facts = look(&world(), &world()).await.unwrap();
    let (mut journal, path) = journal();
    let sign = |journal: &mut Journal, facts: &route::Credit| {
        route::attest(&operator(), journal, &served(), facts, NOW).map(|_| ())
    };
    sign(&mut journal, &facts).unwrap();
    let mut journal = Journal::open(&path).unwrap();
    sign(&mut journal, &facts).unwrap();
    let mut other = facts.clone();
    other.deposit.units += 1;
    assert_eq!(sign(&mut journal, &other), Err(Refusal::Contradiction));
    // Forty of these fill the day.
    for n in 1..=40 {
        let mut next = facts.clone();
        next.deposit.id = [100 + n; 32];
        let expected = match n < 40 {
            true => Ok(()),
            false => Err(Refusal::OverWindow),
        };
        assert_eq!(sign(&mut journal, &next), expected);
    }
}

#[tokio::test]
async fn a_key_of_neither_registry_attests_nothing() {
    let facts = look(&world(), &world()).await.unwrap();
    let stranger = Identity::new(Role::Cosigner, [50; 32], Some([30; 32])).unwrap();
    let signed = route::attest(&stranger, &mut journal().0, &served(), &facts, NOW);
    assert_eq!(signed.err(), Some(Refusal::NotMyKey("co-signers")));
}

#[test]
fn a_co_signer_with_an_attestation_key_attests_no_bitcoin_deposit() {
    let identity = cosigner();
    let key: SigningKey = identity.attestation.clone().unwrap();
    let home = Home {
        bridge: address(1),
        stellar: Network::new(PASSPHRASE),
        bitcoin: [9; 32],
        vaults: Vec::new(),
    };
    // Even if two servers named its key as one of the operators'.
    let facts = deposit::Facts {
        outpoint: Default::default(),
        sats: 10_000,
        recipient: address(9),
        emitter: [0; 32],
        registry: address(2),
        guardian_set: 1,
        guardian_keys: vec![key.verifying_key().to_bytes()],
        vault_operators: identity.bitcoin_public().to_vec(),
    };
    let signed = deposit::sign(
        &identity,
        &mut journal().0,
        &home,
        &Policy::default(),
        &facts,
        NOW,
    );
    assert_eq!(signed.err(), Some(Refusal::NotMyKey("operators")));
}

#[tokio::test]
async fn a_release_is_signed_as_the_vault_reads_it() {
    let payout = record(&world(), &world()).await.unwrap();
    let expected = Release {
        id: ID,
        recipient: [12; 32],
        units: 2_000_000,
    };
    assert_eq!(payout.release, expected);
    for identity in [operator(), cosigner()] {
        let signed = route::sign(&identity, &mut journal().0, &served(), &payout, NOW).unwrap();
        assert_eq!(signed.guardian, vault::guardian(&identity.message.unwrap()));
        // For the set that the vault has now.
        assert_eq!(signed.set, 4);
        let digest = served().route.release(&payout.release, 4).digest();
        assert_eq!(
            vault::signer(&digest, &signed.signature),
            Some(signed.guardian)
        );
    }
}

#[tokio::test]
async fn withdrawals_that_are_refused() {
    let cases: [Case; 6] = [
        (|w| w.network = [0; 32], Refusal::WrongChain),
        (|w| w.config.vault = [0; 32], Refusal::WrongGateway),
        (|w| w.record = None, Refusal::NoWithdrawal),
        (
            |w| w.stops.withdrawals_until = NOW + 1,
            Refusal::PayoutsStopped,
        ),
        (|w| w.released = true, Refusal::Released),
        (
            |w| w.record.as_mut().unwrap().units = 2_500_001,
            Refusal::TooManyUnits {
                units: 2_500_001,
                max: 2_500_000,
            },
        ),
    ];
    for (change, refusal) in cases {
        let bad = changed(change);
        assert_eq!(record(&bad, &world()).await, Err(refusal.clone()));
        assert_eq!(record(&world(), &bad).await, Err(refusal));
    }
    for other in [
        changed(|w| w.record.as_mut().unwrap().recipient = [13; 32]),
        changed(|w| w.keys.guardians.set = 5),
        changed(|w| w.keys.guardians.groups = strangers().1),
    ] {
        assert_eq!(
            record(&world(), &other).await,
            Err(Refusal::SourcesDisagree)
        );
    }
}

fn payout(id: u8, units: u64, set: u32) -> Payout {
    Payout {
        release: Release {
            id: [id; 32],
            recipient: [12; 32],
            units,
        },
        guardians: Guardians {
            set,
            groups: groups(),
        },
    }
}

/// After a change of keys the old signature is worth nothing, and the withdrawal still has to be paid.
#[test]
fn a_release_is_signed_again_for_another_set_and_only_the_same_one() {
    let (mut journal, path) = journal();
    let mut sign = |payout| {
        let signed = route::sign(&operator(), &mut journal, &served(), &payout, NOW);
        signed.map(|s| s.set)
    };
    // All that the key may release in a day.
    assert_eq!(sign(payout(0, 100_000_000, 4)), Ok(4));
    assert_eq!(sign(payout(0, 100_000_000, 5)), Ok(5));
    assert_eq!(sign(payout(0, 99_999_999, 5)), Err(Refusal::Contradiction));
    let mut elsewhere = payout(0, 100_000_000, 6);
    elsewhere.release.recipient = [13; 32];
    assert_eq!(sign(elsewhere), Err(Refusal::Contradiction));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn only_the_guardians_of_the_vault_sign_a_release() {
    let sign = |identity: &Identity, groups| {
        let mut payout = payout(0, 1, 4);
        payout.guardians.groups = groups;
        let signed = route::sign(identity, &mut journal().0, &served(), &payout, NOW);
        signed.map(|_| ()).err()
    };
    for (identity, group) in [(operator(), "operators"), (cosigner(), "co-signers")] {
        assert_eq!(sign(&identity, groups()), None);
        let gone = sign(&identity, strangers().1);
        assert_eq!(gone, Some(Refusal::NotMyKey(group)));
        // In another group than the one of its role.
        let mut swapped = groups();
        std::mem::swap(&mut swapped.operators, &mut swapped.cosigners);
        let other = sign(&identity, swapped);
        assert_eq!(other, Some(Refusal::NotMyKey(group)));
    }
}

#[test]
fn a_key_releases_one_thing_per_withdrawal_and_so_much_a_day() {
    let (mut journal, path) = journal();
    let release = |id: u8, units| payout(id, units, 4);
    let sign = |journal: &mut Journal, release: &Payout| {
        route::sign(&operator(), journal, &served(), release, NOW).map(|_| ())
    };
    sign(&mut journal, &release(0, 10_000_000)).unwrap();
    // The journal was written before the signature was given out.
    let mut journal = Journal::open(&path).unwrap();
    sign(&mut journal, &release(0, 10_000_000)).unwrap();
    assert_eq!(
        sign(&mut journal, &release(0, 9_999_999)),
        Err(Refusal::Contradiction)
    );
    for n in 1..10 {
        sign(&mut journal, &release(n, 10_000_000)).unwrap();
    }
    assert_eq!(
        sign(&mut journal, &release(10, 1)),
        Err(Refusal::OverWindow)
    );
}

async fn coins(
    a: &World,
    b: &World,
    commit: Word,
    terms: Terms<'_>,
) -> std::result::Result<Sweep, Refusal> {
    let gates = [a.clone(), b.clone()];
    let found = route::sweep(&gates, [a, b], &served(), commit, terms).await;
    found.map(|f| f.0)
}

#[tokio::test]
async fn a_sweep_is_signed_as_the_vault_reads_it() {
    let to = address(9);
    let commit = commit(&Party::Contract([9; 32]), None);
    let facts = coins(&world(), &world(), commit, terms(&to, None)).await;
    let facts = facts.unwrap();
    for identity in [operator(), cosigner()] {
        let signed = route::sign_sweep(&identity, &served(), &facts, NOW).unwrap();
        assert_eq!(signed.set, 4);
        let digest = served().route.sweep(commit, 4, signed.expiry).digest();
        let key = identity.message.unwrap();
        assert_eq!(
            vault::signer(&digest, &signed.signature),
            Some(vault::guardian(&key))
        );
    }
}

/// Signatures fit together only if they say the same time.
#[tokio::test]
async fn all_who_sign_a_sweep_in_the_same_half_hour_say_the_same_end() {
    let facts = Sweep {
        commit: ID,
        guardians: world().keys.guardians,
    };
    let end = |now| {
        route::sign_sweep(&operator(), &served(), &facts, now)
            .unwrap()
            .expiry
    };
    let start = NOW / 1_800 * 1_800;
    assert_eq!(end(start), start + 5_400);
    assert_eq!(end(start + 1_799), start + 5_400);
    assert_eq!(end(start + 1_800), start + 7_200);
}

#[tokio::test]
async fn coins_that_do_not_enter_a_vault() {
    let to = address(9);
    let commit = commit(&Party::Contract([9; 32]), None);
    let cases: [Case; 9] = [
        (|w| w.network = [0; 32], Refusal::WrongChain),
        (|w| w.config.network = [0; 32], Refusal::WrongGateway),
        (|w| w.config.vault = [0; 32], Refusal::WrongGateway),
        (|w| w.stops.credits = true, Refusal::CreditsStopped),
        (
            |w| w.waiting = 9_999,
            Refusal::NothingWaiting {
                units: 9_999,
                min: 10_000,
            },
        ),
        (|w| w.receives = false, Refusal::CannotReceive),
        (|w| w.config.token = address(9), Refusal::CannotReceive),
        (|w| w.config.cosigners = address(9), Refusal::CannotReceive),
        // This key would not attest what came of it.
        (
            |w| (w.waiting, w.config.maximum) = (2_600_000, 2_500_001),
            Refusal::TooManyUnits {
                units: 2_500_001,
                max: 2_500_000,
            },
        ),
    ];
    for (change, refusal) in cases {
        let bad = changed(change);
        let first = coins(&bad, &world(), commit, terms(&to, None)).await;
        assert_eq!(first, Err(refusal.clone()));
        let second = coins(&world(), &bad, commit, terms(&to, None)).await;
        assert_eq!(second, Err(refusal));
    }
    // The vault splits this into parts that are small enough, and more may come at any moment.
    let more = changed(|w| w.waiting = 9_000_000);
    let taken = coins(&world(), &more, commit, terms(&to, None)).await;
    assert!(taken.is_ok());
    for other in [
        changed(|w| w.keys.guardians.set = 5),
        changed(|w| w.keys.guardians.groups = strangers().1),
    ] {
        let found = coins(&world(), &other, commit, terms(&to, None)).await;
        assert_eq!(found, Err(Refusal::SourcesDisagree));
    }
}

#[tokio::test]
async fn the_gateway_receives_no_coins_itself() {
    let (gateway, party) = (address(1), Party::Contract([1; 32]));
    let commit = commit(&party, None);
    let found = coins(&world(), &world(), commit, terms(&gateway, None)).await;
    assert_eq!(found, Err(Refusal::CannotReceive));
}

/// When a signature ends, and what counts within a day, follows from the time that the servers say.
#[tokio::test]
async fn servers_with_different_times_are_not_believed() {
    let to = address(9);
    let commit = commit(&Party::Contract([9; 32]), None);
    for (ahead, agree) in [(60, true), (61, false)] {
        let later = changed(|w| w.now += ahead);
        let found = [
            look(&world(), &later).await.err(),
            record(&world(), &later).await.err(),
            coins(&world(), &later, commit, terms(&to, None))
                .await
                .err(),
            keys::read(&[world(), later.clone()], [&world(), &later], &served())
                .await
                .err(),
        ];
        let expected = (!agree).then_some(Refusal::SourcesDisagree);
        assert_eq!(found, [(); 4].map(|()| expected.clone()));
    }
}

/// Nothing that the server says of an address can be something else than what the address stands for.
#[tokio::test]
async fn a_sweep_for_other_terms_is_refused() {
    let to = account();
    let party = Party::Account([9; 32]);
    let plain = commit(&party, None);
    let other = address(8);
    let good = terms(&to, None);
    let lies = [
        Terms { to: &other, ..good },
        Terms { salt: 8, ..good },
        Terms {
            memo: Some(0),
            ..good
        },
        Terms {
            refund: [34; 32],
            ..good
        },
        Terms { to: "", ..good },
    ];
    assert!(coins(&world(), &world(), plain, good).await.is_ok());
    for lie in lies {
        let found = coins(&world(), &world(), plain, lie).await;
        assert_eq!(found, Err(Refusal::WrongRecipient), "{lie:?}");
    }
    // The other way round: a commit with a memo.
    let shared = commit(&party, Some(5));
    let found = coins(&world(), &world(), shared, terms(&to, Some(5))).await;
    assert!(found.is_ok());
    for memo in [None, Some(6)] {
        let found = coins(&world(), &world(), shared, terms(&to, memo)).await;
        assert_eq!(found, Err(Refusal::WrongRecipient));
    }
    // The gateway would never credit it.
    let contract = address(9);
    let commit = commit(&Party::Contract([9; 32]), Some(5));
    let found = coins(&world(), &world(), commit, terms(&contract, Some(5))).await;
    assert_eq!(found, Err(Refusal::MemoNotAllowed));
}

#[test]
fn only_the_guardians_of_the_vault_sign_a_sweep() {
    for (identity, group) in [(operator(), "operators"), (cosigner(), "co-signers")] {
        let facts = Sweep {
            commit: ID,
            guardians: Guardians {
                set: 5,
                groups: strangers().1,
            },
        };
        let signed = route::sign_sweep(&identity, &served(), &facts, NOW);
        assert_eq!(signed.err(), Some(Refusal::NotMyKey(group)));
    }
}

/// A deposit for a customer of an exchange: what its commit names is attested, and nothing else for the same deposit.
#[tokio::test]
async fn a_deposit_has_one_version_and_its_commit_names_it() {
    let to = account();
    let world = changed(|w| {
        w.deposit.as_mut().unwrap().commit = commit(&Party::Account([9; 32]), Some(5));
    });
    let gates = [world.clone(), world.clone()];
    let look = async |memo| {
        let terms = terms(&to, memo);
        let wanted = Wanted {
            id: ID,
            tx: "0xab",
            terms,
        };
        let policy = Policy::default();
        let found = route::credit(&gates, [&world, &world], &served(), &policy, wanted).await;
        found.map(|f| f.0)
    };
    assert_eq!(look(None).await, Err(Refusal::WrongRecipient));
    assert_eq!(look(Some(6)).await, Err(Refusal::WrongRecipient));
    let facts = look(Some(5)).await.unwrap();

    let (mut journal, path) = journal();
    let mut attest =
        |facts: &route::Credit| route::attest(&operator(), &mut journal, &served(), facts, NOW);
    let signed = attest(&facts).unwrap();
    let recipient =
        ScAddress::Account(AccountId(PublicKey::PublicKeyTypeEd25519(Uint256([9; 32]))));
    let recipient = recipient.to_xdr(XdrLimits::none()).unwrap();
    let route = served().route;
    let transfer = route.credit(
        &facts.deposit,
        recipient,
        Some(5),
        [6; 32],
        1,
        signed.expiry,
    );
    assert_eq!(transfer.source.index, 1);
    let key = operator().attestation.unwrap().verifying_key();
    let signature = Signature::from_bytes(&signed.signature);
    key.verify(&ed25519_message(&transfer.digest()), &signature)
        .unwrap();

    // Even if all sources lied about the commit.
    for memo in [None, Some(6)] {
        let other = route::Credit {
            memo,
            ..facts.clone()
        };
        assert_eq!(attest(&other).err(), Some(Refusal::Contradiction));
    }
    std::fs::remove_file(path).unwrap();
}

/// A journal from before there were memos says that there was none.
#[test]
fn an_older_journal_is_read_and_still_counts() {
    let (journal_, path) = journal();
    drop(journal_);
    let old = format!(
        r#"{{"deposits":{{}},"transactions":{{}},"credits":{{"{}/{}":{{"recipient":"{}","units":5,"at":{NOW}}}}}}}"#,
        address(1),
        hex(&ID),
        account()
    );
    std::fs::write(&path, old).unwrap();
    let mut journal = Journal::open(&path).unwrap();
    let facts = |memo| route::Credit {
        deposit: Deposit {
            id: ID,
            commit: [0; 32],
            units: 5,
            tx: String::new(),
        },
        to: account(),
        memo,
        operators: route::Registry {
            id: [6; 32],
            set: 1,
            keys: vec![operator().attestation.unwrap().verifying_key().to_bytes()],
        },
        cosigners: route::Registry {
            id: [7; 32],
            set: 1,
            keys: Vec::new(),
        },
    };
    let mut attest = |memo| {
        let signed = route::attest(&operator(), &mut journal, &served(), &facts(memo), NOW);
        signed.map(|_| ()).err()
    };
    assert_eq!(attest(Some(5)), Some(Refusal::Contradiction));
    assert_eq!(attest(None), None);
    std::fs::remove_file(path).unwrap();
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn a_memo_is_written_in_one_way() {
    let parse = |memo: serde_json::Value| {
        let wanted = serde_json::json!({
            "to": "", "salt": 1, "memo": memo, "refund": "21".repeat(32),
        });
        let wanted: relay::RouteTerms = serde_json::from_value(wanted).unwrap();
        wanted.parse().map(|t| (t.memo, t.refund))
    };
    let largest = "18446744073709551615";
    assert_eq!(parse(serde_json::Value::Null), Some((None, REFUND)));
    assert_eq!(parse(largest.into()), Some((Some(u64::MAX), REFUND)));
    for odd in ["", "+5", "05", "-1", "5.0", "18446744073709551616"] {
        assert_eq!(parse(odd.into()), None, "{odd}");
    }
}

fn silent(change: impl FnOnce(&mut Keys)) -> Keys {
    let mut keys = world().keys;
    keys.active = NOW - 90 * DAY;
    change(&mut keys);
    keys
}

fn pending(groups: Groups, recovery: bool) -> Option<Pending> {
    Some(Pending {
        groups,
        since: NOW - DAY,
        recovery,
    })
}

#[test]
fn guardians_who_were_silent_propose_themselves() {
    for identity in [operator(), cosigner()] {
        let life = |keys: &Keys| keys::sign_life(&identity, &served(), keys, NOW).unwrap();
        let signed = life(&silent(|_| {})).unwrap();
        assert_eq!((signed.set, signed.expiry), (4, (NOW / 1_800 + 3) * 1_800));
        let hash = groups().hash().unwrap();
        let digest = served().route.propose(hash, 4, signed.expiry).digest();
        let key = vault::guardian(identity.message.as_ref().unwrap());
        assert_eq!(vault::signer(&digest, &signed.signature), Some(key));

        assert!(life(&silent(|k| k.active += 1)).is_none());
        // Where the recovery holders could act sooner, so do the guardians.
        let hasty = |active| silent(|k| (k.quiet, k.active) = (600, active));
        assert!(life(&hasty(NOW - 300)).is_some());
        assert!(life(&hasty(NOW - 299)).is_none());
        // The last sign of life is still pending, or recovery holders think that nobody is there.
        assert!(life(&silent(|k| k.pending = pending(groups(), false))).is_some());
        assert!(life(&silent(|k| k.pending = pending(strangers().1, true))).is_some());
    }
}

#[test]
fn signs_of_life_that_are_refused() {
    let life = |served: &Served, keys: &Keys| {
        let signed = keys::sign_life(&operator(), served, keys, NOW);
        signed.map(|_| ()).err()
    };
    let next = hex(&strangers().1.hash().unwrap());
    // Both servers may lie about who the guardians are, and a proposal hands the vault to whom it names.
    let others = silent(|k| k.guardians.groups = strangers().1);
    let unknown = Some(Refusal::UnknownGroups(next.clone()));
    assert_eq!(life(&served(), &others), unknown);
    let mut half = groups();
    half.recovery = strangers().1.recovery;
    let hash = hex(&half.hash().unwrap());
    let half = silent(|k| k.guardians.groups = half);
    assert_eq!(life(&served(), &half), Some(Refusal::UnknownGroups(hash)));
    // It would take the place of what the guardians decided, and nobody could accept that any more.
    let change = silent(|k| k.pending = pending(strangers().1, false));
    let waits = Some(Refusal::ChangePending(next.clone()));
    assert_eq!(life(&served(), &change), waits);
    // The operator wants this recovery to go on.
    let recovery = silent(|k| k.pending = pending(strangers().1, true));
    let mut expecting = served();
    expecting.recovery = vec![strangers().1.hash().unwrap()];
    let expected = Some(Refusal::RecoveryExpected(next));
    assert_eq!(life(&expecting, &recovery), expected);
    // Known to the operator, and this key is in none of them.
    let mut knowing = served();
    knowing.groups = strangers().1.hash();
    let not_mine = Some(Refusal::NotMyKey("operators"));
    assert_eq!(life(&knowing, &others), not_mine);
}

/// The keys of the first groups may be stolen. Servers that lie could say that the vault still has them.
#[test]
fn groups_that_were_replaced_get_no_sign_of_life() {
    let before = silent(|k| k.guardians.set = 5);
    let mut after = served();
    after.groups = strangers().1.hash();
    let refused = keys::sign_life(&operator(), &after, &before, NOW).map(|_| ());
    let hash = hex(&groups().hash().unwrap());
    assert_eq!(refused, Err(Refusal::UnknownGroups(hash)));
}

/// Nobody would attest the deposit afterwards, and inside the vault its owner cannot take it back.
#[tokio::test]
async fn nothing_goes_into_a_vault_that_is_short() {
    let to = address(9);
    let commit = commit(&Party::Contract([9; 32]), None);
    let held = async |issued| {
        let w = changed(|w| (w.issued, w.held, w.waiting) = (issued, 6_000_000, 2_000_000));
        coins(&w, &w, commit, terms(&to, None)).await.map(|_| ())
    };
    assert_eq!(held(6_000_000).await, Ok(()));
    assert_eq!(held(6_000_001).await, Err(Refusal::Uncovered));
}

#[test]
fn an_operator_is_warned_of_what_he_did_not_expect() {
    let warned = |served: &Served, keys: &Keys| keys::warnings(served, keys).unwrap();
    let calm: Vec<String> = Vec::new();
    assert_eq!(warned(&served(), &world().keys), calm);
    let change = silent(|k| k.pending = pending(strangers().1, false));
    assert_eq!(warned(&served(), &change), calm);

    let recovery = silent(|k| k.pending = pending(strangers().1, true));
    let hash = strangers().1.hash().unwrap();
    let said = warned(&served(), &recovery);
    assert_eq!(said.len(), 1);
    assert!(
        said[0].starts_with("WARNING") && said[0].contains(&hex(&hash)),
        "{said:?}"
    );
    // Thirteen days from NOW, which is 2027-01-15 08:00 UTC.
    assert!(said[0].contains("2027-01-28 08:00 UTC"), "{said:?}");
    let mut expecting = served();
    expecting.recovery = vec![hash];
    assert_eq!(warned(&expecting, &recovery), calm);

    let others = silent(|k| k.guardians.groups = strangers().1);
    let said = warned(&served(), &others);
    assert!(said.len() == 1 && said[0].contains(&hex(&hash)), "{said:?}");
}

#[tokio::test]
async fn both_servers_have_to_know_the_same_keys() {
    let read = async |a: &World, b: &World| {
        let gates = [a.clone(), b.clone()];
        keys::read(&gates, [a, b], &served()).await
    };
    let found = read(&world(), &world()).await;
    assert_eq!(found, Ok((world().keys, NOW)));
    let others: [fn(&mut World); 4] = [
        |w| w.keys.guardians.set = 5,
        |w| w.keys.active += 1,
        |w| w.keys.pending = pending(strangers().1, true),
        |w| w.keys.delay += 1,
    ];
    for change in others {
        let found = read(&world(), &changed(change)).await;
        assert_eq!(found, Err(Refusal::SourcesDisagree));
    }
    let elsewhere = changed(|w| w.network = [0; 32]);
    let found = read(&world(), &elsewhere).await;
    assert_eq!(found, Err(Refusal::WrongChain));
}

fn order(step: Step, keys: &Keys, groups: Groups) -> std::result::Result<Order, Refusal> {
    Order::new(step, &served(), keys, groups, NOW, None)
}

/// Who signs each step by hand, and what.
#[test]
fn each_step_is_for_its_own_signers() {
    let ([operator_, cosigner_, holder_], next) = strangers();
    let first = [
        operator().message.unwrap(),
        cosigner().message.unwrap(),
        holder(),
    ];
    let hash = next.hash().unwrap();
    let route = served().route;
    let waits = silent(|k| k.pending = pending(next.clone(), false));
    let quiet = silent(|k| k.active = NOW - 182 * DAY);
    let end = (NOW / DAY + 4) * DAY;
    let cases = [
        (
            Step::Propose,
            &world().keys,
            route.propose(hash, 4, end),
            vec![first[0], first[1]],
        ),
        (
            Step::Accept,
            &waits,
            route.accept(hash, 4, end),
            vec![operator_, cosigner_],
        ),
        (
            Step::Recover,
            &quiet,
            route.recover(hash, 4, end),
            vec![first[2]],
        ),
    ];
    let all = [first.to_vec(), vec![operator_, cosigner_, holder_]].concat();
    for (step, keys, message, signers) in cases {
        let order = order(step, keys, next.clone()).unwrap();
        let mut signatures = Vec::new();
        for key in &all {
            let signed = order.sign(key);
            assert_eq!(signed.is_ok(), signers.contains(key), "{step:?}");
            if let Ok((name, signature)) = signed {
                assert_eq!(vault::signer(&message.digest(), &signature), Some(name));
                signatures.push(signature);
            }
        }
        // What is shown has the groups, who comes and who goes, and the digest.
        let shown = order.show(&served(), keys);
        for part in [
            hex(&hash),
            hex(&message.digest()),
            format!("+ {}", hex(&next.operators.names[0])),
            format!("- {}", hex(&groups().operators.names[0])),
        ] {
            assert!(shown.contains(&part), "{part}\n{shown}");
        }
        let call = order.call(signatures.clone()).unwrap();
        let right = matches!(
            (step, call),
            (Step::Propose, Call::Propose { .. })
                | (Step::Accept, Call::Accept { .. })
                | (Step::Recover, Call::Recover { .. })
        );
        assert!(right, "{step:?}");
        assert!(order.call(signatures[1..].to_vec()).is_err());
    }
}

#[test]
fn steps_that_the_vault_would_refuse() {
    let next = strangers().1;
    let refused = |step, keys: &Keys, groups| order(step, keys, groups).err();
    let none = world().keys;
    assert_eq!(
        refused(Step::Accept, &none, next.clone()),
        Some(Refusal::NotPending)
    );
    let other = silent(|k| k.pending = pending(groups(), false));
    assert_eq!(
        refused(Step::Accept, &other, next.clone()),
        Some(Refusal::NotPending)
    );

    let until = (NOW / DAY + 4) * DAY;
    let recovery = silent(|k| k.pending = pending(next.clone(), true));
    let early = Refusal::TooEarly {
        from: NOW + 13 * DAY,
        until,
    };
    assert_eq!(refused(Step::Accept, &recovery, next.clone()), Some(early));
    let early = Refusal::TooEarly {
        from: NOW + 181 * DAY,
        until,
    };
    assert_eq!(refused(Step::Recover, &none, next.clone()), Some(early));

    let mut bad = next.clone();
    bad.operators.quorum = 0;
    assert_eq!(refused(Step::Propose, &none, bad), Some(Refusal::BadGroups));

    let until = |expiry| {
        let order = Order::new(
            Step::Propose,
            &served(),
            &none,
            next.clone(),
            NOW,
            Some(expiry),
        );
        order.map(|o| o.expiry)
    };
    assert_eq!(until(NOW + 7 * DAY), Ok(NOW + 7 * DAY));
    for bad in [NOW, NOW + 7 * DAY + 1, u64::MAX] {
        assert_eq!(until(bad), Err(Refusal::BadExpiry));
    }
}

#[test]
fn groups_in_a_file() {
    let name = |n: u8| hex(&[n; 20]);
    let file = |operators: Vec<String>, quorum: u8| {
        let group = |n| serde_json::json!({ "quorum": 1, "names": [name(n)] });
        let text = serde_json::json!({
            "operators": { "quorum": quorum, "names": operators },
            "cosigners": group(8),
            "recovery": group(9),
        });
        keys::parse_groups(text.to_string().as_bytes())
    };
    // In any order, and as Ethereum writes addresses.
    let groups = file(vec![name(3), format!("0x{}", name(1)), name(2)], 2).unwrap();
    assert_eq!(groups.operators.names, [[1; 20], [2; 20], [3; 20]]);
    assert_eq!(groups.operators.quorum, 2);
    for (names, quorum) in [
        (vec![name(1), name(1)], 2),
        (vec![name(1), name(8)], 2),
        (vec![name(1), name(2)], 1),
        (vec!["12".into()], 1),
    ] {
        assert!(file(names, quorum).is_err());
    }
}
