//! Vaults on networks with accounts: before a deposit is attested and before a release is signed. Unlike for Bitcoin,
//! nothing on Stellar checks the other network, so what is read here from two servers of it is what counts.

use serde::Deserialize;
use toketoke_attestation::{Word, ed25519_message};
use toketoke_chains::{
    scval,
    stellar::xdr::{Limits as XdrLimits, ScAddress, WriteXdr},
    vault::{self, Deposit, Guardian, Kind, Release, Route, Vault},
};

use crate::{
    Gate, Identity, Journal, Policy, Refusal, Role,
    deposit::{PERIOD, Signature, party},
    journal::{Entry, Transferred},
    one_time, unreachable,
};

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
}

/// A guardian registry of the gateway and its current set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registry {
    pub id: Word,
    pub set: u32,
    pub keys: Vec<[u8; 32]>,
}

/// What one pair of sources says is true of a deposit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credit {
    pub deposit: Deposit,
    /// `G...` or `C...`.
    pub to: String,
    pub operators: Registry,
    pub cosigners: Registry,
}

/// The deposit that the server says is to be credited.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    pub id: Word,
    pub tx: &'a str,
    pub to: &'a str,
    pub salt: u32,
}

/// The gateway has to be the one of the vault that this guardian looks at.
async fn settings<G: Gate, V: Vault + ?Sized>(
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
    let to = party(wanted.to)?;
    if deposit.commit != served.route.commit(wanted.salt, &to) {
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
        to: wanted.to.into(),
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

fn entry(e: Entry) -> Refusal {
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
    let transfer = served
        .route
        .credit(&facts.deposit, recipient, group.id, group.set, expiry);
    let new = Transferred {
        recipient: facts.to.clone(),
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

async fn release_facts<G: Gate, V: Vault + ?Sized>(
    gate: &G,
    vault: &V,
    served: &Served,
    id: Word,
) -> Result<(Release, u64), Refusal> {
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
    Ok((release, now))
}

/// Both pairs of sources must have the same record. Returns what the vault is to pay and the time of the ledger.
pub async fn release<G: Gate, V: Vault + ?Sized>(
    gates: &[G; 2],
    vaults: [&V; 2],
    served: &Served,
    id: Word,
) -> Result<(Release, u64), Refusal> {
    let (a, b) = tokio::join!(
        release_facts(&gates[0], vaults[0], served, id),
        release_facts(&gates[1], vaults[1], served, id)
    );
    let ((a, then), (b, now)) = (a?, b?);
    if a != b {
        return Err(Refusal::SourcesDisagree);
    }
    Ok((a, one_time(then, now)?))
}

/// Writes the journal and then signs. Returns the key's name in the vault with the signature.
pub fn sign(
    identity: &Identity,
    journal: &mut Journal,
    served: &Served,
    release: &Release,
    now: u64,
) -> Result<(Guardian, vault::Signature), Refusal> {
    let key = identity
        .message
        .as_ref()
        .ok_or(Refusal::NotMyKey(identity.role.plural()))?;
    let new = Transferred {
        recipient: hex::encode(release.recipient),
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
    let digest = served.route.release(release).digest();
    Ok((vault::guardian(key), vault::sign(key, &digest)))
}
