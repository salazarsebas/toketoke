//! From a contract call to signed bytes.
//!
//! Written against the XDR types, which are generated from the protocol itself.

use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use stellar_xdr::{
    AccountId, ContractId, DecoratedSignature, FeeBumpTransaction, FeeBumpTransactionEnvelope,
    FeeBumpTransactionExt, FeeBumpTransactionInnerTx, Hash, HashIdPreimage,
    HashIdPreimageSorobanAuthorization, HashIdPreimageSorobanAuthorizationWithAddress,
    HostFunction, InvokeContractArgs, InvokeHostFunctionOp, Limits, Memo, MuxedAccount, Operation,
    OperationBody, Preconditions, PublicKey, ReadXdr, ScAddress, ScMapEntry, ScSymbol, ScVal,
    SequenceNumber, Signature, SignatureHint, SorobanAuthorizationEntry, SorobanCredentials,
    TimeBounds, TimePoint, Transaction, TransactionEnvelope, TransactionExt, TransactionV1Envelope,
    Uint256, WriteXdr,
};

use super::{rpc::Simulation, rules::Attempt};

/// Most instructions a transaction may declare on testnet and mainnet.
const MOST_INSTRUCTIONS: u32 = 400_000_000;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not an account address")]
    BadAddress,
    #[error("not a secret seed")]
    BadSecret,
    #[error("XDR: {0}")]
    Xdr(#[from] stellar_xdr::Error),
    /// The fee field of a transaction has 32 bits: 429 XLM at most.
    #[error("a fee of {0} stroops does not fit into a transaction")]
    FeeTooLarge(i64),
    #[error("nobody here can sign for {0}")]
    NoKeyFor(String),
    #[error("not a contract call that can get a fee bump")]
    NotACall,
}

/// A signing key and its account. Prints as the account.
pub struct Key {
    secret: SigningKey,
    account: AccountId,
}

impl Key {
    pub fn account(&self) -> &AccountId {
        &self.account
    }

    /// The account id behind a `G...` address.
    pub fn account_from(address: &str) -> Result<AccountId, Error> {
        let key = stellar_strkey::ed25519::PublicKey::from_string(address)
            .map_err(|_| Error::BadAddress)?;
        Ok(AccountId(PublicKey::PublicKeyTypeEd25519(Uint256(key.0))))
    }

    pub fn from_seed(seed: &[u8; 32]) -> Self {
        let secret = SigningKey::from_bytes(seed);
        let account = AccountId(PublicKey::PublicKeyTypeEd25519(Uint256(
            secret.verifying_key().to_bytes(),
        )));
        Key { secret, account }
    }

    /// The account of this key, as `G...`.
    pub fn address(&self) -> String {
        self.account.to_string()
    }

    /// Reads a secret seed in its `S...` form.
    pub fn from_secret(secret: &str) -> Result<Self, Error> {
        let seed = stellar_strkey::ed25519::PrivateKey::from_string(secret)
            .map_err(|_| Error::BadSecret)?;
        Ok(Self::from_seed(&seed.0))
    }

    fn public(&self) -> [u8; 32] {
        self.secret.verifying_key().to_bytes()
    }

    fn decorate(&self, hash: &[u8; 32]) -> Result<DecoratedSignature, Error> {
        let public = self.public();
        let hint = SignatureHint([public[28], public[29], public[30], public[31]]);
        Ok(DecoratedSignature {
            hint,
            signature: Signature(self.secret.sign(hash).to_bytes().to_vec().try_into()?),
        })
    }
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Key({})", self.account)
    }
}

/// SHA-256 of the passphrase. It is part of every signature, so bytes for one network are worthless on another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Network(pub [u8; 32]);

impl Network {
    pub fn new(passphrase: &str) -> Self {
        Network(Sha256::digest(passphrase).into())
    }
}

#[derive(Clone, Debug)]
pub struct Call {
    pub contract: ContractId,
    pub function: ScSymbol,
    pub args: Vec<ScVal>,
}

/// What we add to the simulated resources, because the ledger can change until the call runs. Too little costs a fee and
/// a ledger. What the fee has too much comes back, except the part for declared instructions and bytes.
#[derive(Clone, Copy, Debug)]
pub struct Margin {
    /// Percent more instructions.
    pub instructions: u32,
    /// Percent more bytes to write.
    pub write_bytes: u32,
    /// Percent more resource fee. It has to cover the two above.
    pub fee: u32,
}

impl Default for Margin {
    fn default() -> Self {
        Margin {
            instructions: 10,
            write_bytes: 10,
            fee: 25,
        }
    }
}

impl Margin {
    /// More room for a later attempt, in case the first one ran out of it.
    pub fn times(&self, n: u32) -> Self {
        let n = n.clamp(1, 5);
        Margin {
            instructions: self.instructions * n,
            write_bytes: self.write_bytes * n,
            fee: self.fee * n,
        }
    }
}

/// An unsigned transaction with one contract call.
#[derive(Clone, Debug)]
pub struct Draft {
    tx: Transaction,
    call: Call,
}

impl Draft {
    /// `sequence` is the number this transaction uses, one more than the account's last.
    pub fn new(
        source: &AccountId,
        sequence: i64,
        valid_until: u64,
        call: &Call,
    ) -> Result<Self, Error> {
        let tx = Transaction {
            source_account: source.clone().into(),
            fee: 100,
            seq_num: SequenceNumber(sequence),
            cond: Preconditions::Time(TimeBounds {
                min_time: TimePoint(0),
                max_time: TimePoint(valid_until),
            }),
            memo: Memo::None,
            operations: vec![operation(call, vec![])?].try_into()?,
            ext: TransactionExt::V0,
        };
        Ok(Draft {
            tx,
            call: call.clone(),
        })
    }

    /// For a simulation. It needs no signature.
    pub fn envelope(&self) -> Result<TransactionEnvelope, Error> {
        envelope(&self.tx, vec![])
    }

    /// Puts signed authorisations in. The next simulation then checks them and counts what that costs.
    pub fn authorise(&mut self, auth: Vec<SorobanAuthorizationEntry>) -> Result<(), Error> {
        self.tx.operations = vec![operation(&self.call, auth)?].try_into()?;
        Ok(())
    }

    /// Takes over what the simulation found, plus a margin, and offers `inclusion` stroops on top.
    pub fn assemble(
        &mut self,
        simulation: &Simulation,
        margin: &Margin,
        inclusion: u32,
    ) -> Result<(), Error> {
        let more = |value: u32, percent: u32| {
            u32::try_from((u64::from(value) * u64::from(100 + percent)).div_ceil(100))
                .unwrap_or(u32::MAX)
        };
        let mut data = simulation.data.clone();
        data.resources.instructions =
            more(data.resources.instructions, margin.instructions).min(MOST_INSTRUCTIONS);
        data.resources.write_bytes = more(data.resources.write_bytes, margin.write_bytes);
        data.resource_fee = data
            .resource_fee
            .saturating_mul(100 + i64::from(margin.fee))
            / 100;
        let fee = data.resource_fee.saturating_add(inclusion.into());
        self.tx.fee = u32::try_from(fee).map_err(|_| Error::FeeTooLarge(fee))?;
        self.tx.ext = TransactionExt::V1(data);
        Ok(())
    }

    pub fn sign(&self, network: Network, key: &Key, built_at: u64) -> Result<Attempt, Error> {
        let hash = self.tx.hash(network.0)?;
        let Preconditions::Time(bounds) = &self.tx.cond else {
            return Err(Error::NotACall);
        };
        Ok(Attempt {
            hash,
            account: self.source(),
            sequence: self.tx.seq_num.0,
            xdr: envelope(&self.tx, vec![key.decorate(&hash)?])?.to_xdr(Limits::none())?,
            built_at,
            valid_until: bounds.max_time.0,
        })
    }

    fn source(&self) -> String {
        self.tx.source_account.to_string()
    }
}

fn operation(call: &Call, auth: Vec<SorobanAuthorizationEntry>) -> Result<Operation, Error> {
    let function = InvokeContractArgs {
        contract_address: ScAddress::Contract(call.contract.clone()),
        function_name: call.function.clone(),
        args: call.args.clone().try_into()?,
    };
    let body = InvokeHostFunctionOp {
        host_function: HostFunction::InvokeContract(function),
        auth: auth.try_into()?,
    };
    Ok(Operation {
        source_account: None,
        body: OperationBody::InvokeHostFunction(body),
    })
}

fn envelope(
    tx: &Transaction,
    signatures: Vec<DecoratedSignature>,
) -> Result<TransactionEnvelope, Error> {
    Ok(TransactionEnvelope::Tx(TransactionV1Envelope {
        tx: tx.clone(),
        signatures: signatures.try_into()?,
    }))
}

/// Wraps a signed transaction so that `payer` pays for it and offers `inclusion` stroops per operation.
///
/// The transaction inside stays as it is, with its hash, its number and its time bound. So a bump needs no entry of its
/// own in the journal: whoever looks for the inner hash finds it.
pub fn pay_for(
    signed: &[u8],
    network: Network,
    payer: &Key,
    inclusion: u32,
) -> Result<Vec<u8>, Error> {
    let TransactionEnvelope::Tx(inner) = TransactionEnvelope::from_xdr(signed, Limits::none())?
    else {
        return Err(Error::NotACall);
    };
    let TransactionExt::V1(data) = &inner.tx.ext else {
        return Err(Error::NotACall);
    };
    // The bump counts as one more operation, so ten times the price per operation is twenty times the money.
    let operations =
        i64::try_from(inner.tx.operations.len()).map_or(i64::MAX, |n| n.saturating_add(1));
    let bump = FeeBumpTransaction {
        fee_source: payer.account.clone().into(),
        fee: data
            .resource_fee
            .saturating_add(i64::from(inclusion) * operations),
        inner_tx: FeeBumpTransactionInnerTx::Tx(inner),
        ext: FeeBumpTransactionExt::V0,
    };
    let signature = payer.decorate(&bump.hash(network.0)?)?;
    let signed = FeeBumpTransactionEnvelope {
        tx: bump,
        signatures: vec![signature].try_into()?,
    };
    Ok(TransactionEnvelope::TxFeeBump(signed).to_xdr(Limits::none())?)
}

/// Signs the authorisations that ask for an account other than the one that sends the transaction.
pub fn sign_auth(
    entries: &[SorobanAuthorizationEntry],
    network: Network,
    keys: &[&Key],
    valid_until_ledger: u32,
) -> Result<Vec<SorobanAuthorizationEntry>, Error> {
    let sign = |entry: &SorobanAuthorizationEntry| {
        let mut entry = entry.clone();
        let network_id = Hash(network.0);
        let invocation = entry.root_invocation.clone();
        let (credentials, preimage) = match &mut entry.credentials {
            // The signature of the transaction covers it.
            SorobanCredentials::SourceAccount => return Ok(entry),
            SorobanCredentials::Address(c) => {
                c.signature_expiration_ledger = valid_until_ledger;
                let preimage =
                    HashIdPreimage::SorobanAuthorization(HashIdPreimageSorobanAuthorization {
                        network_id,
                        nonce: c.nonce,
                        signature_expiration_ledger: valid_until_ledger,
                        invocation,
                    });
                (c, preimage)
            }
            // Since protocol 30: the address is part of what is signed.
            SorobanCredentials::AddressV2(c) => {
                c.signature_expiration_ledger = valid_until_ledger;
                let preimage = HashIdPreimage::SorobanAuthorizationWithAddress(
                    HashIdPreimageSorobanAuthorizationWithAddress {
                        network_id,
                        nonce: c.nonce,
                        signature_expiration_ledger: valid_until_ledger,
                        address: c.address.clone(),
                        invocation,
                    },
                );
                (c, preimage)
            }
            SorobanCredentials::AddressWithDelegates(c) => {
                return Err(Error::NoKeyFor(format!(
                    "{} with delegates",
                    c.address_credentials.address
                )));
            }
        };
        let owner = keys
            .iter()
            .find(|k| ScAddress::Account(k.account.clone()) == credentials.address);
        let key = owner.ok_or_else(|| Error::NoKeyFor(credentials.address.to_string()))?;
        let digest: [u8; 32] = Sha256::digest(preimage.to_xdr(Limits::none())?).into();
        let field = |name: &str, bytes: Vec<u8>| -> Result<ScMapEntry, Error> {
            Ok(ScMapEntry {
                key: ScVal::Symbol(ScSymbol(name.try_into()?)),
                val: ScVal::Bytes(bytes.try_into()?),
            })
        };
        let signature = vec![
            field("public_key", key.public().to_vec())?,
            field("signature", key.secret.sign(&digest).to_bytes().to_vec())?,
        ];
        credentials.signature = ScVal::Vec(Some(
            vec![ScVal::Map(Some(signature.try_into()?))].try_into()?,
        ));
        Ok(entry)
    };
    entries.iter().map(sign).collect()
}

/// Account of a muxed address, for display.
pub fn account_of(source: &MuxedAccount) -> AccountId {
    let key = match source {
        MuxedAccount::Ed25519(k) => k.clone(),
        MuxedAccount::MuxedEd25519(m) => m.ed25519.clone(),
    };
    AccountId(PublicKey::PublicKeyTypeEd25519(key))
}
