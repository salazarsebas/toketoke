extern crate std;

use super::*;
use soroban_sdk::testutils::{Address as _, EnvTestConfig, Ledger};
use soroban_sdk::vec;

const DAY: u64 = 86_400;

struct World {
    env: Env,
    issuer: IssuerClient<'static>,
    token: TokenClient<'static>,
    bridge: Address,
    user: Address,
}

fn world() -> World {
    let env = Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    });
    env.mock_all_auths();
    env.ledger().set_timestamp(1_800_000_000);
    let asset = env
        .register_stellar_asset_contract_v2(Address::generate(&env))
        .address();
    let bridge = Address::generate(&env);
    let rules = Rules {
        bridge: bridge.clone(),
        token: asset.clone(),
        burst: 300,
        per_day: 2_400,
        ceiling: 1_000,
    };
    let id = env.register(Issuer, (rules,));
    StellarAssetClient::new(&env, &asset).set_admin(&id);
    let user = Address::generate(&env);
    World {
        issuer: IssuerClient::new(&env, &id),
        token: TokenClient::new(&env, &asset),
        bridge,
        user,
        env,
    }
}

impl World {
    fn mint(&self, key: u8, amount: i128) -> Option<Error> {
        let pay = vec![&self.env, (self.user.clone(), amount)];
        self.issuer
            .try_mint(&BytesN::from_array(&self.env, &[key; 32]), &pay)
            .err()
            .map(|e| Error::try_from(e.unwrap()).unwrap())
    }

    fn wait(&self, seconds: u64) {
        self.env
            .ledger()
            .set_timestamp(self.env.ledger().timestamp() + seconds);
    }
}

#[test]
fn a_key_creates_tokens_once() {
    let w = world();
    assert_eq!(w.mint(1, 10), None);
    assert_eq!(w.mint(1, 10), Some(Error::KeyUsed));
    w.issuer.void(&BytesN::from_array(&w.env, &[2; 32]));
    assert_eq!(w.mint(2, 10), Some(Error::KeyUsed));
    assert!(w.issuer.used(&BytesN::from_array(&w.env, &[2; 32])));
    assert!(!w.issuer.used(&BytesN::from_array(&w.env, &[3; 32])));
    // A call that failed uses nothing up.
    assert_eq!(w.mint(3, 0), Some(Error::BadAmount));
    assert_eq!(w.mint(3, 301), Some(Error::TooFast));
    assert_eq!(w.mint(3, 10), None);
    assert_eq!(w.token.balance(&w.user), 20);
}

#[test]
fn the_limit_refills_a_little_every_second() {
    let w = world();
    assert_eq!(w.mint(1, 300), None);
    assert_eq!(w.mint(2, 1), Some(Error::TooFast));
    // 2,400 a day are one every 36 seconds.
    w.wait(35);
    assert_eq!(w.mint(2, 1), Some(Error::TooFast));
    w.wait(1);
    assert_eq!(w.mint(2, 1), None);
    w.wait(DAY);
    assert_eq!(w.issuer.available(), 300);
    // Burning does not make room for more at once.
    w.issuer.burn(&0);
    assert_eq!(w.mint(3, 300), None);
}

#[test]
fn the_ceiling_counts_what_was_not_burned_here() {
    let w = world();
    for key in 1..=3 {
        assert_eq!(w.mint(key, 300), None);
        w.wait(DAY);
    }
    assert_eq!(w.mint(4, 101), Some(Error::TooMuch));
    // A holder destroys tokens without us. That never frees anything.
    w.token.burn(&w.user, &500);
    assert_eq!(w.mint(4, 101), Some(Error::TooMuch));
    w.token.transfer(&w.user, &w.bridge, &400);
    w.issuer.burn(&400);
    assert_eq!(
        (w.issuer.state().issued, w.token.balance(&w.bridge)),
        (500, 0)
    );
    assert_eq!(w.mint(4, 101), None);
}

#[test]
fn only_the_bridge_is_served() {
    let w = world();
    w.env.set_auths(&[]);
    let key = BytesN::from_array(&w.env, &[1; 32]);
    assert!(
        w.issuer
            .try_mint(&key, &vec![&w.env, (w.user.clone(), 1)])
            .is_err()
    );
    assert!(w.issuer.try_void(&key).is_err());
    assert!(w.issuer.try_burn(&1).is_err());
}
