//! Everything the vault on Bitcoin is allowed to do: deposits that become
//! tokens, withdrawals that become payouts, and the coins behind them.
//!
//! A payout is written here first and signed on Bitcoin second. Signers sign
//! transactions whose id is on record and nothing else, so four rules hold:
//!
//! 1. A withdrawal is in at most one record that can still be mined.
//! 2. The bridge writes the transaction itself. It pays owners who asked, the
//!    vault, a depositor who gets a refused deposit back, and nobody else.
//! 3. Tokens are burned before a payout is on record. They never come back. If
//!    the transaction becomes impossible, its payees go into another one.
//! 4. Any other transaction that spends a listed coin is proof of a loss.
//!    Anybody can show it, and the bridge closes without anybody deciding so.
//!
//! The holders of the keys can still break rule 4 on Bitcoin. That trust is not
//! removed here, it becomes visible.
//!
//! Amounts are satoshis unless they are called units.
#![no_std]

#[cfg(test)]
extern crate std;

use soroban_sdk::xdr::ToXdr;
use soroban_sdk::{Address, Bytes, BytesN, Env, Vec, contract, contractimpl, panic_with_error};

use toketoke_bitcoin::payout::{MAX_PARTS, OUTPOINT, Outputs, part, put_output};
use toketoke_bitcoin::script;

mod state;
mod types;

use state::{Bridge, Coins, DUST, LINKED, MAX_TX, SATS_PER_UNIT, copy, is_payable};
pub use types::*;

const PPM: i64 = 1_000_000;
/// Pieces that a move cuts coins into add up to the largest payout with no more
/// than this many of them, which fit into one transaction.
const PIECES: i64 = 32;
/// Largest age a script can ask for in blocks (BIP 68).
const MAX_AGE: u32 = 65_535;

#[contract]
pub struct BridgeContract;

#[contractimpl]
impl BridgeContract {
    pub fn __constructor(env: Env, config: Config, keys: Keys) {
        let valid = config.refund_after <= MAX_AGE
            && config.recover_after <= MAX_AGE
            && config.min_confirmations > 0
            // Whoever can prove a spend can then also prove the coin.
            && config.min_confirmations <= config.final_confirmations
            // Between the last use of a deposit and the opening of its refund
            // path there has to be time to mine the transaction that spends it.
            && config.fresh + config.final_confirmations < config.refund_after
            && config.min_coin >= DUST
            // The issuer creates no empty payment, so there is always a fee.
            && config.fee_min > 0
            && (0..PPM).contains(&config.fee_ppm)
            && config.min_amount >= DUST + (config.fee_min + 1) * SATS_PER_UNIT
            && config.window > 0
            && config.stop_pause > config.stop_length
            && config.council != config.cosigner_council;
        if !valid {
            panic_with_error!(&env, Error::BadConfig)
        }
        let books = Books {
            reserve: 0,
            issued: 0,
            owed: 0,
            fees: 0,
            level: 0,
            level_at: env.ledger().timestamp(),
            stolen: false,
        };
        let never = config.watchers.iter().map(|_| 0u64);
        let last = Vec::from_iter(&env, never);
        env.storage().instance().set(&Key::Config, &config);
        env.storage().instance().set(&Key::Trusted, &0u32);
        env.storage().instance().set(
            &Key::Stops,
            &Stops {
                credits: false,
                payouts_until: 0,
                last,
            },
        );
        env.storage().persistent().set(&Key::Books, &books);
        Bridge::load(&env).add_vault(0, keys);
    }

    // Into Stellar

    /// Witness script and scriptPubKey of a deposit address.
    pub fn deposit_address(env: Env, terms: Terms) -> (Bytes, BytesN<34>) {
        let s = Bridge::load(&env).deposit_script(&terms);
        let s = Bytes::from_slice(&env, s.as_slice());
        let spk = script::p2wsh(&env.crypto().sha256(&s).to_array());
        (s, BytesN::from_array(&env, &spk))
    }

    /// Creates tokens for a deposit that is proven and that the guardians attest.
    /// Permissionless: the recipient comes from the script the money was sent to.
    /// If the recipient cannot receive, the call fails and can be repeated while
    /// the deposit is fresh.
    pub fn credit(
        env: Env,
        terms: Terms,
        raw_tx: Bytes,
        vout: u32,
        proof: Proof,
        attestation: Attestation,
    ) {
        let mut r = Bridge::load(&env);
        r.demand(!r.stops().credits, Error::Stopped);
        r.demand_open();
        let d = r.deposit(&terms, &raw_tx, vout, &proof, r.cfg.min_confirmations);
        r.demand_recent(d.at.tip_time);
        r.demand(d.at.confirmations <= r.cfg.fresh, Error::TooOld);
        r.demand(d.sats >= r.cfg.min_amount, Error::AmountTooSmall);
        // The asset contract would accept all of these.
        let bridge = env.current_contract_address();
        let ours = [
            &r.cfg.token,
            &r.cfg.issuer,
            &r.cfg.spv,
            &r.cfg.registry,
            &bridge,
        ];
        r.demand(
            !ours.contains(&&terms.to) && terms.to.exists(),
            Error::BadRecipient,
        );
        r.demand_attested(&d, &terms.to, attestation);

        // A deposit of 1,239 satoshis is 123 units. The rest stays as surplus.
        let units = d.sats / SATS_PER_UNIT;
        let fee = r.fee(units);
        r.list_deposit(&d, &terms, proof.height);
        r.books.issued += units * SATS_PER_UNIT;
        r.books.fees += fee * SATS_PER_UNIT;
        r.save();
        let payments = [
            (terms.to.clone(), i128::from(units - fee)),
            (bridge, i128::from(fee)),
        ];
        r.mint(&Self::deposit_id(env.clone(), d.outpoint.clone()), payments);
        Credited {
            to: terms.to,
            outpoint: d.outpoint,
            sats: d.sats,
        }
        .publish(&env);
    }

    /// Gives a deposit back that was not credited, for good. The recipient can
    /// decide that. Anybody can if it is too small or too old to be credited.
    /// Records the transaction that sends the very same coin to the depositor.
    pub fn refuse(env: Env, terms: Terms, raw_tx: Bytes, vout: u32, proof: Proof) -> BytesN<32> {
        let mut r = Bridge::load(&env);
        let d = r.deposit(&terms, &raw_tx, vout, &proof, r.cfg.final_confirmations);
        if d.sats >= r.cfg.min_amount && d.at.confirmations <= r.cfg.fresh {
            terms.to.require_auth();
        }
        r.demand(d.sats >= DUST, Error::AmountTooSmall);
        let id = Self::deposit_id(env.clone(), d.outpoint.clone());
        r.void(&id);

        let back = script::p2wpkh(&terms.refund.to_array());
        let mut payee = Outputs::new();
        put_output(&mut payee, d.sats, &back);
        r.list_deposit(&d, &terms, proof.height);
        let mut coins = Coins::new();
        coins.add(
            &r,
            &d.outpoint.to_array(),
            r.expect(r.coin(&d.outpoint), Error::CoinNotFree),
        );
        let txid = r.record(coins, payee.as_slice(), id.clone().into(), d.sats, 0, true);
        r.books.owed += d.sats;
        r.save();
        let w = Withdrawal {
            owner: terms.to,
            units: 0,
            fee: 0,
            sats: d.sats,
            script: Bytes::from_slice(&env, &back),
            at: env.ledger().timestamp(),
            stage: Stage::Approved,
            order: Some(txid.clone()),
        };
        r.set(&Key::Withdrawal(id), &w);
        txid
    }

    /// Key of a deposit at the issuer, and of its refund here.
    pub fn deposit_id(env: Env, outpoint: BytesN<36>) -> BytesN<32> {
        env.crypto().sha256(&outpoint.into()).to_bytes()
    }

    // Out of Stellar

    /// Puts tokens in escrow and asks for a payout to `script`. Fee and amount
    /// are fixed from here on.
    pub fn request(
        env: Env,
        owner: Address,
        salt: BytesN<32>,
        units: i64,
        script: Bytes,
    ) -> BytesN<32> {
        owner.require_auth();
        let r = Bridge::load(&env);
        let id = Self::withdrawal_id(env.clone(), owner.clone(), salt);
        r.demand(r.withdrawal(&id).is_none(), Error::AlreadyRequested);
        r.demand(units <= r.cfg.window_sats / SATS_PER_UNIT, Error::OverLimit);
        let fee = r.fee(units);
        let sats = (units - fee) * SATS_PER_UNIT;
        r.demand(sats >= r.cfg.min_amount, Error::AmountTooSmall);
        let mut s = [0u8; 34];
        r.demand(
            script.len() <= 34 && is_payable(copy(&script, &mut s)),
            Error::BadScript,
        );

        r.token()
            .transfer(&owner, env.current_contract_address(), &units.into());
        let at = env.ledger().timestamp();
        let w = Withdrawal {
            owner: owner.clone(),
            units,
            fee,
            sats,
            script,
            at,
            stage: Stage::Requested,
            order: None,
        };
        r.set(&Key::Withdrawal(id.clone()), &w);
        Requested {
            owner,
            id: id.clone(),
        }
        .publish(&env);
        id
    }

    pub fn withdrawal_id(env: Env, owner: Address, salt: BytesN<32>) -> BytesN<32> {
        let mut b = owner.to_xdr(&env);
        b.append(&salt.into());
        env.crypto().sha256(&b).to_bytes()
    }

    /// Takes the tokens back, to any address. Needs nobody but the owner, and
    /// works until the approval, also while the bridge is closed or stopped.
    pub fn cancel(env: Env, id: BytesN<32>, to: Address) {
        let r = Bridge::load(&env);
        let mut w = r.expect(r.withdrawal(&id), Error::NotRequested);
        r.demand(w.stage == Stage::Requested, Error::NotRequested);
        w.owner.require_auth();
        w.stage = Stage::Cancelled;
        r.set(&Key::Withdrawal(id.clone()), &w);
        r.token()
            .transfer(&env.current_contract_address(), &to, &w.units.into());
        Cancelled { id }.publish(&env);
    }

    /// Burns the tokens of `withdrawals` (ids, 32 bytes each) and records the
    /// transaction that pays them from `inputs` (outpoints, 36 bytes each). Both
    /// lists are in ascending order. Returns the transaction's id.
    ///
    /// Anybody can call this for withdrawals that have waited long enough.
    /// A caller chooses the coins and the company, nothing else.
    pub fn approve(env: Env, by: Address, inputs: Bytes, withdrawals: Bytes) -> BytesN<32> {
        let mut r = Bridge::load(&env);
        let now = env.ledger().timestamp();
        r.demand(now >= r.stops().payouts_until, Error::Stopped);
        r.demand_open();
        let patience = if by == r.cfg.relayer {
            by.require_auth();
            0
        } else {
            r.cfg.patience
        };
        let n = withdrawals.len() as usize / 32;
        r.demand(
            n > 0 && withdrawals.len() as usize == n * 32,
            Error::NotRequested,
        );
        r.demand(
            inputs.len() as usize / OUTPOINT + n <= MAX_PARTS,
            Error::TooLarge,
        );

        let mut asked = [const { None }; MAX_PARTS];
        let mut payees = Outputs::new();
        let (mut pays, mut new, mut fees) = (0, 0, 0);
        let (mut ids, mut last) = ([0u8; MAX_PARTS * 32], [0u8; 32]);
        for (id, slot) in copy(&withdrawals, &mut ids)
            .as_chunks::<32>()
            .0
            .iter()
            .zip(asked.iter_mut())
        {
            // In order, so that none can appear twice.
            r.demand(*id > last, Error::NotRequested);
            last = *id;
            let w = r.expect(
                r.withdrawal(&BytesN::from_array(&env, &last)),
                Error::NotRequested,
            );
            if w.stage == Stage::Requested {
                new += w.sats;
                fees += w.fee;
            } else {
                r.demand(w.stage == Stage::Unpaid, Error::NotRequested);
            }
            let wait = if w.sats >= r.cfg.large_sats {
                patience.max(r.cfg.large_delay)
            } else {
                patience
            };
            r.demand(now >= w.at + wait, Error::TooEarly);
            pays += w.sats;
            let mut script = [0u8; 34];
            put_output(&mut payees, w.sats, copy(&w.script, &mut script));
            *slot = Some(w);
        }

        let coins = r.select(&inputs, true);
        let change = coins.total - pays;
        r.demand(change >= 0, Error::NotEnough);
        // Every coin is needed if the smallest is. A coin may also be
        // needed because the change would be too small to exist without it.
        let without = change - coins.smallest;
        r.demand(without != 0 && without < r.cfg.min_coin, Error::SpareCoin);
        let txid = r.record(
            coins,
            payees.as_slice(),
            withdrawals,
            pays,
            u32::from(change > 0),
            false,
        );
        for (id, w) in ids
            .as_chunks::<32>()
            .0
            .iter()
            .zip(asked.into_iter().flatten())
        {
            let w = Withdrawal {
                stage: Stage::Approved,
                order: Some(txid.clone()),
                ..w
            };
            r.set(&Key::Withdrawal(BytesN::from_array(&env, id)), &w);
        }

        if new > 0 {
            r.release(new);
            r.books.issued -= new;
            r.books.owed += new;
            // The fees stay tokens.
            r.books.fees += fees * SATS_PER_UNIT;
            r.burn((new / SATS_PER_UNIT).into());
        }
        r.save();
        txid
    }

    /// Records a transaction from the vault to the vault, whose keys may have
    /// changed since: sweeping deposits, merging or splitting coins, and moving
    /// to other holders are all this. For the relayer only, because it can reserve
    /// every coin there is. If the relayer is gone, anybody can still sweep a
    /// deposit that payouts can no longer use, before its depositor takes it back.
    pub fn relocate(env: Env, inputs: Bytes, parts: u32) -> BytesN<32> {
        let r = Bridge::load(&env);
        r.demand(
            parts > 0 && inputs.len() as usize / OUTPOINT + parts as usize <= MAX_PARTS,
            Error::TooLarge,
        );
        let coins = r.select(&inputs, false);
        if !(coins.left_behind && parts == 1) {
            r.cfg.relayer.require_auth();
        }
        let least = r.cfg.window_sats.min(r.books.reserve) / PIECES;
        r.demand(
            parts == 1 || part(coins.total, parts, 0) >= least,
            Error::SmallChange,
        );
        r.record(coins, &[], Bytes::new(&env), 0, parts, false)
    }

    /// Sends the collected fees to the treasury. A call of its own, so that a
    /// treasury that cannot receive stops nobody else. Permissionless.
    pub fn pay_fees(env: Env) {
        let mut r = Bridge::load(&env);
        let units = r.books.fees / SATS_PER_UNIT;
        r.demand(units > 0, Error::NothingToDo);
        r.books.fees = 0;
        r.save();
        r.token().transfer(
            &env.current_contract_address(),
            &r.cfg.treasury,
            &units.into(),
        );
    }

    // What happened on Bitcoin

    /// Completes a record with the proof that its transaction was mined.
    /// The proof needs only the id, because the bridge knows the rest.
    pub fn settle(env: Env, txid: BytesN<32>, proof: Proof) {
        let mut r = Bridge::load(&env);
        let mut o = r.open_order(&txid);
        let at = r.include(&txid, &proof, r.cfg.final_confirmations);
        o.status = Status::Done;
        r.set(&Key::Order(txid.clone()), &o);
        for i in 0..o.parts {
            let point = r.outpoint(&txid.to_array(), o.payees + i);
            r.list(
                &point,
                part(o.total - o.pays, o.parts, i),
                o.to,
                proof.height,
                at.hash.clone(),
                false,
            );
        }
        r.books.reserve -= o.total;
        r.books.owed -= o.pays;
        r.save();
        Settled { txid }.publish(&env);
    }

    /// Proves that input `input` of a transaction without a record spent a
    /// listed coin. If the coin was reserved, that record can never be
    /// mined. Unless the second branch was open, the holders of the keys did
    /// this, and the bridge closes until others take over. Permissionless.
    pub fn report(env: Env, raw_tx: Bytes, input: u32, proof: Proof) {
        let mut r = Bridge::load(&env);
        let mut buf = [0u8; MAX_TX];
        let (tx, txid) = r.read_tx(&raw_tx, &mut buf);
        r.demand(
            r.get::<Order>(&Key::Order(txid.clone())).is_none(),
            Error::OnRecord,
        );
        let mut spent = None;
        tx.for_each_input(|i, prev, n| {
            if i == input {
                spent = Some(r.outpoint(prev, n));
            }
        });
        let o = r.expect(spent, Error::BadTransaction);
        r.include(&txid, &proof, r.cfg.final_confirmations);

        let mut c = r.expect(r.coin(&o), Error::NothingToDo);
        let over = matches!(c.state, Coin::Spent | Coin::Taken);
        r.demand(!over, Error::NothingToDo);
        // Nobody is judged by a wrong age. Whoever can prove the spend can also
        // prove the coin in its new block, because both are in the same chain.
        r.demand(r.in_best_chain(&c), Error::Moved);
        let by_others = proof.height >= r.second_branch_opens(&c);
        match c.state {
            Coin::Free => r.books.reserve -= c.sats,
            Coin::Reserved => {
                r.books.reserve -= c.sats;
                let id = c.order.clone().expect(LINKED);
                let mut order = r.order(&id);
                // The depositor took back alone what was on its way back.
                let refunded = order.refund && by_others;
                order.status = if refunded { Status::Done } else { Status::Lost };
                if refunded {
                    r.books.owed -= order.pays;
                }
                r.set(&Key::Order(id), &order);
            }
            Coin::Missing | Coin::Spent | Coin::Taken => {}
        }
        c.state = Coin::Taken;
        r.set(&Key::Coin(o.clone()), &c);
        // Whoever has keys that nobody relies on any more proves nothing with them.
        r.books.stolen |= !by_others && r.is_trusted(c.version);
        r.save();
        Taken {
            outpoint: o,
            txid,
            books: r.books,
        }
        .publish(&env);
    }

    /// Lists outputs to the vault that no record made: capital, what recovery
    /// holders moved, or what a thief sent back. Refuses while an input is still
    /// listed itself, because the same money would count twice.
    pub fn list(env: Env, raw_tx: Bytes, outputs: Vec<u32>, version: u32, proof: Proof) {
        let mut r = Bridge::load(&env);
        r.demand(r.is_trusted(version), Error::WrongScript);
        let mut buf = [0u8; MAX_TX];
        let (tx, txid) = r.read_tx(&raw_tx, &mut buf);
        let at = r.include(&txid, &proof, r.cfg.final_confirmations);
        tx.for_each_input(|_, prev, n| {
            let state = r.coin(&r.outpoint(prev, n)).map(|c| c.state);
            r.demand(
                matches!(state, None | Some(Coin::Spent | Coin::Taken)),
                Error::SpendsListed,
            );
        });
        let vault = r.vault(version).script_pubkey.to_array();
        let mut found = false;
        tx.for_each_output(|i, value, spk| {
            // Cheapest first: there may be thousands of outputs.
            if spk != vault || !outputs.contains(i) {
                return;
            }
            let (sats, o) = (r.sats(value), r.outpoint(&txid.to_array(), i));
            if sats >= r.cfg.min_coin && r.coin(&o).is_none() {
                r.list(&o, sats, version, proof.height, at.hash.clone(), false);
                found = true;
            }
        });
        r.demand(found, Error::NothingToDo);
        r.save();
    }

    /// Stops counting a deposit whose block left the best chain.
    /// Permissionless.
    pub fn discount(env: Env, outpoint: BytesN<36>) {
        let mut r = Bridge::load(&env);
        let mut c = r.expect(r.coin(&outpoint), Error::NothingToDo);
        r.demand(
            c.state == Coin::Free && !r.in_best_chain(&c),
            Error::NothingToDo,
        );
        c.state = Coin::Missing;
        r.set(&Key::Coin(outpoint), &c);
        r.books.reserve -= c.sats;
        r.save();
    }

    /// Proves a coin in the block it is in now, after a reorganization moved it.
    /// If it was discounted, it counts again. Permissionless.
    pub fn restore(env: Env, raw_tx: Bytes, vout: u32, proof: Proof) {
        let mut r = Bridge::load(&env);
        let mut buf = [0u8; MAX_TX];
        let (_, txid) = r.read_tx(&raw_tx, &mut buf);
        let o = r.outpoint(&txid.to_array(), vout);
        let mut c = r.expect(r.coin(&o), Error::NothingToDo);
        match c.state {
            Coin::Missing => {
                c.state = Coin::Free;
                r.books.reserve += c.sats;
            }
            Coin::Free | Coin::Reserved => r.demand(!r.in_best_chain(&c), Error::NothingToDo),
            Coin::Spent | Coin::Taken => r.demand(false, Error::NothingToDo),
        }
        // As deep as the coin had to be when it was listed. Only the age of a
        // deposit is looked at again before a payout.
        let least = if c.deposit {
            r.cfg.min_confirmations
        } else {
            r.cfg.final_confirmations
        };
        c.block = r.include(&txid, &proof, least).hash;
        c.height = proof.height;
        r.set(&Key::Coin(o), &c);
        r.save();
    }

    // Stops. They close one direction each and never what a user needs to get
    // money back: `cancel`, `refuse`, `settle`, `report` and `list` ignore them.

    /// No more credits until the council resumes them.
    pub fn stop_credits(env: Env, by: Address) {
        let r = Bridge::load(&env);
        r.watcher(&by);
        r.set_stops(&Stops {
            credits: true,
            ..r.stops()
        });
        CreditsStopped { by }.publish(&env);
    }

    pub fn resume_credits(env: Env) {
        let r = Bridge::load(&env);
        r.cfg.council.require_auth();
        r.set_stops(&Stops {
            credits: false,
            ..r.stops()
        });
        CreditsResumed {}.publish(&env);
    }

    /// No more approvals for `stop_length`. The same watcher can do it again only
    /// `stop_pause` later, so no single one can close the way out.
    pub fn stop_payouts(env: Env, by: Address) {
        let r = Bridge::load(&env);
        let i = r.watcher(&by);
        let now = env.ledger().timestamp();
        let mut s = r.stops();
        let last = s.last.get(i).unwrap_or(0);
        r.demand(
            last == 0 || now >= last + r.cfg.stop_pause,
            Error::StoppedRecently,
        );
        s.last.set(i, now);
        s.payouts_until = now + r.cfg.stop_length;
        r.set_stops(&s);
        PayoutsStopped {
            by,
            until: s.payouts_until,
        }
        .publish(&env);
    }

    pub fn resume_payouts(env: Env) {
        let r = Bridge::load(&env);
        r.cfg.council.require_auth();
        r.set_stops(&Stops {
            payouts_until: 0,
            ..r.stops()
        });
        PayoutsResumed {}.publish(&env);
    }

    // Governance

    /// Names the relayer and the watchers anew. None of them can take a coin. But
    /// with a stolen key of the relayer somebody could reserve all coins again and
    /// again, and with a watcher's keep deposits closed.
    pub fn appoint(env: Env, relayer: Address, watchers: Vec<Address>) {
        let mut r = Bridge::load(&env);
        r.cfg.council.require_auth();
        // A watcher who stays has not earned another stop by that.
        let s = r.stops();
        let last = watchers.iter().map(|w| {
            let before = r.cfg.watchers.first_index_of(&w);
            before.and_then(|i| s.last.get(i)).unwrap_or(0)
        });
        let last = Vec::from_iter(&env, last);
        r.set_stops(&Stops { last, ..s });
        r.cfg.relayer = relayer.clone();
        r.cfg.watchers = watchers.clone();
        env.storage().instance().set(&Key::Config, &r.cfg);
        Appointed { relayer, watchers }.publish(&env);
    }

    /// Names the next holders of the vault. Every output to the vault goes to
    /// them from now on. Their predecessors sign the moves that bring the coins
    /// over. Reopens the bridge after a theft, and then nothing that arrives at an
    /// address of the predecessors counts any more.
    pub fn rotate(env: Env, keys: Keys) -> u32 {
        let mut r = Bridge::load(&env);
        r.cfg.council.require_auth();
        r.cfg.cosigner_council.require_auth();
        let last = r.version();
        let version = last + 1;
        r.add_vault(version, keys);
        r.trust_from(if r.books.stolen { version } else { last });
        r.books.stolen = false;
        r.save();
        version
    }

    // Reading

    pub fn order(env: Env, txid: BytesN<32>) -> Option<Order> {
        env.storage().persistent().get(&Key::Order(txid))
    }

    pub fn coin(env: Env, outpoint: BytesN<36>) -> Option<CoinRecord> {
        Bridge::load(&env).coin(&outpoint)
    }

    /// What the address of a listed deposit stands for.
    pub fn terms(env: Env, outpoint: BytesN<36>) -> Option<Terms> {
        env.storage().persistent().get(&Key::Terms(outpoint))
    }

    pub fn withdrawal(env: Env, id: BytesN<32>) -> Option<Withdrawal> {
        Bridge::load(&env).withdrawal(&id)
    }

    pub fn books(env: Env) -> Books {
        Bridge::load(&env).books
    }

    pub fn config(env: Env) -> Config {
        Bridge::load(&env).cfg
    }

    pub fn stops(env: Env) -> Stops {
        Bridge::load(&env).stops()
    }

    pub fn limits(env: Env) -> Limits {
        let r = Bridge::load(&env);
        let credit = r.issuer().available() * i128::from(SATS_PER_UNIT);
        Limits {
            credit: i64::try_from(credit).unwrap_or(i64::MAX),
            payout: r.cfg.window_sats - r.level(),
        }
    }

    pub fn version(env: Env) -> u32 {
        Bridge::load(&env).version()
    }

    pub fn vault(env: Env, version: u32) -> Vault {
        Bridge::load(&env).vault(version)
    }
}

#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]
mod test;
