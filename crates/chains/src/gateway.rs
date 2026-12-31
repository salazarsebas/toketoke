//! The contract on Stellar that belongs to a vault: what it stores, what its calls take and what it announces.
//! `contracts/gateway` is the source of these shapes.

use stellar_xdr::ScVal;

use crate::{
    bridge::{Bridge, IssuerState, record},
    scval::{self, Error, FromScVal, Result, field},
    stellar::{
        read::{self, read},
        rpc::{Event, Rpc, Transport},
    },
};

record!(
    /// Amounts are units of the token, times are seconds of the ledger. `G...` and `C...` addresses.
    Config {
        network: [u8; 32],
        vault: [u8; 32],
        asset: [u8; 32],
        last_address: [u8; 32],
        token: String,
        issuer: String,
        operators: String,
        cosigners: String,
        treasury: String,
        council: String,
        watchers: Vec<String>,
        minimum: i128,
        maximum: i128,
        fee_min: i128,
        fee_ppm: i128,
        stop_length: u64,
        stop_pause: u64,
    }
);

impl Config {
    /// Fee for `units`, as the gateway computes it.
    pub fn fee(&self, units: i128) -> i128 {
        self.fee_min
            .max(units.saturating_mul(self.fee_ppm) / 1_000_000)
    }
}

record!(Withdrawal {
    owner: String,
    units: i128,
    fee: i128,
    recipient: [u8; 32],
    at: u64,
});

record!(Stops {
    credits: bool,
    withdrawals_until: u64,
    last: Vec<u64>
});

fn list<T: FromScVal>(v: &ScVal) -> Result<Vec<T>> {
    match v {
        ScVal::Vec(Some(items)) => items.iter().map(T::from_scval).collect(),
        _ => Err(Error::Expected("a list")),
    }
}

impl FromScVal for Vec<String> {
    fn from_scval(v: &ScVal) -> Result<Self> {
        list(v)
    }
}

impl FromScVal for Vec<u64> {
    fn from_scval(v: &ScVal) -> Result<Self> {
        list(v)
    }
}

/// The arguments of `credit`. The attestations come from [`crate::bridge::attestation`].
pub fn credit_args(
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

/// The arguments of `withdraw`. `collect` takes none.
pub fn withdraw_args(
    owner: &str,
    salt: &[u8; 32],
    units: i128,
    recipient: &[u8; 32],
) -> Result<Vec<ScVal>> {
    Ok(vec![
        scval::address(owner)?,
        scval::bytes(salt)?,
        scval::i128(units),
        scval::bytes(recipient)?,
    ])
}

/// What a gateway announced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GatewayEvent {
    Credited {
        to: String,
        id: [u8; 32],
        units: i128,
        fee: i128,
    },
    Withdrawn {
        owner: String,
        id: [u8; 32],
    },
    Other(String),
}

pub fn event(e: &Event) -> Result<GatewayEvent> {
    let name = String::from_scval(e.topics.first().ok_or(Error::Expected("a topic"))?)?;
    let topic = e.topics.get(1).ok_or(Error::Expected("a second topic"));
    let v = &e.value;
    Ok(match name.as_str() {
        "credited" => GatewayEvent::Credited {
            to: String::from_scval(topic?)?,
            id: field(v, "id")?,
            units: field(v, "units")?,
            fee: field(v, "fee")?,
        },
        "withdrawn" => GatewayEvent::Withdrawn {
            owner: String::from_scval(topic?)?,
            id: field(v, "id")?,
        },
        _ => GatewayEvent::Other(name),
    })
}

/// Reads a deployed gateway and the issuer next to it.
pub struct Gateway<'a, T> {
    pub rpc: &'a Rpc<T>,
    /// `C...`.
    pub contract: &'a str,
}

impl<T: Transport> Gateway<'_, T> {
    async fn ask<R: FromScVal>(&self, function: &str, args: Vec<ScVal>) -> read::Result<R> {
        let (_, value) = read(self.rpc, self.contract, function, args).await?;
        R::from_scval(&value).map_err(|reason| read::Error::Value {
            function: function.into(),
            reason,
        })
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

    pub async fn stops(&self) -> read::Result<Stops> {
        self.ask("stops", vec![]).await
    }

    pub async fn withdrawal(&self, id: &[u8; 32]) -> read::Result<Option<Withdrawal>> {
        self.of("withdrawal", id).await
    }

    /// Whether the issuer used up the id of this deposit.
    pub async fn credited(&self, id: &[u8; 32]) -> read::Result<bool> {
        self.of("credited", id).await
    }

    pub async fn issuer_state(&self, issuer: &str) -> read::Result<IssuerState> {
        let bridge = Bridge {
            rpc: self.rpc,
            contract: self.contract,
        };
        bridge.issuer_state(issuer).await
    }
}
