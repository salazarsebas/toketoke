//! Asks a contract a question without sending anything.

use stellar_xdr::{AccountId, ContractId, PublicKey, ScSymbol, ScVal, Uint256};

use super::{
    call::{self, Call, Draft},
    rpc::{self, Rpc, Simulated, Transport},
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Rpc(#[from] rpc::Error),
    #[error(transparent)]
    Call(#[from] call::Error),
    #[error("the contract refused {function}: {why}")]
    Refused { function: String, why: String },
    #[error("unreadable answer of {function}: {reason}")]
    Value {
        function: String,
        reason: crate::scval::Error,
    },
    #[error("not a contract address: {0}")]
    Contract(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// What the contract `contract` (`C...`) answers to `function`. Also returns the ledger it was asked in.
pub async fn read<T: Transport>(
    rpc: &Rpc<T>,
    contract: &str,
    function: &str,
    args: Vec<ScVal>,
) -> Result<(u32, ScVal), Error> {
    let call = call_of(contract, function, args)?;
    // Nobody signs a question, so any account will do.
    let nobody = AccountId(PublicKey::PublicKeyTypeEd25519(Uint256([0; 32])));
    let draft = Draft::new(&nobody, 1, 0, &call)?;
    match rpc.simulate(&draft.envelope()?).await? {
        Simulated::Works(s) => Ok((s.ledger, s.value)),
        Simulated::Refuses { why, .. } => Err(Error::Refused {
            function: function.into(),
            why,
        }),
    }
}

/// A call of `function` on the contract `contract` (`C...`).
pub fn call_of(contract: &str, function: &str, args: Vec<ScVal>) -> Result<Call, Error> {
    let id = stellar_strkey::Contract::from_string(contract)
        .map_err(|_| Error::Contract(contract.into()))?;
    let function = ScSymbol(function.try_into().map_err(call::Error::Xdr)?);
    Ok(Call {
        contract: ContractId(stellar_xdr::Hash(id.0)),
        function,
        args,
    })
}
