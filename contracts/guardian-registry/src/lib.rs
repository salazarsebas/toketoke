//! Who the guardians are, and whether enough of them signed: versioned sets of
//! ed25519 keys, a threshold, rotation, removal and recovery.
//!
//! `check` keeps no record of what it has seen. The bridge does, and a record
//! here would let anybody use up an attestation before the bridge gets to it.
//!
//! The contract never extends the lifetime of its own storage. Anybody can do that from outside.
//! Letting an entry lapse is safe: an archived one has to be restored before a transaction can
//! touch it (CAP-66), so it can never read as "not revoked".
#![no_std]

mod message;
#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]
mod test;

pub use message::{SourceEvent, Transfer};

use message::{
    ACTION_MINT, ed25519_message, event_key, resignation_digest, rotation_digest, transfer_digest,
};
use soroban_sdk::{
    Address, BytesN, Env, Vec, contract, contracterror, contractevent, contractimpl, contracttype,
    panic_with_error,
};

const MAX_GUARDIANS: u32 = 32;

/// Numbered from 300, apart from the other contracts.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Error {
    UnknownSet = 301,
    SetExpired = 302,
    AttestationExpired = 303,
    ExpiryTooFar = 304,
    WrongSignatureCount = 306,
    UnknownSigner = 307,
    RevokedSigner = 308,
    InvalidThreshold = 309,
    KeysNotSorted = 310,
    TooManyGuardians = 311,
    RevokedKey = 312,
    NotAGuardian = 313,
    WouldBreakQuorum = 314,
    RecoveryTooEarly = 315,
    OverlapTooLong = 316,
    ZeroAmount = 317,
    NoRecoveryAnnounced = 318,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuardianSet {
    /// Strictly ascending, so a key can appear once.
    pub keys: Vec<BytesN<32>>,
    pub threshold: u32,
    /// Bit i set means keys[i] no longer counts.
    pub revoked: u32,
    /// Last second at which this set may attest. u64::MAX while it is the current set.
    pub valid_until: u64,
}

/// k signatures from distinct guardians. Bit i of `signers` names keys[i]; signatures follow
/// in ascending bit order. A bitmap cannot name the same guardian twice.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Quorum {
    pub signers: u32,
    pub signatures: Vec<BytesN<64>>,
}

#[contracttype]
#[derive(Clone)]
pub struct Config {
    /// May remove a guardian, and announce and carry out a recovery. Can never attest.
    pub council: Address,
    /// Longest lifetime of an attestation, and longest overlap of an outgoing set.
    pub max_validity: u64,
    /// Time between announcing a recovery and carrying it out.
    pub recovery_delay: u64,
}

/// A set the council wants to install because the guardians are gone. Public from the start, so
/// everyone can see who would take over and when.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Recovery {
    pub keys: Vec<BytesN<32>>,
    pub threshold: u32,
    pub not_before: u64,
}

#[contracttype]
enum Key {
    Config,
    Current,
    Set(u32),
    Recovery,
    Revoked(BytesN<32>),
}

#[contractevent(topics = ["rotated"])]
pub struct Rotated {
    #[topic]
    pub version: u32,
    pub signers: u32,
    pub threshold: u32,
    pub keys: Vec<BytesN<32>>,
}

#[contractevent(topics = ["revoked"])]
pub struct GuardianRevoked {
    #[topic]
    pub key: BytesN<32>,
}

#[contractevent(topics = ["recovery_announced"])]
pub struct RecoveryAnnounced {
    pub not_before: u64,
    pub threshold: u32,
    pub keys: Vec<BytesN<32>>,
}

#[contractevent(topics = ["recovery_cancelled"])]
pub struct RecoveryCancelled {}

#[contract]
pub struct GuardianRegistry;

#[contractimpl]
impl GuardianRegistry {
    pub fn __constructor(env: Env, config: Config, keys: Vec<BytesN<32>>, threshold: u32) {
        env.storage().instance().set(&Key::Config, &config);
        install(&env, 1, keys, threshold, 0);
    }

    pub fn current_set(env: Env) -> u32 {
        current(&env)
    }

    pub fn guardian_set(env: Env, version: u32) -> GuardianSet {
        load(&env, version)
    }

    pub fn recovery(env: Env) -> Option<Recovery> {
        env.storage().instance().get(&Key::Recovery)
    }

    /// The digest guardians must sign to have this contract accept `transfer`.
    pub fn digest(env: Env, transfer: Transfer) -> BytesN<32> {
        let key = event_key(&env, &transfer.source);
        transfer_digest(&env, ACTION_MINT, &transfer, &key)
    }

    /// Fails unless a quorum signed exactly this. Anybody may ask, and nothing is
    /// recorded: whoever acts on the answer has to act once.
    pub fn check(env: Env, transfer: Transfer, quorum: Quorum) {
        if transfer.amount == 0 {
            panic_with_error!(&env, Error::ZeroAmount);
        }
        let set = load(&env, transfer.guardian_set);
        check_window(&env, transfer.expiry);
        let digest = Self::digest(env.clone(), transfer.clone());
        verify(&env, &set, &digest, &quorum);
        if transfer.guardian_set == current(&env) {
            cancel_recovery(&env);
        }
    }

    /// Replace the guardian set. Needs a quorum of the current set, and one signature from
    /// every incoming key, so a set that cannot sign can never be installed.
    pub fn rotate(
        env: Env,
        keys: Vec<BytesN<32>>,
        threshold: u32,
        overlap: u64,
        expiry: u64,
        approvals: Quorum,
        acceptances: Vec<BytesN<64>>,
    ) -> u32 {
        check_window(&env, expiry);
        if overlap > config(&env).max_validity {
            panic_with_error!(&env, Error::OverlapTooLong);
        }
        let version = current(&env);
        let set = load(&env, version);
        let digest = rotation_digest(&env, version, &keys, threshold, overlap, expiry);
        verify(&env, &set, &digest, &approvals);
        cancel_recovery(&env);
        require_all(&env, &keys, &digest, &acceptances);

        retire(&env, version, set, overlap);
        install(&env, version + 1, keys, threshold, approvals.signers);
        version + 1
    }

    /// Emergency removal by the council. The threshold does not move, so removing a guardian
    /// can cost liveness but can never make an attestation easier to forge. One guardian more
    /// than the threshold always stays: otherwise a single accomplice could keep quiet and let
    /// the council take over with `recover`.
    pub fn revoke(env: Env, key: BytesN<32>) {
        config(&env).council.require_auth();
        revoke_key(&env, key);
        let set = load(&env, current(&env));
        if set.keys.len() - set.revoked.count_ones() <= set.threshold {
            panic_with_error!(&env, Error::WouldBreakQuorum);
        }
    }

    /// A guardian (or whoever stole its key) can always take that key out of service, even if
    /// that halts the set. The message never expires, so it can be signed in advance and kept
    /// offline as a kill switch for the key.
    pub fn resign(env: Env, key: BytesN<32>, signature: BytesN<64>) {
        let digest = resignation_digest(&env, &key);
        let message = ed25519_message(&env, &digest);
        env.crypto()
            .ed25519_verify(&key, &message.into(), &signature);
        revoke_key(&env, key);
    }

    /// First step of replacing guardians that lost their keys. For stolen keys it is no help:
    /// whoever holds a quorum can cancel it.
    pub fn announce_recovery(env: Env, keys: Vec<BytesN<32>>, threshold: u32) {
        let config = config(&env);
        config.council.require_auth();
        check_set(&env, &keys, threshold);
        let not_before = env.ledger().timestamp() + config.recovery_delay;
        let plan = Recovery {
            keys: keys.clone(),
            threshold,
            not_before,
        };
        env.storage().instance().set(&Key::Recovery, &plan);
        RecoveryAnnounced {
            not_before,
            threshold,
            keys,
        }
        .publish(&env);
    }

    /// Install the announced set, if no quorum of the current one has acted since.
    pub fn recover(env: Env, expiry: u64, acceptances: Vec<BytesN<64>>) -> u32 {
        config(&env).council.require_auth();
        check_window(&env, expiry);
        let Some(plan) = Self::recovery(env.clone()) else {
            panic_with_error!(&env, Error::NoRecoveryAnnounced)
        };
        if env.ledger().timestamp() < plan.not_before {
            panic_with_error!(&env, Error::RecoveryTooEarly);
        }
        let version = current(&env);
        let digest = rotation_digest(&env, version, &plan.keys, plan.threshold, 0, expiry);
        require_all(&env, &plan.keys, &digest, &acceptances);
        env.storage().instance().remove(&Key::Recovery);
        retire(&env, version, load(&env, version), 0);
        install(&env, version + 1, plan.keys, plan.threshold, 0);
        version + 1
    }
}

fn config(env: &Env) -> Config {
    env.storage()
        .instance()
        .get(&Key::Config)
        .expect("set by the constructor")
}

fn current(env: &Env) -> u32 {
    env.storage()
        .instance()
        .get(&Key::Current)
        .expect("set by the constructor")
}

/// Load a set that may still attest: the current one, or its direct predecessor while the
/// overlap lasts. Anything older is dead whatever its window said, so an emergency rotation
/// cannot leave a set from two rotations ago alive.
fn load(env: &Env, version: u32) -> GuardianSet {
    let set: GuardianSet = match env.storage().persistent().get(&Key::Set(version)) {
        Some(set) => set,
        None => panic_with_error!(env, Error::UnknownSet),
    };
    if version + 1 < current(env) || env.ledger().timestamp() > set.valid_until {
        panic_with_error!(env, Error::SetExpired);
    }
    set
}

fn check_window(env: &Env, expiry: u64) {
    let now = env.ledger().timestamp();
    if now > expiry {
        panic_with_error!(env, Error::AttestationExpired);
    }
    if expiry - now > config(env).max_validity {
        panic_with_error!(env, Error::ExpiryTooFar);
    }
}

/// Exactly `threshold` valid signatures, so the cost is fixed and every named signer signed.
fn verify(env: &Env, set: &GuardianSet, digest: &BytesN<32>, quorum: &Quorum) {
    if quorum.signers.count_ones() != set.threshold || quorum.signatures.len() != set.threshold {
        panic_with_error!(env, Error::WrongSignatureCount);
    }
    if quorum.signers & set.revoked != 0 {
        panic_with_error!(env, Error::RevokedSigner);
    }
    let message = ed25519_message(env, digest).into();
    let mut bits = quorum.signers;
    for signature in quorum.signatures.iter() {
        let index = bits.trailing_zeros();
        bits &= bits - 1;
        match set.keys.get(index) {
            Some(key) => env.crypto().ed25519_verify(&key, &message, &signature),
            None => panic_with_error!(env, Error::UnknownSigner),
        }
    }
}

fn require_all(
    env: &Env,
    keys: &Vec<BytesN<32>>,
    digest: &BytesN<32>,
    signatures: &Vec<BytesN<64>>,
) {
    if signatures.len() != keys.len() {
        panic_with_error!(env, Error::WrongSignatureCount);
    }
    let message = ed25519_message(env, digest).into();
    for (key, signature) in keys.iter().zip(signatures.iter()) {
        env.crypto().ed25519_verify(&key, &message, &signature);
    }
}

fn check_set(env: &Env, keys: &Vec<BytesN<32>>, threshold: u32) {
    let n = keys.len();
    if n > MAX_GUARDIANS {
        panic_with_error!(env, Error::TooManyGuardians);
    }
    // A strict majority: two quorums always share a guardian.
    if threshold > n || threshold <= n / 2 {
        panic_with_error!(env, Error::InvalidThreshold);
    }
    let store = env.storage().persistent();
    let mut previous: Option<BytesN<32>> = None;
    for key in keys.iter() {
        if previous.is_some_and(|p| p >= key) {
            panic_with_error!(env, Error::KeysNotSorted);
        }
        if store.has(&Key::Revoked(key.clone())) {
            panic_with_error!(env, Error::RevokedKey);
        }
        previous = Some(key);
    }
}

fn install(env: &Env, version: u32, keys: Vec<BytesN<32>>, threshold: u32, approved_by: u32) {
    check_set(env, &keys, threshold);
    let set = GuardianSet {
        keys: keys.clone(),
        threshold,
        revoked: 0,
        valid_until: u64::MAX,
    };
    env.storage().persistent().set(&Key::Set(version), &set);
    env.storage().instance().set(&Key::Current, &version);
    Rotated {
        version,
        signers: approved_by,
        threshold,
        keys,
    }
    .publish(env);
}

fn retire(env: &Env, version: u32, mut set: GuardianSet, overlap: u64) {
    let now = env.ledger().timestamp();
    // With no overlap the outgoing set must already be dead in this very second.
    set.valid_until = if overlap == 0 {
        now.saturating_sub(1)
    } else {
        now + overlap
    };
    env.storage().persistent().set(&Key::Set(version), &set);
}

/// Marks the key in the current set and in its predecessor, the only two that can attest.
fn revoke_key(env: &Env, key: BytesN<32>) {
    let store = env.storage().persistent();
    let newest = current(env);
    let mut found = false;
    for version in newest.saturating_sub(1).max(1)..=newest {
        let slot = Key::Set(version);
        let mut set: GuardianSet = store.get(&slot).expect("every version was installed");
        if let Some(i) = set.keys.first_index_of(&key) {
            set.revoked |= 1 << i;
            store.set(&slot, &set);
            found = true;
        }
    }
    if !found {
        panic_with_error!(env, Error::NotAGuardian);
    }
    store.set(&Key::Revoked(key.clone()), &());
    GuardianRevoked { key }.publish(env);
}

/// A working quorum proves that there is nothing to recover. Without an announcement this writes
/// nothing, so attestations can run in parallel. It must not depend on the clock: a transaction
/// declares its writes when it is simulated, and time passes before it runs.
fn cancel_recovery(env: &Env) {
    let store = env.storage().instance();
    if store.has(&Key::Recovery) {
        store.remove(&Key::Recovery);
        RecoveryCancelled {}.publish(env);
    }
}
