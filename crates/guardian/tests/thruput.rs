//! Burns on Thruput: what is signed for them and every reason not to, against an escrow and a bridge that only exist in
//! memory.
#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

use ed25519_dalek::{Signature, Verifier};
use toketoke_attestation::{Word, ed25519_message};
use toketoke_chains::{
    bridge::GuardianSet,
    escrow::{Config, State, Stops},
    stellar::{
        Network,
        xdr::{ContractId, Hash, ScAddress},
    },
    thruput::{Burn, Route, burn_id},
};
use toketoke_guardian::{
    Burns, Hold, Identity, Journal, Policy, Refusal, Role,
    relay::Work,
    thruput::{self, LOOK_BACK, Limits, Owed, Served},
    view::Answer,
};

const NOW: u64 = 1_800_000_000;
const NUMBER: u64 = 3;

fn address(n: u8) -> String {
    ContractId(Hash([n; 32])).to_string()
}

fn recipient(n: u8) -> ScAddress {
    ScAddress::Contract(ContractId(Hash([n; 32])))
}

fn served() -> Served {
    Served {
        escrow: address(1),
        id: [1; 32],
        route: Route {
            stellar: Network::new("Test SDF Network ; September 2015").0,
            network: [2; 32],
            bridge: [3; 32],
        },
        limits: Limits::default(),
    }
}

fn identity(role: Role) -> Identity {
    let n = if role == Role::Operator { 10 } else { 50 };
    Identity::new(role, [n; 32], Some([n + 1; 32])).unwrap()
}

/// What one source of each network knows. Each gets a copy, so a test can make one of them differ.
#[derive(Clone)]
struct World {
    now: u64,
    config: Config,
    stops: Stops,
    locked: i128,
    released: bool,
    thresholds: [u32; 2],
    network: Word,
    escrow: Word,
    burn: Option<Burn>,
    supply: i128,
    /// Other burns by their number, each with its units and whether it was paid. There are none after the last of them.
    others: BTreeMap<u64, (i128, bool)>,
}

fn world() -> World {
    let route = served().route;
    World {
        now: NOW,
        config: Config {
            network: route.network,
            thruput: route.bridge,
            asset: route.asset(),
            token: address(4),
            operators: address(6),
            cosigners: address(7),
            treasury: address(8),
            council: address(8),
            watchers: Vec::new(),
            minimum: 20_000_000,
            maximum: 10_000_000_000,
            ceiling: 4_000_000_000_000,
            burst: 40_000_000_000,
            per_day: 400_000_000_000,
            fee_ppm: 1_000,
            fee_ceiling: 10_000_000,
            fee_delay: 86_400,
            stop_length: 86_400,
            stop_pause: 7 * 86_400,
        },
        stops: Stops {
            locks: false,
            releases_until: NOW,
            last: Vec::new(),
        },
        locked: 30_000_000_000,
        released: false,
        thresholds: [5, 2],
        network: route.network,
        escrow: [1; 32],
        burn: Some(Burn {
            owner: [8; 32],
            units: 10_000_000_000,
            recipient: recipient(9),
            at: NOW - 60,
        }),
        supply: 20_000_000_000,
        others: (0..NUMBER).map(|n| (n, (5_000_000_000, true))).collect(),
    }
}

impl Hold for World {
    async fn now(&self) -> Answer<u64> {
        Ok(self.now)
    }
    async fn config(&self) -> Answer<Config> {
        Ok(self.config.clone())
    }
    async fn stops(&self) -> Answer<Stops> {
        Ok(self.stops.clone())
    }
    async fn state(&self) -> Answer<State> {
        Ok(State {
            locked: self.locked,
            available: 0,
            at: NOW,
        })
    }
    async fn released(&self, id: &Word) -> Answer<bool> {
        if *id == burn_id(NUMBER) {
            return Ok(self.released);
        }
        let other = self.others.iter().find(|(n, _)| burn_id(**n) == *id);
        Ok(other.unwrap().1.1)
    }
    async fn current_set(&self, _: &str) -> Answer<u32> {
        Ok(1)
    }
    async fn guardian_set(&self, registry: &str, _: u32) -> Answer<GuardianSet> {
        let cosigners = registry == self.config.cosigners;
        let role = [Role::Operator, Role::Cosigner][usize::from(cosigners)];
        let key = identity(role).attestation.unwrap().verifying_key();
        Ok(GuardianSet {
            keys: vec![key.to_bytes()],
            threshold: self.thresholds[usize::from(cosigners)],
            revoked: 0,
            valid_until: u64::MAX,
        })
    }
}

impl Burns for World {
    async fn network(&self) -> Answer<Word> {
        Ok(self.network)
    }
    async fn escrow(&self) -> Answer<Word> {
        Ok(self.escrow)
    }
    async fn burned(&self, number: u64) -> Answer<Option<Burn>> {
        if number == NUMBER {
            return Ok(self.burn.clone());
        }
        let (units, _) = self.others[&number];
        let burn = world().burn.unwrap();
        Ok(Some(Burn { units, ..burn }))
    }
    async fn burns(&self) -> Answer<u64> {
        let last = self.others.keys().max().copied().unwrap_or(0);
        Ok(last.max(NUMBER) + 1)
    }
    async fn supply(&self) -> Answer<i128> {
        Ok(self.supply)
    }
}

/// How to spoil what one source says, and what the guardian then says.
type Case = (fn(&mut World), Refusal);

async fn look(holds: [&World; 2], sources: &[World]) -> Result<Owed, Refusal> {
    let holds = holds.map(Clone::clone);
    let policy = Policy::default();
    let owed = thruput::owed(&holds, sources, &served(), &policy, NUMBER).await;
    owed.map(|(owed, _)| owed)
}

fn changed(change: impl FnOnce(&mut World)) -> World {
    let mut w = world();
    change(&mut w);
    w
}

fn journal() -> (Journal, PathBuf) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("thruput-{}-{next}.json", std::process::id());
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&path);
    (Journal::open(&path).unwrap(), path)
}

#[tokio::test]
async fn each_role_signs_for_its_own_registry() {
    let owed = look([&world(), &world()], &[world()]).await.unwrap();
    for (role, registry) in [(Role::Operator, [6; 32]), (Role::Cosigner, [7; 32])] {
        let identity = identity(role);
        let signed = thruput::attest(&identity, &mut journal().0, &served(), &owed, NOW).unwrap();
        assert_eq!(signed.expiry, (NOW / 43_200 + 2) * 43_200);
        let transfer = served()
            .route
            .release(
                NUMBER,
                10_000_000_000,
                &recipient(9),
                registry,
                1,
                signed.expiry,
            )
            .unwrap();
        let key = identity.attestation.unwrap().verifying_key();
        let signature = Signature::from_bytes(&signed.signature);
        key.verify(&ed25519_message(&transfer.digest()), &signature)
            .unwrap();
    }
}

#[tokio::test]
async fn what_the_escrow_says_has_to_fit() {
    let cases: [Case; 9] = [
        (|w| w.config.network = [0; 32], Refusal::WrongEscrow),
        (|w| w.config.thruput = [0; 32], Refusal::WrongEscrow),
        (|w| w.config.asset = [0; 32], Refusal::WrongEscrow),
        (
            |w| w.stops.releases_until = NOW + 1,
            Refusal::PayoutsStopped,
        ),
        (|w| w.released = true, Refusal::BurnPaid),
        (|w| w.locked -= 1, Refusal::NotBacked),
        (|w| w.thresholds = [4, 2], Refusal::WeakRegistry),
        (|w| w.thresholds = [5, 1], Refusal::WeakRegistry),
        (|w| w.now += 61, Refusal::SourcesDisagree),
    ];
    for (change, refusal) in cases {
        let (good, bad) = (world(), changed(change));
        for holds in [[&bad, &good], [&good, &bad]] {
            assert_eq!(look(holds, &[world()]).await, Err(refusal.clone()));
        }
    }
    let other = changed(|w| w.config.operators = address(5));
    let found = look([&world(), &other], &[world()]).await;
    assert_eq!(found, Err(Refusal::SourcesDisagree));
}

/// What is locked for a burn that waits must not pay for one that was made up.
#[tokio::test]
async fn burns_that_wait_need_what_is_locked_for_them() {
    let waits = |number: u64, units: i128| {
        changed(|w| {
            w.others.insert(number, (units, false));
        })
    };
    for number in [1, NUMBER + 1, NUMBER + 20] {
        // So that no number is missing up to there.
        let full = |mut w: World| {
            for n in 0..number {
                w.others.entry(n).or_insert((7, true));
            }
            w.others.remove(&NUMBER);
            w
        };
        let w = full(waits(number, 1));
        assert_eq!(
            look([&w, &w], std::slice::from_ref(&w)).await,
            Err(Refusal::NotBacked)
        );
        let paid = full(changed(|w| {
            w.others.insert(number, (1, true));
        }));
        look([&paid, &paid], std::slice::from_ref(&paid))
            .await
            .unwrap();
        let backed = World {
            locked: w.locked + 1,
            ..w.clone()
        };
        look([&backed, &backed], std::slice::from_ref(&backed))
            .await
            .unwrap();
        // One source that knows of it is enough, and one of Stellar that says it was not paid.
        assert_eq!(
            look([&w, &paid], &[w.clone(), paid.clone()]).await,
            Err(Refusal::NotBacked)
        );
    }
}

/// One source still has as tokens what the other one has as a burn already. Nothing is missing.
#[tokio::test]
async fn a_source_that_is_a_block_behind_does_not_matter() {
    let behind = world();
    let ahead = changed(|w| {
        w.others.insert(NUMBER + 1, (5_000_000_000, false));
        w.supply -= 5_000_000_000;
    });
    for sources in [
        [behind.clone(), ahead.clone()],
        [ahead.clone(), behind.clone()],
    ] {
        look([&ahead, &ahead], &sources).await.unwrap();
        // If one unit is missing it is, whichever of them says so.
        let short = World {
            locked: ahead.locked - 1,
            ..ahead.clone()
        };
        assert_eq!(
            look([&short, &short], &sources).await,
            Err(Refusal::NotBacked)
        );
    }
    let more = World {
        supply: ahead.supply + 1,
        ..ahead.clone()
    };
    for sources in [[behind.clone(), more.clone()], [more, behind]] {
        assert_eq!(
            look([&ahead, &ahead], &sources).await,
            Err(Refusal::NotBacked)
        );
    }
}

/// The bound: a burn that waits is counted until `LOOK_BACK` newer ones came.
#[tokio::test]
async fn burns_are_counted_as_far_back_as_the_bound() {
    for (newest, counts) in [(LOOK_BACK, true), (LOOK_BACK + 1, false)] {
        let w = changed(|w| {
            w.others = (0..=newest).map(|n| (n, (7, true))).collect();
            w.others.remove(&NUMBER);
            w.others.insert(1, (1, false));
        });
        let found = look([&w, &w], std::slice::from_ref(&w)).await;
        assert_eq!(found.is_err(), counts, "{newest}");
    }
}

#[tokio::test]
async fn every_source_of_thruput_has_to_say_the_same() {
    let cases: [Case; 7] = [
        (|w| w.network = [0; 32], Refusal::WrongThruput),
        (|w| w.escrow = [0; 32], Refusal::WrongEscrow),
        (|w| w.burn = None, Refusal::NoBurn),
        (
            |w| w.burn.as_mut().unwrap().units += 1,
            Refusal::TooManyUnits {
                units: 10_000_000_001,
                max: 10_000_000_000,
            },
        ),
        (
            |w| w.burn.as_mut().unwrap().units = -1,
            Refusal::TooManyUnits {
                units: -1,
                max: 10_000_000_000,
            },
        ),
        (|w| w.supply += 1, Refusal::NotBacked),
        // The others know nothing of these tokens, which is why the highest number counts.
        (|w| w.supply = i128::MAX, Refusal::NotBacked),
    ];
    let w = world();
    for (change, refusal) in cases {
        let bad = changed(change);
        for sources in [
            vec![bad.clone()],
            vec![bad.clone(), world()],
            vec![world(), world(), bad],
        ] {
            assert_eq!(look([&w, &w], &sources).await, Err(refusal.clone()));
        }
    }
    let less: [fn(&mut World); 2] = [
        |w| w.burn.as_mut().unwrap().units -= 1,
        |w| w.burn.as_mut().unwrap().recipient = recipient(10),
    ];
    for change in less {
        let found = look([&w, &w], &[world(), changed(change)]).await;
        assert_eq!(found, Err(Refusal::SourcesDisagree));
    }
    assert!(matches!(
        look([&w, &w], &[]).await,
        Err(Refusal::Unreachable(_))
    ));
}

#[tokio::test]
async fn a_key_signs_one_thing_per_burn_and_so_much_a_day() {
    let owed = look([&world(), &world()], &[world()]).await.unwrap();
    let (mut first, path) = journal();
    let sign = |journal: &mut Journal, owed: &Owed| {
        thruput::attest(&identity(Role::Operator), journal, &served(), owed, NOW).map(|_| ())
    };
    sign(&mut first, &owed).unwrap();
    // It outlives the process, and the same again is no contradiction.
    let mut journal = Journal::open(&path).unwrap();
    sign(&mut journal, &owed).unwrap();
    let mut other = owed.clone();
    other.recipient = recipient(10);
    assert_eq!(sign(&mut journal, &other), Err(Refusal::Contradiction));
    // Forty of these fill the day.
    for n in 1..=40 {
        let mut next = owed.clone();
        next.number = 100 + n;
        let expected = match n < 40 {
            true => Ok(()),
            false => Err(Refusal::OverWindow),
        };
        assert_eq!(sign(&mut journal, &next), expected);
    }
}

#[tokio::test]
async fn a_key_of_nobody_signs_nothing() {
    let owed = look([&world(), &world()], &[world()]).await.unwrap();
    let strangers = [
        Identity::new(Role::Operator, [10; 32], Some([99; 32])).unwrap(),
        Identity::new(Role::Cosigner, [50; 32], None).unwrap(),
        // An operator's key does not count among the co-signers.
        Identity::new(Role::Cosigner, [10; 32], Some([11; 32])).unwrap(),
    ];
    for identity in strangers {
        let refusal = Refusal::NotMyKey(match identity.role {
            Role::Operator => "operators",
            Role::Cosigner => "co-signers",
        });
        let signed = thruput::attest(&identity, &mut journal().0, &served(), &owed, NOW);
        assert_eq!(signed.map(|_| ()), Err(refusal));
    }
}

#[test]
fn the_server_names_escrow_and_number() {
    let work: Work = serde_json::from_str(r#"{"burns":[{"escrow":"C","number":7}]}"#).unwrap();
    assert_eq!((&*work.burns[0].escrow, work.burns[0].number), ("C", 7));
}
