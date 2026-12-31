//! Before a deposit is attested.

use toketoke_attestation::{Action, SourceEvent, Transfer, Word, asset_id, ed25519_message};
use toketoke_bitcoin::{
    hash::{Native, Sha256},
    script::{self, Group, Locks, Party},
};
use toketoke_chains::{
    bridge::{SATS_PER_UNIT, Terms, Vault},
    btc::{
        self,
        bitcoin::{OutPoint, ScriptBuf, constants::COINBASE_MATURITY, hashes::Hash},
    },
    scval,
    stellar::{
        Network,
        xdr::{Limits, ScAddress, WriteXdr},
    },
};

use crate::{
    Identity, Journal, Ledger, Policy, Refusal, clock, depth, journal::Attested, journal::Entry,
    transaction, unreachable,
};

/// Attestations made in the same half day are identical, and last 12 to 24 hours.
pub const PERIOD: u64 = 43_200;

/// Which bridge this guardian serves.
#[derive(Clone, Debug)]
pub struct Home {
    /// `C...`.
    pub bridge: String,
    pub stellar: Network,
    /// Hash of the genesis block of the Bitcoin network, in the byte order of a header.
    pub bitcoin: Word,
    /// The scriptPubKeys of the vaults this operator has compared, the oldest first. No other vault gets or keeps coins,
    /// and none goes from a newer one to an older one.
    pub vaults: Vec<[u8; 34]>,
}

/// What one pair of sources says is true of a deposit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub outpoint: OutPoint,
    pub sats: u64,
    pub recipient: String,
    pub emitter: Word,
    pub registry: String,
    pub guardian_set: u32,
    pub guardian_keys: Vec<[u8; 32]>,
    pub vault_operators: Vec<u8>,
}

/// A signature of one operator, ready to hand in.
#[derive(Clone, Debug)]
pub struct Signature {
    pub guardian_set: u32,
    pub expiry: u64,
    pub key: [u8; 32],
    pub signature: [u8; 64],
}

fn party(address: &str) -> Result<Party, Refusal> {
    match scval::parse_address(address).map_err(|_| Refusal::WrongScript)? {
        ScAddress::Account(a) => {
            let toketoke_chains::stellar::xdr::PublicKey::PublicKeyTypeEd25519(k) = a.0;
            Ok(Party::Account(k.0))
        }
        ScAddress::Contract(c) => Ok(Party::Contract(c.0.0)),
        _ => Err(Refusal::WrongScript),
    }
}

/// The two locks of a vault, checked against what this operator accepts.
pub(crate) fn locks<'a>(
    vault: &'a Vault,
    policy: &Policy,
    version: u32,
) -> Result<Locks<'a>, Refusal> {
    let k = &vault.keys;
    let sound = |need: u32, keys: &[u8], least: u32| {
        need >= least
            && keys.len().is_multiple_of(33)
            && usize::try_from(need).is_ok_and(|n| n <= keys.len() / 33)
    };
    let strong = sound(k.quorum, &k.operators, policy.operator_quorum)
        && sound(k.cosign, &k.cosigners, policy.cosigner_quorum)
        && k.operators.len() + k.cosigners.len() + k.recovery.len() <= 20 * 33;
    match strong {
        true => Ok(Locks {
            operators: Group {
                need: k.quorum,
                keys: &k.operators,
            },
            cosigners: Group {
                need: k.cosign,
                keys: &k.cosigners,
            },
        }),
        false => Err(Refusal::WeakVault(version)),
    }
}

/// The witness script of a vault: one the operator named, and the one behind the address the bridge pays.
pub(crate) fn vault_script(
    home: &Home,
    policy: &Policy,
    vault: &Vault,
    version: u32,
) -> Result<ScriptBuf, Refusal> {
    let locks = locks(vault, policy, version)?;
    let recovery = Group {
        need: vault.keys.recover,
        keys: &vault.keys.recovery,
    };
    let script = script::vault_script(&locks, &recovery, policy.recover_after);
    let script = ScriptBuf::from_bytes(script.as_slice().to_vec());
    if script.to_p2wsh().as_bytes() != vault.script_pubkey {
        return Err(Refusal::WrongCoin);
    }
    match home.vaults.contains(&vault.script_pubkey) {
        true => Ok(script),
        false => Err(Refusal::UnknownVault(version)),
    }
}

/// The witness script of the deposit address for `terms`, built here.
pub fn witness_script(
    home: &Home,
    policy: &Policy,
    vault: &Vault,
    terms: &Terms,
) -> Result<ScriptBuf, Refusal> {
    let commit = script::deposit_commit(
        &Native,
        &home.stellar.0,
        terms.salt,
        &party(&home.bridge)?,
        &party(&terms.to)?,
    );
    let locks = locks(vault, policy, terms.version)?;
    let script = script::deposit_script(&locks, &commit, &terms.refund, policy.refund_after);
    Ok(ScriptBuf::from_bytes(script.as_slice().to_vec()))
}

pub(crate) fn outpoint_bytes(at: &OutPoint) -> [u8; 36] {
    let mut bytes = [0; 36];
    bytes[..32].copy_from_slice(&at.txid.to_byte_array());
    bytes[32..].copy_from_slice(&at.vout.to_le_bytes());
    bytes
}

/// Reads one pair of sources. Everything that drifts from moment to moment is checked here and left out of the facts.
pub async fn facts<L: Ledger, B: btc::Chain>(
    ledger: &L,
    bitcoin: &B,
    home: &Home,
    policy: &Policy,
    at: OutPoint,
    terms: &Terms,
) -> Result<Facts, Refusal> {
    let config = ledger.config().await.map_err(unreachable)?;
    if config.bitcoin_network != home.bitcoin {
        return Err(Refusal::WrongNetwork);
    }
    if ledger.stops().await.map_err(unreachable)?.credits {
        return Err(Refusal::CreditsStopped);
    }
    let books = ledger.books().await.map_err(unreachable)?;
    if books.stolen {
        return Err(Refusal::VaultLost);
    }
    let issued = ledger
        .issuer(&config.issuer)
        .await
        .map_err(unreachable)?
        .issued;
    if books.surplus() < 0
        || issued.saturating_mul(i128::from(SATS_PER_UNIT)) > i128::from(books.issued)
    {
        return Err(Refusal::BooksShort);
    }

    let vault = ledger.vault(terms.version).await.map_err(unreachable)?;
    vault_script(home, policy, &vault, terms.version)?;
    let expected = witness_script(home, policy, &vault, terms)?.to_p2wsh();
    let tx = transaction(bitcoin, &at.txid).await?;
    let output = usize::try_from(at.vout).ok().and_then(|v| tx.output.get(v));
    let output = output
        .filter(|o| o.script_pubkey == expected)
        .ok_or(Refusal::WrongScript)?;
    let sats = output.value.to_sat();
    if sats < policy.min_sats {
        return Err(Refusal::TooSmall {
            sats,
            min: policy.min_sats,
        });
    }
    if sats > policy.max_transfer_sats {
        return Err(Refusal::TooLarge {
            sats,
            max: policy.max_transfer_sats,
        });
    }
    let have = depth(bitcoin, &at.txid).await?;
    // Bitcoin lets nobody spend a block reward earlier, and a payout that needs the coin would wait for it.
    let need = match tx.is_coinbase() {
        true => policy.confirmations.max(COINBASE_MATURITY),
        false => policy.confirmations,
    };
    if have < need {
        return Err(Refusal::Unconfirmed { have, need });
    }
    if have > policy.fresh {
        return Err(Refusal::TooOld {
            age: have,
            max: policy.fresh,
        });
    }
    if ledger
        .coin(&outpoint_bytes(&at))
        .await
        .map_err(unreachable)?
        .is_some()
    {
        return Err(Refusal::AlreadyKnown);
    }
    if !bitcoin.is_unspent(&at).await.map_err(unreachable)? {
        return Err(Refusal::Spent);
    }

    let guardian_set = ledger
        .current_set(&config.registry)
        .await
        .map_err(unreachable)?;
    let set = ledger
        .guardian_set(&config.registry, guardian_set)
        .await
        .map_err(unreachable)?;
    Ok(Facts {
        outpoint: at,
        sats,
        recipient: terms.to.clone(),
        emitter: Native.sha256(expected.as_bytes()),
        registry: config.registry,
        guardian_set,
        guardian_keys: set.keys,
        vault_operators: vault.keys.operators,
    })
}

/// The message about these facts. `now` is the time of the ledger.
pub fn transfer(home: &Home, facts: &Facts, now: u64) -> Result<Transfer, Refusal> {
    let recipient = scval::parse_address(&facts.recipient)
        .ok()
        .and_then(|a| a.to_xdr(Limits::none()).ok())
        .ok_or(Refusal::WrongScript)?;
    let registry = scval::parse_address(&facts.registry)
        .ok()
        .and_then(|a| match a {
            ScAddress::Contract(c) => Some(c.0.0),
            _ => None,
        });
    let mut amount = [0; 32];
    amount[24..].copy_from_slice(&facts.sats.to_be_bytes());
    Ok(Transfer {
        action: Action::Mint,
        source: SourceEvent {
            network: home.bitcoin,
            emitter: facts.emitter,
            id: facts.outpoint.txid.to_byte_array(),
            index: facts.outpoint.vout,
        },
        destination_network: home.stellar.0,
        // The guardian registry checks the signatures, so it is the destination they name.
        destination_contract: registry
            .ok_or_else(|| unreachable("the registry is not a contract"))?,
        asset: asset_id(home.bitcoin, &[]),
        amount,
        recipient,
        guardian_set: facts.guardian_set,
        expiry: (now / PERIOD + 2) * PERIOD,
    })
}

/// Signs facts that both pairs of sources gave, with one operator's key.
pub fn sign(
    identity: &Identity,
    journal: &mut Journal,
    home: &Home,
    policy: &Policy,
    facts: &Facts,
    now: u64,
) -> Result<Signature, Refusal> {
    let key = identity
        .attestation
        .as_ref()
        .ok_or(Refusal::NotMyKey("operators"))?;
    let public = key.verifying_key().to_bytes();
    if !facts.guardian_keys.contains(&public)
        || !facts
            .vault_operators
            .chunks(33)
            .any(|k| k == identity.bitcoin_public())
    {
        return Err(Refusal::NotMyKey("operators"));
    }
    let transfer = transfer(home, facts, now)?;
    let entry = Attested {
        recipient: facts.recipient.clone(),
        sats: facts.sats,
        registry: facts.registry.clone(),
        at: now,
    };
    journal
        .attest(facts.outpoint.to_string(), entry, policy.max_day_sats)
        .map_err(|e| match e {
            Entry::Contradiction => Refusal::Contradiction,
            Entry::OverLimit => Refusal::OverWindow,
            Entry::Io(e) => Refusal::Journal(e.to_string()),
        })?;
    let message = ed25519_message(&transfer.digest());
    let signature = ed25519_dalek::Signer::sign(key, &message).to_bytes();
    Ok(Signature {
        guardian_set: transfer.guardian_set,
        expiry: transfer.expiry,
        key: public,
        signature,
    })
}

/// Both pairs of sources must see the deposit and say the same. Returns the facts and the time of the ledger.
pub async fn agreed<L: Ledger, B: btc::Chain>(
    ledgers: &[L; 2],
    bitcoins: &[B; 2],
    home: &Home,
    policy: &Policy,
    at: OutPoint,
    terms: &Terms,
) -> Result<(Facts, u64), Refusal> {
    let (a, b) = tokio::join!(
        facts(&ledgers[0], &bitcoins[0], home, policy, at, terms),
        facts(&ledgers[1], &bitcoins[1], home, policy, at, terms)
    );
    let (a, b) = (a?, b?);
    if a != b {
        return Err(Refusal::SourcesDisagree);
    }
    Ok((a, clock(ledgers).await?))
}
