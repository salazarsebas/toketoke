//! The contracts as programs see them: what they store, what their calls take and what they announce.
//! The contract crates are the source of these shapes.

use stellar_xdr::ScVal;

use crate::{
    btc::proof::{BlockSig, Inclusion},
    scval::{self, Error, FromScVal, Result, field},
    stellar::{
        read::{self, read},
        rpc::{Event, Rpc, Transport},
    },
};

/// The token has seven decimals, so its smallest unit is ten satoshis.
pub const SATS_PER_UNIT: i64 = 10;

macro_rules! record {
    ($(#[$meta:meta])* $name:ident { $($field:ident: $type:ty),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $name { $(pub $field: $type),* }

        impl FromScVal for $name {
            fn from_scval(v: &ScVal) -> Result<Self> {
                Ok($name { $($field: field(v, stringify!($field))?),* })
            }
        }
    };
}

pub(crate) use record;

macro_rules! codes {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $code:literal),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($variant),* }

        impl FromScVal for $name {
            fn from_scval(v: &ScVal) -> Result<Self> {
                match u32::from_scval(v)? {
                    $($code => Ok($name::$variant),)*
                    _ => Err(Error::Expected(stringify!($name))),
                }
            }
        }
    };
}

codes!(CoinState { Free = 0, Reserved = 1, Spent = 2, Taken = 3, Missing = 4 });
codes!(Stage { Requested = 0, Approved = 1, Paid = 2, Unpaid = 3, Cancelled = 4 });
codes!(Status { Open = 0, Done = 1, Lost = 2 });

record!(
    /// Amounts are satoshis, times are seconds of the ledger, ages are Bitcoin blocks. `G...` and `C...` addresses.
    Config {
        spv: String,
        token: String,
        issuer: String,
        registry: String,
        treasury: String,
        relayer: String,
        council: String,
        cosigner_council: String,
        bitcoin_network: [u8; 32],
        min_confirmations: u32,
        final_confirmations: u32,
        fresh: u32,
        refund_after: u32,
        recover_after: u32,
        max_lag: u32,
        min_amount: i64,
        min_coin: i64,
        fee_ppm: i64,
        fee_min: i64,
        window_sats: i64,
        window: u64,
        large_sats: i64,
        large_delay: u64,
        patience: u64,
    }
);

impl Config {
    /// Fee for `units` of the token, as the bridge computes it.
    pub fn fee(&self, units: i64) -> i64 {
        self.fee_min
            .max(units.saturating_mul(self.fee_ppm) / 1_000_000)
    }
}

record!(Books {
    reserve: i64,
    issued: i64,
    owed: i64,
    level: i64,
    level_at: u64,
    stolen: bool
});

impl Books {
    /// Coins beyond tokens and open payouts. Negative if something is missing.
    pub fn surplus(&self) -> i64 {
        self.reserve
            .saturating_sub(self.issued)
            .saturating_sub(self.owed)
    }
}

record!(Keys { quorum: u32, operators: Vec<u8>, cosign: u32, cosigners: Vec<u8>, recover: u32, recovery: Vec<u8> });
record!(Vault {
    keys: Keys,
    script_pubkey: [u8; 34],
    witness: u32,
    deposit_witness: u32
});
record!(CoinRecord {
    state: CoinState,
    sats: i64,
    height: u32,
    block: [u8; 32],
    deposit: bool,
    version: u32,
    order: Option<[u8; 32]>,
});
record!(Withdrawal {
    owner: String,
    units: i64,
    fee: i64,
    sats: i64,
    script: Vec<u8>,
    at: u64,
    stage: Stage,
    order: Option<[u8; 32]>,
});
record!(
    /// A Bitcoin transaction the holders of the vault may sign, stored under its id.
    Order {
        status: Status,
        raw: Vec<u8>,
        version: u32,
        to: u32,
        payees: u32,
        parts: u32,
        total: i64,
        pays: i64,
        refund: bool,
        withdrawals: Vec<u8>,
    }
);

impl Order {
    /// What it pays, in the order of the outputs. `None` if there is not one id for each payee.
    pub fn ids(&self) -> Option<&[[u8; 32]]> {
        let (ids, rest) = self.withdrawals.as_chunks::<32>();
        (rest.is_empty() && u32::try_from(ids.len()) == Ok(self.payees)).then_some(ids)
    }
}

record!(Stops {
    credits: bool,
    payouts_until: u64
});
record!(Limits {
    credit: i64,
    payout: i64
});
record!(
    /// What the issuer has created and not destroyed, in units of the token.
    IssuerState {
        issued: i128,
        available: i128,
        at: u64
    }
);
record!(
    /// The light client's best block.
    LightTip {
        height: u32,
        hash: [u8; 32],
        time: u32
    }
);
record!(
    /// One version of the guardian set of the registry.
    GuardianSet { keys: Vec<[u8; 32]>, threshold: u32, revoked: u32, valid_until: u64 }
);

impl FromScVal for Vec<[u8; 32]> {
    fn from_scval(v: &ScVal) -> Result<Self> {
        match v {
            ScVal::Vec(Some(items)) => items.iter().map(<[u8; 32]>::from_scval).collect(),
            _ => Err(Error::Expected("a list")),
        }
    }
}

record!(
    /// What a deposit address stands for: `to` is `G...` or `C...`, `refund` the HASH160 of the key that can take the
    /// deposit back.
    Terms {
        version: u32,
        to: String,
        salt: u32,
        refund: [u8; 20],
    }
);

impl Terms {
    pub fn to_scval(&self) -> Result<ScVal> {
        scval::structure(vec![
            ("version", ScVal::U32(self.version)),
            ("to", scval::address(&self.to)?),
            ("salt", ScVal::U32(self.salt)),
            ("refund", scval::bytes(&self.refund)?),
        ])
    }
}

impl Inclusion {
    /// The `proof` argument of `credit`, `refuse`, `settle` and the other calls that take one.
    pub fn to_scval(&self) -> Result<ScVal> {
        scval::structure(vec![
            ("height", ScVal::U32(self.height)),
            ("header", scval::bytes(&self.header)?),
            ("index", ScVal::U32(self.index)),
            ("siblings", scval::bytes(&self.siblings)?),
        ])
    }
}

impl BlockSig {
    pub fn to_scval(&self) -> Result<ScVal> {
        scval::structure(vec![
            ("coinbase", scval::bytes(&self.coinbase)?),
            ("siblings", scval::bytes(&self.siblings)?),
            ("recovery_id", ScVal::U32(self.recovery_id)),
        ])
    }
}

/// The `attestation` argument of `credit`. `signatures` are (index of the key in the guardian set, signature), from as
/// many guardians as its threshold.
pub fn attestation(
    guardian_set: u32,
    expiry: u64,
    signatures: &[(u32, [u8; 64])],
) -> Result<ScVal> {
    let mut sorted = signatures.to_vec();
    sorted.sort_by_key(|s| s.0);
    let mut signers = 0u32;
    for (index, _) in &sorted {
        signers |= 1u32
            .checked_shl(*index)
            .ok_or(Error::Expected("a key index below 32"))?;
    }
    let signatures = sorted
        .iter()
        .map(|(_, s)| scval::bytes(s))
        .collect::<Result<Vec<_>>>()?;
    let quorum = scval::structure(vec![
        ("signers", ScVal::U32(signers)),
        ("signatures", scval::vec(signatures)?),
    ])?;
    scval::structure(vec![
        ("guardian_set", ScVal::U32(guardian_set)),
        ("expiry", ScVal::U64(expiry)),
        ("quorum", quorum),
    ])
}

/// What the bridge announced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BridgeEvent {
    Credited {
        to: String,
        outpoint: [u8; 36],
        sats: i64,
    },
    Requested {
        owner: String,
        id: [u8; 32],
    },
    Cancelled {
        id: [u8; 32],
    },
    /// A transaction to sign. The ids are in the order of its outputs.
    Recorded {
        txid: [u8; 32],
        withdrawals: Vec<[u8; 32]>,
    },
    Settled {
        txid: [u8; 32],
    },
    Taken {
        outpoint: [u8; 36],
        txid: [u8; 32],
    },
    Other(String),
}

pub fn event(e: &Event) -> Result<BridgeEvent> {
    let name = String::from_scval(e.topics.first().ok_or(Error::Expected("a topic"))?)?;
    let topic = e.topics.get(1).ok_or(Error::Expected("a second topic"));
    let v = &e.value;
    Ok(match name.as_str() {
        "credited" => BridgeEvent::Credited {
            to: String::from_scval(topic?)?,
            outpoint: field(v, "outpoint")?,
            sats: field(v, "sats")?,
        },
        "requested" => BridgeEvent::Requested {
            owner: String::from_scval(topic?)?,
            id: field(v, "id")?,
        },
        "cancelled" => BridgeEvent::Cancelled {
            id: field(v, "id")?,
        },
        "recorded" => {
            let ids: Vec<u8> = field(v, "withdrawals")?;
            let (chunks, rest) = ids.as_chunks::<32>();
            if !rest.is_empty() {
                return Err(Error::Expected("ids of 32 bytes"));
            }
            BridgeEvent::Recorded {
                txid: <[u8; 32]>::from_scval(topic?)?,
                withdrawals: chunks.to_vec(),
            }
        }
        "settled" => BridgeEvent::Settled {
            txid: <[u8; 32]>::from_scval(topic?)?,
        },
        "taken" => BridgeEvent::Taken {
            outpoint: field(v, "outpoint")?,
            txid: field(v, "txid")?,
        },
        _ => BridgeEvent::Other(name),
    })
}

/// Reads a deployed bridge and the contracts next to it.
pub struct Bridge<'a, T> {
    pub rpc: &'a Rpc<T>,
    /// `C...`.
    pub contract: &'a str,
}

impl<T: Transport> Bridge<'_, T> {
    async fn ask<R: FromScVal>(
        &self,
        contract: &str,
        function: &str,
        args: Vec<ScVal>,
    ) -> read::Result<R> {
        let (_, value) = read(self.rpc, contract, function, args).await?;
        R::from_scval(&value).map_err(|reason| read::Error::Value {
            function: function.into(),
            reason,
        })
    }

    async fn own<R: FromScVal>(&self, function: &str, args: Vec<ScVal>) -> read::Result<R> {
        self.ask(self.contract, function, args).await
    }

    fn arg(value: Result<ScVal>) -> read::Result<Vec<ScVal>> {
        value.map(|v| vec![v]).map_err(|reason| read::Error::Value {
            function: "argument".into(),
            reason,
        })
    }

    pub async fn config(&self) -> read::Result<Config> {
        self.own("config", vec![]).await
    }

    pub async fn books(&self) -> read::Result<Books> {
        self.own("books", vec![]).await
    }

    pub async fn version(&self) -> read::Result<u32> {
        self.own("version", vec![]).await
    }

    pub async fn vault(&self, version: u32) -> read::Result<Vault> {
        self.own("vault", vec![ScVal::U32(version)]).await
    }

    pub async fn stops(&self) -> read::Result<Stops> {
        self.own("stops", vec![]).await
    }

    pub async fn limits(&self) -> read::Result<Limits> {
        self.own("limits", vec![]).await
    }

    pub async fn order(&self, txid: &[u8; 32]) -> read::Result<Option<Order>> {
        self.own("order", Self::arg(scval::bytes(txid))?).await
    }

    pub async fn coin(&self, outpoint: &[u8; 36]) -> read::Result<Option<CoinRecord>> {
        self.own("coin", Self::arg(scval::bytes(outpoint))?).await
    }

    /// What the address of a credited or refused deposit stands for. `None` for a coin of the vault.
    pub async fn terms(&self, outpoint: &[u8; 36]) -> read::Result<Option<Terms>> {
        self.own("terms", Self::arg(scval::bytes(outpoint))?).await
    }

    pub async fn withdrawal(&self, id: &[u8; 32]) -> read::Result<Option<Withdrawal>> {
        self.own("withdrawal", Self::arg(scval::bytes(id))?).await
    }

    /// Witness script and scriptPubKey of the deposit address for `terms`.
    pub async fn deposit_address(&self, terms: &Terms) -> read::Result<(Vec<u8>, [u8; 34])> {
        let args = Self::arg(terms.to_scval())?;
        let (_, value) = read(self.rpc, self.contract, "deposit_address", args).await?;
        let unreadable = |reason| read::Error::Value {
            function: "deposit_address".into(),
            reason,
        };
        let ScVal::Vec(Some(pair)) = &value else {
            return Err(unreadable(Error::Expected("a pair")));
        };
        match pair.as_slice() {
            [script, spk] => Ok((
                Vec::<u8>::from_scval(script).map_err(unreadable)?,
                <[u8; 34]>::from_scval(spk).map_err(unreadable)?,
            )),
            _ => Err(unreadable(Error::Expected("a pair"))),
        }
    }

    pub async fn issuer_state(&self, issuer: &str) -> read::Result<IssuerState> {
        self.ask(issuer, "state", vec![]).await
    }

    pub async fn light_tip(&self, spv: &str) -> read::Result<LightTip> {
        self.ask(spv, "tip", vec![]).await
    }

    pub async fn current_set(&self, registry: &str) -> read::Result<u32> {
        self.ask(registry, "current_set", vec![]).await
    }

    pub async fn guardian_set(&self, registry: &str, version: u32) -> read::Result<GuardianSet> {
        self.ask(registry, "guardian_set", vec![ScVal::U32(version)])
            .await
    }
}
