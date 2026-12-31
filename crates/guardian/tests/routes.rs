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
use toketoke_chains::{
    bridge::{GuardianSet, IssuerState},
    gateway::{Config, Stops, Withdrawal},
    stellar::{
        Network,
        xdr::{ContractId, Hash, Limits as XdrLimits, ScAddress, WriteXdr},
    },
    vault::{self, Deposit, Guardians, Kind, Release, Result, Route, Vault},
};
use toketoke_guardian::{
    Gate, Identity, Journal, Policy, Refusal, Role,
    deposit::{self, Home},
    route::{self, Limits, Overrides, Served, Wanted},
    view::Answer,
};

const NOW: u64 = 1_800_000_000;
const PASSPHRASE: &str = "Test SDF Network ; September 2015";
const ID: Word = [5; 32];
const SALT: u32 = 7;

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
    }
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
}

fn world() -> World {
    let route = served().route;
    let units = 2_500_000;
    World {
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
            fee_min: 1_000,
            fee_ppm: 1_000,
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
            commit: route.commit(SALT, &toketoke_bitcoin::script::Party::Contract([9; 32])),
            units,
            tx: "0xab".into(),
        }),
        released: false,
        held: 6_000_000,
        route,
    }
}

impl Gate for World {
    async fn now(&self) -> Answer<u64> {
        Ok(NOW)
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
    async fn guardians(&self) -> Result<Guardians> {
        unimplemented!()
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
    async fn waiting(&self, _: &[Word]) -> Result<Vec<u64>> {
        unimplemented!()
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
        to: &to,
        salt: SALT,
    };
    let vaults = [a, b];
    route::credit(&gates, vaults, &served(), &Policy::default(), wanted)
        .await
        .map(|f| f.0)
}

async fn record(a: &World, b: &World) -> std::result::Result<Release, Refusal> {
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
        let transfer = served()
            .route
            .credit(&facts.deposit, to, registry, 1, signed.expiry);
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
    let cases: [Case; 11] = [
        (|w| w.network = [0; 32], Refusal::WrongChain),
        (|w| w.config.network = [0; 32], Refusal::WrongGateway),
        (|w| w.config.vault = [0; 32], Refusal::WrongGateway),
        (|w| w.config.asset = [0; 32], Refusal::WrongGateway),
        (|w| w.stops.credits = true, Refusal::CreditsStopped),
        (|w| w.deposit = None, Refusal::NoDeposit),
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
    let release = record(&world(), &world()).await.unwrap();
    let expected = Release {
        id: ID,
        recipient: [12; 32],
        units: 2_000_000,
    };
    assert_eq!(release, expected);
    let (guardian, signature) =
        route::sign(&operator(), &mut journal().0, &served(), &release, NOW).unwrap();
    assert_eq!(guardian, vault::guardian(&operator().message.unwrap()));
    let digest = served().route.release(&release).digest();
    assert_eq!(vault::signer(&digest, &signature), Some(guardian));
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
    let other = changed(|w| w.record.as_mut().unwrap().recipient = [13; 32]);
    assert_eq!(
        record(&world(), &other).await,
        Err(Refusal::SourcesDisagree)
    );
}

#[test]
fn a_key_releases_one_thing_per_withdrawal_and_so_much_a_day() {
    let (mut journal, path) = journal();
    let release = |id: u8, units| Release {
        id: [id; 32],
        recipient: [12; 32],
        units,
    };
    let sign = |journal: &mut Journal, release: &Release| {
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
