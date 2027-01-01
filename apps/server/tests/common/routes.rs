//! Routes on made up networks: a deployment entry, its guardians and what they do.

use std::sync::Arc;

use bitcoin::secp256k1::SecretKey;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use stellar_xdr::{Limits, WriteXdr};
use toketoke_attestation::ed25519_message;
use toketoke_chains::scval;
use toketoke_chains::vault::{
    self, Deposit, Group, Groups, Release, Vault, guardian, refundable, sign,
};
use toketoke_server::chain::GuardianSet;
use toketoke_server::chain::fake::Fake;
use toketoke_server::router;
use toketoke_server::routes::fake::FakeVault;
use toketoke_server::routes::{Deployment, Route, vault_route};

use crate::common::{ACCOUNT, Test, start};

/// The same guardians serve every route.
pub const OPERATORS: [u8; 3] = [1, 2, 3];
pub const COSIGNERS: [u8; 2] = [11, 12];
pub const RECOVERY: [u8; 3] = [21, 22, 23];
/// What the depositor of the tests gets coins back to.
pub const REFUND: [u8; 32] = [6; 32];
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
                       "cosigners": names(&COSIGNERS), "cosigner_quorum": 2,
                       "recovery": names(&RECOVERY), "recovery_quorum": 2 },
        "rules": { "minimum": MINIMUM.to_string(), "maximum": MAXIMUM.to_string(), "burst": MAXIMUM.to_string(),
                   "per_day": "100000000", "fee_min_in": "1000", "fee_min_out": "1000",
                   "fee_ceiling": "5000", "fee_delay": "86400", "fee_ppm": "1000", "withdrawal_minimum": "10000",
                   "quiet": "15724800", "delay": "1209600" },
        "derivation": {}
    }))
    .expect("an entry")
}

pub fn groups(operators: &[u8], cosigners: &[u8]) -> Groups {
    let group = |keys: &[u8]| {
        let mut names: Vec<_> = keys.iter().map(|n| guardian(&secret(*n))).collect();
        names.sort();
        Group { names, quorum: 2 }
    };
    Groups {
        operators: group(operators),
        cosigners: group(cosigners),
        recovery: group(&RECOVERY),
    }
}

/// When an order that guardians sign now ends.
pub fn order_expiry() -> u64 {
    let now = u64::try_from(time::OffsetDateTime::now_utc().unix_timestamp()).expect("a time");
    (now / 1_800 + 3) * 1_800
}

pub struct Network {
    pub route: Arc<Route>,
    pub vault: FakeVault,
}

fn network(asset: &str, n: u8) -> Network {
    let deployment = deployment(asset, n);
    let route = vault_route(&deployment, [9; 32]).expect("a route");
    let vault = FakeVault::new(route, groups(&OPERATORS, &COSIGNERS), MAXIMUM);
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
            "refund_address": format!("0x{}", hex::encode(REFUND)),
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
        let terms = &work["terms"];
        assert_eq!(
            self.commit(terms),
            deposit.commit,
            "the address stands for the recipient and the refund"
        );
        let to = terms["to"].as_str().expect("a recipient");
        let memo = terms["memo"].as_str().map(|m| m.parse().expect("a memo"));
        let recipient = scval::parse_address(to)
            .expect("an address")
            .to_xdr(Limits::none())
            .expect("xdr");
        let expiry = u64::try_from(expiry).expect("a time");
        let digest = self
            .vault
            .route()
            .credit(&deposit, recipient, memo, registry.0, 1, expiry)
            .digest();
        let signature = ed25519(n).sign(&ed25519_message(&digest));
        json!({ "asset": self.asset(), "id": work["id"], "guardian_set": 1, "expiry": expiry,
                "key": hex::encode(ed25519(n).verifying_key().to_bytes()),
                "signature": hex::encode(signature.to_bytes()) })
    }

    /// What the terms of a sweep or a credit stand for, as a guardian computes it.
    pub fn commit(&self, terms: &Value) -> [u8; 32] {
        let to = terms["to"].as_str().expect("a recipient");
        let salt = u32::try_from(terms["salt"].as_u64().expect("a salt")).expect("u32");
        let memo = terms["memo"].as_str().map(|m| m.parse().expect("a memo"));
        let refund: [u8; 32] = hex::decode(terms["refund"].as_str().expect("a refund"))
            .expect("hex")
            .try_into()
            .expect("32");
        let party = toketoke_server::routes::party(to).expect("an address");
        refundable(&self.vault.route().inner(salt, &party, memo), &refund)
    }

    /// One guardian's signature of the sweep that a `sweeps` entry asks for.
    pub fn sweep(&self, work: &Value, n: u8, expiry: u64) -> Value {
        let commit: [u8; 32] = hex::decode(work["commit"].as_str().expect("a commit"))
            .expect("hex")
            .try_into()
            .expect("32");
        assert_eq!(self.commit(&work["terms"]), commit);
        let set = self.vault.net().set;
        let digest = self.vault.route().sweep(commit, set, expiry).digest();
        json!({ "asset": self.asset(), "commit": work["commit"], "guardian_set": set, "expiry": expiry,
                "guardian": hex::encode(vault::guardian(&secret(n))),
                "signature": hex::encode(sign(&secret(n), &digest)) })
    }

    /// One guardian's sign of life.
    pub fn life(&self, n: u8, expiry: u64) -> Value {
        let (set, groups) = {
            let net = self.vault.net();
            (net.set, net.groups.clone())
        };
        let hash = groups.hash().expect("groups");
        let digest = self.vault.route().propose(hash, set, expiry).digest();
        json!({ "gateway": self.route.deployment.contracts.gateway, "guardian_set": set, "expiry": expiry,
                "guardian": hex::encode(vault::guardian(&secret(n))),
                "signature": hex::encode(sign(&secret(n), &digest)) })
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
        let set = self.vault.net().set;
        let digest = self.vault.route().release(&release, set).digest();
        json!({ "asset": self.asset(), "id": id, "guardian_set": set,
                "guardian": hex::encode(vault::guardian(&secret(n))),
                "signature": hex::encode(sign(&secret(n), &digest)) })
    }
}

async fn post(t: &Test, path: &str, body: Value) -> u16 {
    let (status, _) = t.request("POST", path, Some(body), None).await;
    status.as_u16()
}

/// Guardians sign the sweeps that they are asked to.
pub async fn sweeps(t: &Test, networks: &[Network], groups: &[usize]) {
    let (status, work) = t.get("/relay/v1/work").await;
    assert_eq!(status, 200, "{work}");
    let keys = [&OPERATORS[..2], &COSIGNERS[..]];
    for network in networks {
        let asked = work["sweeps"].as_array().cloned().unwrap_or_default();
        for sweep in asked.iter().filter(|w| w["asset"] == network.asset()) {
            for group in groups {
                for n in keys[*group] {
                    let body = network.sweep(sweep, *n, order_expiry());
                    assert_eq!(post(t, "/relay/v1/route-sweeps", body).await, 204);
                }
            }
        }
    }
}

/// What waits at the addresses goes into the vaults, and the server sees it there.
pub async fn take_in(t: &Test, networks: &[Network]) {
    for network in networks {
        t.run(&network.kind()).await;
    }
    sweeps(t, networks, &[0, 1]).await;
    for network in networks {
        t.run(&network.kind()).await;
        network.vault.finalize();
        t.run(&network.kind()).await;
    }
}

/// Guardians sign all that they are asked to. `groups` says which of the two take part.
pub async fn guardians(t: &Test, networks: &[Network], groups: &[usize]) {
    sweeps(t, networks, groups).await;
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
    let fee = network.route.deployment.rules.fee(units, 1_000);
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
