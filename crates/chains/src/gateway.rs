//! The contract on Stellar that belongs to a vault: what it stores, what its calls take and what it announces.
//! `contracts/gateway` is the source of these shapes.

use stellar_xdr::{
    AlphaNum4, AlphaNum12, AssetCode4, AssetCode12, ContractDataDurability, LedgerEntryData,
    LedgerKey, LedgerKeyContractData, LedgerKeyTrustLine, ScAddress, ScVal, TrustLineAsset,
    TrustLineEntry, TrustLineEntryExt,
};

use crate::{
    bridge::{Bridge, IssuerState, record},
    scval::{self, Error, FromScVal, Result, entry, field},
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
        fee_ppm: i128,
        fee_ceiling: i128,
        fee_delay: u64,
        stop_length: u64,
        stop_pause: u64,
    }
);

impl Config {
    /// Fee for `units`, as the gateway computes it. `least` is the smallest one of the direction, from [`Gateway::fees`].
    pub fn fee(&self, units: i128, least: i128) -> i128 {
        least.max(units.saturating_mul(self.fee_ppm) / 1_000_000)
    }
}

record!(
    /// The smallest fee for what arrives on Stellar and for what leaves it.
    Fees {
        min_in: i128,
        min_out: i128,
    }
);

record!(
    /// `next` is charged from the time `from` on, and is the same as `current` when nothing is announced.
    FeePlan {
        current: Fees,
        next: Fees,
        from: u64,
    }
);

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
    memo: Option<u64>,
    units: i128,
    operators: ScVal,
    cosigners: ScVal,
) -> Result<Vec<ScVal>> {
    Ok(vec![
        scval::bytes(id)?,
        scval::address(to)?,
        memo.map_or(ScVal::Void, ScVal::U64),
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
    max_fee: i128,
) -> Result<Vec<ScVal>> {
    Ok(vec![
        scval::address(owner)?,
        scval::bytes(salt)?,
        scval::i128(units),
        scval::bytes(recipient)?,
        scval::i128(max_fee),
    ])
}

/// What a gateway announced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GatewayEvent {
    Credited {
        to: String,
        id: [u8; 32],
        memo: Option<u64>,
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
            // An event leaves out what is empty.
            memo: match entry(v, "memo") {
                Err(Error::Missing(_)) => None,
                memo => Option::from_scval(memo?)?,
            },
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

    /// The smallest fees now, and which come next and when.
    pub async fn fees(&self) -> read::Result<FeePlan> {
        self.ask("fees", vec![]).await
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
    /// Whether `to` can take in `units` of the token now. An account needs a trustline with enough room, and a contract
    /// has to exist. The issuer of the token has no trustline, and what it gets is gone.
    pub async fn receives(&self, token: &str, to: &str, units: i128) -> read::Result<bool> {
        let unreadable = |reason| read::Error::Value {
            function: "name".into(),
            reason,
        };
        let key = match scval::parse_address(to).map_err(unreadable)? {
            ScAddress::Account(account_id) => {
                let (_, name) = read(self.rpc, token, "name", vec![]).await?;
                let asset = match &name {
                    ScVal::String(name) => trusted(&name.0.to_utf8_string_lossy()),
                    _ => None,
                };
                let asset = asset.ok_or_else(|| unreadable(Error::Expected("an asset")))?;
                LedgerKey::Trustline(LedgerKeyTrustLine { account_id, asset })
            }
            contract @ ScAddress::Contract(_) => LedgerKey::ContractData(LedgerKeyContractData {
                contract,
                key: ScVal::LedgerKeyContractInstance,
                durability: ContractDataDurability::Persistent,
            }),
            _ => return Ok(false),
        };
        let (_, found) = self.rpc.entries(&[key], 0).await?;
        Ok(match found.into_iter().flatten().next().map(|e| e.data) {
            Some(LedgerEntryData::Trustline(line)) => room(&line) >= units,
            Some(LedgerEntryData::ContractData(_)) => true,
            _ => false,
        })
    }
}

/// How much more a trustline can take in. None without the issuer's permission.
fn room(line: &TrustLineEntry) -> i128 {
    const AUTHORIZED: u32 = 1;
    if line.flags & AUTHORIZED == 0 {
        return 0;
    }
    let bids = match &line.ext {
        TrustLineEntryExt::V0 => 0,
        TrustLineEntryExt::V1(v1) => v1.liabilities.buying,
    };
    i128::from(line.limit) - i128::from(line.balance) - i128::from(bids)
}

/// The asset that a token contract names as `CODE:G...`.
fn trusted(name: &str) -> Option<TrustLineAsset> {
    let (code, issuer) = name.split_once(':')?;
    let ScAddress::Account(issuer) = scval::parse_address(issuer).ok()? else {
        return None;
    };
    let mut bytes = [0; 12];
    bytes
        .get_mut(..code.len())?
        .copy_from_slice(code.as_bytes());
    Some(match code.len() {
        0 => return None,
        1..=4 => {
            let [a, b, c, d, ..] = bytes;
            TrustLineAsset::CreditAlphanum4(AlphaNum4 {
                asset_code: AssetCode4([a, b, c, d]),
                issuer,
            })
        }
        _ => TrustLineAsset::CreditAlphanum12(AlphaNum12 {
            asset_code: AssetCode12(bytes),
            issuer,
        }),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use stellar_xdr::{
        AccountId, Liabilities, PublicKey, TrustLineEntryV1, TrustLineEntryV1Ext, Uint256,
    };

    use super::*;

    fn line() -> TrustLineEntry {
        TrustLineEntry {
            account_id: AccountId(PublicKey::PublicKeyTypeEd25519(Uint256([1; 32]))),
            asset: TrustLineAsset::Native,
            balance: 60,
            limit: 100,
            flags: 1,
            ext: TrustLineEntryExt::V0,
        }
    }

    #[test]
    fn a_trustline_takes_what_its_limit_leaves() {
        assert_eq!(room(&line()), 40);
        // Frozen, or only allowed to keep what it has.
        for flags in [0, 2] {
            assert_eq!(room(&TrustLineEntry { flags, ..line() }), 0);
        }
        let ext = TrustLineEntryExt::V1(TrustLineEntryV1 {
            liabilities: Liabilities {
                buying: 15,
                selling: 9,
            },
            ext: TrustLineEntryV1Ext::V0,
        });
        assert_eq!(room(&TrustLineEntry { ext, ..line() }), 25);
    }

    #[test]
    fn the_asset_of_a_token_contract() {
        let issuer = AccountId(PublicKey::PublicKeyTypeEd25519(Uint256([7; 32])));
        let short = trusted(&format!("tkE:{issuer}")).unwrap();
        assert!(matches!(short, TrustLineAsset::CreditAlphanum4(a)
            if a.asset_code.0 == *b"tkE\0" && a.issuer == issuer));
        let long = trusted(&format!("tkETH:{issuer}")).unwrap();
        assert!(matches!(long, TrustLineAsset::CreditAlphanum12(a)
            if a.asset_code.0 == *b"tkETH\0\0\0\0\0\0\0" && a.issuer == issuer));
        for odd in [
            "native",
            ":",
            "tkETH:",
            &format!(":{issuer}"),
            &format!("thirteen_long:{issuer}"),
        ] {
            assert_eq!(trusted(odd), None, "{odd}");
        }
    }

    /// As the contract writes it: the SDK leaves a field out that is `None`.
    #[test]
    fn a_credit_without_a_memo_is_read_too() {
        let to = AccountId(PublicKey::PublicKeyTypeEd25519(Uint256([7; 32]))).to_string();
        let read = |memo: Option<u64>| {
            let mut fields = vec![
                ("fee", scval::i128(3)),
                ("id", scval::bytes(&[1; 32]).unwrap()),
            ];
            fields.extend(memo.map(|memo| ("memo", ScVal::U64(memo))));
            fields.push(("units", scval::i128(50)));
            event(&Event {
                ledger: 1,
                id: String::new(),
                tx_hash: String::new(),
                contract: String::new(),
                topics: vec![
                    scval::symbol("credited").unwrap(),
                    scval::address(&to).unwrap(),
                ],
                value: scval::structure(fields).unwrap(),
            })
            .unwrap()
        };
        for memo in [None, Some(9)] {
            let expected = GatewayEvent::Credited {
                to: to.clone(),
                id: [1; 32],
                memo,
                units: 50,
                fee: 3,
            };
            assert_eq!(read(memo), expected);
        }
    }

    #[test]
    fn a_memo_is_an_argument_or_nothing() {
        let to = AccountId(PublicKey::PublicKeyTypeEd25519(Uint256([7; 32]))).to_string();
        let args = |memo| credit_args(&[1; 32], &to, memo, 5, ScVal::Void, ScVal::Void).unwrap();
        assert_eq!((args(None).len(), &args(None)[2]), (6, &ScVal::Void));
        assert_eq!(args(Some(u64::MAX))[2], ScVal::U64(u64::MAX));
    }
}
