//! An escrow with an asset and both registries.

pub use super::guardians::*;
use crate::*;
use soroban_sdk::Vec as SVec;
use soroban_sdk::testutils::{Address as _, Ledger};
use soroban_sdk::token::{StellarAssetClient, TokenClient};

pub const MIN: i128 = 10_000;
pub const MAX: i128 = 10_000_000;
pub const FEE_MIN: i128 = 1_000;
pub const FEE_CEILING: i128 = 5_000;
pub const FEE_DELAY: u64 = 86_400;
pub const BURST: i128 = 20_000_000;
/// Above what a random history can lock.
pub const CEILING: i128 = 1_000_000_000;
pub const PER_DAY: i128 = 8_640_000;
pub const STOP_LENGTH: u64 = 86_400;
pub const STOP_PAUSE: u64 = 7 * 86_400;

pub fn fee_of(units: i128) -> i128 {
    FEE_MIN.max(units / 1_000)
}

pub struct World {
    pub env: Env,
    pub escrow: EscrowClient<'static>,
    pub token: TokenClient<'static>,
    pub operators: Group,
    pub cosigners: Group,
    used: u64,
}

pub fn fees() -> Fees {
    Fees {
        min_in: FEE_MIN,
        min_out: FEE_MIN,
    }
}

pub fn config(env: &Env) -> Config {
    let a = || Address::generate(env);
    let b = |x| BytesN::from_array(env, &[x; 32]);
    Config {
        network: b(0x11),
        thruput: b(0x22),
        asset: b(0x33),
        token: a(),
        operators: a(),
        cosigners: a(),
        treasury: env.register(Wallet, ()),
        council: a(),
        watchers: SVec::from_iter(env, (0..3).map(|_| a())),
        minimum: MIN,
        maximum: MAX,
        ceiling: CEILING,
        burst: BURST,
        per_day: PER_DAY,
        fee_ppm: 1_000,
        fee_ceiling: FEE_CEILING,
        fee_delay: FEE_DELAY,
        stop_length: STOP_LENGTH,
        stop_pause: STOP_PAUSE,
    }
}

impl World {
    pub fn new() -> Self {
        let env = env();
        let token = env.register_stellar_asset_contract_v2(Address::generate(&env));
        Self::with(env, token.address())
    }

    pub fn with(env: Env, token: Address) -> Self {
        Self::having(env, token, |_| {})
    }

    pub fn having(env: Env, token: Address, change: impl FnOnce(&mut Config)) -> Self {
        let mut config = config(&env);
        change(&mut config);
        let operators = group(&env, &config.council, 1, 7, 5);
        let cosigners = group(&env, &config.council, 101, 3, 2);
        config.operators = operators.registry.address.clone();
        config.cosigners = cosigners.registry.address.clone();
        config.token = token.clone();
        let escrow = Address::generate(&env);
        deploy(&env, &escrow, "escrow", Escrow, (config, fees()));
        World {
            escrow: EscrowClient::new(&env, &escrow),
            token: TokenClient::new(&env, &token),
            operators,
            cosigners,
            used: 0,
            env,
        }
    }

    pub fn wait(&self, seconds: u64) {
        self.env
            .ledger()
            .set_timestamp(self.env.ledger().timestamp() + seconds);
    }

    pub fn user(&self) -> Address {
        self.env.register(Wallet, ())
    }

    pub fn funded(&self, units: i128) -> Address {
        let user = self.user();
        StellarAssetClient::new(&self.env, &self.token.address).mint(&user, &units);
        user
    }

    /// 32 bytes nobody used before.
    pub fn unused(&mut self) -> BytesN<32> {
        self.used += 1;
        let mut b = [0; 32];
        b[24..].copy_from_slice(&self.used.to_be_bytes());
        BytesN::from_array(&self.env, &b)
    }

    /// An address on Thruput.
    pub fn payee(&self) -> BytesN<32> {
        BytesN::from_array(&self.env, &[7; 32])
    }

    /// Locks so much that `units` are created on Thruput, for a new owner.
    pub fn lock(&mut self, units: i128) {
        // The fee is a part of what is paid, not of what arrives.
        let paid = units + FEE_MIN.max(units / 999);
        let (owner, salt) = (self.funded(paid), self.unused());
        self.escrow.lock(&owner, &salt, &paid, &self.payee(), &paid);
    }

    /// What an honest guardian reads on its own node of Thruput. Shares nothing with the escrow.
    pub fn seen(&self, id: &BytesN<32>, to: &Address, units: i128) -> guardian_registry::Transfer {
        let b = |x| BytesN::from_array(&self.env, &[x; 32]);
        guardian_registry::Transfer {
            source: guardian_registry::SourceEvent {
                network: b(0x11),
                emitter: b(0x22),
                id: id.clone(),
                index: 0,
            },
            asset: b(0x33),
            amount: units.unsigned_abs(),
            recipient: to.clone(),
            guardian_set: 1,
            expiry: (self.env.ledger().timestamp() / 43_200 + 2) * 43_200,
        }
    }

    pub fn try_release_as(
        &self,
        id: &BytesN<32>,
        to: &Address,
        units: i128,
        seen: &guardian_registry::Transfer,
    ) -> Tried<()> {
        let operators = self.operators.attest(seen);
        let cosigners = self.cosigners.attest(seen);
        self.escrow
            .try_release(id, to, &units, &operators, &cosigners)
    }

    pub fn try_release(&self, id: &BytesN<32>, to: &Address, units: i128) -> Tried<()> {
        self.try_release_as(id, to, units, &self.seen(id, to, units))
    }
}
