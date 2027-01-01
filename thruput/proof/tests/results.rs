#![allow(clippy::unwrap_used)]

mod common;

use arbitrary::{Arbitrary, Unstructured};
use common::{LARGE, OUTCOME, REAL, TRANSACTION, noise, sha256};
use stellar_xdr::{
    Hash, InnerTransactionResultResult, InvokeHostFunctionResult, Limited, Limits, OperationResult,
    OperationResultTr, ReadXdr, TransactionResult, TransactionResultExt, TransactionResultPair,
    TransactionResultResult, TransactionResultSet, WriteXdr,
};
use toketoke_stellar_proof::results::{Outcome, Walk};
use toketoke_stellar_proof::xdr::Reader;
use toketoke_stellar_proof::{Bytes32, Result};

fn read(bytes: &[u8], wanted: Bytes32) -> Result<Outcome> {
    let mut walk = Walk::new(wanted);
    walk.read(bytes)?;
    walk.finish()
}

fn bytes(set: &TransactionResultSet) -> Vec<u8> {
    set.to_xdr(Limits::none()).unwrap()
}

fn invoked(operations: &[OperationResult]) -> Outcome {
    let found = operations.iter().find_map(|operation| match operation {
        OperationResult::OpInner(OperationResultTr::InvokeHostFunction(
            InvokeHostFunctionResult::Success(hash),
        )) => Some(hash.0),
        _ => None,
    });
    found.map_or(Outcome::Nothing, Outcome::Success)
}

/// What Stellar's own types say about a transaction.
fn expected(pair: &TransactionResultPair) -> Outcome {
    match &pair.result.result {
        TransactionResultResult::TxSuccess(operations) => invoked(operations),
        TransactionResultResult::TxFeeBumpInnerSuccess(inner) => match &inner.result.result {
            InnerTransactionResultResult::TxSuccess(operations) => invoked(operations),
            _ => Outcome::Nothing,
        },
        _ => Outcome::Nothing,
    }
}

#[test]
fn finds_every_transaction_of_testnet() {
    for recorded in [REAL, LARGE] {
        let set = TransactionResultSet::from_xdr(recorded.results, Limits::none()).unwrap();
        for pair in set.results.iter() {
            assert_eq!(
                read(recorded.results, pair.transaction_hash.0),
                Ok(expected(pair))
            );
        }
        assert_eq!(read(recorded.results, [7; 32]), Ok(Outcome::NotSeen));
    }
    assert_eq!(
        read(REAL.results, *TRANSACTION),
        Ok(Outcome::Success(sha256(OUTCOME)))
    );
}

fn pair(hash: u8, result: TransactionResultResult) -> TransactionResultPair {
    TransactionResultPair {
        transaction_hash: Hash([hash; 32]),
        result: TransactionResult {
            fee_charged: 100,
            result,
            ext: TransactionResultExt::V0,
        },
    }
}

/// Reads the start of `tail` as a `T`, and gives the bytes of it.
fn head<T: ReadXdr>(tail: &[u8]) -> Option<Vec<u8>> {
    let mut rest = Limited::new(tail, Limits::none());
    T::read_xdr(&mut rest).ok()?;
    Some(tail[..tail.len() - rest.inner.len()].to_vec())
}

/// Every code of every operation there is, and those around them that there are not.
#[test]
fn knows_exactly_the_codes_that_stellar_knows() {
    let mut known = 0;
    for kind in 0..40_i32 {
        for code in -40..5_i32 {
            let tail = [
                &0_i32.to_be_bytes(),
                &kind.to_be_bytes(),
                &code.to_be_bytes(),
                &[0; 400][..],
            ]
            .concat();
            let Some(operation) = head::<OperationResult>(&tail) else {
                let set = [&[0, 0, 0, 1][..], &[1; 32], &[0; 12], &[0, 0, 0, 1], &tail].concat();
                assert!(
                    read(&set, [1; 32]).is_err(),
                    "operation {kind} has no code {code}"
                );
                continue;
            };
            let set = [
                &[0, 0, 0, 1][..],
                &[1; 32],
                &[0; 12],
                &[0, 0, 0, 1],
                &operation,
                &[0; 4],
            ]
            .concat();
            let theirs = TransactionResultSet::from_xdr(&set, Limits::none()).unwrap();
            assert_eq!(
                read(&set, [1; 32]),
                Ok(expected(&theirs.results[0])),
                "operation {kind}, code {code}"
            );
            known += 1;
        }
    }
    for code in -40..5_i32 {
        let operation = head::<OperationResult>(&[&code.to_be_bytes(), &[0; 400][..]].concat());
        let set = [
            &[0, 0, 0, 1][..],
            &[1; 32],
            &[0; 12],
            &[0, 0, 0, 1],
            &code.to_be_bytes(),
            &[0; 4],
        ]
        .concat();
        assert_eq!(
            read(&set, [1; 32]).is_ok(),
            operation.is_some() && code != 0,
            "code {code} of an operation"
        );
        let set = [
            &[0, 0, 0, 1][..],
            &[1; 32],
            &[0; 8],
            &code.to_be_bytes(),
            &[0; 400],
        ]
        .concat();
        let theirs = head::<TransactionResultSet>(&set);
        let set = theirs.clone().unwrap_or(set);
        // With nothing but zeros a failed fee bump says that the transaction inside succeeded.
        let sound = theirs.is_some() && code != -13;
        assert_eq!(
            read(&set, [1; 32]).is_ok(),
            sound,
            "code {code} of a transaction"
        );
    }
    assert_eq!(known, 194);
}

/// A fee bump says twice how it went. Both have to say the same.
#[test]
fn a_fee_bump_cannot_contradict_itself() {
    let set = TransactionResultSet::from_xdr(REAL.results, Limits::none()).unwrap();
    let TransactionResultResult::TxFeeBumpInnerSuccess(inner) = ({
        let own = set
            .results
            .iter()
            .find(|pair| pair.transaction_hash.0 == *TRANSACTION)
            .unwrap();
        match own.result.result.clone() {
            TransactionResultResult::TxSuccess(operations) => {
                TransactionResultResult::TxFeeBumpInnerSuccess(
                    stellar_xdr::InnerTransactionResultPair {
                        transaction_hash: Hash([9; 32]),
                        result: stellar_xdr::InnerTransactionResult {
                            fee_charged: 1,
                            result: InnerTransactionResultResult::TxSuccess(operations),
                            ext: stellar_xdr::InnerTransactionResultExt::V0,
                        },
                    },
                )
            }
            bump => bump,
        }
    }) else {
        panic!()
    };
    let one = |result| {
        bytes(&TransactionResultSet {
            results: [pair(1, result)].try_into().unwrap(),
        })
    };
    let good = one(TransactionResultResult::TxFeeBumpInnerSuccess(
        inner.clone(),
    ));
    assert_eq!(read(&good, [1; 32]), Ok(Outcome::Success(sha256(OUTCOME))));
    // The inner transaction is not the one that Stellar lists.
    assert_eq!(read(&good, [9; 32]), Ok(Outcome::NotSeen));
    assert!(
        read(
            &one(TransactionResultResult::TxFeeBumpInnerFailed(inner.clone())),
            [1; 32]
        )
        .is_err()
    );
    let mut failed = inner;
    failed.result.result = InnerTransactionResultResult::TxBadSeq;
    assert!(
        read(
            &one(TransactionResultResult::TxFeeBumpInnerSuccess(
                failed.clone()
            )),
            [1; 32]
        )
        .is_err()
    );
    assert_eq!(
        read(
            &one(TransactionResultResult::TxFeeBumpInnerFailed(failed)),
            [1; 32]
        ),
        Ok(Outcome::Nothing)
    );
}

/// A failed transaction can carry the success of one of its operations. It did not happen.
#[test]
fn a_failed_transaction_counts_for_nothing() {
    let call = OperationResult::OpInner(OperationResultTr::InvokeHostFunction(
        InvokeHostFunctionResult::Success(Hash([5; 32])),
    ));
    let set = |result| {
        bytes(&TransactionResultSet {
            results: [pair(1, result)].try_into().unwrap(),
        })
    };
    let calls: stellar_xdr::VecM<_> = [call].try_into().unwrap();
    assert_eq!(
        read(
            &set(TransactionResultResult::TxSuccess(calls.clone())),
            [1; 32]
        ),
        Ok(Outcome::Success([5; 32]))
    );
    assert_eq!(
        read(&set(TransactionResultResult::TxFailed(calls)), [1; 32]),
        Ok(Outcome::Nothing)
    );
}

/// A balance id is 32 bytes that somebody can choose, so a whole result can be hidden in some of them.
#[test]
fn nothing_inside_of_a_result_is_one() {
    let mut all = pair(1, TransactionResultResult::TxBadSeq);
    let creation = |id| {
        OperationResult::OpInner(OperationResultTr::CreateClaimableBalance(
            stellar_xdr::CreateClaimableBalanceResult::Success(
                stellar_xdr::ClaimableBalanceId::ClaimableBalanceIdTypeV0(Hash(id)),
            ),
        ))
    };
    all.result.result = TransactionResultResult::TxSuccess(
        [creation([7; 32]), creation([0; 32])].try_into().unwrap(),
    );
    let set = bytes(&TransactionResultSet {
        results: [all].try_into().unwrap(),
    });
    assert!(set.windows(32).any(|part| part == [7; 32]));
    assert_eq!(read(&set, [7; 32]), Ok(Outcome::NotSeen));
}

#[test]
fn a_transaction_is_there_once() {
    let twice = [
        pair(1, TransactionResultResult::TxBadSeq),
        pair(1, TransactionResultResult::TxTooLate),
    ];
    assert!(
        read(
            &bytes(&TransactionResultSet {
                results: twice.try_into().unwrap()
            }),
            [1; 32]
        )
        .is_err()
    );
}

#[test]
fn takes_no_other_length() {
    for length in 0..REAL.results.len() {
        assert!(read(&REAL.results[..length], *TRANSACTION).is_err());
    }
    assert!(read(&[REAL.results, &[0; 4]].concat(), *TRANSACTION).is_err());
    assert_eq!(read(&[0; 4], *TRANSACTION), Ok(Outcome::NotSeen));
}

/// Sets that Stellar's types can express, from noise. Also every place where the walk may stop, through its packed form.
#[test]
fn agrees_with_stellar_about_any_set() {
    let (mut items, mut successes) = (0, 0);
    for seed in 0..3000 {
        let noise = noise(seed, 4000);
        let set = TransactionResultSet::arbitrary(&mut Unstructured::new(&noise)).unwrap();
        let bytes = bytes(&set);
        for pair in set.results.iter().take(3) {
            let wanted = pair.transaction_hash.0;
            let alone = set
                .results
                .iter()
                .filter(|other| other.transaction_hash.0 == wanted)
                .count()
                == 1;
            // Stellar's types allow what Stellar never does: two calls in a transaction, a fee bump that contradicts
            // itself. Those are refused, so only what is accepted is compared.
            let Ok(outcome) = read(&bytes, wanted) else {
                continue;
            };
            assert!(alone);
            assert_eq!(outcome, expected(pair));
            successes += 1;

            let mut r = Reader::new(&bytes);
            let mut walk = Walk::new(wanted);
            while !r.is_empty() {
                walk.step(&mut r).unwrap();
                let again = Walk::unpack(&walk.pack()).unwrap();
                assert_eq!(again, walk);
                walk = again;
                items += 1;
            }
            assert_eq!(walk.finish(), Ok(outcome));
        }
    }
    println!("{successes} transactions, {items} items");
    assert!(successes > 100 && items > 1000);
}

/// One changed byte: refused, or read like Stellar reads it.
#[test]
fn never_reads_something_else_than_stellar() {
    for at in 0..REAL.results.len() {
        for change in [1, 2, 4, 8, 0x80, 0xff] {
            let mut changed = REAL.results.to_vec();
            changed[at] ^= change;
            let Ok(outcome) = read(&changed, *TRANSACTION) else {
                continue;
            };
            let theirs = TransactionResultSet::from_xdr(&changed, Limits::none()).unwrap();
            let own = theirs
                .results
                .iter()
                .find(|pair| pair.transaction_hash.0 == *TRANSACTION);
            assert_eq!(outcome, own.map_or(Outcome::NotSeen, expected));
        }
    }
}

/// Where the walk may stop. The builder finds the same places in another language, and its test reads the same files.
#[test]
fn the_builder_knows_where_to_cut() {
    for (results, cuts) in [
        (REAL.results, include_str!("../../fixtures/real/cuts.json")),
        (
            LARGE.results,
            include_str!("../../fixtures/large/cuts.json"),
        ),
    ] {
        let (mut r, mut walk) = (Reader::new(results), Walk::new([0; 32]));
        let mut found = Vec::new();
        while !r.is_empty() {
            walk.step(&mut r).unwrap();
            let mut rest = r.clone();
            let left = std::iter::from_fn(|| rest.take(1).ok()).count();
            found.push((results.len() - left).to_string());
        }
        assert_eq!(format!("[{}]", found.join(",")), cuts.trim());
    }
}
