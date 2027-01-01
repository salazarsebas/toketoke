//! A server that serves Thruput, over a made up escrow and bridge.

use ed25519_dalek::SigningKey;
use serde_json::json;
use toketoke_server::chain::GuardianSet;
use toketoke_server::thruput::{Deployment, Lock};

use crate::common::{ACCOUNT, Test, start};

pub const OPERATORS: [u8; 3] = [1, 2, 3];
pub const COSIGNERS: [u8; 3] = [11, 12, 13];
pub const XLM: u64 = 10_000_000;

pub fn contract(n: u8) -> String {
    let id = stellar_strkey::Contract([n; 32]).to_string();
    id.as_str().into()
}

pub fn deployment() -> Deployment {
    serde_json::from_value(json!({
        "rpc": "https://rpc.example", "network": hex::encode([2; 32]), "bridge": hex::encode([3; 32]),
        "bridge_address": "Bridge", "client_address": "Client",
        "contracts": { "escrow": contract(1), "token": contract(4), "operators": contract(6),
                       "cosigners": contract(7) },
        "start": { "stellar": 5, "thruput": "6" },
        "rules": { "minimum": "20000000", "maximum": "10000000000", "burst": "40000000000",
                   "per_day": "400000000000", "ceiling": "4000000000000", "fee_min_in": "1000000",
                   "fee_min_out": "100000", "fee_ceiling": "10000000", "fee_ppm": "1000" }
    }))
    .expect("a deployment")
}

pub fn key(n: u8) -> SigningKey {
    SigningKey::from_bytes(&[n; 32])
}

/// A server that serves the route. 100 XLM are locked and have their tokens.
pub async fn serving(name: &str) -> Option<Test> {
    let t = start(name).await?;
    {
        let mut s = t.chains.state();
        s.thruput.deployment = Some(Box::leak(Box::new(deployment())));
        s.thruput.available = 40 * XLM;
        for (registry, keys) in [(contract(6), OPERATORS), (contract(7), COSIGNERS)] {
            let set = GuardianSet {
                keys: keys.map(|n| key(n).verifying_key().to_bytes()).to_vec(),
                threshold: 2,
                revoked: 0,
            };
            s.registries.insert(registry, set);
        }
        s.thruput.lock([1; 32], lock(100 * XLM));
        s.thruput.paid.insert([1; 32]);
    }
    t.run("snapshot").await;
    Some(t)
}

pub fn lock(units: u64) -> Lock {
    Lock {
        owner: ACCOUNT.into(),
        recipient: [0; 32],
        units,
        fee: XLM,
        at: 1_700_000_000,
    }
}
