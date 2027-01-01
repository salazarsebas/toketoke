//! Vaults on networks with accounts: before a deposit is attested and before a release is signed. Unlike for Bitcoin,
//! nothing on Stellar checks the other network, so what is read here from two servers of it is what counts.

use serde::Deserialize;
use toketoke_attestation::{Word, ed25519_message};
use toketoke_bitcoin::script::Party;
use toketoke_chains::{
    bridge::GuardianSet,
    btc::bitcoin::secp256k1::SecretKey,
    scval,
    stellar::xdr::{Limits as XdrLimits, ScAddress, WriteXdr},
    vault::{self, Deposit, Guardian, Guardians, Kind, Release, Route, Vault, refundable},
};

use crate::{
    Gate, Identity, Journal, Policy, Refusal, Role,
    deposit::{PERIOD, Signature, party},
    journal::{Entry, Transferred},
    one_time, unreachable,
};

/// Orders to a vault that were signed in the same half hour are identical, and last 60 to 90 minutes.
const ORDER_PERIOD: u64 = 1_800;

/// Most that one key signs for one vault, in units of the token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub deposit: u64,
    pub deposits_per_day: u64,
    pub payout: u64,
    pub payouts_per_day: u64,
}

/// What an operator changes of the published values.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Overrides {
    pub deposit: Option<u64>,
    pub deposits_per_day: Option<u64>,
    pub payout: Option<u64>,
    pub payouts_per_day: Option<u64>,
}

impl Limits {
    /// The values of the test deployment: the largest deposit of the vault and what it pays in a day.
    pub fn new(kind: Kind, changed: Overrides) -> Self {
        let (single, day) = match kind {
            Kind::Ethereum => (2_500_000, 100_000_000),
            Kind::Solana => (125_000_000, 5_000_000_000),
            Kind::Starknet => (250_000_000_000, 10_000_000_000_000),
        };
        Limits {
            deposit: changed.deposit.unwrap_or(single),
            deposits_per_day: changed.deposits_per_day.unwrap_or(day),
            payout: changed.payout.unwrap_or(single),
            payouts_per_day: changed.payouts_per_day.unwrap_or(day),
        }
    }
}

/// A vault and its gateway, as the operator's settings name them.
#[derive(Clone, Debug)]
pub struct Served {
    /// `C...`, the same contract as `route.gateway`.
    pub gateway: String,
    pub route: Route,
    pub limits: Limits,
    /// Hash of the groups that this operator has compared. A sign of life names the groups of the vault again, and two
    /// servers that lie together could otherwise have the guardians name somebody else's. Only one, because groups that
    /// were replaced may be stolen.
    pub groups: Option<Word>,
    /// Hashes of groups that the recovery holders may name, because this operator knows why.
    pub recovery: Vec<Word>,
}

/// A guardian registry of the gateway and its current set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registry {
    pub id: Word,
    pub set: u32,
    pub keys: Vec<[u8; 32]>,
}

/// What the server says that a deposit address stands for.
#[derive(Clone, Copy, Debug)]
pub struct Terms<'a> {
    /// `G...` or `C...`.
    pub to: &'a str,
    pub salt: u32,
    pub memo: Option<u64>,
    /// Who can take the coins back, on the vault's network.
    pub refund: Word,
}

impl Terms<'_> {
    /// The commit that follows from them.
    fn commit(&self, route: &Route) -> Result<Word, Refusal> {
        let to = party(self.to).map_err(|_| Refusal::WrongRecipient)?;
        // The gateway credits no contract with a memo, so these coins could only go back.
        if self.memo.is_some() && matches!(to, Party::Contract(_)) {
            return Err(Refusal::MemoNotAllowed);
        }
        let inner = route.inner(self.salt, &to, self.memo);
        Ok(refundable(&inner, &self.refund))
    }
}

/// What one pair of sources says is true of a deposit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credit {
    pub deposit: Deposit,
    /// `G...` or `C...`.
    pub to: String,
    pub memo: Option<u64>,
    pub operators: Registry,
    pub cosigners: Registry,
}

/// The deposit that the server says is to be credited.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    pub id: Word,
    pub tx: &'a str,
    pub terms: Terms<'a>,
}

/// What both pairs of sources say of coins that are to enter a vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sweep {
    pub commit: Word,
    pub guardians: Guardians,
}

/// A release, and who signs for the vault that pays it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Payout {
    pub release: Release,
    pub guardians: Guardians,
}

/// A signature that a vault takes.
#[derive(Clone, Copy, Debug)]
pub struct Signed {
    /// The set number of the vault that it is for.
    pub set: u32,
    pub expiry: u64,
    pub guardian: Guardian,
    pub signature: vault::Signature,
}

/// The gateway has to be the one of the vault that this guardian looks at.
pub(crate) async fn settings<G: Gate, V: Vault + ?Sized>(
    gate: &G,
    vault: &V,
    served: &Served,
) -> Result<toketoke_chains::gateway::Config, Refusal> {
    let route = &served.route;
    if vault.network().await.map_err(unreachable)? != route.network {
        return Err(Refusal::WrongChain);
    }
    let config = gate.config().await.map_err(unreachable)?;
    let ours = config.network == route.network
        && config.vault == route.vault
        && config.asset == route.asset();
    match ours {
        true => Ok(config),
        false => Err(Refusal::WrongGateway),
    }
}

fn contract(address: &str) -> Result<Word, Refusal> {
    match scval::parse_address(address) {
        Ok(ScAddress::Contract(c)) => Ok(c.0.0),
        _ => Err(unreachable("a registry is not a contract")),
    }
}

async fn registry<G: Gate>(gate: &G, address: &str, least: u32) -> Result<Registry, Refusal> {
    let set = gate.current_set(address).await.map_err(unreachable)?;
    let keys = gate.guardian_set(address, set).await.map_err(unreachable)?;
    strong(address, set, keys, least)
}

/// The registry, if it asks for at least so many signatures.
pub(crate) fn strong(
    address: &str,
    set: u32,
    keys: GuardianSet,
    least: u32,
) -> Result<Registry, Refusal> {
    if keys.threshold < least {
        return Err(Refusal::WeakRegistry);
    }
    Ok(Registry {
        id: contract(address)?,
        set,
        keys: keys.keys,
    })
}

async fn credit_facts<G: Gate, V: Vault + ?Sized>(
    gate: &G,
    vault: &V,
    served: &Served,
    policy: &Policy,
    wanted: Wanted<'_>,
) -> Result<(Credit, u64), Refusal> {
    let config = settings(gate, vault, served).await?;
    if gate.stops().await.map_err(unreachable)?.credits {
        return Err(Refusal::CreditsStopped);
    }
    let deposit = vault
        .deposit(&wanted.id, wanted.tx)
        .await
        .map_err(unreachable)?
        .filter(|d| d.id == wanted.id)
        .ok_or(Refusal::NoDeposit)?;
    if deposit.commit != wanted.terms.commit(&served.route)? {
        return Err(Refusal::WrongRecipient);
    }
    if gate.credited(&wanted.id).await.map_err(unreachable)? {
        return Err(Refusal::Credited);
    }
    if deposit.units > served.limits.deposit {
        return Err(Refusal::TooManyUnits {
            units: deposit.units.into(),
            max: served.limits.deposit,
        });
    }
    let issued = gate.issuer(&config.issuer).await.map_err(unreachable)?;
    let held = vault.held().await.map_err(unreachable)?;
    // The vault holds this deposit already, and pays a withdrawal only after its tokens are burned.
    if issued.issued.saturating_add(deposit.units.into()) > i128::from(held) {
        return Err(Refusal::Uncovered);
    }
    let facts = Credit {
        deposit,
        to: wanted.terms.to.into(),
        memo: wanted.terms.memo,
        operators: registry(gate, &config.operators, policy.operator_quorum).await?,
        cosigners: registry(gate, &config.cosigners, policy.cosigner_quorum).await?,
    };
    Ok((facts, gate.now().await.map_err(unreachable)?))
}

/// Both pairs of sources must see the deposit and say the same. Returns the facts and the time of the ledger.
pub async fn credit<G: Gate, V: Vault + ?Sized>(
    gates: &[G; 2],
    vaults: [&V; 2],
    served: &Served,
    policy: &Policy,
    wanted: Wanted<'_>,
) -> Result<(Credit, u64), Refusal> {
    let (a, b) = tokio::join!(
        credit_facts(&gates[0], vaults[0], served, policy, wanted),
        credit_facts(&gates[1], vaults[1], served, policy, wanted)
    );
    let ((a, then), (b, now)) = (a?, b?);
    // The transaction id is how a server writes it and is not part of what is signed.
    let same = |c: &Credit| {
        let d = &c.deposit;
        (d.id, d.commit, d.units)
    };
    if same(&a) != same(&b) || (&a.operators, &a.cosigners) != (&b.operators, &b.cosigners) {
        return Err(Refusal::SourcesDisagree);
    }
    Ok((a, one_time(then, now)?))
}

pub(crate) fn entry(e: Entry) -> Refusal {
    match e {
        Entry::Contradiction => Refusal::Contradiction,
        Entry::OverLimit => Refusal::OverWindow,
        Entry::Io(e) => Refusal::Journal(e.to_string()),
    }
}

/// Signs for the registry of the key's own role.
pub fn attest(
    identity: &Identity,
    journal: &mut Journal,
    served: &Served,
    facts: &Credit,
    now: u64,
) -> Result<Signature, Refusal> {
    let group = match identity.role {
        Role::Operator => &facts.operators,
        Role::Cosigner => &facts.cosigners,
    };
    let not_mine = Refusal::NotMyKey(identity.role.plural());
    let key = identity.attestation.as_ref().ok_or(not_mine.clone())?;
    let public = key.verifying_key().to_bytes();
    if !group.keys.contains(&public) {
        return Err(not_mine);
    }
    let recipient = scval::parse_address(&facts.to)
        .ok()
        .and_then(|a| a.to_xdr(XdrLimits::none()).ok())
        .ok_or(Refusal::WrongRecipient)?;
    let expiry = (now / PERIOD + 2) * PERIOD;
    let transfer = served.route.credit(
        &facts.deposit,
        recipient,
        facts.memo,
        group.id,
        group.set,
        expiry,
    );
    let new = Transferred {
        recipient: facts.to.clone(),
        memo: facts.memo,
        units: facts.deposit.units,
        at: now,
    };
    journal
        .credit(
            &served.gateway,
            &hex::encode(facts.deposit.id),
            new,
            served.limits.deposits_per_day,
        )
        .map_err(entry)?;
    let message = ed25519_message(&transfer.digest());
    Ok(Signature {
        guardian_set: group.set,
        expiry,
        key: public,
        signature: ed25519_dalek::Signer::sign(key, &message).to_bytes(),
    })
}

/// When an order to a vault that is signed now ends.
pub(crate) fn order_expiry(now: u64) -> u64 {
    (now / ORDER_PERIOD + 3) * ORDER_PERIOD
}

/// The key of this identity, if its role's group has it now.
pub(crate) fn member<'a>(
    identity: &'a Identity,
    guardians: &Guardians,
) -> Result<&'a SecretKey, Refusal> {
    let group = match identity.role {
        Role::Operator => &guardians.groups.operators,
        Role::Cosigner => &guardians.groups.cosigners,
    };
    let key = identity.message.as_ref();
    key.filter(|key| group.names.contains(&vault::guardian(key)))
        .ok_or(Refusal::NotMyKey(identity.role.plural()))
}

async fn sweep_facts<G: Gate, V: Vault + ?Sized>(
    gate: &G,
    vault: &V,
    served: &Served,
    commit: Word,
    terms: Terms<'_>,
) -> Result<(Sweep, u64), Refusal> {
    let config = settings(gate, vault, served).await?;
    if gate.stops().await.map_err(unreachable)?.credits {
        return Err(Refusal::CreditsStopped);
    }
    if commit != terms.commit(&served.route)? {
        return Err(Refusal::WrongRecipient);
    }
    // No deposit is attested while the vault holds less than was issued, so until that is over nothing goes in either.
    let issued = gate.issuer(&config.issuer).await.map_err(unreachable)?;
    if issued.issued > i128::from(vault.held().await.map_err(unreachable)?) {
        return Err(Refusal::Uncovered);
    }
    let waiting = vault.waiting(&[commit]).await.map_err(unreachable)?;
    let [units] = waiting[..] else {
        return Err(unreachable("another number of amounts than asked for"));
    };
    if i128::from(units) < config.minimum {
        return Err(Refusal::NothingWaiting {
            units,
            min: config.minimum,
        });
    }
    // The vault splits what is above its maximum. What this key would not attest afterwards it also keeps out, because
    // inside the vault nobody can take it back any more.
    let largest = i128::from(units).min(config.maximum);
    if largest > i128::from(served.limits.deposit) {
        return Err(Refusal::TooManyUnits {
            units: largest,
            max: served.limits.deposit,
        });
    }
    // The gateway credits none of its own contracts.
    let ours = [
        &config.token,
        &config.issuer,
        &config.operators,
        &config.cosigners,
        &served.gateway,
    ];
    let receives = !ours.iter().any(|ours| *ours == terms.to)
        && gate
            .receives(&config.token, terms.to, units.into())
            .await
            .map_err(unreachable)?;
    if !receives {
        return Err(Refusal::CannotReceive);
    }
    let facts = Sweep {
        commit,
        guardians: vault.guardians().await.map_err(unreachable)?,
    };
    Ok((facts, gate.now().await.map_err(unreachable)?))
}

/// Both pairs of sources must find that the coins at the address of `commit` can enter the vault and be credited. Until
/// then whoever sent them can take them back. Returns the facts and the time of the ledger.
pub async fn sweep<G: Gate, V: Vault + ?Sized>(
    gates: &[G; 2],
    vaults: [&V; 2],
    served: &Served,
    commit: Word,
    terms: Terms<'_>,
) -> Result<(Sweep, u64), Refusal> {
    let (a, b) = tokio::join!(
        sweep_facts(&gates[0], vaults[0], served, commit, terms),
        sweep_facts(&gates[1], vaults[1], served, commit, terms)
    );
    agreed(a?, b?)
}

fn agreed<T: PartialEq>((a, then): (T, u64), (b, now): (T, u64)) -> Result<(T, u64), Refusal> {
    match a == b {
        true => Ok((a, one_time(then, now)?)),
        false => Err(Refusal::SourcesDisagree),
    }
}

/// Signs the order to take the coins in. It pays nobody, and the vault keeps what it takes in, so the journal does not
/// need to know.
pub fn sign_sweep(
    identity: &Identity,
    served: &Served,
    facts: &Sweep,
    now: u64,
) -> Result<Signed, Refusal> {
    let key = member(identity, &facts.guardians)?;
    let (set, expiry) = (facts.guardians.set, order_expiry(now));
    let digest = served.route.sweep(facts.commit, set, expiry).digest();
    Ok(Signed {
        set,
        expiry,
        guardian: vault::guardian(key),
        signature: vault::sign(key, &digest),
    })
}

async fn release_facts<G: Gate, V: Vault + ?Sized>(
    gate: &G,
    vault: &V,
    served: &Served,
    id: Word,
) -> Result<(Payout, u64), Refusal> {
    settings(gate, vault, served).await?;
    let record = gate
        .withdrawal(&id)
        .await
        .map_err(unreachable)?
        .ok_or(Refusal::NoWithdrawal)?;
    let now = gate.now().await.map_err(unreachable)?;
    if now < gate.stops().await.map_err(unreachable)?.withdrawals_until {
        return Err(Refusal::PayoutsStopped);
    }
    if vault.released(&id).await.map_err(unreachable)? {
        return Err(Refusal::Released);
    }
    let max = served.limits.payout;
    let units = u64::try_from(record.units)
        .ok()
        .filter(|units| *units <= max)
        .ok_or(Refusal::TooManyUnits {
            units: record.units,
            max,
        })?;
    let release = Release {
        id,
        recipient: record.recipient,
        units,
    };
    let guardians = vault.guardians().await.map_err(unreachable)?;
    Ok((Payout { release, guardians }, now))
}

/// Both pairs of sources must have the same record. Returns what the vault is to pay and the time of the ledger.
pub async fn release<G: Gate, V: Vault + ?Sized>(
    gates: &[G; 2],
    vaults: [&V; 2],
    served: &Served,
    id: Word,
) -> Result<(Payout, u64), Refusal> {
    let (a, b) = tokio::join!(
        release_facts(&gates[0], vaults[0], served, id),
        release_facts(&gates[1], vaults[1], served, id)
    );
    agreed(a?, b?)
}

/// Writes the journal and then signs, for the set that the vault has now.
pub fn sign(
    identity: &Identity,
    journal: &mut Journal,
    served: &Served,
    payout: &Payout,
    now: u64,
) -> Result<Signed, Refusal> {
    let key = member(identity, &payout.guardians)?;
    let release = &payout.release;
    let new = Transferred {
        recipient: hex::encode(release.recipient),
        memo: None,
        units: release.units,
        at: now,
    };
    journal
        .release(
            &served.gateway,
            &hex::encode(release.id),
            new,
            served.limits.payouts_per_day,
        )
        .map_err(entry)?;
    let set = payout.guardians.set;
    let message = served.route.release(release, set);
    Ok(Signed {
        set,
        expiry: message.expiry,
        guardian: vault::guardian(key),
        signature: vault::sign(key, &message.digest()),
    })
}
