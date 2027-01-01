//! Both chains made up in memory, for tests and load tests. A call takes effect once, like on a real chain, and
//! the counters show whether anything was asked for twice.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use sha2::{Digest, Sha256};

use super::{
    AccountState, Block, BlockTx, Bridge, Built, Call, Chains, Coin, Deposit, DepositScript,
    DepositState, Event, Fate, Member, OrderState, Output, Prepared, Result, Stage, Stop, Tip,
    Txid, Wallet, Withdrawal,
};
use super::{Burned, GatewayEvent, Gateways, GuardianSet, Issuer, Stops};
use crate::routes::{Current, FeePlan, Least, Route};

#[derive(Default)]
pub struct Order {
    pub withdrawals: Vec<[u8; 32]>,
    /// Once broadcast.
    pub confirmations: Option<u64>,
    pub settled: bool,
    /// What its child pays per virtual byte, and the coins it spends.
    pub rate: u64,
    pub fees: Vec<(Txid, u32)>,
}

/// The height of the first block.
const BASE: u64 = 1_000;
/// The ledger of Stellar in which everything is read.
pub const LEDGER: u64 = 7_000;
const FEE_ADDRESS: &str = "tb1qfees";

#[derive(Default)]
pub struct State {
    pub blocks: Vec<Block>,
    mempool: Vec<BlockTx>,
    /// The miners take no payout whose child pays less.
    pub min_rate: u64,
    /// The coins the last approval could choose from.
    pub offered: Vec<Coin>,
    pub credited: BTreeSet<(Txid, u32)>,
    /// Satoshis of tokens that exist.
    pub issued: u64,
    pub withdrawals: BTreeMap<[u8; 32], Withdrawal>,
    pub orders: BTreeMap<Txid, Order>,
    pub events: Vec<Event>,
    prepared: BTreeMap<[u8; 32], Call>,
    sent: BTreeSet<[u8; 32]>,
    applied: BTreeSet<[u8; 32]>,
    nonce: u64,
    /// Calls that changed something.
    pub effects: Vec<String>,
    /// Payouts that were sent at least once.
    pub broadcasts: u32,
    pub payouts_stop_until: Option<u64>,
    /// Orders that are refunds too small to pay for.
    pub cheap: BTreeSet<Txid>,
    /// Orders whose coin something else spent.
    pub lost: BTreeSet<Txid>,
    /// Block rewards.
    pub rewards: Vec<Txid>,
    /// Attestations a credit needs, one unless a test says otherwise.
    pub threshold: Option<u32>,
    /// Withdrawals the bridge refuses to approve.
    pub refused_ids: BTreeSet<[u8; 32]>,
    /// The answer to a credit is lost after it was applied, and the next send says nothing is known yet.
    pub silent_credits: bool,
    /// The process dies at this call to the chains, counted from one.
    pub die_at: Option<u32>,
    pub calls: u32,
    /// The answer to a sent transaction is lost once, after it was applied.
    pub lose_answer: bool,
    /// Ledgers do not close: what is sent stays open.
    pub hold: bool,
    /// Transactions handed over, each time it happens.
    pub sends: u32,

    /// What the gateways of the routes hold. Keys are the gateway's address and the id.
    pub gateway_events: Vec<(String, GatewayEvent)>,
    pub minted: BTreeSet<(String, [u8; 32])>,
    pub burned: BTreeMap<(String, [u8; 32]), Burned>,
    pub route_stops: Stops,
    /// The smallest fees of the gateways. None: 1000 units in both directions.
    pub route_fees: Option<FeePlan>,
    /// The guardian sets of the registries, by address. Version 1 is all there is.
    pub registries: BTreeMap<String, GuardianSet>,
    /// Room of every issuer of a route, unlimited unless a test says otherwise.
    pub room: Option<u64>,
    /// Accounts without the trustline of a route's token.
    pub trustless: BTreeSet<String>,
    /// The credits of routes that changed something.
    pub route_credits: Vec<Call>,
    pub thruput: crate::thruput::fake::State,
}

impl State {
    /// The ledger that takes a sent transaction.
    fn close(&mut self, hash: [u8; 32], call: &Call) -> Fate {
        if !apply(self, call) {
            return Fate::Failed;
        }
        self.applied.insert(hash);
        Fate::Applied
    }

    pub fn height(&self) -> u64 {
        BASE + self.blocks.len() as u64 - 1
    }

    fn fresh(&mut self) -> [u8; 32] {
        self.nonce += 1;
        Sha256::digest(self.nonce.to_le_bytes()).into()
    }

    fn block(&mut self, txs: Vec<BlockTx>) {
        let prev = self.blocks.last().map_or([0; 32], |b| b.hash);
        let hash = self.fresh();
        self.blocks.push(Block { hash, prev, txs });
    }

    fn transaction(&mut self, address: &str, sats: u64) -> BlockTx {
        BlockTx {
            txid: self.fresh(),
            spends: Vec::new(),
            outputs: vec![(address.as_bytes().to_vec(), sats)],
        }
    }

    fn outputs(&self, address: &str) -> Vec<Output> {
        let spent: BTreeSet<(Txid, u32)> = self
            .blocks
            .iter()
            .flat_map(|b| &b.txs)
            .flat_map(|t| t.spends.clone())
            .collect();
        let mined = (BASE..)
            .zip(&self.blocks)
            .flat_map(|(height, b)| b.txs.iter().map(move |t| (Some(height), t)));
        mined
            .chain(self.mempool.iter().map(|t| (None, t)))
            .flat_map(|(height, t)| {
                (0u32..)
                    .zip(&t.outputs)
                    .map(move |(vout, (script, sats))| (height, t.txid, vout, script, *sats))
            })
            .filter(|(_, txid, vout, script, _)| {
                script.as_slice() == address.as_bytes() && !spent.contains(&(*txid, *vout))
            })
            .map(|(height, txid, vout, _, sats)| Output {
                txid,
                vout,
                sats,
                height,
            })
            .collect()
    }

    /// Mines one block with what waits, payouts included if their child pays enough.
    fn mine_one(&mut self) {
        let mut txs = std::mem::take(&mut self.mempool);
        let min_rate = self.min_rate;
        let mut paid = Vec::new();
        for (id, order) in &mut self.orders {
            match order.confirmations {
                Some(0) if order.rate >= min_rate => {
                    paid.push((*id, order.rate, order.fees.clone()))
                }
                Some(n) if n > 0 => order.confirmations = Some(n + 1),
                _ => continue,
            }
            if order.confirmations == Some(0) {
                order.confirmations = Some(1);
            }
        }
        for (id, rate, fees) in paid {
            let held: u64 = self
                .outputs(FEE_ADDRESS)
                .iter()
                .filter(|o| fees.contains(&(o.txid, o.vout)))
                .map(|o| o.sats)
                .sum();
            txs.push(BlockTx {
                txid: id,
                spends: Vec::new(),
                outputs: Vec::new(),
            });
            let change = self.transaction(FEE_ADDRESS, held.saturating_sub(rate * CHILD_SIZE));
            txs.push(BlockTx {
                spends: fees,
                ..change
            });
        }
        self.block(txs);
    }
}

fn index(height: u64) -> usize {
    usize::try_from(height.saturating_sub(BASE)).unwrap_or(usize::MAX)
}

/// Virtual bytes a child is taken to pay for.
const CHILD_SIZE: u64 = 400;

pub struct Fake(pub Mutex<State>, pub Vec<Arc<Route>>);

impl Default for Fake {
    fn default() -> Self {
        let mut state = State::default();
        state.block(Vec::new());
        let funding = state.transaction(FEE_ADDRESS, 1_000_000);
        state.block(vec![funding]);
        Self(Mutex::new(state), Vec::new())
    }
}

pub const GUARDIAN: [u8; 32] = [7; 32];

/// What the fake accepts as a signature of `key` over an outpoint.
pub fn attestation_of(key: &[u8], txid: &Txid) -> Vec<u8> {
    Sha256::new()
        .chain_update(key)
        .chain_update(txid)
        .finalize()
        .to_vec()
}

impl Fake {
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Every call passes here first, which is where a test kills the process.
    pub(crate) fn step(&self) -> MutexGuard<'_, State> {
        let mut s = self.state();
        s.calls += 1;
        assert!(s.die_at != Some(s.calls), "killed by the test");
        s
    }

    /// A payment in a block of its own.
    pub fn pay(&self, address: &str, sats: u64) -> Txid {
        let mut s = self.state();
        let tx = s.transaction(address, sats);
        let txid = tx.txid;
        s.block(vec![tx]);
        txid
    }

    /// A block whose reward goes to the address.
    pub fn reward(&self, address: &str, sats: u64) {
        let mut s = self.state();
        let mut tx = s.transaction(address, sats);
        tx.spends = vec![([0; 32], u32::MAX)];
        s.rewards.push(tx.txid);
        s.block(vec![tx]);
    }

    /// A payment that waits for the next block.
    pub fn pay_unmined(&self, address: &str, sats: u64) -> Txid {
        let mut s = self.state();
        let tx = s.transaction(address, sats);
        let txid = tx.txid;
        s.mempool.push(tx);
        txid
    }

    /// Another transaction took the place of those that wait.
    pub fn replaced(&self) {
        self.state().mempool.clear();
    }

    /// A block that spends one output.
    pub fn spend(&self, txid: Txid, vout: u32) {
        let mut s = self.state();
        let tx = BlockTx {
            txid: s.fresh(),
            spends: vec![(txid, vout)],
            outputs: Vec::new(),
        };
        s.block(vec![tx]);
    }

    pub fn fee_coins(&self) -> Vec<Output> {
        self.state().outputs(FEE_ADDRESS)
    }

    pub fn mine(&self, blocks: u64) {
        let mut s = self.state();
        for _ in 0..blocks {
            s.mine_one();
        }
    }

    /// The last `depth` blocks are replaced by one more, all empty. Returns what was in them.
    pub fn reorg(&self, depth: usize) -> Vec<BlockTx> {
        let mut s = self.state();
        let keep = s.blocks.len().saturating_sub(depth);
        let gone = s.blocks.split_off(keep);
        for _ in 0..=depth {
            s.block(Vec::new());
        }
        gone.into_iter().flat_map(|b| b.txs).collect()
    }

    /// A block with these transactions.
    pub fn include(&self, txs: Vec<BlockTx>) {
        self.state().block(txs);
    }

    pub fn request(&self, id: [u8; 32], owner: &str, recipient: &str, sats: u64) {
        let mut s = self.state();
        let fee_sats = 500.max(sats / 1000);
        s.withdrawals.insert(
            id,
            Withdrawal {
                owner: owner.into(),
                sats: sats - fee_sats,
                fee_sats,
                recipient: recipient.into(),
                stage: Stage::Requested,
                order: None,
                requested_at: 0,
            },
        );
        s.events.push(Event::Requested { id, tx: [1; 32] });
    }
}

fn apply(s: &mut State, call: &Call) -> bool {
    match call {
        Call::Headers | Call::Relocate { .. } => false,
        Call::Release { .. } => {
            let done = s.thruput.release(call);
            if done {
                s.effects.push("release".into());
            }
            done
        }
        Call::RouteCredit {
            gateway, id, units, ..
        } => {
            let done = s.minted.insert((gateway.clone(), *id));
            if done {
                s.effects.push(format!("route-credit {}", hex::encode(id)));
                s.route_credits.push(call.clone());
                let least = s.route_fees.map_or(1_000, |f| f.current.min_in);
                let event = GatewayEvent::Credited {
                    id: *id,
                    fee: least.max(*units / 1_000),
                    tx: [5; 32],
                };
                s.gateway_events.push((gateway.clone(), event));
            }
            done
        }
        Call::Credit { deposit, .. } => {
            let done = s.credited.insert((deposit.txid, deposit.vout));
            if done {
                s.issued += deposit.sats;
                s.effects
                    .push(format!("credit {}", hex::encode(deposit.txid)));
                s.events.push(Event::Credited {
                    txid: deposit.txid,
                    vout: deposit.vout,
                    tx: [2; 32],
                });
            }
            done
        }
        Call::Approve { withdrawals, coins } => {
            s.offered = coins.clone();
            let order: Txid = Sha256::digest(withdrawals.concat()).into();
            for id in withdrawals {
                let Some(w) = s.withdrawals.get_mut(id) else {
                    return false;
                };
                if w.stage != Stage::Requested {
                    return false;
                }
                w.stage = Stage::Approved;
                w.order = Some(order);
                s.issued = s.issued.saturating_sub(w.sats);
            }
            s.orders.insert(
                order,
                Order {
                    withdrawals: withdrawals.clone(),
                    ..Order::default()
                },
            );
            s.events.push(Event::Approved {
                ids: withdrawals.clone(),
                order,
                tx: [3; 32],
            });
            s.effects.push(format!("approve {}", hex::encode(order)));
            true
        }
        Call::Settle { order } => {
            let Some(o) = s.orders.get_mut(order) else {
                return false;
            };
            let done = !std::mem::replace(&mut o.settled, true);
            if done {
                s.effects.push(format!("settle {}", hex::encode(order)));
                s.events.push(Event::Settled {
                    order: *order,
                    tx: [4; 32],
                });
            }
            done
        }
    }
}

#[async_trait]
impl Gateways for Fake {
    fn routes(&self) -> &[Arc<Route>] {
        &self.1
    }

    async fn gateway_events(
        &self,
        gateway: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<GatewayEvent>, String)> {
        let s = self.step();
        let from: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        let new = s.gateway_events.get(from..).unwrap_or_default();
        let found = new.iter().filter(|(g, _)| g == gateway);
        Ok((
            found.map(|(_, e)| e.clone()).collect(),
            s.gateway_events.len().to_string(),
        ))
    }

    async fn gateway_credited(&self, gateway: &str, id: &[u8; 32]) -> Result<bool> {
        Ok(self.step().minted.contains(&(gateway.into(), *id)))
    }

    async fn gateway_withdrawal(&self, gateway: &str, id: &[u8; 32]) -> Result<Option<Burned>> {
        Ok(self.step().burned.get(&(gateway.into(), *id)).cloned())
    }

    async fn gateway_stops(&self, _: &str) -> Result<Stops> {
        Ok(self.step().route_stops)
    }

    async fn gateway_fees(&self, _: &str) -> Result<FeePlan> {
        let least = Least {
            min_in: 1_000,
            min_out: 1_000,
        };
        let unchanged = FeePlan {
            current: least,
            next: least,
            from: 0,
        };
        Ok(self.step().route_fees.unwrap_or(unchanged))
    }

    async fn current_set(&self, registry: &str) -> Result<Current> {
        let threshold = self.guardian_set(registry, 1).await?.threshold;
        Ok(Current { set: 1, threshold })
    }

    async fn guardian_set(&self, registry: &str, version: u32) -> Result<GuardianSet> {
        let set = self.step().registries.get(registry).cloned();
        set.filter(|_| version == 1)
            .ok_or_else(|| super::ChainError::Refused("no such set".into()))
    }

    async fn issuer(&self, issuer: &str) -> Result<Issuer> {
        let s = self.step();
        let route = self
            .1
            .iter()
            .map(|r| &r.deployment.contracts)
            .find(|c| c.issuer == issuer);
        let ours = |gateway: &String| route.is_some_and(|c| c.gateway == *gateway);
        let made = s.route_credits.iter().map(|call| match call {
            Call::RouteCredit { gateway, units, .. } if ours(gateway) => *units,
            _ => 0,
        });
        let burned = s.burned.iter().filter(|((gateway, _), _)| ours(gateway));
        let gone: u64 = burned.map(|(_, b)| b.units).sum();
        let available = s.room.unwrap_or(u64::MAX);
        Ok(Issuer {
            ledger: LEDGER,
            issued: made.sum::<u64>().saturating_sub(gone),
            available,
            remaining: available,
        })
    }

    async fn holder(&self, address: &str, _: &str) -> Result<AccountState> {
        Ok(AccountState {
            exists: true,
            trusts_token: !self.step().trustless.contains(address),
        })
    }
}

impl Fake {
    /// A call of `withdraw` on a gateway.
    pub fn burn(&self, gateway: &str, id: [u8; 32], burned: Burned) {
        let mut s = self.state();
        s.burned.insert((gateway.into(), id), burned);
        let event = GatewayEvent::Withdrawn { id, tx: [6; 32] };
        s.gateway_events.push((gateway.into(), event));
    }
}

#[async_trait]
impl Chains for Fake {
    async fn bridge(&self) -> Result<Bridge> {
        let s = self.step();
        Ok(Bridge {
            ledger: LEDGER,
            ledger_time: 1_700_000_000,
            bridge_contract: "C".to_owned() + &"A".repeat(55),
            bitcoin_client_contract: "CCLIENT".into(),
            guardian_registry_contract: "CREGISTRY".into(),
            issuer_contract: "CISSUER".into(),
            token_contract: "CTOKEN".into(),
            token_asset: "tkBTC:GISSUER".into(),
            guardian_set: 1,
            vault_version: 0,
            guardian_threshold: s.threshold.unwrap_or(1),
            members: vec![Member {
                name: None,
                cosigner: false,
                account: "GOPERATOR".into(),
                vault_key: None,
                attestation_key: Some(hex::encode(GUARDIAN)),
            }],
            issue_available_sats: 300_000_000,
            issue_total_remaining_sats: 10_000_000_000,
            payout_available_sats: 300_000_000,
            minimum_sats: 5_000,
            smallest_coin_sats: 5_000,
            maximum_deposit_sats: 300_000_000,
            maximum_payout_sats: 300_000_000,
            issued_sats: s.issued,
            large_payout_sats: 100_000_000,
            large_payout_wait_seconds: 21_600,
            fee_floor_sats: 500,
            fee_basis_points: 10,
            confirmations: 3,
            refund_blocks: 4_320,
            vault_addresses: vec!["tb1qvault".into()],
            light_height: s.height(),
            payouts_stop: s.payouts_stop_until.map(|until| Stop {
                by: None,
                since: None,
                until: Some(until),
            }),
            ..Bridge::default()
        })
    }

    async fn bitcoin_tip(&self) -> Result<Tip> {
        Ok(Tip {
            height: self.step().height(),
            time: 1_700_000_000,
        })
    }

    async fn deposit_script(
        &self,
        to: &str,
        salt: u32,
        refund_address: &str,
    ) -> Result<DepositScript> {
        drop(self.step());
        if !refund_address.starts_with("tb1q") {
            return Err(super::ChainError::Refused("not a tb1q address".into()));
        }
        let hash = hex::encode(Sha256::digest(format!("{to}{salt}{refund_address}")));
        Ok(DepositScript {
            address: format!("tb1qdeposit{}", &hash[..20]),
            version: 0,
            refund: vec![9; 20],
            witness_script: vec![0x63],
            script_pubkey: format!("tb1qdeposit{}", &hash[..20]).into_bytes(),
        })
    }

    fn output_script(&self, address: &str) -> Option<Vec<u8>> {
        address
            .starts_with("tb1")
            .then(|| address.as_bytes().to_vec())
    }

    fn valid_stellar_address(&self, address: &str) -> bool {
        address.len() == 56 && (address.starts_with('G') || address.starts_with('C'))
    }

    fn withdrawal_id(&self, owner: &str, salt: &[u8; 32]) -> Result<[u8; 32]> {
        Ok(Sha256::new()
            .chain_update(owner)
            .chain_update(salt)
            .finalize()
            .into())
    }

    fn request_arguments(
        &self,
        _: &str,
        _: &[u8; 32],
        _: i128,
        _: &[u8],
    ) -> Result<Vec<(String, String)>> {
        Ok(vec![("owner".into(), "AAAA".into())])
    }

    async fn is_coinbase(&self, txid: &Txid) -> Result<bool> {
        Ok(self.step().rewards.contains(txid))
    }

    async fn outputs(&self, address: &str) -> Result<Vec<Output>> {
        Ok(self.step().outputs(address))
    }

    fn scan_start(&self) -> Option<u64> {
        Some(BASE)
    }

    async fn block_hash(&self, height: u64) -> Result<Option<[u8; 32]>> {
        let block = self.step().blocks.get(index(height)).map(|b| b.hash);
        Ok(block)
    }

    async fn block(&self, height: u64) -> Result<Option<Block>> {
        let block = self.step().blocks.get(index(height)).cloned();
        Ok(block)
    }

    async fn bitcoin_confirmations(&self, txid: &Txid) -> Result<Option<u64>> {
        Ok(self.step().orders.get(txid).and_then(|o| o.confirmations))
    }

    async fn stellar_transaction(&self, hash: &[u8; 32]) -> Result<Option<bool>> {
        Ok(self.step().applied.contains(hash).then_some(true))
    }

    async fn account(&self, address: &str) -> Result<AccountState> {
        drop(self.step());
        Ok(AccountState {
            exists: true,
            trusts_token: !address.ends_with("NOTRUST"),
        })
    }

    async fn deposit_state(&self, txid: &Txid, vout: u32) -> Result<DepositState> {
        let s = self.step();
        Ok(if s.credited.contains(&(*txid, vout)) {
            DepositState::Credited
        } else {
            DepositState::Open
        })
    }

    async fn withdrawal(&self, id: &[u8; 32]) -> Result<Option<Withdrawal>> {
        Ok(self.step().withdrawals.get(id).cloned())
    }

    async fn order_state(&self, order: &Txid) -> Result<Option<OrderState>> {
        let s = self.step();
        Ok(s.orders.get(order).map(|o| {
            if s.lost.contains(order) {
                OrderState::Lost
            } else if o.settled {
                OrderState::Done
            } else {
                OrderState::Open
            }
        }))
    }

    async fn events(&self, cursor: Option<&str>) -> Result<(Vec<Event>, String)> {
        let s = self.step();
        let from: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        Ok((
            s.events.get(from..).unwrap_or_default().to_vec(),
            s.events.len().to_string(),
        ))
    }

    async fn check_attestation(
        &self,
        deposit: &Deposit,
        guardian_set: u32,
        _expiry: u64,
        key: &[u8],
        signature: &[u8],
    ) -> Result<bool> {
        drop(self.step());
        Ok(guardian_set == 1 && key == GUARDIAN && signature == attestation_of(key, &deposit.txid))
    }

    async fn order_inputs(&self, _: &Txid) -> Result<Vec<(Txid, u32)>> {
        drop(self.step());
        Ok(Vec::new())
    }

    async fn check_payout_signatures(&self, _: &Txid, _: &[u8], s: &[Vec<u8>]) -> Result<bool> {
        drop(self.step());
        Ok(s.iter().all(|s| s == b"signed"))
    }

    async fn build_payout(
        &self,
        order: &Txid,
        signed: &[(Vec<u8>, Vec<Vec<u8>>)],
        fees: &[Coin],
        rate: u64,
    ) -> Result<Built> {
        drop(self.step());
        if signed.is_empty() {
            return Ok(Built::Unsigned);
        }
        let held: u64 = fees.iter().map(|c| c.sats).sum();
        let needed = rate * CHILD_SIZE + 546;
        if held < needed {
            return Ok(Built::Unfunded {
                missing_sats: needed - held,
            });
        }
        let mut child = rate.to_le_bytes().to_vec();
        for coin in fees {
            child.extend_from_slice(&coin.txid);
            child.extend_from_slice(&coin.vout.to_le_bytes());
        }
        Ok(Built::Package {
            parent: order.to_vec(),
            child,
            spends: fees.iter().map(|c| (c.txid, c.vout)).collect(),
        })
    }

    async fn send_package(&self, parent: &[u8], child: &[u8]) -> Result<()> {
        let mut s = self.step();
        let id = Txid::try_from(parent)
            .map_err(|_| super::ChainError::Refused("not a payout".into()))?;
        let rate = child.first_chunk().map_or(0, |b| u64::from_le_bytes(*b));
        let fees = child
            .get(8..)
            .unwrap_or_default()
            .as_chunks::<36>()
            .0
            .iter()
            .filter_map(|c| {
                Some((
                    Txid::try_from(&c[..32]).ok()?,
                    u32::from_le_bytes(c[32..].try_into().ok()?),
                ))
            })
            .collect();
        let Some(order) = s.orders.get_mut(&id) else {
            return Ok(());
        };
        let first = order.confirmations.is_none();
        if order.confirmations.is_none_or(|n| n == 0) {
            (order.confirmations, order.rate, order.fees) = (Some(0), rate, fees);
        }
        s.broadcasts += u32::from(first);
        Ok(())
    }

    async fn stellar_time(&self, _: &[u8; 32]) -> Result<Option<u64>> {
        drop(self.step());
        Ok(Some(1_700_000_100))
    }

    async fn payout_signers(
        &self,
        _: &Txid,
        signed: &[(Vec<u8>, Vec<Vec<u8>>)],
    ) -> Result<Option<(Vec<Vec<u8>>, u64)>> {
        drop(self.step());
        Ok(Some((
            signed.iter().map(|(key, _)| key.clone()).collect(),
            1_700_000_200,
        )))
    }

    fn wallet(&self) -> Wallet {
        Wallet {
            address: FEE_ADDRESS.into(),
            needed_sats: 2_546,
            rate: 2,
            rate_max: 50,
        }
    }

    async fn worth_paying(&self, order: &Txid) -> Result<bool> {
        Ok(!self.step().cheap.contains(order))
    }

    fn relayer(&self) -> String {
        "GRELAYER".into()
    }

    async fn prepare(&self, call: &Call) -> Result<Option<Prepared>> {
        let mut s = self.step();
        if matches!(call, Call::Headers) {
            return Ok(None);
        }
        if let Call::Approve { withdrawals, .. } = call
            && withdrawals.iter().any(|id| s.refused_ids.contains(id))
        {
            return Err(super::ChainError::Refused("a bad request".into()));
        }
        if let Call::Release { to, .. } = call
            && s.thruput.missing.contains(to)
        {
            return Err(super::ChainError::Refused("no such account".into()));
        }
        s.nonce += 1;
        let hash: [u8; 32] = Sha256::digest(s.nonce.to_le_bytes()).into();
        s.prepared.insert(hash, call.clone());
        Ok(Some(Prepared {
            hash,
            envelope: hash.to_vec(),
            built_at: 1,
            valid_until: 46,
        }))
    }

    async fn send(&self, tx: &Prepared) -> Result<Fate> {
        let mut s = self.step();
        s.sends += 1;
        if s.silent_credits && matches!(s.prepared.get(&tx.hash), Some(Call::Credit { .. })) {
            if let Some(call) = s.prepared.get(&tx.hash).cloned()
                && apply(&mut s, &call)
            {
                s.applied.insert(tx.hash);
                return Err(super::ChainError::Unreachable("the answer was lost".into()));
            }
            return Ok(Fate::Open);
        }
        if s.applied.contains(&tx.hash) {
            return Ok(Fate::Applied);
        }
        let Some(call) = s.prepared.get(&tx.hash).cloned() else {
            return Ok(Fate::Dead);
        };
        s.sent.insert(tx.hash);
        if s.hold {
            return Ok(Fate::Open);
        }
        let fate = s.close(tx.hash, &call);
        if fate == Fate::Applied && std::mem::take(&mut s.lose_answer) {
            return Err(super::ChainError::Unreachable("the answer was lost".into()));
        }
        Ok(fate)
    }

    async fn look(&self, tx: &Prepared) -> Result<Fate> {
        let mut s = self.step();
        let silent =
            s.silent_credits && matches!(s.prepared.get(&tx.hash), Some(Call::Credit { .. }));
        if silent {
            return Ok(Fate::Open);
        }
        if s.applied.contains(&tx.hash) {
            return Ok(Fate::Applied);
        }
        match s.prepared.get(&tx.hash).cloned() {
            Some(call) if !s.hold && s.sent.contains(&tx.hash) => Ok(s.close(tx.hash, &call)),
            _ => Ok(Fate::Open),
        }
    }
}
