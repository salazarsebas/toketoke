//! Our contract on Thruput: what guardians and the server read from a JSON-RPC server of that network. Nothing is sent.
//! `thruput/bridge` is the source of these shapes. A block of Thruput is final, so there is nothing to wait for.

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use stellar_xdr::{
    AccountId, ContractId, Hash, Limits, PublicKey, ScAddress, Uint256, WriteXdr as _,
};
use toketoke_attestation::{Action, SourceEvent, Transfer, Word, asset_id};

use crate::{
    patience,
    vault::{Error, Result},
};

/// A server that does not answer must not hold up the others.
const CONNECT: Duration = Duration::from_secs(5);
const REQUEST: Duration = Duration::from_secs(20);

/// The first 8 bytes of SHA-256 over `<interface>::0.1::<function>`.
const SETTINGS: &str = "2d05f615453503cf";
const BURNED: &str = "a4a437ddd944ec8a";
const BURNS: &str = "4cb5a5f851ac971f";
const AVAILABLE: &str = "e44988c2dab20358";
const PAID: &str = "7d98d593c2da8c08";
const TOTAL_SUPPLY: &str = "2cbfcd0cb5c3f962";

/// Fixed for good. Amounts are units of the token, which has 7 decimals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Our contract that knows Stellar's ledgers.
    pub client: Word,
    /// The id of the escrow on Stellar.
    pub escrow: Word,
    /// Contracts on Stellar that no burn can name as its recipient.
    pub unpayable: Vec<Word>,
    /// Least and most of one burn.
    pub minimum: i128,
    pub maximum: i128,
    /// How fast tokens can be made, and how many can exist.
    pub burst: i128,
    pub per_day: i128,
    pub ceiling: i128,
    /// Least that an address holds, if it holds anything.
    pub smallest: i128,
    pub deposits: Deposits,
}

/// What a new entry costs who creates it, in the smallest unit of Thruput's coin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deposits {
    /// For a lock that is paid, and on top of it if the recipient has no tokens yet.
    pub paid: u64,
    pub balance: u64,
    pub burn: u64,
    /// For results in pieces, and for an allowance. Both are given back.
    pub reading: u64,
    pub allowance: u64,
}

/// Something the escrow owes. The tokens are gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Burn {
    pub owner: Word,
    pub units: i128,
    /// On Stellar.
    pub recipient: ScAddress,
    /// Unix time.
    pub at: u64,
}

/// What an attestation of a burn says apart from the burn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// The id of the Stellar network.
    pub stellar: Word,
    /// The hash of Thruput's network, and our contract there.
    pub network: Word,
    pub bridge: Word,
}

/// The id of a burn on Stellar, which is also topic 1 of its event.
pub fn burn_id(number: u64) -> Word {
    let mut id = [0; 32];
    id[24..].copy_from_slice(&number.to_be_bytes());
    id
}

/// An address as Thruput writes it.
pub fn show(address: &Word) -> String {
    bs58::encode(address).into_string()
}

impl Route {
    pub fn asset(&self) -> Word {
        asset_id(self.network, &self.bridge)
    }

    /// What a guardian signs for `registry`, so that the escrow pays `units` to `recipient`.
    pub fn release(
        &self,
        number: u64,
        units: u64,
        recipient: &ScAddress,
        registry: Word,
        guardian_set: u32,
        expiry: u64,
    ) -> Result<Transfer> {
        let mut amount = [0; 32];
        amount[24..].copy_from_slice(&units.to_be_bytes());
        Ok(Transfer {
            // The registries know one action. Seen from Stellar, the burn is the event that is paid for.
            action: Action::Mint,
            source: SourceEvent {
                network: self.network,
                emitter: self.bridge,
                id: burn_id(number),
                index: 0,
            },
            destination_network: self.stellar,
            destination_contract: registry,
            asset: self.asset(),
            amount,
            recipient: recipient.to_xdr(Limits::none()).map_err(unreadable)?,
            guardian_set,
            expiry,
        })
    }
}

/// One server of the network, asked about one bridge.
pub struct Bridge {
    url: String,
    http: reqwest::Client,
    address: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Simulated {
    output: Output,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Output {
    result: String,
    #[serde(default)]
    return_data: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NetworkInfo {
    network_hash: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tip {
    block_height: String,
}

impl Bridge {
    pub fn new(url: &str, bridge: &Word) -> Result<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT)
            .timeout(REQUEST)
            .build()
            .map_err(unreachable)?;
        Ok(Self {
            url: url.to_owned(),
            http,
            address: show(bridge),
        })
    }

    async fn get<T: for<'a> Deserialize<'a>>(&self, method: &str, params: Value) -> Result<T> {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let response = patience::send(|| self.http.post(&self.url).json(&body)).await;
        let mut answer: Value = response
            .and_then(reqwest::Response::error_for_status)
            .map_err(unreachable)?
            .json()
            .await
            .map_err(unreachable)?;
        if let Some(fault) = answer.get("error") {
            return Err(Error::Unreachable(format!("{method}: {fault}")));
        }
        let result = answer.get_mut("result").map(Value::take);
        serde_json::from_value(result.unwrap_or_default()).map_err(unreadable)
    }

    /// What the contract answers. A view does not refuse, so anything else than an answer is trouble.
    async fn view<T>(
        &self,
        entrypoint: &str,
        arguments: &[u8],
        read: impl FnOnce(&mut Reader) -> Result<T>,
    ) -> Result<T> {
        let params = json!({
            "address": self.address,
            "entrypoint": format!("0x{entrypoint}"),
            "calldata": format!("0x{}", hex::encode(arguments)),
        });
        let simulated: Simulated = self.get("simulateInvocation", params).await?;
        let data = simulated.output.return_data.as_deref();
        let data = data.filter(|_| simulated.output.result == "return");
        let data = data.and_then(|d| hex::decode(d.strip_prefix("0x")?).ok());
        let data = data.ok_or_else(|| unreadable("the contract gave no answer"))?;
        whole(&data, read)
    }

    /// The hash of the network that the server serves.
    pub async fn network(&self) -> Result<Word> {
        let info: NetworkInfo = self.get("getNetworkInfo", json!({})).await?;
        let hash = bs58::decode(&info.network_hash).into_vec();
        hash.ok()
            .and_then(|h| h.try_into().ok())
            .ok_or_else(|| unreadable("a network hash has 32 bytes"))
    }

    /// The height of the newest block.
    pub async fn height(&self) -> Result<u64> {
        let tip: Tip = self.get("getChainTip", json!({})).await?;
        tip.block_height.parse().map_err(unreadable)
    }

    pub async fn settings(&self) -> Result<Settings> {
        self.view(SETTINGS, &[], settings).await
    }

    /// The burn with this number. They start at 0.
    pub async fn burned(&self, number: u64) -> Result<Option<Burn>> {
        self.view(BURNED, &short(number), |r| r.option(burn)).await
    }

    /// How many there are.
    pub async fn burns(&self) -> Result<u64> {
        self.view(BURNS, &[], |r| r.number()).await
    }

    /// The most that one lock could be paid with now.
    pub async fn available(&self) -> Result<i128> {
        self.view(AVAILABLE, &[], |r| r.signed()).await
    }

    /// The tokens that exist.
    pub async fn supply(&self) -> Result<i128> {
        self.view(TOTAL_SUPPLY, &[], |r| r.signed()).await
    }

    /// Whether the tokens of this lock were made.
    pub async fn paid(&self, lock: &Word) -> Result<bool> {
        self.view(PAID, lock, |r| r.flag()).await
    }
}

fn unreachable(error: reqwest::Error) -> Error {
    Error::Unreachable(crate::reason(error))
}

fn unreadable(error: impl std::fmt::Display) -> Error {
    Error::Unreachable(format!("bad answer: {error}"))
}

fn settings(r: &mut Reader) -> Result<Settings> {
    Ok(Settings {
        client: r.word()?,
        escrow: r.word()?,
        unpayable: {
            let count = r.number()?;
            (0..count).map(|_| r.word()).collect::<Result<_>>()?
        },
        minimum: r.signed()?,
        maximum: r.signed()?,
        burst: r.signed()?,
        per_day: r.signed()?,
        ceiling: r.signed()?,
        smallest: r.signed()?,
        deposits: Deposits {
            paid: r.number()?,
            balance: r.number()?,
            burn: r.number()?,
            reading: r.number()?,
            allowance: r.number()?,
        },
    })
}

fn burn(r: &mut Reader) -> Result<Burn> {
    Ok(Burn {
        owner: r.word()?,
        units: r.signed()?,
        recipient: match (r.number()?, r.word()?) {
            (0, key) => {
                ScAddress::Account(AccountId(PublicKey::PublicKeyTypeEd25519(Uint256(key))))
            }
            (1, id) => ScAddress::Contract(ContractId(Hash(id))),
            _ => return Err(unreadable("no kind of recipient")),
        },
        at: r.number()? / 1_000_000_000,
    })
}

/// Thruput writes a number below 63 as one byte, and a larger one as a mark and 1, 2, 4 or 8 bytes, the lowest first.
fn short(n: u64) -> Vec<u8> {
    let bytes = n.to_le_bytes();
    let (mark, length) = match n {
        0..63 => return bytes[..1].to_vec(),
        63..=0xff => (0x3f, 1),
        0x100..=0xffff => (0x7f, 2),
        0x1_0000..=0xffff_ffff => (0xbf, 4),
        _ => (0xff, 8),
    };
    [&[mark], &bytes[..length]].concat()
}

/// Reads all of `data`. What is left over would mean that this is not the contract we think it is.
fn whole<T>(data: &[u8], read: impl FnOnce(&mut Reader) -> Result<T>) -> Result<T> {
    let mut reader = Reader(data);
    let value = read(&mut reader)?;
    match reader.0 {
        [] => Ok(value),
        _ => Err(unreadable("more than asked for")),
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (first, rest) = self
            .0
            .split_first_chunk::<N>()
            .ok_or_else(|| unreadable("too short"))?;
        self.0 = rest;
        Ok(*first)
    }

    fn word(&mut self) -> Result<Word> {
        self.take()
    }

    fn number(&mut self) -> Result<u64> {
        let [first] = self.take()?;
        let n = match first {
            0..=62 => return Ok(first.into()),
            0x3f => u8::from_le_bytes(self.take()?).into(),
            0x7f => u16::from_le_bytes(self.take()?).into(),
            0xbf => u32::from_le_bytes(self.take()?).into(),
            0xff => u64::from_le_bytes(self.take()?),
            _ => return Err(unreadable("no number")),
        };
        Ok(n)
    }

    /// An `i128`: its upper half and then its lower one.
    fn signed(&mut self) -> Result<i128> {
        let (high, low) = (self.number()?, self.number()?);
        Ok((i128::from(high.cast_signed()) << 64) | i128::from(low))
    }

    fn flag(&mut self) -> Result<bool> {
        match self.take()? {
            [0] => Ok(false),
            [1] => Ok(true),
            _ => Err(unreadable("neither true nor false")),
        }
    }

    fn option<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T>) -> Result<Option<T>> {
        match self.flag()? {
            true => read(self).map(Some),
            false => Ok(None),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn bytes(text: &str) -> Vec<u8> {
        hex::decode(text.replace(char::is_whitespace, "")).unwrap()
    }

    fn word(text: &str) -> Word {
        bytes(text).try_into().unwrap()
    }

    /// What a bridge on Futurenet answered.
    const BURN: &str = "01 8667c54b7574fb9acf6b8c74abc64461adc6bf775c71f970937f0c313915def8 00bf002d3101 \
         00 7a9b531c620da4b0110da55359166da84630254c595cfc9a3ca088c78f81e200 ffc98e50afa27ff618";

    #[test]
    fn a_burn_of_futurenet() {
        let found = whole(&bytes(BURN), |r| r.option(burn)).unwrap().unwrap();
        assert_eq!(found.units, 20_000_000);
        assert!(found.recipient.to_string().starts_with('G'));
        assert_eq!(found.at, 1_798_765_437);
        assert_eq!(whole(&[0], |r| r.option(burn)).unwrap(), None);
        // The same key as a contract is another recipient, and there is no third kind.
        let other = |kind| {
            let mut data = bytes(BURN);
            data[39] = kind;
            whole(&data, |r| r.option(burn))
        };
        let contract = other(1).unwrap().unwrap().recipient.to_string();
        assert!(contract.starts_with('C'));
        assert!(other(2).is_err());
    }

    #[test]
    fn an_answer_that_is_cut_or_too_long_is_no_answer() {
        let data = bytes(BURN);
        for end in 0..data.len() {
            assert!(whole(&data[..end], |r| r.option(burn)).is_err(), "{end}");
        }
        let longer = [&data[..], &[0]].concat();
        assert!(whole(&longer, |r| r.option(burn)).is_err());
    }

    #[test]
    fn the_settings_of_futurenet() {
        let data = bytes(
            "ac0ac58b390a28dca0e923e316f2ad4f072cc0c5bb2ca8104ce33d2874664055 \
             bf313eac35422a3a977be5e7cf10f33fa870f18de537edcd06855010285bce48 01 \
             0101010101010101010101010101010101010101010101010101010101010101 \
             00bf002d3101 00ff00e40b5402000000 00ff00902f5009000000 00ff00a0db215d000000 00ff00409452a3030000 \
             00bf80969800 7fa861 7fa861 7f9065 7f4871 7fa861",
        );
        let read = whole(&data, settings).unwrap();
        assert_eq!(read.unpayable, [[1; 32]]);
        assert_eq!(
            [
                read.minimum,
                read.maximum,
                read.burst,
                read.per_day,
                read.ceiling
            ],
            [
                20_000_000,
                10_000_000_000,
                40_000_000_000,
                400_000_000_000,
                4_000_000_000_000
            ]
        );
        assert_eq!(read.smallest, 10_000_000);
        let deposits = Deposits {
            paid: 25_000,
            balance: 25_000,
            burn: 26_000,
            reading: 29_000,
            allowance: 25_000,
        };
        assert_eq!(read.deposits, deposits);
    }

    #[test]
    fn numbers_of_every_length() {
        for n in [
            0,
            62,
            63,
            0xff,
            0x100,
            0xffff,
            0x1_0000,
            0xffff_ffff,
            1 << 32,
            u64::MAX,
        ] {
            assert_eq!(whole(&short(n), |r| r.number()).unwrap(), n);
        }
        assert_eq!(short(20_000_000), bytes("bf002d3101"));
        let minus_two = [short(u64::MAX), short(u64::MAX - 1)].concat();
        assert_eq!(whole(&minus_two, |r| r.signed()).unwrap(), -2);
    }

    /// `thruput/deploy` makes the escrow with the asset id of the same bridge.
    #[test]
    fn the_asset_that_the_deployment_wrote() {
        let route = Route {
            stellar: [0; 32],
            network: word("b611daaded4a4533a1c92198ebb8815ad11997d8b2dad41e73689c1a9cf5f778"),
            bridge: word("e75233f60214d045a163a6a6aa2e429c7c11224b8fb694b035016f3852ba59c7"),
        };
        assert_eq!(
            hex::encode(route.asset()),
            "03e1b56fa8e0a3475aedef1c335b1805750af964b61c78a58b95c191cd65d666"
        );
    }

    #[test]
    fn a_burn_is_known_by_its_number() {
        assert_eq!(burn_id(0), [0; 32]);
        let id = burn_id(0x0102);
        assert_eq!((id[30], id[31]), (1, 2));
        assert_eq!(id[..30], [0; 30]);
    }
}
