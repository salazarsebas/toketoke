extern crate std;

use super::*;
use soroban_sdk::testutils::Ledger;
use std::vec::Vec as V;

const BITS: u32 = 0x207f_ffff;

fn mine(env: &Env, prev: &[u8; 80], time: u32, bits: u32, salt: u32, good: bool) -> [u8; 80] {
    let mut h = [0u8; 80];
    h[..4].copy_from_slice(&salt.to_le_bytes());
    if prev != &[0; 80] {
        h[4..36].copy_from_slice(&Header(prev).hash(&Host(env)));
    }
    h[68..72].copy_from_slice(&time.to_le_bytes());
    h[72..76].copy_from_slice(&bits.to_le_bytes());
    let t = target_from_bits(BITS).unwrap();
    for nonce in 0u32.. {
        h[76..].copy_from_slice(&nonce.to_le_bytes());
        if (U256::from_le_bytes(&Header(&h).hash(&Host(env))) <= t) == good {
            return h;
        }
    }
    unreachable!()
}

fn setup() -> (Env, BitcoinClientClient<'static>, [u8; 80]) {
    let env = Env::default();
    env.cost_estimate().budget().reset_unlimited();
    env.ledger().set_timestamp(1_800_000_000);
    let g = mine(&env, &[0; 80], 1_700_000_000, BITS, 0, true);
    let params = Params {
        pow_limit_bits: BITS,
        retarget: false,
        challenge: Bytes::new(&env),
    };
    let id = env.register(
        BitcoinClient,
        (
            params,
            0u32,
            Bytes::from_array(&env, &g),
            Period {
                bits: BITS,
                first_time: 0,
            },
        ),
    );
    let c = BitcoinClientClient::new(&env, &id);
    (env, c, g)
}

fn chain(env: &Env, from: &[u8; 80], n: u32, salt: u32) -> V<[u8; 80]> {
    let mut v: V<[u8; 80]> = V::new();
    for _ in 0..n {
        let p = *v.last().unwrap_or(from);
        v.push(mine(env, &p, Header(&p).time() + 600, BITS, salt, true));
    }
    v
}

fn join(env: &Env, v: &[[u8; 80]]) -> Bytes {
    let mut b = Bytes::new(env);
    for h in v {
        b.append(&Bytes::from_array(env, h));
    }
    b
}

fn code<T: std::fmt::Debug, E: std::fmt::Debug>(
    r: Result<Result<T, E>, Result<soroban_sdk::Error, soroban_sdk::InvokeError>>,
) -> u32 {
    r.unwrap_err().unwrap().get_code()
}

#[test]
fn heavier_branch_wins_and_an_equal_one_does_not() {
    let (env, c, g) = setup();
    let none = Vec::new(&env);
    let a = chain(&env, &g, 5, 1);
    assert_eq!(c.submit(&0, &join(&env, &a), &none), 5);
    let b = chain(&env, &a[1], 3, 2);
    assert_eq!(
        code(c.try_submit(&2, &join(&env, &b), &none)),
        Error::NotBetter as u32
    );
    let b = chain(&env, &a[1], 4, 2);
    assert_eq!(c.submit(&2, &join(&env, &b), &none), 6);
    assert_eq!(
        c.hash_at(&3).unwrap().to_array(),
        Header(&b[0]).hash(&Host(&env))
    );
    assert_eq!(c.hash_at(&7), None);
    // Repeating what is known changes nothing.
    assert_eq!(
        code(c.try_submit(&2, &join(&env, &b), &none)),
        Error::NotBetter as u32
    );
}

#[test]
fn bad_headers_are_refused() {
    let (env, c, g) = setup();
    let none = Vec::new(&env);
    let t = Header(&g).time();
    let try1 = |h: [u8; 80]| code(c.try_submit(&0, &Bytes::from_array(&env, &h), &none));
    assert_eq!(
        try1(mine(&env, &g, t + 600, BITS, 0, false)),
        Error::NotEnoughWork as u32
    );
    assert_eq!(
        try1(mine(&env, &g, t, BITS, 0, true)),
        Error::TimeTooOld as u32
    );
    assert_eq!(
        try1(mine(&env, &g, 1_800_007_201, BITS, 0, true)),
        Error::TimeTooNew as u32
    );
    assert_eq!(
        try1(mine(&env, &g, t + 600, 0x207f_fffe, 0, true)),
        Error::WrongDifficulty as u32
    );
    let a = chain(&env, &g, 2, 1);
    assert_eq!(try1(a[1]), Error::NotLinked as u32);
    assert_eq!(
        code(c.try_submit(&1, &join(&env, &a), &none)),
        Error::UnknownBlock as u32
    );
    assert_eq!(
        code(c.try_submit(&0, &Bytes::from_array(&env, &[0; 79]), &none)),
        Error::BadLength as u32
    );
}

/// Two relayers at once, or one that starts a little lower to be safe.
#[test]
fn a_repeated_header_is_not_a_reorganization() {
    use soroban_sdk::testutils::Events;
    let (env, c, g) = setup();
    let none = Vec::new(&env);
    let a = chain(&env, &g, 4, 1);
    c.submit(&0, &join(&env, &a[..2]), &none);
    c.submit(&1, &join(&env, &a[1..3]), &none);
    assert_eq!(env.events().all().events().len(), 1, "only the new tip");
    let b = chain(&env, &a[1], 3, 2);
    c.submit(&2, &join(&env, &b), &none);
    assert_eq!(env.events().all().events().len(), 2);
}

/// Real blocks around a change of difficulty, with their signatures.
#[test]
fn the_public_signet_is_followed() {
    let v: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/signet.json")).unwrap();
    let env = Env::default();
    env.ledger().set_timestamp(1_800_000_000);
    let bytes =
        |v: &serde_json::Value| Bytes::from_slice(&env, &hex::decode(v.as_str().unwrap()).unwrap());
    let number = |v: &serde_json::Value| u32::try_from(v.as_u64().unwrap()).unwrap();
    let params = Params {
        pow_limit_bits: 0x1e03_77ae,
        retarget: true,
        challenge: Bytes::from_array(&env, &signet::DEFAULT_CHALLENGE),
    };
    let period = Period {
        bits: number(&v["period"]["bits"]),
        first_time: number(&v["period"]["first_time"]),
    };
    let start = number(&v["checkpoint_start"]);
    let id = env.register(
        BitcoinClient,
        (params, start, bytes(&v["checkpoint"]), period),
    );
    let c = BitcoinClientClient::new(&env, &id);
    let submit = |b: &serde_json::Value, coinbase: Bytes, recovery_id: u32| {
        let sig = BlockSig {
            coinbase,
            siblings: bytes(&b["siblings"]),
            recovery_id,
        };
        let sigs = Vec::from_array(&env, [sig]);
        c.try_submit(&(number(&b["height"]) - 1), &bytes(&b["header"]), &sigs)
            .is_ok()
    };
    for b in v["blocks"].as_array().unwrap() {
        let coinbase = bytes(&b["coinbase"]);
        // A signature belongs to its block, and a block needs one.
        let mut changed = coinbase.clone();
        changed.set(4, 2);
        assert!((0..4).all(|id| !submit(b, changed.clone(), id)));
        assert!(
            c.try_submit(&c.height(), &bytes(&b["header"]), &Vec::new(&env))
                .is_err()
        );
        assert!((0..2).any(|id| submit(b, coinbase.clone(), id)));
        assert_eq!(c.height(), number(&b["height"]));
    }
    // One mined block without a signature is worth nothing here.
    let tip = &v["blocks"][2]["header"];
    let raw: [u8; 80] = hex::decode(tip.as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    let mut h = raw;
    h[4..36].copy_from_slice(&Header(&raw).hash(&Host(&env)));
    assert!(
        c.try_submit(&c.height(), &Bytes::from_array(&env, &h), &Vec::new(&env))
            .is_err()
    );
}
