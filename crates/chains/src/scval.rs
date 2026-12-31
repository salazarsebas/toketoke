//! Between Rust values and the values a Soroban contract takes and returns.

use stellar_xdr::{
    AccountId, ContractId, Hash, PublicKey, ScAddress, ScMap, ScMapEntry, ScVal, Uint256,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("expected {0}")]
    Expected(&'static str),
    #[error("the field {0} is missing")]
    Missing(&'static str),
    #[error("XDR: {0}")]
    Xdr(#[from] stellar_xdr::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Reads a value. `field` of a struct: [`field`].
pub trait FromScVal: Sized {
    fn from_scval(v: &ScVal) -> Result<Self>;
}

pub fn field<T: FromScVal>(v: &ScVal, name: &'static str) -> Result<T> {
    T::from_scval(entry(v, name)?)
}

pub fn entry<'a>(v: &'a ScVal, name: &'static str) -> Result<&'a ScVal> {
    let ScVal::Map(Some(map)) = v else {
        return Err(Error::Expected("a struct"));
    };
    let is_name =
        |e: &&ScMapEntry| matches!(&e.key, ScVal::Symbol(s) if s.0.as_slice() == name.as_bytes());
    map.0
        .iter()
        .find(is_name)
        .map(|e| &e.val)
        .ok_or(Error::Missing(name))
}

impl FromScVal for ScVal {
    fn from_scval(v: &ScVal) -> Result<Self> {
        Ok(v.clone())
    }
}

/// `None` is the void value.
impl<T: FromScVal> FromScVal for Option<T> {
    fn from_scval(v: &ScVal) -> Result<Self> {
        match v {
            ScVal::Void => Ok(None),
            v => T::from_scval(v).map(Some),
        }
    }
}

impl FromScVal for bool {
    fn from_scval(v: &ScVal) -> Result<Self> {
        match v {
            ScVal::Bool(b) => Ok(*b),
            _ => Err(Error::Expected("a bool")),
        }
    }
}

impl FromScVal for u32 {
    fn from_scval(v: &ScVal) -> Result<Self> {
        match v {
            ScVal::U32(n) => Ok(*n),
            _ => Err(Error::Expected("a u32")),
        }
    }
}

impl FromScVal for u64 {
    fn from_scval(v: &ScVal) -> Result<Self> {
        match v {
            ScVal::U64(n) => Ok(*n),
            ScVal::Timepoint(t) => Ok(t.0),
            _ => Err(Error::Expected("a u64")),
        }
    }
}

impl FromScVal for i64 {
    fn from_scval(v: &ScVal) -> Result<Self> {
        match v {
            ScVal::I64(n) => Ok(*n),
            _ => Err(Error::Expected("an i64")),
        }
    }
}

impl FromScVal for i128 {
    fn from_scval(v: &ScVal) -> Result<Self> {
        match v {
            ScVal::I128(p) => Ok((i128::from(p.hi) << 64) | i128::from(p.lo)),
            _ => Err(Error::Expected("an i128")),
        }
    }
}

impl FromScVal for Vec<u8> {
    fn from_scval(v: &ScVal) -> Result<Self> {
        match v {
            ScVal::Bytes(b) => Ok(b.0.to_vec()),
            _ => Err(Error::Expected("bytes")),
        }
    }
}

impl<const N: usize> FromScVal for [u8; N] {
    fn from_scval(v: &ScVal) -> Result<Self> {
        Vec::<u8>::from_scval(v)?
            .try_into()
            .map_err(|_| Error::Expected("bytes of another length"))
    }
}

/// `G...` or `C...`.
impl FromScVal for String {
    fn from_scval(v: &ScVal) -> Result<Self> {
        match v {
            ScVal::Address(a) => Ok(a.to_string()),
            ScVal::Symbol(s) => Ok(s.0.to_utf8_string_lossy()),
            _ => Err(Error::Expected("an address")),
        }
    }
}

pub fn bytes(b: &[u8]) -> Result<ScVal> {
    Ok(ScVal::Bytes(b.to_vec().try_into()?))
}

pub fn symbol(name: &str) -> Result<ScVal> {
    Ok(ScVal::Symbol(stellar_xdr::ScSymbol(name.try_into()?)))
}

pub fn i128(n: i128) -> ScVal {
    let [hi @ .., a, b, c, d, e, f, g, h] = n.to_be_bytes();
    ScVal::I128(stellar_xdr::Int128Parts {
        hi: i64::from_be_bytes(hi),
        lo: u64::from_be_bytes([a, b, c, d, e, f, g, h]),
    })
}

pub fn vec(items: Vec<ScVal>) -> Result<ScVal> {
    Ok(ScVal::Vec(Some(items.try_into()?)))
}

/// A contract struct. The host wants its fields sorted by name.
pub fn structure(mut fields: Vec<(&str, ScVal)>) -> Result<ScVal> {
    fields.sort_by(|a, b| a.0.cmp(b.0));
    let entries = fields.into_iter().map(|(k, val)| {
        Ok(ScMapEntry {
            key: symbol(k)?,
            val,
        })
    });
    Ok(ScVal::Map(Some(ScMap(
        entries.collect::<Result<Vec<_>>>()?.try_into()?,
    ))))
}

/// Reads a `G...` or `C...` address.
pub fn parse_address(text: &str) -> Result<ScAddress> {
    if let Ok(k) = stellar_strkey::ed25519::PublicKey::from_string(text) {
        return Ok(ScAddress::Account(AccountId(
            PublicKey::PublicKeyTypeEd25519(Uint256(k.0)),
        )));
    }
    let c = stellar_strkey::Contract::from_string(text)
        .map_err(|_| Error::Expected("a G or C address"))?;
    Ok(ScAddress::Contract(ContractId(Hash(c.0))))
}

pub fn address(text: &str) -> Result<ScVal> {
    parse_address(text).map(ScVal::Address)
}
