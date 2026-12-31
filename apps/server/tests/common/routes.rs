//! Routes on made up networks: a deployment entry, its guardians and what they do.

use std::sync::Arc;

use bitcoin::secp256k1::SecretKey;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use stellar_xdr::{Limits, WriteXdr};
use toketoke_attestation::ed25519_message;
use toketoke_chains::scval;
use toketoke_chains::vault::{self, Deposit, Guardians, Release, Vault, guardian, sign};
use toketoke_server::chain::GuardianSet;
use toketoke_server::chain::fake::Fake;
use toketoke_server::router;
use toketoke_server::routes::fake::FakeVault;
use toketoke_server::routes::{Deployment, Route, vault_route};

use crate::common::{ACCOUNT, Test, start};

/// The same guardians serve every route.
const OPERATORS: [u8; 3] = [1, 2, 3];
const COSIGNERS: [u8; 2] = [11, 12];
pub const MINIMUM: u64 = 10_000;
pub const MAXIMUM: u64 = 10_000_000;

fn contract(n: u8) -> String {
    stellar_strkey::Contract([n; 32])
        .to_string()
        .as_str()
        .into()
}

fn secret(n: u8) -> SecretKey {
    SecretKey::from_slice(&[n; 32]).expect("a key")
}

fn names(keys: &[u8]) -> Vec<String> {
    let mut names: Vec<String> = keys
        .iter()
        .map(|n| hex::encode(guardian(&secret(*n))))
        .collect();
    names.sort();
    names
}

/// An entry of `routes` in the deployment file. `n` sets this network apart from the others.
pub fn deployment(asset: &str, n: u8) -> Deployment {
    let (kind, chain, decimals) = match asset {
        "eth" => ("ethereum", "eip155:11155111", 18),
        "sol" => ("solana", "solana:EtWTRABZaYq6iMfeYKouRu166VU2xqa1", 9),
        _ => ("starknet", "starknet:SN_SEPOLIA", 18),
    };
    serde_json::from_value(json!({
        "asset": asset, "kind": kind, "chain": chain, "chain_name": format!("Test {asset}"),
        "name": asset, "symbol": asset.to_uppercase(), "decimals": decimals,
        "network": hex::encode([n; 32]), "vault": hex::encode([n + 1; 32]),
        "vault_address": format!("0x{}", hex::encode([n + 1; 20])), "coin": "", "start": 1,
        "explorer": "https://explorer.example/?cluster=devnet",
        "contracts": { "gateway": contract(n), "issuer": contract(n + 1), "token": contract(n + 2),
                       "operators": contract(n + 3), "cosigners": contract(n + 4) },
        "token_asset": format!("tk{}:{ACCOUNT}", asset.to_uppercase()),
        "guardians": { "operators": names(&OPERATORS), "operator_quorum": 2,
                       "cosigners": names(&COSIGNERS), "cosigner_quorum": 2 },
        "rules": { "minimum": MINIMUM.to_string(), "maximum": MAXIMUM.to_string(), "burst": MAXIMUM.to_string(),
                   "per_day": "100000000", "fee_min": "1000", "fee_ppm": "1000", "withdrawal_minimum": "10000" },
        "derivation": {}
    }))
    .expect("an entry")
}

pub struct Network {
    pub route: Arc<Route>,
    pub vault: FakeVault,
}

fn network(asset: &str, n: u8) -> Network {
    let deployment = deployment(asset, n);
    let route = vault_route(&deployment, [9; 32]).expect("a route");
    let list = |keys: &[String]| {
        keys.iter()
            .map(|k| hex::decode(k).expect("hex").try_into().expect("20"))
            .collect()
    };
    let guardians = Guardians {
        operators: list(&deployment.guardians.operators),
        operator_quorum: 2,
        cosigners: list(&deployment.guardians.cosigners),
        cosigner_quorum: 2,
    };
    let vault = FakeVault::new(route, guardians, MAXIMUM);
    let route = Route::new(deployment, Box::new(vault.clone())).expect("a route");
    Network {
        route: Arc::new(route),
        vault,
    }
}

/// A server with these routes, and its bridge already read.
pub async fn start_routes(name: &str, assets: &[&str]) -> Option<(Test, Vec<Network>)> {
    let mut t = start(name).await?;
    let networks: Vec<Network> = (20u8..)
        .step_by(10)
        .zip(assets)
        .map(|(n, asset)| network(asset, n))
        .collect();
    let routes = networks.iter().map(|n| n.route.clone()).collect();
    let fake = Fake::default();
    let chains = Arc::new(Fake(fake.0, routes));
    register(&chains, &networks);
    t.app.chains = chains.clone();
    t.chains = chains;
    t.router = router(t.app.clone());
    t.run("snapshot").await;
    for network in &networks {
        t.run(&network.kind()).await;
    }
    Some((t, networks))
}

/// The registries of each group, as they are on Stellar.
fn register(chains: &Fake, networks: &[Network]) {
    let mut state = chains.state();
    for network in networks {
        let c = &network.route.deployment.contracts;
        for (registry, keys) in [(&c.operators, &OPERATORS[..]), (&c.cosigners, &COSIGNERS)] {
            let keys = keys.iter().map(|k| ed25519(*k).verifying_key().to_bytes());
            let set = GuardianSet {
                keys: keys.collect(),
                threshold: 2,
                revoked: 0,
            };
            state.registries.insert(registry.clone(), set);
        }
    }
}

fn ed25519(n: u8) -> SigningKey {
    SigningKey::from_bytes(&[n; 32])
}

impl Network {
    pub fn kind(&self) -> String {
        format!("route:{}", self.route.asset())
    }

    pub fn asset(&self) -> &str {
        self.route.asset()
    }

    /// Whole units as an amount on the network.
    pub fn external(&self, units: u64) -> Value {
        self.route.amount(units, self.route.deployment.decimals)
    }

    pub async fn deposit(&self, t: &Test, key: &str, to: &str, units: u64) -> Value {
        let body = json!({
            "asset": self.asset(), "source_chain": self.route.deployment.chain,
            "destination_chain": "stellar:testnet", "amount": self.external(units), "recipient": to,
        });
        let (status, transfer) = t
            .request("POST", "/v1/transfers", Some(body), Some(key))
            .await;
        assert!(status.is_success(), "{status} {transfer}");
        transfer
    }

    pub async fn withdrawal(&self, t: &Test, key: &str, units: u64) -> Value {
        let body = json!({
            "asset": self.asset(), "source_chain": "stellar:testnet",
            "destination_chain": self.route.deployment.chain,
            "amount": { "units": units.to_string(), "decimals": 7 },
            "recipient": format!("0x{}", hex::encode([5; 32])), "sender": ACCOUNT,
        });
        let (status, transfer) = t
            .request("POST", "/v1/transfers", Some(body), Some(key))
            .await;
        assert!(status.is_success(), "{status} {transfer}");
        transfer
    }

    /// One guardian's attestation of the deposit a `credits` entry names, as the program of a guardian makes it.
    pub async fn attestation(&self, work: &Value, group: usize, n: u8) -> Value {
        self.attestation_until(work, group, n, crate::common::expiry(2))
            .await
    }

    pub async fn attestation_until(&self, work: &Value, group: usize, n: u8, expiry: i64) -> Value {
        let id: [u8; 32] = hex::decode(work["id"].as_str().expect("an id"))
            .expect("hex")
            .try_into()
            .expect("32");
        let found = self.vault.deposit(&id, "").await.expect("the vault");
        let deposit: Deposit = found.expect("a final deposit");
        let c = &self.route.deployment.contracts;
        let registry = [&c.operators, &c.cosigners][group];
        let registry = stellar_strkey::Contract::from_string(registry).expect("an address");
        let to = work["to"].as_str().expect("a recipient");
        let salt = u32::try_from(work["salt"].as_u64().expect("a salt")).expect("u32");
        let party = toketoke_server::routes::party(to).expect("an address");
        assert_eq!(
            self.vault.route().commit(salt, &party),
            deposit.commit,
            "the address stands for the recipient"
        );
        let recipient = scval::parse_address(to)
            .expect("an address")
            .to_xdr(Limits::none())
            .expect("xdr");
        let expiry = u64::try_from(expiry).expect("a time");
        let digest = self
            .vault
            .route()
            .credit(&deposit, recipient, registry.0, 1, expiry)
            .digest();
        let signature = ed25519(n).sign(&ed25519_message(&digest));
        json!({ "asset": self.asset(), "id": work["id"], "guardian_set": 1, "expiry": expiry,
                "key": hex::encode(ed25519(n).verifying_key().to_bytes()),
                "signature": hex::encode(signature.to_bytes()) })
    }

    /// One guardian's signature of the release of a withdrawal.
    pub async fn signature(&self, t: &Test, id: &str, n: u8) -> Value {
        let bytes: [u8; 32] = hex::decode(id).expect("hex").try_into().expect("32");
        let gateway = &self.route.deployment.contracts.gateway;
        let burned = t.chains.state().burned[&(gateway.clone(), bytes)].clone();
        let release = Release {
            id: bytes,
            recipient: burned.recipient,
            units: burned.units,
        };
        let digest = self.vault.route().release(&release).digest();
        json!({ "asset": self.asset(), "id": id, "guardian": hex::encode(vault::guardian(&secret(n))),
                "signature": hex::encode(sign(&secret(n), &digest)) })
    }
}

async fn post(t: &Test, path: &str, body: Value) -> u16 {
    let (status, _) = t.request("POST", path, Some(body), None).await;
    status.as_u16()
}

/// Guardians sign all that they are asked to. `groups` says which of the two take part.
pub async fn guardians(t: &Test, networks: &[Network], groups: &[usize]) {
    let (status, work) = t.get("/relay/v1/work").await;
    assert_eq!(status, 200, "{work}");
    let keys = [&OPERATORS[..2], &COSIGNERS[..]];
    for network in networks {
        let ours = |list: &str| {
            let list = work[list].as_array().cloned().unwrap_or_default();
            list.into_iter()
                .filter(|w| w["asset"] == network.asset())
                .collect::<Vec<_>>()
        };
        for group in groups {
            for credit in ours("credits") {
                for n in keys[*group] {
                    let body = network.attestation(&credit, *group, *n).await;
                    assert_eq!(post(t, "/relay/v1/route-attestations", body).await, 204);
                }
            }
            for release in ours("releases") {
                let id = release["id"].as_str().expect("an id");
                for n in keys[*group] {
                    let body = network.signature(t, id, *n).await;
                    assert_eq!(post(t, "/relay/v1/route-signatures", body).await, 204);
                }
            }
        }
    }
}

/// Passes, guardians and final blocks until nothing changes any more.
pub async fn settle(t: &Test, networks: &[Network]) {
    for _ in 0..8 {
        for network in networks {
            t.run(&network.kind()).await;
        }
        guardians(t, networks, &[0, 1]).await;
        for network in networks {
            network.vault.finalize();
        }
    }
}

pub async fn read(t: &Test, transfer: &Value) -> Value {
    let id = transfer["id"].as_str().expect("an id");
    t.get(&format!("/v1/transfers/{id}")).await.1
}

pub fn address(transfer: &Value) -> &str {
    transfer["next_action"]["deposit_address"]["address"]
        .as_str()
        .expect("an address")
}

/// What the wallet's call of `withdraw` does.
pub async fn burn(t: &Test, network: &Network, transfer: &Value, units: u64) {
    let id: Vec<u8> =
        sqlx::query_scalar("SELECT withdrawal_id FROM transfers WHERE asset = $1 AND id = $2")
            .bind(network.asset())
            .bind(toketoke_server::model::parse_id(
                "tr",
                transfer["id"].as_str().expect("an id"),
            ))
            .fetch_one(&t.app.db)
            .await
            .expect("a withdrawal");
    let fee = network.route.deployment.rules.fee(units);
    t.chains.burn(
        &network.route.deployment.contracts.gateway,
        id.try_into().expect("32 bytes"),
        toketoke_server::chain::Burned {
            owner: ACCOUNT.into(),
            units: units - fee,
            fee,
            recipient: [5; 32],
        },
    );
}
