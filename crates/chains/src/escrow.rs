//! The contract on Stellar that holds what is used on Thruput: what it stores, what its calls take and what it
//! announces. `contracts/escrow` is the source of these shapes.

use stellar_xdr::ScVal;

use crate::{
    bridge::record,
    gateway::FeePlan,
    scval::{self, Error, FromScVal, Result, field},
    stellar::{
        read::{self, read},
        rpc::{Event, Rpc, Transport},
    },
};

record!(
    /// Amounts are units of the asset, times are seconds of the ledger. `G...` and `C...` addresses.
    Config {
        network: [u8; 32],
        thruput: [u8; 32],
        asset: [u8; 32],
        token: String,
        operators: String,
        cosigners: String,
        treasury: String,
        council: String,
        watchers: Vec<String>,
        minimum: i128,
        maximum: i128,
        ceiling: i128,
        burst: i128,
        per_day: i128,
        fee_ppm: i128,
        fee_ceiling: i128,
        fee_delay: u64,
        stop_length: u64,
        stop_pause: u64,
    }
);

record!(
    /// What belongs to the tokens on Thruput, and what could be released at `at`.
    State {
        locked: i128,
        available: i128,
        at: u64,
    }
);

record!(Lock {
    owner: String,
    units: i128,
    fee: i128,
    recipient: [u8; 32],
    at: u64,
});

record!(Stops {
    locks: bool,
    releases_until: u64,
    last: Vec<u64>
});

/// The arguments of `release`. The attestations come from [`crate::bridge::attestation`].
pub fn release_args(
    id: &[u8; 32],
    to: &str,
    units: i128,
    operators: ScVal,
    cosigners: ScVal,
) -> Result<Vec<ScVal>> {
    Ok(vec![
        scval::bytes(id)?,
        scval::address(to)?,
        scval::i128(units),
        operators,
        cosigners,
    ])
}

/// What an escrow announced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EscrowEvent {
    Locked { id: [u8; 32] },
    Released { id: [u8; 32], fee: i128 },
    Other(String),
}

pub fn event(e: &Event) -> Result<EscrowEvent> {
    let name = String::from_scval(e.topics.first().ok_or(Error::Expected("a topic"))?)?;
    let v = &e.value;
    Ok(match name.as_str() {
        "locked" => EscrowEvent::Locked {
            id: field(v, "id")?,
        },
        "released" => EscrowEvent::Released {
            id: field(v, "id")?,
            fee: field(v, "fee")?,
        },
        _ => EscrowEvent::Other(name),
    })
}

/// Reads a deployed escrow.
pub struct Escrow<'a, T> {
    pub rpc: &'a Rpc<T>,
    /// `C...`.
    pub contract: &'a str,
}

impl<T: Transport> Escrow<'_, T> {
    async fn ask<R: FromScVal>(&self, function: &str, args: Vec<ScVal>) -> read::Result<R> {
        self.at(function, args).await.map(|(_, value)| value)
    }

    /// The answer and the ledger it is from.
    async fn at<R: FromScVal>(&self, function: &str, args: Vec<ScVal>) -> read::Result<(u32, R)> {
        let (ledger, value) = read(self.rpc, self.contract, function, args).await?;
        let value = R::from_scval(&value).map_err(|reason| read::Error::Value {
            function: function.into(),
            reason,
        })?;
        Ok((ledger, value))
    }

    async fn of<R: FromScVal>(&self, function: &str, id: &[u8; 32]) -> read::Result<R> {
        let id = scval::bytes(id).map_err(|reason| read::Error::Value {
            function: function.into(),
            reason,
        })?;
        self.ask(function, vec![id]).await
    }

    pub async fn config(&self) -> read::Result<Config> {
        self.ask("config", vec![]).await
    }

    /// Also gives the ledger.
    pub async fn state(&self) -> read::Result<(u32, State)> {
        self.at("state", vec![]).await
    }

    /// What could be released now.
    pub async fn available(&self) -> read::Result<i128> {
        self.ask("available", vec![]).await
    }

    /// The smallest fees now, and which come next and when.
    pub async fn fees(&self) -> read::Result<FeePlan> {
        self.ask("fees", vec![]).await
    }

    pub async fn stops(&self) -> read::Result<Stops> {
        self.ask("stops", vec![]).await
    }

    pub async fn locked(&self, id: &[u8; 32]) -> read::Result<Option<Lock>> {
        self.of("locked", id).await
    }

    /// Whether the burn with this id was paid.
    pub async fn released(&self, id: &[u8; 32]) -> read::Result<bool> {
        self.of("released", id).await
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn announced(name: &str, value: ScVal) -> Event {
        Event {
            ledger: 1,
            id: String::new(),
            contract: String::new(),
            topics: vec![scval::symbol(name).unwrap()],
            value,
            tx_hash: String::new(),
        }
    }

    #[test]
    fn what_an_escrow_announces() {
        let id = ("id", scval::bytes(&[7; 32]).unwrap());
        let lock = scval::structure(vec![id.clone()]).unwrap();
        assert_eq!(
            event(&announced("locked", lock.clone())).unwrap(),
            EscrowEvent::Locked { id: [7; 32] }
        );
        let paid = scval::structure(vec![id, ("fee", scval::i128(9))]).unwrap();
        assert_eq!(
            event(&announced("released", paid)).unwrap(),
            EscrowEvent::Released {
                id: [7; 32],
                fee: 9
            }
        );
        assert_eq!(
            event(&announced("fees_set", ScVal::Void)).unwrap(),
            EscrowEvent::Other("fees_set".into())
        );
        assert!(event(&announced("released", lock)).is_err());
    }
}
