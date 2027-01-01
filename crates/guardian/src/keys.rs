//! The keys of a vault: what its guardians sign by themselves to show that they are there, what an operator is warned of,
//! and what people sign by hand to replace them. By hand means at a terminal: the server gets none of it.

use std::fmt::Write;

use serde::Deserialize;
use toketoke_attestation::{Transfer, Word};
use toketoke_chains::{
    btc::bitcoin::secp256k1::SecretKey,
    vault::{self, Call, Group, Groups, Guardian, Keys, Vault, signer},
};

use crate::{
    Gate, Identity, Refusal, one_time,
    route::{Served, Signed, member, order_expiry, settings},
    unreachable,
};

/// Without a sign of the guardians for so long they give one, well before the recovery holders could act.
const SILENCE: u64 = 90 * 86_400;
const DAY: u64 = 86_400;
/// The longest that a vault takes signatures for.
const LONGEST: u64 = 7 * DAY;

/// What both pairs of sources say of the vault's keys, and the time of the ledger.
pub async fn read<G: Gate, V: Vault + ?Sized>(
    gates: &[G; 2],
    vaults: [&V; 2],
    served: &Served,
) -> Result<(Keys, u64), Refusal> {
    let one = async |gate: &G, vault: &V| {
        settings(gate, vault, served).await?;
        let keys = vault.keys().await.map_err(unreachable)?;
        Ok::<_, Refusal>((keys, gate.now().await.map_err(unreachable)?))
    };
    let (a, b) = tokio::join!(one(&gates[0], vaults[0]), one(&gates[1], vaults[1]));
    let ((a, then), (b, now)) = (a?, b?);
    match a == b {
        true => Ok((a, one_time(then, now)?)),
        false => Err(Refusal::SourcesDisagree),
    }
}

fn hash(groups: &Groups) -> Result<Word, Refusal> {
    groups.hash().ok_or(Refusal::BadGroups)
}

/// Signs a proposal of the groups that the vault has already, which nobody has to accept. `None` while there has been a
/// sign of the guardians lately.
pub fn sign_life(
    identity: &Identity,
    served: &Served,
    keys: &Keys,
    now: u64,
) -> Result<Option<Signed>, Refusal> {
    // On a test network `quiet` can be shorter than that.
    if now < keys.active.saturating_add(SILENCE.min(keys.quiet / 2)) {
        return Ok(None);
    }
    let current = hash(&keys.guardians.groups)?;
    if served.groups != Some(current) {
        return Err(Refusal::UnknownGroups(hex::encode(current)));
    }
    if let Some(pending) = &keys.pending {
        let next = hash(&pending.groups)?;
        if pending.recovery && served.recovery.contains(&next) {
            return Err(Refusal::RecoveryExpected(hex::encode(next)));
        }
        // The last sign of life may still be pending.
        if !pending.recovery && next != current {
            return Err(Refusal::ChangePending(hex::encode(next)));
        }
    }
    let key = member(identity, &keys.guardians)?;
    let (set, expiry) = (keys.guardians.set, order_expiry(now));
    let digest = served.route.propose(current, set, expiry).digest();
    Ok(Some(Signed {
        set,
        expiry,
        guardian: vault::guardian(key),
        signature: vault::sign(key, &digest),
    }))
}

/// What the operator has to know about the keys of the vault.
pub fn warnings(served: &Served, keys: &Keys) -> Result<Vec<String>, Refusal> {
    let mut found = Vec::new();
    let current = hash(&keys.guardians.groups)?;
    if served.groups != Some(current) {
        found.push(format!(
            "the groups of the vault are {}, which is not what the settings say. Compare them and put their hash \
             there, or this guardian gives no sign of life",
            hex::encode(current)
        ));
    }
    if let Some(pending) = keys.pending.as_ref().filter(|p| p.recovery) {
        let next = hash(&pending.groups)?;
        if !served.recovery.contains(&next) {
            found.push(format!(
                "WARNING: the recovery holders named the groups {}, which this operator did not expect. They can take \
                 over the vault from {} on. A sweep or a proposal of the guardians stops them",
                hex::encode(next),
                time(pending.since.saturating_add(keys.delay))
            ));
        }
    }
    Ok(found)
}

/// What people sign to replace the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The current guardians name the next groups.
    Propose,
    /// The next guardians take over.
    Accept,
    /// The recovery holders name the next groups.
    Recover,
}

/// Groups as people write them, in any order.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupsFile {
    operators: GroupFile,
    cosigners: GroupFile,
    recovery: GroupFile,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupFile {
    quorum: u8,
    /// 20 bytes each, in hex.
    names: Vec<String>,
}

/// Reads `{"operators": {"quorum": 5, "names": ["<40 hex>", ...]}, "cosigners": {...}, "recovery": {...}}`.
pub fn parse_groups(text: &[u8]) -> Result<Groups, String> {
    let group = |file: GroupFile| {
        let mut names = Vec::new();
        for text in &file.names {
            let mut name: Guardian = [0; 20];
            let digits = text.strip_prefix("0x").unwrap_or(text);
            hex::decode_to_slice(digits, &mut name)
                .map_err(|_| format!("{text:?} is not a name of 20 bytes in hex"))?;
            names.push(name);
        }
        names.sort_unstable();
        Ok::<_, String>(Group {
            names,
            quorum: file.quorum,
        })
    };
    let file: GroupsFile = serde_json::from_slice(text).map_err(|e| e.to_string())?;
    let groups = Groups {
        operators: group(file.operators)?,
        cosigners: group(file.cosigners)?,
        recovery: group(file.recovery)?,
    };
    match groups.hash() {
        Some(_) => Ok(groups),
        None => Err(
            "a vault refuses these groups: a quorum has to be more than half of its group, and nobody is named twice"
                .into(),
        ),
    }
}

/// One step, ready to be shown and signed.
#[derive(Clone, Debug)]
pub struct Order {
    pub step: Step,
    pub groups: Groups,
    pub expiry: u64,
    message: Transfer,
    /// Those whose signatures count.
    signers: Vec<(&'static str, Group)>,
}

impl Order {
    /// Refuses what the vault would refuse. Without an `expiry`, all who sign on the same day get the same one.
    pub fn new(
        step: Step,
        served: &Served,
        keys: &Keys,
        groups: Groups,
        now: u64,
        expiry: Option<u64>,
    ) -> Result<Self, Refusal> {
        let expiry = expiry.unwrap_or((now / DAY + 4) * DAY);
        if expiry <= now || expiry > now.saturating_add(LONGEST) {
            return Err(Refusal::BadExpiry);
        }
        let named = hash(&groups)?;
        let (route, set) = (&served.route, keys.guardians.set);
        let current = &keys.guardians.groups;
        let both = |groups: &Groups| {
            vec![
                ("operators", groups.operators.clone()),
                ("co-signers", groups.cosigners.clone()),
            ]
        };
        let (message, signers, from) = match step {
            Step::Propose => (route.propose(named, set, expiry), both(current), 0),
            Step::Accept => {
                let pending = keys.pending.as_ref().filter(|p| p.groups == groups);
                let pending = pending.ok_or(Refusal::NotPending)?;
                let wait = if pending.recovery { keys.delay } else { 0 };
                let message = route.accept(named, set, expiry);
                (message, both(&groups), pending.since.saturating_add(wait))
            }
            Step::Recover => {
                let holders = vec![("recovery holders", current.recovery.clone())];
                let from = keys.active.saturating_add(keys.quiet);
                (route.recover(named, set, expiry), holders, from)
            }
        };
        if from > expiry {
            return Err(Refusal::TooEarly {
                from,
                until: expiry,
            });
        }
        Ok(Order {
            step,
            groups,
            expiry,
            message,
            signers,
        })
    }

    /// Everything that the signature says, and what it does.
    pub fn show(&self, served: &Served, keys: &Keys) -> String {
        let (what, then) = match self.step {
            Step::Propose => (
                "PROPOSE new groups for a vault, as one of its guardians",
                "The new groups can take over as soon as they accept. This takes the place of whatever is pending.",
            ),
            Step::Accept => (
                "ACCEPT a vault, as one of its next guardians",
                "The groups below take over at once. What the ones before them signed is worth nothing afterwards.",
            ),
            Step::Recover => (
                "RECOVER a vault whose guardians are gone, as one of its recovery holders",
                "The new groups can take over after the delay, unless the guardians give a sign until then.",
            ),
        };
        let mut out = format!("{what}\n\n{then}\n\n");
        let route = &served.route;
        let mut line = |name: &str, value: &dyn std::fmt::Display| {
            let _ = writeln!(out, "{name:<15} {value}");
        };
        line("gateway", &served.gateway);
        line("network", &hex::encode(route.network));
        line("vault", &hex::encode(route.vault));
        line("set now", &keys.guardians.set);
        line("signed for set", &self.message.guardian_set);
        line("last sign", &time(keys.active));
        line(
            "quiet, delay",
            &format!("{} s, {} s", keys.quiet, keys.delay),
        );
        line(
            "good until",
            &format!("{} ({})", time(self.expiry), self.expiry),
        );
        line("groups now", &named(&keys.guardians.groups));
        if let Some(pending) = &keys.pending {
            let by = match pending.recovery {
                true => "recovery holders",
                false => "guardians",
            };
            let since = time(pending.since);
            line(
                "pending",
                &format!("{}, named by the {by} on {since}", named(&pending.groups)),
            );
        }
        line("groups signed", &hex::encode(self.message.source.id));
        line("digest", &hex::encode(self.message.digest()));
        let (old, new) = (&keys.guardians.groups, &self.groups);
        for (name, old, new) in [
            ("operators", &old.operators, &new.operators),
            ("co-signers", &old.cosigners, &new.cosigners),
            ("recovery holders", &old.recovery, &new.recovery),
        ] {
            let _ = writeln!(
                out,
                "\n{name}: {} of {}, now {} of {}",
                new.quorum,
                new.names.len(),
                old.quorum,
                old.names.len()
            );
            for one in &new.names {
                let mark = if old.names.contains(one) { ' ' } else { '+' };
                let _ = writeln!(out, "  {mark} {}", hex::encode(one));
            }
            for one in old.names.iter().filter(|one| !new.names.contains(one)) {
                let _ = writeln!(out, "  - {}", hex::encode(one));
            }
        }
        out
    }

    pub fn sign(&self, key: &SecretKey) -> Result<(Guardian, vault::Signature), Refusal> {
        let name = vault::guardian(key);
        if !self.signers.iter().any(|(_, g)| g.names.contains(&name)) {
            return Err(Refusal::NotMyKey(
                self.signers.first().map_or("signers", |(group, _)| *group),
            ));
        }
        Ok((name, vault::sign(key, &self.message.digest())))
    }

    /// The call that brings the signatures to the vault, once they are enough.
    pub fn call(&self, signatures: Vec<vault::Signature>) -> Result<Call, String> {
        let digest = self.message.digest();
        for (name, group) in &self.signers {
            let signed = group.names.iter().filter(|one| {
                let by = |s| signer(&digest, s).as_ref() == Some(*one);
                signatures.iter().any(by)
            });
            let (signed, quorum) = (signed.count(), usize::from(group.quorum));
            if signed < quorum {
                return Err(format!("{signed} of {quorum} signatures of the {name}"));
            }
        }
        let (groups, expiry) = (self.groups.clone(), self.expiry);
        Ok(match self.step {
            Step::Propose => Call::Propose {
                groups,
                expiry,
                signatures,
            },
            Step::Accept => Call::Accept { expiry, signatures },
            Step::Recover => Call::Recover {
                groups,
                expiry,
                signatures,
            },
        })
    }
}

fn named(groups: &Groups) -> String {
    groups.hash().map(hex::encode).unwrap_or_default()
}

/// Unix seconds as a date and time in UTC.
fn time(seconds: u64) -> String {
    let (days, rest) = (seconds / DAY, seconds % DAY);
    // Days since the first of March of the year 0, where the leap day is the last one of a year.
    let days = days.saturating_add(719_468);
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let (year, month) = match month < 10 {
        true => (era * 400 + year, month + 3),
        false => (era * 400 + year + 1, month - 9),
    };
    let (hours, minutes) = (rest / 3_600, rest / 60 % 60);
    format!("{year}-{month:02}-{date:02} {hours:02}:{minutes:02} UTC")
}

#[cfg(test)]
mod tests {
    use super::time;

    #[test]
    fn writes_times() {
        // From `date -u -r`.
        for (seconds, text) in [
            (0, "1970-01-01 00:00 UTC"),
            (951_782_399, "2000-02-28 23:59 UTC"),
            (951_782_400, "2000-02-29 00:00 UTC"),
            (1_798_761_599, "2026-12-31 23:59 UTC"),
            (1_798_761_600, "2027-01-01 00:00 UTC"),
            (4_107_542_400, "2100-03-01 00:00 UTC"),
        ] {
            assert_eq!(time(seconds), text);
        }
    }
}
