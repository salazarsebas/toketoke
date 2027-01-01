//! What the gateway and the escrow have in common: how they ask the two groups of guardians, how their fees change and
//! what a watcher may do. No contract of its own, it is compiled into both.
#![no_std]

use soroban_sdk::{Address, BytesN, Env, Vec, contractclient, contracttype};

pub const PPM: i128 = 1_000_000;

/// The guardian registry's interface, see `guardian-registry`.
#[contractclient(name = "RegistryClient")]
pub trait RegistryInterface {
    fn check(env: Env, transfer: Transfer, quorum: Quorum);
}

/// What happened on the other network.
#[contracttype]
#[derive(Clone)]
pub struct SourceEvent {
    pub network: BytesN<32>,
    pub emitter: BytesN<32>,
    pub id: BytesN<32>,
    pub index: u32,
}

/// What the guardians sign for it, next to the network and the address of the registry.
#[contracttype]
#[derive(Clone)]
pub struct Transfer {
    pub source: SourceEvent,
    pub asset: BytesN<32>,
    pub amount: u128,
    pub recipient: Address,
    pub guardian_set: u32,
    pub expiry: u64,
}

/// Bit i of `signers` names key i of the set. Signatures follow in that order.
#[contracttype]
#[derive(Clone)]
pub struct Quorum {
    pub signers: u32,
    pub signatures: Vec<BytesN<64>>,
}

/// The part of an attestation that the contract cannot know by itself.
#[contracttype]
#[derive(Clone)]
pub struct Attestation {
    pub guardian_set: u32,
    pub expiry: u64,
    pub quorum: Quorum,
}

/// Fails unless a quorum of every registry signed exactly this.
pub fn check(
    env: &Env,
    registries: [(&Address, Attestation); 2],
    source: &SourceEvent,
    asset: &BytesN<32>,
    units: i128,
    to: &Address,
) {
    for (registry, a) in registries {
        let transfer = Transfer {
            source: source.clone(),
            asset: asset.clone(),
            amount: units.unsigned_abs(),
            recipient: to.clone(),
            guardian_set: a.guardian_set,
            expiry: a.expiry,
        };
        RegistryClient::new(env, registry).check(&transfer, &a.quorum);
    }
}

/// The smallest fee of each direction: for what arrives on Stellar and for what leaves it.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fees {
    pub min_in: i128,
    pub min_out: i128,
}

/// The smallest fees now, and those announced for later.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeePlan {
    pub current: Fees,
    /// The same as `current` when nothing is announced.
    pub next: Fees,
    /// When `next` becomes current. Zero when nothing is announced.
    pub from: u64,
}

impl Fees {
    /// There is always a fee, and never a smallest one above `ceiling`.
    pub fn valid(&self, ceiling: i128) -> bool {
        [self.min_in, self.min_out]
            .iter()
            .all(|fee| (1..=ceiling).contains(fee))
    }
}

impl From<Fees> for FeePlan {
    fn from(fees: Fees) -> Self {
        FeePlan {
            current: fees.clone(),
            next: fees,
            from: 0,
        }
    }
}

impl FeePlan {
    /// The plan as it stands at `now`.
    pub fn at(self, now: u64) -> Self {
        if now >= self.from {
            self.next.into()
        } else {
            self
        }
    }

    /// What gets lower does so at once, what gets higher waits for `delay`. It replaces what was announced before.
    pub fn change(self, to: Fees, now: u64, delay: u64) -> Self {
        let before = self.at(now).current;
        let current = Fees {
            min_in: before.min_in.min(to.min_in),
            min_out: before.min_out.min(to.min_out),
        };
        if current == to {
            return to.into();
        }
        FeePlan {
            current,
            next: to,
            from: now + delay,
        }
    }
}

/// `ppm` millionths of `units`, but at least `least`.
pub fn fee(units: i128, least: i128, ppm: i128) -> i128 {
    least.max(units * ppm / PPM)
}

/// Whether a watcher who last closed the way out at `last` may do it again.
pub fn may_stop(last: u64, now: u64, pause: u64) -> bool {
    last == 0 || now >= last + pause
}

/// When each of the `new` watchers last closed the way out. Who stays has not earned another stop by that.
pub fn carry_over(env: &Env, old: &Vec<Address>, last: &Vec<u64>, new: &Vec<Address>) -> Vec<u64> {
    let last = new.iter().map(|w| {
        let before = old.first_index_of(&w);
        before.and_then(|i| last.get(i)).unwrap_or(0)
    });
    Vec::from_iter(env, last)
}

#[cfg(test)]
mod test {
    use super::*;

    fn fees(min_in: i128, min_out: i128) -> Fees {
        Fees { min_in, min_out }
    }

    #[test]
    fn a_fee_falls_at_once_and_rises_later() {
        let plan = FeePlan::from(fees(10, 10)).change(fees(5, 20), 100, 50);
        assert_eq!(
            (&plan.current, &plan.next, plan.from),
            (&fees(5, 10), &fees(5, 20), 150)
        );
        assert_eq!(plan.clone().at(149), plan);
        assert_eq!(plan.clone().at(150), fees(5, 20).into());
        // A new announcement starts the delay again.
        let again = plan.clone().change(fees(5, 21), 149, 50);
        assert_eq!((&again.current, again.from), (&fees(5, 10), 199));
        // What was announced and is due counts as the fee before.
        assert_eq!(
            plan.clone().change(fees(5, 20), 150, 50),
            fees(5, 20).into()
        );
        // Taking an increase back needs no delay.
        assert_eq!(plan.change(fees(5, 10), 120, 50), fees(5, 10).into());
    }

    #[test]
    fn a_fee_is_within_its_bounds() {
        assert!(fees(1, 9).valid(9));
        for bad in [
            fees(0, 1),
            fees(1, 0),
            fees(10, 1),
            fees(1, 10),
            fees(-1, 1),
        ] {
            assert!(!bad.valid(9));
        }
        assert_eq!(fee(1_000, 5, 1_000), 5);
        assert_eq!(fee(10_000, 5, 1_000), 10);
    }
}
