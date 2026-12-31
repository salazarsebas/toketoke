//! Before a payout is signed. The bridge has burned the tokens and recorded the one transaction that may pay. It is
//! built again here, with a library the contract does not use, from the facts behind the record.

use std::collections::BTreeSet;

use toketoke_bitcoin::{payout::MAX_PARTS, script};
use toketoke_chains::{
    bridge::{CoinState, SATS_PER_UNIT, Stage, Status, Vault},
    btc::{
        self,
        bitcoin::{
            Amount, OutPoint, ScriptBuf, Sequence, Transaction, TxIn, TxOut, Txid, Witness,
            absolute::LockTime, hashes::Hash, transaction::Version,
        },
        payout::{ANCHOR, Spend},
    },
};

use crate::{
    Identity, Journal, Ledger, Policy, Refusal, Role, clock,
    deposit::{self, Home, outpoint_bytes},
    journal::{Entry, Payee, Payment, Transactions},
    transaction, unreachable,
};

/// What one pair of sources says about a payout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub transaction: Transaction,
    pub spends: Vec<Spend>,
    /// Withdrawal id and satoshis.
    pub payees: Vec<([u8; 32], u64)>,
    pub operators: Vec<u8>,
    pub cosigners: Vec<u8>,
    /// Returns one deposit, whole, to its depositor.
    pub refund: bool,
}

fn sats(n: i64) -> Result<u64, Refusal> {
    u64::try_from(n).map_err(|_| Refusal::WrongTransaction)
}

pub async fn plan<L: Ledger, B: btc::Chain>(
    ledger: &L,
    bitcoin: &B,
    home: &Home,
    policy: &Policy,
    txid: Txid,
    now: u64,
) -> Result<Plan, Refusal> {
    let id = txid.to_byte_array();
    let config = ledger.config().await.map_err(unreachable)?;
    if config.bitcoin_network != home.bitcoin {
        return Err(Refusal::WrongNetwork);
    }
    let order = ledger
        .order(&id)
        .await
        .map_err(unreachable)?
        .filter(|o| o.status == Status::Open);
    let order = order.ok_or(Refusal::NoOrder)?;
    // A stop or a shortage holds back what takes coins out. Refunds and sweeps have to go on.
    if order.payees > 0 && !order.refund {
        if now < ledger.stops().await.map_err(unreachable)?.payouts_until {
            return Err(Refusal::PayoutsStopped);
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
    }
    // The record gives the coins. Everything else it says is checked against them.
    let recorded = btc::proof::parse_tx(&order.raw).map_err(|_| Refusal::WrongTransaction)?;

    // Before anything is built from numbers that a source gave.
    let size = [order.payees, order.parts]
        .iter()
        .fold(recorded.input.len() as u64, |n, &m| n + u64::from(m));
    if size > MAX_PARTS as u64 {
        return Err(Refusal::TooMany);
    }
    let withdrawals = order.ids().ok_or(Refusal::WrongPayee)?;
    let mut payees = Vec::new();
    let mut outputs = Vec::new();
    let mut seen = BTreeSet::new();
    for withdrawal in withdrawals {
        let w = ledger
            .withdrawal(withdrawal)
            .await
            .map_err(unreachable)?
            .ok_or(Refusal::WrongPayee)?;
        if !seen.insert(*withdrawal) || w.stage != Stage::Approved || w.order != Some(id) {
            return Err(Refusal::WrongPayee);
        }
        let amount = sats(w.sats)?;
        if order.refund {
            if w.units != 0 || w.fee != 0 {
                return Err(Refusal::WrongPayee);
            }
        } else if w.units != 0 || w.fee != 0 {
            // The tokens taken, less the fee, are what is paid.
            if w.units <= 0
                || w.units
                    .checked_sub(w.fee)
                    .and_then(|u| u.checked_mul(SATS_PER_UNIT))
                    != Some(w.sats)
            {
                return Err(Refusal::WrongPayee);
            }
            let most = policy
                .fee_min_units
                .max(w.units.saturating_mul(policy.fee_ppm) / 1_000_000);
            if w.fee > most {
                return Err(Refusal::FeeTooHigh);
            }
        }
        // No tokens and no fee is a refund that lost its coin and is paid from others. It takes from the reserve, so
        // the limits of a payout hold for it.
        if !order.refund {
            if amount > policy.max_transfer_sats {
                return Err(Refusal::TooLarge {
                    sats: amount,
                    max: policy.max_transfer_sats,
                });
            }
            let free = w.at.saturating_add(policy.large_delay);
            if amount >= policy.large_sats && now < free {
                return Err(Refusal::HeldUntil(free));
            }
        }
        payees.push((*withdrawal, amount));
        outputs.push(TxOut {
            value: Amount::from_sat(amount),
            script_pubkey: ScriptBuf::from_bytes(w.script),
        });
    }

    let vault = ledger.vault(order.version).await.map_err(unreachable)?;
    let script = deposit::vault_script(home, policy, &vault, order.version)?;
    let mut spends = Vec::new();
    let mut total: u64 = 0;
    for input in &recorded.input {
        let at = input.previous_output;
        let coin = ledger
            .coin(&outpoint_bytes(&at))
            .await
            .map_err(unreachable)?;
        let coin = coin
            .filter(|c| {
                c.state == CoinState::Reserved && c.order == Some(id) && c.version == order.version
            })
            .ok_or(Refusal::NotReserved)?;
        let (witness_script, terms) = match coin.deposit {
            true => {
                let terms = ledger
                    .terms(&outpoint_bytes(&at))
                    .await
                    .map_err(unreachable)?
                    .filter(|t| t.version == coin.version)
                    .ok_or(Refusal::WrongCoin)?;
                (
                    deposit::witness_script(home, policy, &vault, &terms)?,
                    Some(terms),
                )
            }
            false => (script.clone(), None),
        };
        let previous = transaction(bitcoin, &at.txid).await?;
        let output = usize::try_from(at.vout)
            .ok()
            .and_then(|v| previous.output.get(v));
        let value = sats(coin.sats)?;
        if !output.is_some_and(|o| {
            o.value.to_sat() == value && o.script_pubkey == witness_script.to_p2wsh()
        }) {
            return Err(Refusal::WrongCoin);
        }
        let have = crate::depth(bitcoin, &at.txid).await?;
        if have < policy.confirmations {
            return Err(Refusal::Unconfirmed {
                have,
                need: policy.confirmations,
            });
        }
        if order.refund {
            // A refund returns one deposit, whole, to the key its address names.
            let back = terms.map(|t| ScriptBuf::from_bytes(script::p2wpkh(&t.refund).to_vec()));
            let whole = recorded.input.len() == 1
                && outputs.len() == 1
                && outputs[0].value.to_sat() == value
                && Some(&outputs[0].script_pubkey) == back.as_ref();
            if !whole {
                return Err(Refusal::WrongPayee);
            }
        }
        total = total.checked_add(value).ok_or(Refusal::WrongTransaction)?;
        spends.push(Spend {
            witness_script,
            sats: value,
        });
    }

    // Everything that is not paid to a payee goes back to the vault, split evenly.
    let paid: u64 = payees.iter().map(|p| p.1).sum();
    // The window will never have room for it.
    if !order.refund && paid > policy.max_window_sats {
        return Err(Refusal::TooLarge {
            sats: paid,
            max: policy.max_window_sats,
        });
    }
    let back = total.checked_sub(paid).ok_or(Refusal::WrongTransaction)?;
    if order.parts == 0 {
        if back != 0 {
            return Err(Refusal::WrongTransaction);
        }
    } else {
        let to = ledger.vault(order.to).await.map_err(unreachable)?;
        let script_pubkey = deposit::vault_script(home, policy, &to, order.to)?.to_p2wsh();
        // By the operator's own list, because a source could give the versions in another order.
        let place = |v: &Vault| home.vaults.iter().position(|p| *p == v.script_pubkey);
        if place(&to) < place(&vault) {
            return Err(Refusal::OldVault(order.to));
        }
        let each = back / u64::from(order.parts);
        for i in 0..order.parts {
            let value = match i + 1 == order.parts {
                true => back - each * u64::from(i),
                false => each,
            };
            outputs.push(TxOut {
                value: Amount::from_sat(value),
                script_pubkey: script_pubkey.clone(),
            });
        }
    }
    outputs.push(TxOut {
        value: Amount::ZERO,
        script_pubkey: ScriptBuf::from_bytes(ANCHOR.to_vec()),
    });
    let input = recorded.input.iter().map(|i| TxIn {
        previous_output: i.previous_output,
        script_sig: ScriptBuf::new(),
        sequence: Sequence::ENABLE_RBF_NO_LOCKTIME,
        witness: Witness::new(),
    });
    let built = Transaction {
        version: Version(3),
        lock_time: LockTime::ZERO,
        input: input.collect(),
        output: outputs,
    };
    if built.compute_txid() != txid || built.input.is_empty() {
        return Err(Refusal::WrongTransaction);
    }
    Ok(Plan {
        transaction: built,
        spends,
        payees,
        operators: vault.keys.operators,
        cosigners: vault.keys.cosigners,
        refund: order.refund,
    })
}

fn payment(plan: &Plan) -> Payment {
    let (ids, tx) = (plan.payees.iter(), &plan.transaction);
    let payees = ids.zip(&tx.output).map(|((id, sats), output)| Payee {
        id: hex::encode(id),
        script: output.script_pubkey.to_hex_string(),
        sats: *sats,
    });
    let inputs = tx.input.iter().map(|i| i.previous_output.to_string());
    Payment {
        payees: payees.collect(),
        inputs: inputs.collect(),
        refund: plan.refund,
    }
}

/// What this key signed before for these withdrawals with none of these coins. Both could confirm, unless the earlier
/// ones are dead.
pub fn earlier(journal: &Journal, plan: &Plan) -> Transactions {
    journal.apart(&payment(plan))
}

/// Which of these transactions are no obstacle. Either the bridge never recorded it, or it can never confirm: the
/// record is lost, Bitcoin does not know the transaction, and one of its coins is gone. All sources have to say so.
pub async fn dead<L: Ledger, B: btc::Chain>(
    ledgers: &[L; 2],
    bitcoins: &[B; 2],
    earlier: &Transactions,
) -> BTreeSet<String> {
    let mut dead = BTreeSet::new();
    for (txid, coins) in earlier {
        let (a, b) = tokio::join!(
            is_dead(&ledgers[0], &bitcoins[0], txid, coins),
            is_dead(&ledgers[1], &bitcoins[1], txid, coins)
        );
        if a == Some(true) && b == Some(true) {
            dead.insert(txid.clone());
        }
    }
    dead
}

/// `None` if a source did not answer.
async fn is_dead<L: Ledger, B: btc::Chain>(
    ledger: &L,
    bitcoin: &B,
    txid: &str,
    coins: &BTreeSet<String>,
) -> Option<bool> {
    let txid: Txid = txid.parse().ok()?;
    let Some(order) = ledger.order(&txid.to_byte_array()).await.ok()? else {
        // This key signed it while both Stellar sources lied. Its coins may never move, and somebody's real payout must
        // not wait for that. If they are lying now, they could just as well name a withdrawal with a new id.
        return Some(true);
    };
    if order.status != Status::Lost || bitcoin.tx_height(&txid).await.ok()?.is_some() {
        return Some(false);
    }
    for coin in coins {
        let coin: OutPoint = coin.parse().ok()?;
        let gone = match bitcoin.tx_height(&coin.txid).await.ok()? {
            // It had confirmations when it was signed for, and its block has been replaced since.
            None => true,
            Some(None) => false,
            Some(Some(_)) => bitcoin.is_spent_in_block(&coin).await.ok()?,
        };
        if gone {
            return Some(true);
        }
    }
    Some(false)
}

/// Signs a plan that both pairs of sources gave: one signature per input, DER with the sighash byte. `dead` is what
/// [`dead`] says about [`earlier`].
pub fn sign(
    identity: &Identity,
    journal: &mut Journal,
    policy: &Policy,
    plan: &Plan,
    now: u64,
    dead: &BTreeSet<String>,
) -> Result<Vec<Vec<u8>>, Refusal> {
    let group = match identity.role {
        Role::Operator => &plan.operators,
        Role::Cosigner => &plan.cosigners,
    };
    if !group.chunks(33).any(|k| k == identity.bitcoin_public()) {
        return Err(Refusal::NotMyKey(identity.role.plural()));
    }
    journal
        .pay(
            plan.transaction.compute_txid().to_string(),
            payment(plan),
            dead,
            now,
            policy,
        )
        .map_err(|e| match e {
            Entry::Contradiction => Refusal::Contradiction,
            Entry::OverLimit => Refusal::OverWindow,
            Entry::Io(e) => Refusal::Journal(e.to_string()),
        })?;
    btc::payout::sign(&plan.transaction, &plan.spends, &identity.bitcoin)
        .map_err(|_| Refusal::WrongTransaction)
}

/// Both pairs of sources must build the same. Returns the plan and the time of the ledger.
pub async fn agreed<L: Ledger, B: btc::Chain>(
    ledgers: &[L; 2],
    bitcoins: &[B; 2],
    home: &Home,
    policy: &Policy,
    txid: Txid,
) -> Result<(Plan, u64), Refusal> {
    let now = clock(ledgers).await?;
    let (a, b) = tokio::join!(
        plan(&ledgers[0], &bitcoins[0], home, policy, txid, now),
        plan(&ledgers[1], &bitcoins[1], home, policy, txid, now)
    );
    let (a, b) = (a?, b?);
    if a != b {
        return Err(Refusal::SourcesDisagree);
    }
    Ok((a, now))
}
