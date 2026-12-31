//! Random histories of users, signers, miners and thieves.
//!
//! Everything on record is signed at once and never forgotten, which is the
//! worst case: it may be mined at any later time. Miners choose freely among
//! conflicting transactions, and up to `FINAL - 1` blocks may be replaced.

use super::chain::{Id, Point, Tx};
use super::world::*;
use crate::*;
use proptest::prelude::*;
use proptest::test_runner::{Config as Cases, TestCaseError, TestRunner};
use soroban_sdk::testutils::Address as _;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::vec;
use std::vec::Vec;

#[derive(Clone, Copy, Debug)]
enum Act {
    Mine,
    Reorg,
    Quiet,
    Wait,
    Deposit,
    DepositToNobody,
    Arrive,
    Capital,
    Credit,
    Refuse,
    Request,
    Cancel,
    Destroy,
    Approve,
    Relocate,
    Settle,
    Steal,
    TakeBack,
    Recover,
    Report,
    List,
    Discount,
    Restore,
    Rotate,
    StopCredits,
    StopPayouts,
    Resume,
    PayFees,
    Cover,
}

/// The numbers choose among what is possible at that moment.
type Step = (Act, u32, u32, u32);

fn history() -> impl Strategy<Value = Vec<Step>> {
    use Act::*;
    let act = prop_oneof![
        24 => Just(Mine), 3 => Just(Reorg), 2 => Just(Quiet), 5 => Just(Wait),
        6 => Just(Deposit), 2 => Just(DepositToNobody), 1 => Just(Arrive), 3 => Just(Capital),
        12 => Just(Credit), 4 => Just(Refuse),
        12 => Just(Request), 3 => Just(Cancel), 1 => Just(Destroy),
        16 => Just(Approve), 4 => Just(Relocate), 14 => Just(Settle),
        1 => Just(Steal), 1 => Just(TakeBack), 1 => Just(Recover),
        7 => Just(Report), 5 => Just(List), 4 => Just(Discount), 4 => Just(Restore), 2 => Just(Rotate),
        1 => Just(StopCredits), 2 => Just(StopPayouts), 3 => Just(Resume), 2 => Just(PayFees), 4 => Just(Cover),
    ];
    prop::collection::vec((act, any::<u32>(), any::<u32>(), any::<u32>()), 40..160)
}

/// How often each thing happened over all histories. A test whose histories
/// never get anywhere would pass too.
static SEEN: Mutex<BTreeMap<&'static str, u32>> = Mutex::new(BTreeMap::new());

fn saw(what: &'static str) {
    *SEEN.lock().unwrap().entry(what).or_default() += 1;
}

/// The value of a call, or nothing if a contract refused it. Any other failure
/// is a mistake.
fn ok<T>(r: Tried<T>) -> Option<T> {
    if matches!(r, Ok(Ok(_))) {
        return r.ok()?.ok();
    }
    code(r);
    None
}

fn pick<T: Clone>(list: &[T], n: u32) -> Option<T> {
    (!list.is_empty()).then(|| list[n as usize % list.len()].clone())
}

/// Some of the list, starting anywhere, in either direction.
fn some<T: Clone>(list: &[T], mask: u32, turn: u32) -> Vec<T> {
    let mut l: Vec<T> = list.to_vec();
    if !l.is_empty() {
        let n = turn as usize % l.len();
        l.rotate_left(n);
    }
    if turn & 0x8000_0000 != 0 {
        l.reverse();
    }
    l.into_iter()
        .enumerate()
        .filter(|(i, _)| mask >> (i % 32) & 1 == 1)
        .map(|(_, t)| t)
        .collect()
}

fn amount(kind: u32, rest: u32) -> i64 {
    [
        3_000,
        15_000,
        80_000,
        700_000,
        5_000_000,
        60_000_000,
        130_000_000,
    ][kind as usize % 7]
        + rest as i64 % 5_000
}

struct Deposit {
    tx: Tx,
    terms: Terms,
    /// Where the depositor's own way out leads.
    refund: Vec<u8>,
}

impl Deposit {
    fn coin(&self) -> Point {
        (self.tx.id(), 1)
    }

    fn sats(&self) -> i64 {
        self.tx.outputs[1].0
    }
}

/// A withdrawal, or the refund of a refused deposit.
struct Ask {
    id: BytesN<32>,
    owner: Address,
    script: Vec<u8>,
    units: i64,
    sats: i64,
    at: u64,
    refund: Option<Point>,
}

/// Who signed a transaction that is not on record.
#[derive(Clone, Copy, PartialEq, Debug)]
enum By {
    Anybody,
    Thief,
    Depositor,
    Recovery,
}

struct History {
    w: World,
    users: Vec<Address>,
    /// Recipients that do not exist yet.
    nobody: Vec<Address>,
    deposits: Vec<Deposit>,
    asks: Vec<Ask>,
    recorded: Vec<Tx>,
    others: Vec<(Tx, By)>,
    /// Coins the bridge was told about.
    known: BTreeSet<Point>,
    /// Units created for each deposit.
    created: BTreeMap<Point, i64>,
    destroyed: i64,
    /// Time and amount of everything that was allowed to leave.
    left: Vec<(u64, i64)>,
}

impl History {
    fn new() -> Self {
        let w = World::new();
        let users = (0..3).map(|_| w.user()).collect();
        let nobody = (0..3).map(|_| Address::generate(&w.env)).collect();
        let mut h = History {
            w,
            users,
            nobody,
            deposits: vec![],
            asks: vec![],
            recorded: vec![],
            others: vec![],
            known: BTreeSet::new(),
            created: BTreeMap::new(),
            destroyed: 0,
            left: vec![],
        };
        // Enough to start with, or most histories would be about waiting.
        for (i, sats) in [3_000_000, 40_000_000].into_iter().enumerate() {
            h.deposit(h.users[i].clone(), sats);
        }
        h.capital(&[900_000, 2_000_000]);
        (0..FINAL).for_each(|_| h.mine(u32::MAX, 0));
        (0..2).for_each(|_| h.credit(0));
        h.list(0);
        h
    }

    fn act(&mut self, (act, a, b, c): Step) {
        match act {
            Act::Mine => self.mine(a, b),
            // Weeks in which nobody paid a miner.
            Act::Quiet => self.w.mine_empty(REFUND / 2 + a % REFUND),
            Act::Reorg => self.reorg(1 + a % (FINAL - 1), b, c),
            Act::Wait => self
                .w
                .wait([600, PATIENCE, LARGE_DELAY, 5 * 3600][a as usize % 4]),
            Act::Deposit => {
                let to = pick(&self.users, a).unwrap();
                self.deposit(to, amount(b, c))
            }
            Act::DepositToNobody => {
                if let Some(to) = pick(&self.nobody, a) {
                    self.deposit(to, amount(b, c))
                }
            }
            Act::Arrive => {
                if let Some(who) = pick(&self.nobody, a) {
                    self.w.env.register_at(&who, Wallet, ());
                    self.nobody.retain(|n| *n != who);
                    self.users.push(who);
                }
            }
            Act::Capital => self.capital(&[amount(b, a).max(MIN), amount(c, a).max(MIN)]),
            Act::Credit => self.credit(a),
            Act::Refuse => self.refuse(a),
            Act::Request => self.request(a, b),
            Act::Cancel => self.cancel(a as usize),
            Act::Destroy => self.destroy(a, b),
            Act::Approve => self.approve(a, b, c),
            Act::Relocate => self.relocate(a, b, c),
            Act::Settle => self.settle(a),
            Act::Steal => self.steal(a, b, c),
            Act::TakeBack => self.take_back(a),
            Act::Recover => self.recover(a, b),
            Act::Report => self.report(a),
            Act::List => self.list(a),
            Act::Discount => self.discount(a),
            Act::Restore => self.restore(a),
            Act::StopCredits => self.w.bridge.stop_credits(&self.watcher(a)),
            Act::StopPayouts => {
                if ok(self.w.bridge.try_stop_payouts(&self.watcher(a))).is_some() {
                    saw("payouts stopped");
                }
            }
            Act::Resume => {
                self.w.bridge.resume_credits();
                if a % 2 == 0 {
                    self.w.bridge.resume_payouts();
                }
            }
            Act::Cover => self.cover(),
            Act::PayFees => {
                if ok(self.w.bridge.try_pay_fees()).is_some() {
                    saw("fees paid");
                }
            }
            Act::Rotate => {
                if self.w.version < 8 {
                    self.w.rotate();
                    saw("new holders");
                }
            }
        }
    }

    fn watcher(&self, n: u32) -> Address {
        self.w.bridge.config().watchers.get(n % WATCHERS).unwrap()
    }

    /// What the councils do after a loss: new holders, and money for the hole.
    fn cover(&mut self) {
        if self.closed() && self.w.version < 12 {
            self.w.rotate();
            let missing = (-self.w.surplus()).max(0) + self.w.bridge.books().owed + 10 * MIN;
            let fresh = self.w.capital(&[missing]);
            self.known.extend(fresh);
            saw("loss covered");
        }
    }

    fn closed(&self) -> bool {
        self.w.surplus() < 0 || self.w.bridge.books().stolen
    }

    // Bitcoin

    fn mine(&mut self, mask: u32, turn: u32) {
        let wanted = some(&self.w.chain.minable(), mask, turn);
        self.w.mine(&wanted);
    }

    fn reorg(&mut self, depth: u32, mask: u32, turn: u32) {
        let before = self.w.chain.mined.clone();
        self.w.reorg(depth, |c| some(&c.minable(), mask, turn));
        if self
            .recorded
            .iter()
            .any(|t| before.contains_key(&t.id()) && !self.mined(t))
        {
            saw("reorganization undid a recorded transaction");
        }
    }

    fn mined(&self, tx: &Tx) -> bool {
        self.w.chain.mined.contains_key(&tx.id())
    }

    fn height(&self, id: &Id) -> u32 {
        self.w.chain.mined[id].0
    }

    /// Whether another transaction took an input for good.
    fn dead(&self, tx: &Tx) -> bool {
        let id = tx.id();
        let taken = |by: &Id| *by != id && self.w.chain.confirmations(by) >= FINAL;
        tx.inputs
            .iter()
            .any(|i| self.w.chain.spent.get(i).is_some_and(taken))
    }

    fn sign(&mut self, tx: Tx, by: By) {
        let age = match by {
            By::Anybody | By::Thief => 0,
            By::Depositor => REFUND,
            By::Recovery => RECOVER,
        };
        self.w.chain.sign(tx.clone(), age);
        if !self.others.iter().any(|t| t.0 == tx) {
            self.others.push((tx, by));
        }
    }

    fn deposit(&mut self, to: Address, sats: i64) {
        let refund = self.w.script();
        let hash = BytesN::from_array(&self.w.env, refund[2..].try_into().unwrap());
        let terms = Terms {
            version: self.w.version,
            to,
            salt: 0,
            refund: hash,
        };
        let spk = self.w.bridge.deposit_address(&terms).1.to_array().to_vec();
        let tx = Tx::new(
            vec![self.w.fresh_coin()],
            vec![(777, vec![0, 0x14, 9]), (sats, spk)],
        );
        self.w.chain.sign(tx.clone(), 0);
        self.deposits.push(Deposit { tx, terms, refund });
    }

    fn capital(&mut self, sats: &[i64]) {
        let vault = self.w.vault();
        let tx = Tx::new(
            vec![self.w.fresh_coin()],
            sats.iter().map(|s| (*s, vault.clone())).collect(),
        );
        self.sign(tx, By::Anybody);
    }

    /// The depositor's own way out.
    fn take_back(&mut self, n: u32) {
        let d = &self.deposits[n as usize % self.deposits.len()];
        let tx = Tx::new(vec![d.coin()], vec![(d.sats() - 500, d.refund.clone())]);
        self.sign(tx, By::Depositor);
    }

    fn unspent(&self, deposits: bool) -> Vec<(Point, i64)> {
        let ours = |s: &[u8]| {
            (0..=self.w.version).any(|v| self.w.bridge.vault(&v).script_pubkey.to_array() == s)
                || deposits && self.deposits.iter().any(|d| d.tx.outputs[1].1 == s)
        };
        self.w
            .chain
            .unspent()
            .iter()
            .filter(|(_, u)| ours(&u.script))
            .map(|(p, u)| (*p, u.sats))
            .collect()
    }

    /// The holders of both locks sign something that is not on record.
    fn steal(&mut self, n: u32, m: u32, back: u32) {
        let coins = self.unspent(true);
        let Some(first) = pick(&coins, n) else { return };
        let mut loot = vec![first];
        loot.extend(pick(&coins, m).filter(|c| *c != first));
        let total: i64 = loot.iter().map(|c| c.1).sum();
        let mut outputs = vec![(total / 3, vec![0, 0x14, 0x66])];
        if back.is_multiple_of(2) && total / 2 >= MIN {
            outputs.push((total / 2, self.w.vault()));
        }
        self.sign(
            Tx::new(loot.iter().map(|c| c.0).collect(), outputs),
            By::Thief,
        );
    }

    /// The recovery holders bring a coin to whoever holds the vault now.
    fn recover(&mut self, n: u32, fee: u32) {
        let Some((coin, sats)) = pick(&self.unspent(false), n) else {
            return;
        };
        let tx = Tx::new(
            vec![coin],
            vec![(sats - fee as i64 % 1_000, self.w.vault())],
        );
        self.sign(tx, By::Recovery);
    }

    // Into Stellar

    /// A mined deposit that was neither credited nor refused.
    fn waiting(&self, n: u32) -> Option<usize> {
        let new = |d: &Deposit| self.mined(&d.tx) && !self.known.contains(&d.coin());
        let list: Vec<usize> = (0..self.deposits.len())
            .filter(|i| new(&self.deposits[*i]))
            .collect();
        pick(&list, n)
    }

    fn credit(&mut self, n: u32) {
        let Some(i) = self.waiting(n) else { return };
        let d = &self.deposits[i];
        let closed = self.closed() || self.w.bridge.stops().credits;
        if ok(self.w.credit_terms(&d.terms, &d.tx)).is_some() {
            assert!(!closed, "credited while closed");
            self.known.insert(d.coin());
            self.created.insert(d.coin(), d.sats() / 10);
            saw("credited");
        }
    }

    fn refuse(&mut self, n: u32) {
        let Some(i) = self.waiting(n) else { return };
        let d = &self.deposits[i];
        let (raw, proof) = (self.w.b(&d.tx.raw()), self.w.proof(&d.tx.id()));
        let Some(txid) = ok(self.w.bridge.try_refuse(&d.terms, &raw, &1, &proof)) else {
            return;
        };
        let coin = d.coin();
        let ask = Ask {
            id: self.w.bridge.deposit_id(&self.w.point(&coin)),
            owner: d.terms.to.clone(),
            script: d.refund.clone(),
            units: 0,
            sats: d.sats(),
            at: 0,
            refund: Some(coin),
        };
        self.asks.push(ask);
        self.known.insert(coin);
        saw("refused");
        self.check_record(txid);
    }

    /// A holder destroys tokens without telling the bridge.
    fn destroy(&mut self, n: u32, m: u32) {
        let who = pick(&self.users, n).unwrap();
        let units = self.w.balance(&who) / 50 * (m as i64 % 2);
        self.w.token.burn(&who, &(units as i128));
        self.destroyed += units;
    }

    // Out of Stellar

    fn request(&mut self, n: u32, part: u32) {
        let owner = pick(&self.users, n).unwrap();
        let balance = self.w.balance(&owner);
        let units = [balance, balance / 2, balance / 10, 11_000_000, 30_000][part as usize % 5];
        if units > balance {
            return;
        }
        let (script, salt) = (self.w.script(), self.w.salt());
        let at = self.w.env.ledger().timestamp();
        if let Some(id) = ok(self
            .w
            .bridge
            .try_request(&owner, &salt, &units, &self.w.b(&script)))
        {
            self.asks.push(Ask {
                id,
                owner,
                script,
                units,
                sats: (units - fee(units)) * 10,
                at,
                refund: None,
            });
        }
    }

    /// Whoever has a request without a recorded payout gets the tokens back.
    fn cancel(&mut self, n: usize) {
        let Some(a) = self.asks.get(n % self.asks.len().max(1)) else {
            return;
        };
        let before = self.w.balance(&a.owner);
        let may = self.w.stage(&a.id) == Stage::Requested;
        let done = ok(self.w.bridge.try_cancel(&a.id, &a.owner)).is_some();
        assert_eq!(done, may);
        if done {
            assert_eq!(self.w.balance(&a.owner), before + a.units);
            saw("cancelled");
        }
    }

    fn approve(&mut self, who: u32, a: u32, b: u32) {
        let w = &self.w;
        // One in eight picks from everything, to try what must be refused.
        let wild = who.is_multiple_of(8);
        let open = |a: &Ask| matches!(w.stage(&a.id), Stage::Requested | Stage::Unpaid);
        let asks: Vec<&Ask> = self.asks.iter().filter(|a| wild || open(a)).collect();
        let mut asks = some(&asks, a | 1, b);
        asks.truncate(1 + a as usize % 4);
        let need: i64 = asks.iter().map(|a| a.sats).sum();
        let known: Vec<Point> = self.known.iter().copied().collect();
        let coins = self.enough(&some(&known, u32::MAX, a), need, wild);
        let ids: Vec<BytesN<32>> = asks.iter().map(|a| a.id.clone()).collect();
        let again = asks.iter().any(|a| w.stage(&a.id) == Stage::Unpaid);
        let new: i64 = asks
            .iter()
            .filter(|a| w.stage(&a.id) == Stage::Requested)
            .map(|a| a.sats)
            .sum();
        let stranger = who.is_multiple_of(3);
        let by = if stranger { &w.stranger } else { &w.relayer };
        let stopped = w.env.ledger().timestamp() < w.bridge.stops().payouts_until;
        let closed = self.closed() || stopped;
        let Some(txid) = ok(w.bridge.try_approve(by, &w.points(&coins), &w.ids(&ids))) else {
            return;
        };

        assert!(!closed, "a payout while closed");
        let now = w.env.ledger().timestamp();
        for a in &asks {
            let wait = (stranger as u64 * PATIENCE).max((a.sats >= LARGE) as u64 * LARGE_DELAY);
            assert!(a.refund.is_some() || now >= a.at + wait, "too early");
        }
        self.left.push((now, new));
        let window: i64 = self
            .left
            .iter()
            .filter(|(t, _)| t + 86_400 > now)
            .map(|l| l.1)
            .sum();
        assert!(
            window <= 2 * WINDOW,
            "more than twice the limit in one window"
        );
        saw(if stranger {
            "approved by a stranger"
        } else {
            "approved"
        });
        if again {
            saw("approved again after a loss");
        }
        self.check_record(txid);
    }

    /// Coins that cover `need` with none to spare, if there are any.
    fn enough(&self, from: &[Point], need: i64, wild: bool) -> Vec<Point> {
        let (mut coins, mut total) = (vec![], 0);
        for o in from {
            let c = self.w.bridge.coin(&self.w.point(o)).unwrap();
            if (wild || c.state == Coin::Free) && total != need && total < need + MIN {
                coins.push((c.sats, *o));
                total += c.sats;
            }
        }
        coins.sort();
        while coins.len() > 1 && !wild && total - coins[0].0 >= need + MIN {
            total -= coins.remove(0).0;
        }
        coins.iter().map(|c| c.1).collect()
    }

    fn relocate(&mut self, a: u32, b: u32, c: u32) {
        let known: Vec<Point> = self.known.iter().copied().collect();
        let free = |o: &Point| self.w.state(o) == Some(Coin::Free);
        let coins: Vec<Point> = known
            .into_iter()
            .filter(|o| a.is_multiple_of(8) || free(o))
            .collect();
        let mut coins = some(&coins, b | 1, c);
        coins.truncate(1 + a as usize % 3);
        if let Some(txid) = ok(self
            .w
            .bridge
            .try_relocate(&self.w.points(&coins), &(1 + b % 3)))
        {
            saw("move");
            self.check_record(txid);
        }
    }

    // Proofs

    fn settle(&mut self, n: u32) {
        let mined: Vec<Tx> = self
            .recorded
            .iter()
            .filter(|t| self.mined(t))
            .cloned()
            .collect();
        if let Some(tx) = pick(&mined, n) {
            self.settle_one(&tx);
        }
    }

    fn settle_one(&mut self, tx: &Tx) {
        if ok(self.w.try_settle(tx)).is_none() {
            return;
        }
        assert!(self.w.chain.confirmations(&tx.id()) >= FINAL);
        let o = self
            .w
            .bridge
            .order(&BytesN::from_array(&self.w.env, &tx.id()))
            .unwrap();
        self.known
            .extend((o.payees..o.payees + o.parts).map(|n| (tx.id(), n)));
        saw(match (o.payees, o.refund) {
            (0, _) => "move settled",
            (_, true) => "refund settled",
            _ => "payout settled",
        });
    }

    /// Every transaction in the chain that has to do with the vault.
    fn any_mined(&self, n: u32) -> Option<Tx> {
        let all = self.others.iter().map(|o| &o.0).chain(&self.recorded);
        pick(
            &all.filter(|t| self.mined(t)).cloned().collect::<Vec<Tx>>(),
            n,
        )
    }

    fn report(&mut self, n: u32) {
        if let Some(tx) = self.any_mined(n) {
            (0..tx.inputs.len() as u32).for_each(|i| self.report_input(&tx, i));
        }
    }

    fn report_input(&mut self, tx: &Tx, i: u32) {
        let coin = tx.inputs[i as usize];
        let mut before = self.w.bridge.coin(&self.w.point(&coin));
        let accused = self.w.bridge.books().stolen;
        let first = self.w.try_report(tx, i);
        let unknown = matches!(&first, Err(Ok(e)) if e.get_code() == Error::Moved as u32);
        let mut told = ok(first);
        if unknown {
            assert!(self.show(&coin), "a coin that cannot be shown");
            before = self.w.bridge.coin(&self.w.point(&coin));
            told = ok(self.w.try_report(tx, i));
            assert!(told.is_some(), "a spend that cannot be reported");
            saw("reported after a move");
        }
        if told.is_none() {
            return;
        }
        assert!(
            !self.recorded.contains(tx),
            "reported a recorded transaction"
        );
        let before = before.unwrap();
        let by = self.others.iter().find(|t| t.0 == *tx).unwrap().1;
        // By what Bitcoin says, and not by what the bridge has on record.
        let late = self.height(&tx.id())
            >= self.height(&coin.0) + if before.deposit { REFUND } else { RECOVER };
        assert!(late || by == By::Thief);
        let trusted = self.w.inside(|b| b.is_trusted(before.version));
        assert_eq!(
            self.w.bridge.books().stolen,
            accused || !late && trusted,
            "blame"
        );
        if !trusted {
            saw("loss of retired keys");
        }
        saw(match by {
            By::Thief if late => "theft that looks like an exit",
            By::Thief => "theft",
            By::Depositor => "depositor left alone",
            _ => "recovery",
        });
        if before.state == Coin::Reserved {
            let refund = self
                .asks
                .iter()
                .find(|a| a.refund == Some(tx.inputs[i as usize]));
            saw(match refund {
                Some(a) if self.w.stage(&a.id) == Stage::Paid => "depositor overtook the refund",
                _ => "record ended by a proof",
            });
        }
    }

    fn list(&mut self, n: u32) {
        if let Some(tx) = self.any_mined(n) {
            self.list_all(&tx);
        }
    }

    fn list_all(&mut self, tx: &Tx) {
        for version in 0..=self.w.version {
            let vault = self.w.bridge.vault(&version).script_pubkey.to_array();
            if ok(self.w.try_list(version, tx)).is_some() {
                assert!(!self.recorded.contains(tx), "listed what a record made");
                let ours = (0..tx.outputs.len())
                    .filter(|n| tx.outputs[*n].1 == vault && tx.outputs[*n].0 >= MIN);
                self.known.extend(ours.map(|n| (tx.id(), n as u32)));
                saw("listed");
            }
        }
    }

    fn discount(&mut self, n: u32) {
        let known: Vec<Point> = self.known.iter().copied().collect();
        if let Some(o) = pick(&known, n)
            && ok(self.w.bridge.try_discount(&self.w.point(&o))).is_some()
        {
            assert!(
                !self.w.chain.mined.contains_key(&o.0) || self.moved(&o),
                "discounted a coin that exists"
            );
            saw("discounted");
        }
    }

    /// Whether a coin is in another block than the bridge thinks.
    fn moved(&self, o: &Point) -> bool {
        let c = self.w.bridge.coin(&self.w.point(o)).unwrap();
        let (height, header, ..) = self.w.chain.proof(&o.0);
        height != c.height || super::chain::twice(&header) != c.block.to_array()
    }

    fn restore(&mut self, n: u32) {
        let known: Vec<Point> = self.known.iter().copied().collect();
        if let Some(o) = pick(&known, n) {
            self.show(&o);
        }
    }

    /// Proves where a coin is now. Everything but a credited deposit is listed
    /// after `FINAL` blocks and does not move.
    fn show(&mut self, o: &Point) -> bool {
        let Some(tx) = self.deposits.iter().find(|d| d.coin() == *o).map(|d| &d.tx) else {
            return false;
        };
        let state = self.w.state(o);
        if state.is_none() || !self.mined(tx) {
            return false;
        }
        let news = state == Some(Coin::Missing) || self.moved(o);
        let raw = self.w.b(&tx.raw());
        if ok(self.w.bridge.try_restore(&raw, &1, &self.w.proof(&o.0))).is_none() {
            return false;
        }
        assert!(news, "restored a coin that never moved");
        assert!(!self.moved(o));
        saw(match state {
            Some(Coin::Missing) => "restored",
            _ => "shown in its new block",
        });
        true
    }

    // What has to be true

    /// A record spends what the bridge reserved for it and pays its payees to
    /// the satoshi, the vault, and nobody else, not even a miner.
    fn check_record(&mut self, txid: BytesN<32>) {
        let o = self.w.bridge.order(&txid).unwrap();
        let tx = self.w.recorded(&txid);
        assert!(!self.recorded.contains(&tx), "the same transaction twice");
        for i in &tx.inputs {
            let c = self.w.bridge.coin(&self.w.point(i)).unwrap();
            assert_eq!((c.state, c.order), (Coin::Reserved, Some(txid.clone())));
        }
        let vault = self
            .w
            .bridge
            .vault(&self.w.version)
            .script_pubkey
            .to_array();
        let mut seen = BTreeSet::new();
        for (n, (sats, script)) in tx.outputs.iter().enumerate() {
            if *script == vault {
                assert!(*sats >= MIN);
            } else if let Some(ask) = self.asks.iter().find(|a| a.script == *script) {
                assert_eq!(
                    self.w.bridge.withdrawal(&ask.id).unwrap().order,
                    Some(txid.clone())
                );
                assert_eq!(*sats, ask.sats);
                assert!(seen.insert(script), "one payee twice");
            } else {
                assert_eq!(
                    (*sats, &script[..], n + 1),
                    (ANCHOR.0, &ANCHOR.1[..], tx.outputs.len())
                );
            }
        }
        assert_eq!(seen.len(), o.payees as usize);
        let total: i64 = tx.outputs.iter().map(|o| o.0).sum();
        assert_eq!((o.total, o.status), (total, Status::Open));
        self.w.chain.sign(tx.clone(), 0);
        self.recorded.push(tx);
    }

    fn check(&self) {
        let w = &self.w;
        let holders = self.users.iter().chain([&w.treasury, &w.bridge.address]);
        let tokens = holders.map(|u| w.balance(u)).sum::<i64>() + self.destroyed;
        let escrow = w.escrow();
        assert_eq!(w.issuer.state().issued, tokens as i128);
        w.inside(|r| {
            // The books say what the records say.
            let coin = |o: &Point| r.coin(&w.point(o)).unwrap();
            let sats = |is: &[Coin]| -> i64 {
                self.known
                    .iter()
                    .map(coin)
                    .filter(|c| is.contains(&c.state))
                    .map(|c| c.sats)
                    .sum()
            };
            let stages: Vec<Withdrawal> = self
                .asks
                .iter()
                .map(|a| r.withdrawal(&a.id).unwrap())
                .collect();
            let sum = |is: &[Stage], of: fn(&Withdrawal) -> i64| -> i64 {
                stages
                    .iter()
                    .filter(|w| is.contains(&w.stage))
                    .map(of)
                    .sum()
            };
            assert_eq!(r.books.reserve, sats(&[Coin::Free, Coin::Reserved]));
            assert_eq!(
                r.books.owed,
                sum(&[Stage::Approved, Stage::Unpaid], |w| w.sats)
            );
            assert_eq!(r.books.issued, tokens * 10);
            assert_eq!(escrow, sum(&[Stage::Requested], |w| w.units));
            // Tokens exist once for each deposit, less what was paid out.
            let gone = sum(&[Stage::Approved, Stage::Unpaid, Stage::Paid], |w| {
                w.units - w.fee
            });
            assert_eq!(tokens, self.created.values().sum::<i64>() - gone);
            // Only a loss on Bitcoin can leave a claim without coins.
            assert!(
                r.surplus() + sats(&[Coin::Taken, Coin::Missing]) >= 0,
                "a claim without coins"
            );

            // A transaction that can still pay somebody is the one that person
            // is waiting for. So nobody is paid twice in any future.
            for old in &self.recorded {
                let current = |w: &Withdrawal| {
                    matches!(w.stage, Stage::Approved | Stage::Paid)
                        && w.order.as_ref().is_some_and(|o| o.to_array() == old.id())
                };
                let over = self.dead(old) && !self.mined(old);
                for (a, w) in self.asks.iter().zip(&stages) {
                    let pays = old.outputs.iter().any(|o| o.1 == a.script);
                    assert!(
                        !pays || current(w) || over,
                        "an old payout is still possible"
                    );
                }
            }
            for (a, w) in self.asks.iter().zip(&stages) {
                let pays = |t: &&Tx| t.outputs.iter().any(|o| o.1 == a.script) && self.mined(t);
                // A depositor who left alone counts, if the deposit was refused.
                let paid = self
                    .recorded
                    .iter()
                    .chain(self.others.iter().map(|o| &o.0))
                    .filter(pays)
                    .count();
                assert!(paid <= 1, "paid twice");
                // Once a refused deposit is old enough for its depositor, nothing on
                // the chain says whether the depositor or the vault's holders took
                // it. The bridge has to assume the first, or it would pay twice.
                let left = |o: &Point| {
                    let takes = |t: &(Tx, By)| {
                        t.1 == By::Thief
                            && t.0.inputs.contains(o)
                            && self.mined(&t.0)
                            && self.height(&t.0.id()) >= self.height(&o.0) + REFUND
                    };
                    self.others.iter().any(takes)
                };
                let paid = paid == 1 || a.refund.as_ref().is_some_and(left);
                assert!(
                    w.stage != Stage::Paid || paid,
                    "completed without a payment"
                );
            }
        });
    }

    fn prove_all(&mut self) {
        for _ in 0..3 {
            for tx in self.recorded.clone() {
                if self.mined(&tx) {
                    self.settle_one(&tx);
                }
            }
            for (tx, _) in self.others.clone() {
                if self.mined(&tx) {
                    (0..tx.inputs.len() as u32).for_each(|i| self.report_input(&tx, i));
                    self.list_all(&tx);
                }
            }
        }
        self.check();
    }

    /// Mines whatever anybody ever signed, brings every proof, and compares the
    /// register with the node.
    fn finish(&mut self, turn: u32) {
        for round in 0.. {
            if self.w.chain.minable().is_empty() && round > 0 {
                break;
            }
            self.mine(u32::MAX, turn.rotate_left(round));
            // Long enough for every second branch to open.
            self.w.mine_empty(RECOVER + FINAL);
        }
        self.check();
        self.prove_all();
        for tx in &self.recorded {
            let o = self
                .w
                .bridge
                .order(&BytesN::from_array(&self.w.env, &tx.id()))
                .unwrap();
            assert_ne!(o.status, Status::Open, "a record without an end");
        }
        self.compare_with_node();

        // Whatever was lost, once somebody covers it everybody owed is paid, and
        // everybody still waiting can leave without help.
        self.w.rotate();
        self.w.bridge.resume_payouts();
        let missing = (-self.w.surplus()).max(0) + self.w.bridge.books().owed + 10 * MIN;
        let fresh = self.w.capital(&[missing]);
        self.known.extend(&fresh);
        let owed: Vec<BytesN<32>> = self
            .asks
            .iter()
            .map(|a| a.id.clone())
            .filter(|id| self.w.stage(id) == Stage::Unpaid)
            .collect();
        if !owed.is_empty() {
            let tx = self.w.approve(&fresh, &owed);
            self.w.finish(&tx);
            self.recorded.push(tx.clone());
            self.known.insert((tx.id(), owed.len() as u32));
        }
        assert_eq!(self.w.bridge.books().owed, 0);
        (0..self.asks.len()).for_each(|i| self.cancel(i));
        assert_eq!(self.w.escrow(), 0);
        self.check();
        self.compare_with_node();
    }

    fn compare_with_node(&self) {
        // What counts exists, with the value on record.
        for o in &self.known {
            let c = self.w.bridge.coin(&self.w.point(o)).unwrap();
            let node = self.w.chain.unspent().get(o).map(|u| u.sats);
            match c.state {
                Coin::Free => assert_eq!(node, Some(c.sats)),
                Coin::Spent | Coin::Taken => assert_eq!(node, None),
                Coin::Reserved => panic!("reserved by nothing"),
                Coin::Missing => {}
            }
        }
        // What the vault has is on record.
        for version in (0..=self.w.version).filter(|v| self.w.inside(|b| b.is_trusted(*v))) {
            let vault = self.w.bridge.vault(&version).script_pubkey.to_array();
            for (o, u) in self
                .w
                .chain
                .unspent()
                .iter()
                .filter(|(_, u)| u.script == vault && u.sats >= MIN)
            {
                assert_eq!(self.w.state(o), Some(Coin::Free), "{} sats missing", u.sats);
            }
        }
    }
}

#[test]
fn every_history_keeps_the_promises() {
    let cases = std::env::var("CASES").map_or(300, |n| n.parse().unwrap());
    let settings = Cases {
        cases,
        failure_persistence: None,
        max_shrink_iters: 2_000,
        ..Cases::default()
    };
    let result = TestRunner::new(settings).run(&(history(), any::<u32>()), |(steps, turn)| {
        let mut h = History::new();
        for s in steps {
            h.act(s);
            h.check();
        }
        h.finish(turn);
        Ok::<_, TestCaseError>(())
    });
    let seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    std::println!("{cases} histories: {seen:#?}");
    if let Err(e) = result {
        panic!("{e}");
    }
    let often = [
        "credited",
        "refused",
        "cancelled",
        "approved",
        "approved by a stranger",
        "move",
        "payout settled",
        "refund settled",
        "move settled",
        "theft",
        "loss covered",
        "depositor left alone",
        "recovery",
        "record ended by a proof",
        "listed",
        "new holders",
        "payouts stopped",
        "fees paid",
        "reorganization undid a recorded transaction",
    ];
    // `rules.rs` has a test for each of these, too.
    let rarely = [
        "approved again after a loss",
        "depositor overtook the refund",
        "discounted",
        "restored",
        "shown in its new block",
        "reported after a move",
    ];
    for (cases_needed, list) in [(300, &often[..]), (3_000, &rarely[..])] {
        for what in list {
            assert!(
                cases < cases_needed || seen.contains_key(what),
                "never saw: {what}"
            );
        }
    }
}
