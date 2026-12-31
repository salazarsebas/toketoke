//! Shared state and the rules every public function relies on.

use soroban_sdk::address_payload::AddressPayload;
use soroban_sdk::token::TokenClient;
use soroban_sdk::{Address, Bytes, BytesN, Env, IntoVal, TryFromVal, Val, panic_with_error};
use toketoke_bitcoin::buf::Buf;
use toketoke_bitcoin::hash::{H256, Sha256, sha256d};
use toketoke_bitcoin::payout::{self, MAX_PARTS, MAX_VSIZE, OUTPOINT, part};
use toketoke_bitcoin::script::{self, Group, KEY, Locks, Party};
use toketoke_bitcoin::tx::Tx;

use crate::types::*;

/// The token has seven decimals, so its smallest unit is ten satoshis.
pub const SATS_PER_UNIT: i64 = 10;
/// Largest foreign transaction accepted, without witness data. Covers every
/// transaction nodes relay. A miner could still include a larger one.
pub const MAX_TX: usize = 100_000;
/// Highest dust limit among the script forms a payout may use.
pub const DUST: i64 = 546;
/// Keys in one group, and in all three together, that the scripts have room for.
const MAX_GROUP: u32 = 15;
const MAX_KEYS: u32 = 20;
const KEY_LEN: u32 = 33;

/// Why a stored value can be relied on.
const SET: &str = "the constructor stored it";
/// Why a record can be read from a coin or a withdrawal.
pub const LINKED: &str = "whoever set this state named the record";

/// `keccak(T.Asset || network || keccak(token))` starts with this type hash. The
/// token is empty for bitcoin itself.
const ASSET_TYPE: H256 = [
    0x55, 0xd2, 0x35, 0xf4, 0x01, 0x81, 0x64, 0x84, 0x26, 0xde, 0x6f, 0x35, 0xeb, 0xa2, 0x78, 0x42,
    0x4a, 0x63, 0x99, 0xb7, 0xe3, 0xc7, 0x8e, 0x3a, 0xb9, 0xc4, 0xa7, 0x3d, 0xa3, 0x80, 0x31, 0x3a,
];

pub struct Host<'a>(pub &'a Env);

impl Sha256 for Host<'_> {
    fn sha256(&self, data: &[u8]) -> H256 {
        self.0
            .crypto()
            .sha256(&Bytes::from_slice(self.0, data))
            .to_array()
    }
}

/// Coins picked for one transaction.
pub struct Coins {
    points: Buf<{ MAX_PARTS * OUTPOINT }>,
    records: [Option<CoinRecord>; MAX_PARTS],
    count: usize,
    version: u32,
    witness: u32,
    pub total: i64,
    pub smallest: i64,
    /// Nothing but one deposit that is too old for a payout.
    pub left_behind: bool,
}

/// A proven payment to a deposit address.
pub struct Deposit {
    pub txid: BytesN<32>,
    pub vout: u32,
    pub script_pubkey: [u8; 34],
    pub outpoint: BytesN<36>,
    pub sats: i64,
    pub at: Inclusion,
}

pub struct Bridge {
    pub env: Env,
    pub cfg: Config,
    pub books: Books,
}

impl Bridge {
    pub fn load(env: &Env) -> Self {
        let cfg = env.storage().instance().get(&Key::Config).expect(SET);
        let books = env.storage().persistent().get(&Key::Books).expect(SET);
        Bridge {
            env: env.clone(),
            cfg,
            books,
        }
    }

    pub fn save(&self) {
        self.set(&Key::Books, &self.books);
    }

    pub fn get<T: TryFromVal<Env, Val>>(&self, key: &Key) -> Option<T> {
        self.env.storage().persistent().get(key)
    }

    pub fn set<T: IntoVal<Env, Val>>(&self, key: &Key, value: &T) {
        self.env.storage().persistent().set(key, value);
    }

    pub fn demand(&self, ok: bool, otherwise: Error) {
        if !ok {
            panic_with_error!(&self.env, otherwise)
        }
    }

    pub fn expect<T>(&self, value: Option<T>, otherwise: Error) -> T {
        value.unwrap_or_else(|| panic_with_error!(&self.env, otherwise))
    }

    pub fn outpoint(&self, txid: &H256, vout: u32) -> BytesN<36> {
        let mut o = [0u8; OUTPOINT];
        o[..32].copy_from_slice(txid);
        o[32..].copy_from_slice(&vout.to_le_bytes());
        BytesN::from_array(&self.env, &o)
    }

    pub fn stops(&self) -> Stops {
        self.env.storage().instance().get(&Key::Stops).expect(SET)
    }

    pub fn set_stops(&self, stops: &Stops) {
        self.env.storage().instance().set(&Key::Stops, stops);
    }

    /// Position of `by` among the watchers, after proving who it is.
    pub fn watcher(&self, by: &Address) -> u32 {
        by.require_auth();
        self.expect(self.cfg.watchers.first_index_of(by), Error::NotAWatcher)
    }

    // Who holds the coins

    pub fn version(&self) -> u32 {
        self.env.storage().instance().get(&Key::Version).expect(SET)
    }

    pub fn vault(&self, version: u32) -> Vault {
        let v = self.env.storage().instance().get(&Key::Vault(version));
        self.expect(v, Error::WrongScript)
    }

    /// New money is accepted under the current keys and the ones before them,
    /// because somebody may have paid to an address made just before a change.
    /// Older keys could be in anybody's hands, and so could keys that lost a coin.
    pub fn is_trusted(&self, version: u32) -> bool {
        version >= self.env.storage().instance().get(&Key::Trusted).expect(SET)
    }

    pub fn trust_from(&self, version: u32) {
        self.env.storage().instance().set(&Key::Trusted, &version);
    }

    /// Both scripts of a set of keys. A deposit needs what its address says.
    fn with_locks<T>(&self, k: &Keys, f: impl FnOnce(&Locks, &Group) -> T) -> T {
        let mut b = [[0u8; MAX_GROUP as usize * KEY]; 3];
        let [o, c, r] = &mut b;
        let locks = Locks {
            operators: Group {
                need: k.quorum,
                keys: copy(&k.operators, o),
            },
            cosigners: Group {
                need: k.cosign,
                keys: copy(&k.cosigners, c),
            },
        };
        f(
            &locks,
            &Group {
                need: k.recover,
                keys: copy(&k.recovery, r),
            },
        )
    }

    pub fn add_vault(&self, version: u32, keys: Keys) {
        let mut all = 0;
        for (need, k) in [
            (keys.quorum, &keys.operators),
            (keys.cosign, &keys.cosigners),
            (keys.recover, &keys.recovery),
        ] {
            let n = k.len() / KEY_LEN;
            all += n;
            let valid = k.len() % KEY_LEN == 0
                && n <= MAX_GROUP
                && need > 0
                && need <= n
                && all <= MAX_KEYS;
            self.demand(valid, Error::BadConfig);
        }
        self.demand_distinct(&keys);
        let vault = self.vault_script(&keys);
        let deposit = self.with_locks(&keys, |locks, _| {
            script::deposit_script(locks, &[0; 32], &[0; 20], self.cfg.refund_after)
        });
        let signatures = keys.quorum + keys.cosign;
        let script_pubkey = script::p2wsh(&Host(&self.env).sha256(vault.as_slice()));
        let v = Vault {
            keys,
            script_pubkey: BytesN::from_array(&self.env, &script_pubkey),
            witness: payout::witness(signatures, vault.as_slice()),
            deposit_witness: payout::witness(signatures, deposit.as_slice()),
        };
        let store = self.env.storage().instance();
        store.set(&Key::Vault(version), &v);
        store.set(&Key::Version, &version);
        Rotated {
            version,
            script_pubkey: v.script_pubkey,
        }
        .publish(&self.env);
    }

    pub fn vault_script(&self, keys: &Keys) -> script::Script {
        self.with_locks(keys, |locks, recovery| {
            script::vault_script(locks, recovery, self.cfg.recover_after)
        })
    }

    /// No key may count twice, in one group or in two. `02 x` and `03 x` belong to
    /// the same secret.
    fn demand_distinct(&self, keys: &Keys) {
        let mut buf = [0u8; MAX_KEYS as usize * KEY];
        let mut all = keys.operators.clone();
        all.append(&keys.cosigners);
        all.append(&keys.recovery);
        let (all, _) = copy(&all, &mut buf).as_chunks::<KEY>();
        for (i, k) in all.iter().enumerate() {
            let seen = all[..i].iter().any(|other| other[1..] == k[1..]);
            self.demand(matches!(k[0], 2 | 3) && !seen, Error::BadConfig);
        }
    }

    /// Witness script of a deposit address. It commits to this contract on this
    /// network, the recipient and a salt.
    pub fn deposit_script(&self, t: &Terms) -> script::Script {
        let network = self.env.ledger().network_id().to_array();
        let (bridge, to) = (
            self.party(&self.env.current_contract_address()),
            self.party(&t.to),
        );
        let commit = script::deposit_commit(&Host(&self.env), &network, t.salt, &bridge, &to);
        self.with_locks(&self.vault(t.version).keys, |locks, _| {
            script::deposit_script(locks, &commit, &t.refund.to_array(), self.cfg.refund_after)
        })
    }

    fn party(&self, a: &Address) -> Party {
        match a.to_payload() {
            Some(AddressPayload::AccountIdPublicKeyEd25519(k)) => Party::Account(k.to_array()),
            Some(AddressPayload::ContractIdHash(k)) => Party::Contract(k.to_array()),
            None => panic_with_error!(&self.env, Error::BadRecipient),
        }
    }

    // What the guardians say

    /// Fails unless the guardians saw the same deposit on their own nodes. All
    /// they can disagree about comes from the transaction that was just proven.
    pub fn demand_attested(&self, d: &Deposit, to: &Address, a: Attestation) {
        let env = &self.env;
        let mut asset = Buf::<96>::new();
        asset
            .put(&ASSET_TYPE)
            .put(&self.cfg.bitcoin_network.to_array());
        asset.put(&env.crypto().keccak256(&Bytes::new(env)).to_array());
        let source = SourceEvent {
            network: self.cfg.bitcoin_network.clone(),
            emitter: BytesN::from_array(env, &Host(env).sha256(&d.script_pubkey)),
            id: d.txid.clone(),
            index: d.vout,
        };
        let transfer = Transfer {
            source,
            asset: env
                .crypto()
                .keccak256(&Bytes::from_slice(env, asset.as_slice()))
                .to_bytes(),
            amount: d.sats.unsigned_abs().into(),
            recipient: to.clone(),
            guardian_set: a.guardian_set,
            expiry: a.expiry,
        };
        RegistryClient::new(env, &self.cfg.registry).check(&transfer, &a.quorum);
    }

    // What Bitcoin says

    pub fn spv(&self) -> SpvClient<'_> {
        SpvClient::new(&self.env, &self.cfg.spv)
    }

    /// Fails if the light client stands still: old coins would look recent.
    pub fn demand_recent(&self, tip_time: u32) {
        let now = self.env.ledger().timestamp();
        self.demand(
            u64::from(tip_time) + u64::from(self.cfg.max_lag) >= now,
            Error::StaleChain,
        );
    }

    pub fn include(&self, txid: &BytesN<32>, p: &Proof, least: u32) -> Inclusion {
        let at = self
            .spv()
            .verify(&p.height, &p.header, txid, &p.index, &p.siblings);
        self.demand(at.confirmations >= least, Error::TooFewConfirmations);
        at
    }

    pub fn in_best_chain(&self, c: &CoinRecord) -> bool {
        self.spv().hash_at(&c.height) == Some(c.block.clone())
    }

    /// Reads a deposit from a proven transaction. It has to be new to us.
    pub fn deposit(
        &self,
        t: &Terms,
        raw_tx: &Bytes,
        vout: u32,
        proof: &Proof,
        least: u32,
    ) -> Deposit {
        self.demand(self.is_trusted(t.version), Error::WrongScript);
        let mut buf = [0u8; MAX_TX];
        let (tx, txid) = self.read_tx(raw_tx, &mut buf);
        let (sats, spk) = self.expect(tx.output(vout), Error::BadTransaction);
        let expected = script::p2wsh(&Host(&self.env).sha256(self.deposit_script(t).as_slice()));
        self.demand(spk == expected, Error::WrongScript);
        let outpoint = self.outpoint(&txid.to_array(), vout);
        self.demand(self.coin(&outpoint).is_none(), Error::AlreadyKnown);
        let at = self.include(&txid, proof, least);
        Deposit {
            txid,
            vout,
            script_pubkey: expected,
            outpoint,
            sats: self.sats(sats),
            at,
        }
    }

    /// Bitcoin has fewer satoshis than an i64 can count.
    pub fn sats(&self, value: u64) -> i64 {
        self.expect(i64::try_from(value).ok(), Error::BadTransaction)
    }

    /// Copies a transaction somebody else wrote into linear memory.
    pub fn read_tx<'a>(&self, raw: &Bytes, buf: &'a mut [u8; MAX_TX]) -> (Tx<'a>, BytesN<32>) {
        self.demand(raw.len() as usize <= MAX_TX, Error::BadTransaction);
        let raw = copy(raw, buf);
        let txid = BytesN::from_array(&self.env, &sha256d(&Host(&self.env), raw));
        (self.expect(Tx::parse(raw), Error::BadTransaction), txid)
    }

    // Records. A coin or a withdrawal says which record it belongs to. What
    // became of it follows from the record, so completing one writes a single
    // entry however many coins and withdrawals it has.

    pub fn order(&self, txid: &BytesN<32>) -> Order {
        self.expect(self.get(&Key::Order(txid.clone())), Error::NoRecord)
    }

    pub fn open_order(&self, txid: &BytesN<32>) -> Order {
        let order = self.order(txid);
        self.demand(order.status == Status::Open, Error::NoRecord);
        order
    }

    /// A coin with the state its record gives it.
    pub fn coin(&self, o: &BytesN<36>) -> Option<CoinRecord> {
        let mut c: CoinRecord = self.get(&Key::Coin(o.clone()))?;
        if c.state == Coin::Reserved {
            c.state = match self.order(c.order.as_ref().expect(LINKED)).status {
                Status::Open => Coin::Reserved,
                Status::Done => Coin::Spent,
                Status::Lost => Coin::Free,
            };
        }
        Some(c)
    }

    /// A withdrawal with the stage its record gives it.
    pub fn withdrawal(&self, id: &BytesN<32>) -> Option<Withdrawal> {
        let mut w: Withdrawal = self.get(&Key::Withdrawal(id.clone()))?;
        if w.stage == Stage::Approved {
            w.stage = match self.order(w.order.as_ref().expect(LINKED)).status {
                Status::Open => Stage::Approved,
                Status::Done => Stage::Paid,
                Status::Lost => Stage::Unpaid,
            };
        }
        Some(w)
    }

    /// Lists a deposit together with what whoever signs for it has to know.
    pub fn list_deposit(&mut self, d: &Deposit, terms: &Terms, height: u32) {
        let block = d.at.hash.clone();
        self.list(&d.outpoint, d.sats, terms.version, height, block, true);
        self.set(&Key::Terms(d.outpoint.clone()), terms);
    }

    pub fn list(
        &mut self,
        o: &BytesN<36>,
        sats: i64,
        version: u32,
        height: u32,
        block: BytesN<32>,
        deposit: bool,
    ) {
        let c = CoinRecord {
            state: Coin::Free,
            sats,
            height,
            block,
            deposit,
            version,
            order: None,
        };
        self.set(&Key::Coin(o.clone()), &c);
        self.books.reserve += sats;
    }

    /// First block that may contain a spend by the second branch.
    pub fn second_branch_opens(&self, c: &CoinRecord) -> u32 {
        c.height
            + if c.deposit {
                self.cfg.refund_after
            } else {
                self.cfg.recover_after
            }
    }

    /// Picks coins from a list of outpoints. For a payout they have to be sure
    /// to stay: a deposit can disappear while it is young, by a reorganization,
    /// and once it is old, because its depositor may take it back.
    pub fn select(&self, inputs: &Bytes, payout: bool) -> Coins {
        let n = inputs.len() as usize / OUTPOINT;
        self.demand(
            n > 0 && inputs.len() as usize == n * OUTPOINT,
            Error::CoinNotFree,
        );
        self.demand(n <= MAX_PARTS, Error::TooLarge);
        let mut buf = [0u8; MAX_PARTS * OUTPOINT];
        let mut coins = Coins::new();
        let (mut last, mut tip) = ([0u8; OUTPOINT], None);
        for point in copy(inputs, &mut buf).as_chunks::<OUTPOINT>().0 {
            // In order, so that none can appear twice.
            self.demand(*point > last, Error::CoinNotFree);
            last = *point;
            let c = self.expect(
                self.coin(&BytesN::from_array(&self.env, &last)),
                Error::CoinNotFree,
            );
            self.demand(c.state == Coin::Free, Error::CoinNotFree);
            // Holders who left may not sign, and the tokens would be burned.
            self.demand(!payout || self.is_trusted(c.version), Error::WrongScript);
            if c.deposit {
                let tip = tip.get_or_insert_with(|| self.spv().tip());
                self.demand_recent(tip.time);
                let age = tip.height + 1 - c.height;
                self.demand(
                    age >= self.cfg.final_confirmations,
                    Error::TooFewConfirmations,
                );
                self.demand(!payout || age <= self.cfg.fresh, Error::TooOld);
                coins.left_behind = n == 1 && age > self.cfg.fresh;
            }
            // A record with an input that never existed could never end.
            self.demand(self.in_best_chain(&c), Error::CoinNotFree);
            coins.add(self, &last, c);
        }
        coins
    }

    /// Writes the transaction that spends `coins`, reserves them and puts it on
    /// record. `payees` holds the outputs for `withdrawals`, everything else goes
    /// back to the vault.
    pub fn record(
        &self,
        coins: Coins,
        payees: &[u8],
        withdrawals: Bytes,
        pays: i64,
        parts: u32,
        refund: bool,
    ) -> BytesN<32> {
        let count = withdrawals.len() / 32;
        let back = coins.total - pays;
        self.demand(
            parts == 0 || part(back, parts, 0) >= self.cfg.min_coin,
            Error::SmallChange,
        );
        let to = self.version();
        let vault = self.vault(to).script_pubkey.to_array();
        let raw = payout::write(coins.points.as_slice(), payees, count, &vault, back, parts);
        self.demand(
            payout::vsize(&raw, coins.witness) <= MAX_VSIZE,
            Error::TooLarge,
        );
        let raw = Bytes::from_slice(&self.env, raw.as_slice());
        let txid = self
            .env
            .crypto()
            .sha256(&self.env.crypto().sha256(&raw).into())
            .to_bytes();

        for (point, c) in coins
            .points
            .as_slice()
            .as_chunks::<OUTPOINT>()
            .0
            .iter()
            .zip(coins.records.into_iter().flatten())
        {
            let c = CoinRecord {
                state: Coin::Reserved,
                order: Some(txid.clone()),
                ..c
            };
            self.set(&Key::Coin(BytesN::from_array(&self.env, point)), &c);
        }
        let (version, total) = (coins.version, coins.total);
        let order = Order {
            status: Status::Open,
            raw,
            version,
            to,
            payees: count,
            parts,
            total,
            pays,
            refund,
            withdrawals: withdrawals.clone(),
        };
        self.set(&Key::Order(txid.clone()), &order);
        Recorded {
            txid: txid.clone(),
            withdrawals,
        }
        .publish(&self.env);
        txid
    }

    // Amounts

    pub fn surplus(&self) -> i64 {
        self.books.reserve - self.books.issued - self.books.owed
    }

    /// Neither new tokens nor new payouts while something is missing.
    pub fn demand_open(&self) {
        self.demand(!self.books.stolen && self.surplus() >= 0, Error::Closed);
    }

    /// Fee for this many units of the token.
    pub fn fee(&self, units: i64) -> i64 {
        self.cfg.fee_min.max(units * self.cfg.fee_ppm / crate::PPM)
    }

    /// What was released recently and has not drained yet.
    pub fn level(&self) -> i64 {
        let elapsed = i128::from(self.env.ledger().timestamp() - self.books.level_at);
        let drained = elapsed * i128::from(self.cfg.window_sats) / i128::from(self.cfg.window);
        // Below zero after a long time, and never above the last level.
        i64::try_from((i128::from(self.books.level) - drained).max(0)).unwrap_or(self.books.level)
    }

    /// Counts `sats` against what may be released.
    pub fn release(&mut self, sats: i64) {
        self.books.level = self.level() + sats;
        self.books.level_at = self.env.ledger().timestamp();
        self.demand(self.books.level <= self.cfg.window_sats, Error::WindowFull);
    }

    // Tokens

    pub fn token(&self) -> TokenClient<'_> {
        TokenClient::new(&self.env, &self.cfg.token)
    }

    /// Has its own markers and its own limit.
    pub fn issuer(&self) -> IssuerClient<'_> {
        IssuerClient::new(&self.env, &self.cfg.issuer)
    }

    pub fn mint(&self, key: &BytesN<32>, payments: [(Address, i128); 2]) {
        self.issuer()
            .mint(key, &soroban_sdk::Vec::from_array(&self.env, payments));
    }

    pub fn void(&self, key: &BytesN<32>) {
        self.issuer().void(key);
    }

    pub fn burn(&self, units: i128) {
        use soroban_sdk::auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation};
        let env = &self.env;
        env.authorize_as_current_contract(soroban_sdk::vec![
            env,
            InvokerContractAuthEntry::Contract(SubContractInvocation {
                context: ContractContext {
                    contract: self.cfg.token.clone(),
                    fn_name: soroban_sdk::symbol_short!("burn"),
                    args: (env.current_contract_address(), units).into_val(env),
                },
                sub_invocations: soroban_sdk::vec![env],
            })
        ]);
        self.issuer().burn(&units);
    }
}

impl Coins {
    pub fn new() -> Self {
        Coins {
            points: Buf::new(),
            records: [const { None }; MAX_PARTS],
            count: 0,
            version: 0,
            witness: 0,
            total: 0,
            smallest: i64::MAX,
            left_behind: false,
        }
    }

    pub fn add(&mut self, r: &Bridge, point: &[u8; OUTPOINT], c: CoinRecord) {
        if self.count == 0 {
            self.version = c.version;
        }
        r.demand(self.version == c.version, Error::MixedVaults);
        let vault = r.vault(c.version);
        self.witness += if c.deposit {
            vault.deposit_witness
        } else {
            vault.witness
        };
        self.total += c.sats;
        self.smallest = self.smallest.min(c.sats);
        self.points.put(point);
        self.records[self.count] = Some(c);
        self.count += 1;
    }
}

pub fn copy<'a>(from: &Bytes, to: &'a mut [u8]) -> &'a [u8] {
    let to = &mut to[..from.len() as usize];
    from.copy_into_slice(to);
    to
}

/// Standard script forms a payout may use.
pub fn is_payable(s: &[u8]) -> bool {
    matches!(
        (s.len(), s),
        (22, [0x00, 0x14, ..])
            | (34, [0x00, 0x20, ..])
            | (34, [0x51, 0x20, ..])
            | (23, [0xa9, 0x14, .., 0x87])
            | (25, [0x76, 0xa9, 0x14, .., 0x88, 0xac])
    )
}
