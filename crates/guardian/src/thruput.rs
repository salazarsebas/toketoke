//! Before the escrow pays for a burn on Thruput. Nothing on Stellar can check that network, so what is read here is what
//! counts. Locks need no guardian: the contract on Thruput checks Stellar itself.

use std::collections::BTreeMap;

use serde::Deserialize;
use toketoke_attestation::{Word, ed25519_message};
use toketoke_chains::{
    stellar::xdr::ScAddress,
    thruput::{Route, burn_id},
};

use crate::{
    Identity, Journal, Policy, Refusal, Role,
    deposit::{PERIOD, Signature},
    journal::Transferred,
    one_time,
    route::{Registry, entry, strong},
    unreachable,
    view::{Burns, Hold},
};

/// How many of the newest burns count as owed while they are unpaid. Each costs a question to every source, so there has to be
/// an end. An unpaid burn that is older is not seen here, and a made-up one could be paid with what is locked for it.
pub const LOOK_BACK: u64 = 32;

/// Most that one key signs out of the escrow, in units of 7 decimals. The published values of the test network: the
/// largest burn, and what the escrow releases in a day.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    pub payout: u64,
    pub payouts_per_day: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            payout: 10_000_000_000,
            payouts_per_day: 400_000_000_000,
        }
    }
}

/// The escrow and the contract on Thruput, as the operator's settings name them.
#[derive(Clone, Debug)]
pub struct Served {
    /// `C...`.
    pub escrow: String,
    /// The same as 32 bytes.
    pub id: Word,
    pub route: Route,
    pub limits: Limits,
}

/// What all sources say is true of a burn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owed {
    pub number: u64,
    pub units: u64,
    pub recipient: ScAddress,
    pub operators: Registry,
    pub cosigners: Registry,
}

/// The burn, the others that are not older than `LOOK_BACK`, and how many tokens there still are.
async fn burn<B: Burns>(
    source: &B,
    served: &Served,
    number: u64,
) -> Result<(u64, ScAddress, BTreeMap<u64, i128>, i128), Refusal> {
    if source.network().await.map_err(unreachable)? != served.route.network {
        return Err(Refusal::WrongThruput);
    }
    if source.escrow().await.map_err(unreachable)? != served.id {
        return Err(Refusal::WrongEscrow);
    }
    let burn = source
        .burned(number)
        .await
        .map_err(unreachable)?
        .ok_or(Refusal::NoBurn)?;
    let max = served.limits.payout;
    let units = u64::try_from(burn.units)
        .ok()
        .filter(|units| *units <= max)
        .ok_or(Refusal::TooManyUnits {
            units: burn.units,
            max,
        })?;
    // Before the supply, or a burn in between would count twice.
    let count = source.burns().await.map_err(unreachable)?;
    let mut others = BTreeMap::new();
    for other in count.saturating_sub(LOOK_BACK)..count {
        if other != number {
            let burn = source.burned(other).await.map_err(unreachable)?;
            others.insert(other, burn.ok_or(Refusal::NoBurn)?.units);
        }
    }
    let supply = source.supply().await.map_err(unreachable)?;
    Ok((units, burn.recipient, others, supply))
}

/// Both registries and the time of the ledger, if the escrow has `needed` and what it owes for `others`.
async fn escrow<H: Hold>(
    hold: &H,
    served: &Served,
    policy: &Policy,
    number: u64,
    others: &BTreeMap<u64, i128>,
    mut needed: i128,
) -> Result<(Registry, Registry, u64), Refusal> {
    let config = hold.config().await.map_err(unreachable)?;
    let route = &served.route;
    if (config.network, config.thruput, config.asset)
        != (route.network, route.bridge, route.asset())
    {
        return Err(Refusal::WrongEscrow);
    }
    let now = hold.now().await.map_err(unreachable)?;
    if now < hold.stops().await.map_err(unreachable)?.releases_until {
        return Err(Refusal::PayoutsStopped);
    }
    let paid = hold.released(&burn_id(number)).await;
    if paid.map_err(unreachable)? {
        return Err(Refusal::BurnPaid);
    }
    for (other, units) in others {
        let paid = hold.released(&burn_id(*other)).await;
        if !paid.map_err(unreachable)? {
            needed = needed.saturating_add((*units).max(0));
        }
    }
    // Every token was locked first, and only a release unlocks. So this can only be short if somebody made tokens that
    // nobody locked XLM for, and then this burn may be one of those.
    if hold.state().await.map_err(unreachable)?.locked < needed {
        return Err(Refusal::NotBacked);
    }
    let registry = async |address: &str, least| {
        let set = hold.current_set(address).await.map_err(unreachable)?;
        let keys = hold.guardian_set(address, set).await.map_err(unreachable)?;
        strong(address, set, keys, least)
    };
    Ok((
        registry(&config.operators, policy.operator_quorum).await?,
        registry(&config.cosigners, policy.cosigner_quorum).await?,
        now,
    ))
}

/// Every source on Thruput and both on Stellar must find that the escrow owes this. Returns the facts and the time of the
/// ledger.
pub async fn owed<H: Hold, B: Burns>(
    holds: &[H; 2],
    sources: &[B],
    served: &Served,
    policy: &Policy,
    number: u64,
) -> Result<(Owed, u64), Refusal> {
    // Thruput first: a token that is counted here was locked before.
    let mut seen: Option<(u64, ScAddress)> = None;
    let mut supply = 0;
    // A source can be a block behind. What any of them knows of counts.
    let mut others = BTreeMap::new();
    for source in sources {
        let (units, recipient, found, tokens) = burn(source, served, number).await?;
        for (other, units) in found {
            let most = others.entry(other).or_insert(units);
            *most = units.max(*most);
        }
        let same = (units, recipient);
        if seen.as_ref().is_some_and(|seen| *seen != same) {
            return Err(Refusal::SourcesDisagree);
        }
        seen = Some(same);
        supply = tokens.max(supply);
    }
    let (units, recipient) = seen.ok_or_else(|| unreachable("no source of Thruput"))?;
    let needed = supply.saturating_add(units.into());
    let (a, b) = tokio::join!(
        escrow(&holds[0], served, policy, number, &others, needed),
        escrow(&holds[1], served, policy, number, &others, needed)
    );
    let ((operators, cosigners, then), (o, c, now)) = (a?, b?);
    if (&operators, &cosigners) != (&o, &c) {
        return Err(Refusal::SourcesDisagree);
    }
    let owed = Owed {
        number,
        units,
        recipient,
        operators,
        cosigners,
    };
    Ok((owed, one_time(then, now)?))
}

/// Writes the journal and then signs for the registry of the key's own role.
pub fn attest(
    identity: &Identity,
    journal: &mut Journal,
    served: &Served,
    owed: &Owed,
    now: u64,
) -> Result<Signature, Refusal> {
    let group = match identity.role {
        Role::Operator => &owed.operators,
        Role::Cosigner => &owed.cosigners,
    };
    let not_mine = Refusal::NotMyKey(identity.role.plural());
    let key = identity.attestation.as_ref().ok_or(not_mine.clone())?;
    let public = key.verifying_key().to_bytes();
    if !group.keys.contains(&public) {
        return Err(not_mine);
    }
    let expiry = (now / PERIOD + 2) * PERIOD;
    let transfer = served
        .route
        .release(
            owed.number,
            owed.units,
            &owed.recipient,
            group.id,
            group.set,
            expiry,
        )
        .map_err(unreachable)?;
    let new = Transferred {
        recipient: owed.recipient.to_string(),
        memo: None,
        units: owed.units,
        at: now,
    };
    journal
        .release(
            &served.escrow,
            &owed.number.to_string(),
            new,
            served.limits.payouts_per_day,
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
