//! A Stellar of our own: three validators whose keys we have, so that it can be made to lie.

use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use stellar_xdr::{
    ContractEvent, ContractEventBody, ContractEventType, ContractEventV0, ContractId,
    ExtensionPoint, Hash, Int128Parts, InvokeHostFunctionResult, InvokeHostFunctionSuccessPreImage,
    LedgerCloseValueSignature, LedgerHeader, LedgerHeaderExt, Limits, NodeId, OperationResult,
    OperationResultTr, PublicKey, ScBytes, ScMap, ScMapEntry, ScSymbol, ScVal, ScpBallot,
    ScpEnvelope, ScpStatement, ScpStatementExternalize, ScpStatementPledges, StellarValue,
    StellarValueExt, StellarValueProposedValue, TimePoint, TransactionResult, TransactionResultExt,
    TransactionResultPair, TransactionResultResult, TransactionResultSet, Uint256, Value, WriteXdr,
};

pub type Bytes32 = [u8; 32];

pub const ESCROW: Bytes32 = [0xe5; 32];
/// When our ledgers close.
pub const CLOSED: u64 = 1_800_000_000;

pub fn sha256(bytes: &[u8]) -> Bytes32 {
    Sha256::digest(bytes).into()
}

pub fn network() -> Bytes32 {
    sha256(b"a network of our own")
}

/// In the order of their public keys.
pub fn validators() -> Vec<SigningKey> {
    let mut keys: Vec<_> = (1..=3)
        .map(|seed| SigningKey::from_bytes(&[seed; 32]))
        .collect();
    keys.sort_by_key(|key| key.verifying_key().to_bytes());
    keys
}

pub fn public(key: &SigningKey) -> Bytes32 {
    key.verifying_key().to_bytes()
}

fn encode(value: &impl WriteXdr) -> Vec<u8> {
    value.to_xdr(Limits::none()).unwrap()
}

fn node(key: Bytes32) -> NodeId {
    NodeId(PublicKey::PublicKeyTypeEd25519(Uint256(key)))
}

fn signature() -> LedgerCloseValueSignature {
    LedgerCloseValueSignature {
        node_id: node([1; 32]),
        signature: vec![1; 64].try_into().unwrap(),
    }
}

/// A value that names a set, as most do.
pub fn value(set: Bytes32) -> StellarValue {
    closed(set, CLOSED)
}

pub fn closed(set: Bytes32, at: u64) -> StellarValue {
    StellarValue {
        tx_set_hash: Hash(set),
        close_time: TimePoint(at),
        upgrades: Default::default(),
        ext: StellarValueExt::Signed(signature()),
    }
}

/// A value whose set the validators dropped.
pub fn dropped(previous: Bytes32) -> StellarValue {
    let mut value = value([0; 32]);
    value.ext = StellarValueExt::EmptyTxSet(StellarValueProposedValue {
        tx_set_hash: Hash([3; 32]),
        previous_ledger_hash: Hash(previous),
        previous_ledger_version: 30,
        lc_value_signature: signature(),
    });
    value
}

pub fn externalize(value: &StellarValue) -> ScpStatementPledges {
    ScpStatementPledges::Externalize(ScpStatementExternalize {
        commit: ScpBallot {
            counter: 1,
            value: Value(encode(value).try_into().unwrap()),
        },
        n_h: 1,
        commit_quorum_set_hash: Hash([8; 32]),
    })
}

/// Signed for `network`.
pub fn sign(
    key: &SigningKey,
    network: Bytes32,
    sequence: u32,
    pledges: ScpStatementPledges,
) -> Vec<u8> {
    let statement = ScpStatement {
        node_id: node(public(key)),
        slot_index: sequence.into(),
        pledges,
    };
    let message = [&network[..], &[0, 0, 0, 1], &encode(&statement)].concat();
    encode(&ScpEnvelope {
        statement,
        signature: key.sign(&message).to_bytes().to_vec().try_into().unwrap(),
    })
}

pub fn header(sequence: u32, previous: Bytes32, results: &[u8]) -> Vec<u8> {
    encode(&LedgerHeader {
        ledger_version: 30,
        previous_ledger_hash: Hash(previous),
        scp_value: value([2; 32]),
        tx_set_result_hash: Hash(sha256(results)),
        bucket_list_hash: Hash([4; 32]),
        ledger_seq: sequence,
        total_coins: 1,
        fee_pool: 1,
        inflation_seq: 0,
        id_pool: 1,
        base_fee: 100,
        base_reserve: 5_000_000,
        max_tx_set_size: 100,
        skip_list: [Hash([0; 32]), Hash([0; 32]), Hash([0; 32]), Hash([0; 32])],
        ext: LedgerHeaderExt::V0,
    })
}

/// A set for the ledger after `header`. The contract reads no more of it than its start, so the rest is only length.
pub fn set(header: &[u8], length: usize) -> Vec<u8> {
    let mut set = [&[0, 0, 0, 1][..], &sha256(header)].concat();
    set.resize(length.max(36), 0xab);
    set
}

/// What `submit` takes.
#[derive(Clone)]
pub struct Decision {
    pub sequence: u32,
    pub header: Vec<u8>,
    pub statements: Vec<Vec<u8>>,
    pub set: Vec<u8>,
}

/// An honest decision with this header in it.
pub fn decide(sequence: u32, header: Vec<u8>) -> Decision {
    let set = set(&header, 200);
    let pledges = externalize(&value(sha256(&set)));
    let statements = validators()
        .iter()
        .map(|key| sign(key, network(), sequence + 1, pledges.clone()))
        .collect();
    Decision {
        sequence,
        header,
        statements,
        set,
    }
}

fn symbol(name: &str) -> ScVal {
    ScVal::Symbol(ScSymbol(name.try_into().unwrap()))
}

fn bytes(value: &[u8]) -> ScVal {
    ScVal::Bytes(ScBytes(value.to_vec().try_into().unwrap()))
}

pub fn event(contract: Bytes32, topic: &str, data: ScVal) -> ContractEvent {
    ContractEvent {
        ext: ExtensionPoint::V0,
        contract_id: Some(ContractId(Hash(contract))),
        type_: ContractEventType::Contract,
        body: ContractEventBody::V0(ContractEventV0 {
            topics: [symbol(topic)].try_into().unwrap(),
            data,
        }),
    }
}

/// The event of `contracts/escrow`, as made by `contract`.
pub fn lock(contract: Bytes32, id: Bytes32, recipient: Bytes32, units: i128) -> ContractEvent {
    let entry = |key, val| ScMapEntry {
        key: symbol(key),
        val,
    };
    let units = ScVal::I128(Int128Parts {
        hi: (units >> 64) as i64,
        lo: units as u64,
    });
    let entries = [
        entry("id", bytes(&id)),
        entry("recipient", bytes(&recipient)),
        entry("units", units),
    ];
    event(
        contract,
        "locked",
        ScVal::Map(Some(ScMap(entries.try_into().unwrap()))),
    )
}

pub fn outcome(events: &[ContractEvent]) -> Vec<u8> {
    encode(&InvokeHostFunctionSuccessPreImage {
        return_value: bytes(&[9; 32]),
        events: events.to_vec().try_into().unwrap(),
    })
}

pub fn result(transaction: Bytes32, result: TransactionResultResult) -> TransactionResultPair {
    TransactionResultPair {
        transaction_hash: Hash(transaction),
        result: TransactionResult {
            fee_charged: 100,
            result,
            ext: TransactionResultExt::V0,
        },
    }
}

fn call(outcome: &[u8]) -> stellar_xdr::VecM<OperationResult> {
    let success = InvokeHostFunctionResult::Success(Hash(sha256(outcome)));
    [OperationResult::OpInner(
        OperationResultTr::InvokeHostFunction(success),
    )]
    .try_into()
    .unwrap()
}

pub fn succeeded(transaction: Bytes32, outcome: &[u8]) -> TransactionResultPair {
    result(
        transaction,
        TransactionResultResult::TxSuccess(call(outcome)),
    )
}

pub fn failed(transaction: Bytes32, outcome: &[u8]) -> TransactionResultPair {
    result(
        transaction,
        TransactionResultResult::TxFailed(call(outcome)),
    )
}

pub fn results(all: &[TransactionResultPair]) -> Vec<u8> {
    encode(&TransactionResultSet {
        results: all.to_vec().try_into().unwrap(),
    })
}
