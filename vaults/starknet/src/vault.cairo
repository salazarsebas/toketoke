use starknet::{ClassHash, ContractAddress, EthAddress};

/// Fixed when the vault is made. Amounts are in units of the token on Stellar, 7 decimals.
#[derive(Drop, Copy, Serde, starknet::Store)]
pub struct Settings {
    pub coin: ContractAddress,
    pub deposit_class: ClassHash,
    pub stellar: u256,
    pub gateway: u256,
    pub minimum: u128,
    pub maximum: u128,
    pub burst: u128,
    pub per_day: u128,
    /// Seconds without a sign of the guardians, after which the recovery holders may name new ones.
    pub quiet: u64,
    /// Seconds that everybody has to see what they named before it counts.
    pub delay: u64,
}

/// Each group strictly ascending, with a quorum of more than half, and nobody in two of them.
#[derive(Drop, Serde, PartialEq, Debug)]
pub struct Guardians {
    pub operators: Array<EthAddress>,
    pub operator_quorum: u32,
    pub cosigners: Array<EthAddress>,
    pub cosigner_quorum: u32,
    pub recovery: Array<EthAddress>,
    pub recovery_quorum: u32,
}

/// Guardians that wait for `accept`.
#[derive(Drop, Serde)]
pub struct Pending {
    pub guardians: Guardians,
    pub since: u64,
    /// Named by the recovery holders, so that `delay` has to pass, and not by the guardians.
    pub recovery: bool,
}

#[derive(Drop, Copy, Serde)]
pub struct Signature {
    pub r: u256,
    pub s: u256,
    pub v: u8,
}

/// What one group brings: exactly a quorum of signatures. Bit i of `bitmap` names guardian i, and
/// they are in that order.
#[derive(Drop, Serde)]
pub struct Signers {
    pub bitmap: u32,
    pub signatures: Array<Signature>,
}

#[starknet::interface]
pub trait IVault<T> {
    /// Takes everything at the deposit address of `commit`. Both groups sign, so that coins only
    /// come in while somebody is there to credit them.
    fn sweep(ref self: T, commit: u256, expiry: u64, operators: Signers, cosigners: Signers);
    /// Gives what is at a deposit address back to the address that its commit names, which has to
    /// be the caller. It needs nobody's permission: only coins that are inside the vault are ever
    /// credited, and these are not.
    fn refund(ref self: T, inner: u256, refund: u256);
    /// Pays a withdrawal that both groups signed. It never expires, so it is no sign that the
    /// guardians are still there.
    fn release(
        ref self: T,
        id: u256,
        recipient: ContractAddress,
        units: u128,
        operators: Signers,
        cosigners: Signers,
    );
    /// The guardians name the next ones, who take over with `accept`. A later proposal takes the
    /// place of this one.
    fn propose(
        ref self: T, guardians: Guardians, expiry: u64, operators: Signers, cosigners: Signers,
    );
    /// Makes the pending guardians the current ones. They sign it themselves, for the number that
    /// their set will have, so that nobody takes over who cannot sign.
    fn accept(ref self: T, expiry: u64, operators: Signers, cosigners: Signers);
    /// The recovery holders name new guardians after a long time without a sign of the current
    /// ones. It counts only after `delay`, and a sweep or a proposal until then stops it.
    fn recover(ref self: T, guardians: Guardians, expiry: u64, holders: Signers);
    fn deposit_address(self: @T, commit: u256) -> ContractAddress;
    /// Units at the address of each commit, so that one call asks for many.
    fn waiting(self: @T, commits: Array<u256>) -> Array<u128>;
    fn is_released(self: @T, id: u256) -> bool;
    /// What could be released now.
    fn available(self: @T) -> u128;
    fn settings(self: @T) -> Settings;
    fn guardians(self: @T) -> Guardians;
    /// The number of the current guardians. It starts at 1.
    fn guardian_set(self: @T) -> u32;
    fn pending(self: @T) -> Option<Pending>;
    /// When the guardians last gave a sign: a sweep, a proposal or an acceptance.
    fn active(self: @T) -> u64;
    /// The block that the vault was made in, from which on its events are read.
    fn made_at(self: @T) -> u64;
}

#[starknet::contract]
pub mod Vault {
    use core::pedersen::pedersen;
    use starknet::eth_signature::is_eth_signature_valid;
    use starknet::secp256_trait::Signature as Ecdsa;
    use starknet::storage::{
        Map, MutableVecTrait, StorageAsPath, StoragePath, StoragePathEntry,
        StoragePointerReadAccess, StoragePointerWriteAccess, Vec, VecTrait,
    };
    use starknet::syscalls::deploy_syscall;
    use starknet::{
        ContractAddress, EthAddress, SyscallResultTrait, get_block_number, get_block_timestamp,
        get_caller_address, get_contract_address, get_tx_info,
    };
    use crate::coin::{ICoinDispatcher, ICoinDispatcherTrait};
    use crate::deposit_address::{IDepositAddressDispatcher, IDepositAddressDispatcherTrait};
    use crate::digest::{
        Action, Order, Release, commit as commit_of, groups_hash, order_digest, release_digest,
    };
    use super::{Guardians, Pending, Settings, Signature, Signers};

    /// One unit of the token on Stellar, in fri.
    const UNIT: u256 = 100_000_000_000;
    const SECONDS_PER_DAY: u256 = 86_400;
    /// The longest that signatures for anything but a release are good.
    const LONGEST: u64 = 7 * 86_400;
    /// Half of the order of secp256k1. Of the two `s` that fit a message only the lower one counts.
    const HALF_ORDER: u256 = 0x7fffffffffffffffffffffffffffffff5d576e7357a4501ddfe92f46681b20a0;
    /// Contract addresses are below 2^251 - 256.
    const ADDRESS_BOUND: u256 = 0x7ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff00;

    #[starknet::storage_node]
    struct Lists {
        operators: Vec<EthAddress>,
        operator_quorum: u32,
        cosigners: Vec<EthAddress>,
        cosigner_quorum: u32,
        recovery: Vec<EthAddress>,
        recovery_quorum: u32,
    }

    #[storage]
    struct Storage {
        settings: Settings,
        /// All guardians that were ever named, in that order, so that no list is written over.
        lists: Map<u64, Lists>,
        /// How many there are.
        named: u64,
        /// Which of them are the current ones.
        current: u64,
        guardian_set: u32,
        active: u64,
        /// Which of them are pending. Zero, like the first ones, if there are none.
        pending: u64,
        pending_since: u64,
        pending_recovery: bool,
        /// What could be released at `refilled_at`.
        bucket: u128,
        refilled_at: u64,
        made_at: u64,
        /// Number of the next deposit.
        next: u256,
        /// Commits whose deposit address has its contract.
        deployed: Map<u256, bool>,
        released: Map<u256, bool>,
    }

    #[event]
    #[derive(Drop, starknet::Event)]
    pub enum Event {
        Deposit: Deposit,
        Released: Released,
        Refunded: Refunded,
        Proposed: Proposed,
        Accepted: Accepted,
        RecoveryStopped: RecoveryStopped,
    }

    #[derive(Drop, starknet::Event)]
    pub struct Deposit {
        #[key]
        pub number: u256,
        #[key]
        pub commit: u256,
        pub units: u128,
    }

    #[derive(Drop, starknet::Event)]
    pub struct Released {
        #[key]
        pub id: u256,
        #[key]
        pub recipient: ContractAddress,
        pub units: u128,
    }

    /// `amount` is in fri.
    #[derive(Drop, starknet::Event)]
    pub struct Refunded {
        #[key]
        pub commit: u256,
        #[key]
        pub to: ContractAddress,
        pub amount: u256,
    }

    #[derive(Drop, starknet::Event)]
    pub struct Proposed {
        #[key]
        pub groups_hash: u256,
        pub recovery: bool,
    }

    #[derive(Drop, starknet::Event)]
    pub struct Accepted {
        #[key]
        pub guardian_set: u32,
        pub groups_hash: u256,
    }

    #[derive(Drop, starknet::Event)]
    pub struct RecoveryStopped {}

    #[constructor]
    fn constructor(ref self: ContractState, settings: Settings, guardians: Guardians) {
        assert(settings.minimum > 0, 'bad minimum');
        // What is left when an amount is split still has to be a deposit.
        assert(settings.maximum / 2 >= settings.minimum, 'bad maximum');
        assert(settings.burst >= settings.maximum, 'bad burst');
        assert(settings.per_day > 0, 'bad per day');
        assert(settings.quiet > 0, 'bad quiet');
        assert(settings.delay > 0, 'bad delay');
        check_groups(@guardians);
        self.current.write(self.store(guardians));
        self.guardian_set.write(1);
        self.active.write(get_block_timestamp());
        self.settings.write(settings);
        self.bucket.write(settings.burst);
        self.refilled_at.write(get_block_timestamp());
        self.made_at.write(get_block_number());
    }

    #[abi(embed_v0)]
    impl VaultImpl of super::IVault<ContractState> {
        fn sweep(
            ref self: ContractState,
            commit: u256,
            expiry: u64,
            operators: Signers,
            cosigners: Signers,
        ) {
            let digest = self.order(Action::Sweep, commit, expiry, self.guardian_set.read());
            check_both(digest, @self.guardians(), operators, cosigners);
            self.note_sign();
            let settings = self.settings.read();
            let mut rest: u128 = (self.collect(commit) / UNIT).try_into().expect('too much');
            assert(rest >= settings.minimum, 'below minimum');

            let mut number = self.next.read();
            while rest != 0 {
                let units = first_part(rest, settings.minimum, settings.maximum);
                self.emit(Deposit { number, commit, units });
                number += 1;
                rest -= units;
            }
            self.next.write(number);
        }

        fn refund(ref self: ContractState, inner: u256, refund: u256) {
            let caller = get_caller_address();
            let name: felt252 = caller.into();
            assert(name.into() == refund, 'not yours');
            let commit = commit_of(inner, refund);
            let amount = self.collect(commit);
            assert(amount > 0, 'nothing there');
            let coin = ICoinDispatcher { contract_address: self.settings.read().coin };
            assert(coin.transfer(caller, amount), 'transfer failed');
            self.emit(Refunded { commit, to: caller, amount });
        }

        fn release(
            ref self: ContractState,
            id: u256,
            recipient: ContractAddress,
            units: u128,
            operators: Signers,
            cosigners: Signers,
        ) {
            assert(!self.released.entry(id).read(), 'already released');
            let to: felt252 = recipient.into();
            assert(to != 0, 'no recipient');

            let settings = self.settings.read();
            let coin_word: felt252 = settings.coin.into();
            let vault: felt252 = get_contract_address().into();
            let digest = release_digest(
                Release {
                    stellar: settings.stellar,
                    gateway: settings.gateway,
                    network: get_tx_info().chain_id.into(),
                    vault: vault.into(),
                    coin: coin_word.into(),
                    id,
                    recipient: to.into(),
                    units,
                    guardian_set: self.guardian_set.read(),
                },
            );
            check_both(digest, @self.guardians(), operators, cosigners);
            self.released.entry(id).write(true);
            let available = self.available();
            assert(units <= available, 'too fast');
            self.bucket.write(available - units);
            self.refilled_at.write(get_block_timestamp());
            let coin = ICoinDispatcher { contract_address: settings.coin };
            assert(coin.transfer(recipient, units.into() * UNIT), 'transfer failed');
            self.emit(Released { id, recipient, units });
        }

        fn propose(
            ref self: ContractState,
            guardians: Guardians,
            expiry: u64,
            operators: Signers,
            cosigners: Signers,
        ) {
            check_groups(@guardians);
            let hash = groups_hash(@guardians);
            let digest = self.order(Action::Propose, hash, expiry, self.guardian_set.read());
            check_both(digest, @self.guardians(), operators, cosigners);
            self.note_sign();
            self.name(guardians, hash, false);
        }

        fn accept(ref self: ContractState, expiry: u64, operators: Signers, cosigners: Signers) {
            let Pending { guardians, since, recovery } = self.pending().expect('nothing pending');
            let now = get_block_timestamp();
            assert(!recovery || now - since >= self.settings.read().delay, 'too early');
            let guardian_set = self.guardian_set.read() + 1;
            let groups_hash = groups_hash(@guardians);
            let digest = self.order(Action::Accept, groups_hash, expiry, guardian_set);
            check_both(digest, @guardians, operators, cosigners);

            self.current.write(self.pending.read());
            self.guardian_set.write(guardian_set);
            self.active.write(now);
            self.forget();
            self.emit(Accepted { guardian_set, groups_hash });
        }

        fn recover(ref self: ContractState, guardians: Guardians, expiry: u64, holders: Signers) {
            let quiet = get_block_timestamp() - self.active.read();
            assert(quiet >= self.settings.read().quiet, 'not quiet');
            check_groups(@guardians);
            let hash = groups_hash(@guardians);
            let digest = self.order(Action::Recover, hash, expiry, self.guardian_set.read());
            let current = self.guardians();
            check_signatures(digest, current.recovery.span(), current.recovery_quorum, holders);
            // Otherwise anybody could bring the same signatures again and have the delay start
            // anew.
            if let Option::Some(pending) = self.pending() {
                assert(!pending.recovery || pending.guardians != guardians, 'already pending');
            }
            self.name(guardians, hash, true);
        }

        fn deposit_address(self: @ContractState, commit: u256) -> ContractAddress {
            let settings = self.settings.read();
            let coin: felt252 = settings.coin.into();
            let calldata = hash_array([coin, commit.high.into(), commit.low.into()].span());
            let hash = hash_array(
                [
                    'STARKNET_CONTRACT_ADDRESS', get_contract_address().into(), 0,
                    settings.deposit_class.into(), calldata,
                ]
                    .span(),
            );
            let address: felt252 = (Into::<felt252, u256>::into(hash) % ADDRESS_BOUND)
                .try_into()
                .unwrap();
            address.try_into().unwrap()
        }

        fn waiting(self: @ContractState, commits: Array<u256>) -> Array<u128> {
            let coin = ICoinDispatcher { contract_address: self.settings.read().coin };
            let mut units = array![];
            for commit in commits {
                let balance = coin.balance_of(self.deposit_address(commit)) / UNIT;
                units.append(balance.try_into().expect('too much'));
            }
            units
        }

        fn is_released(self: @ContractState, id: u256) -> bool {
            self.released.entry(id).read()
        }

        fn available(self: @ContractState) -> u128 {
            let settings = self.settings.read();
            let elapsed = get_block_timestamp() - self.refilled_at.read();
            let refill = settings.per_day.into() * elapsed.into() / SECONDS_PER_DAY;
            let filled: u256 = self.bucket.read().into() + refill;
            if filled < settings.burst.into() {
                filled.try_into().unwrap()
            } else {
                settings.burst
            }
        }

        fn settings(self: @ContractState) -> Settings {
            self.settings.read()
        }

        fn guardians(self: @ContractState) -> Guardians {
            self.load(self.current.read())
        }

        fn guardian_set(self: @ContractState) -> u32 {
            self.guardian_set.read()
        }

        fn pending(self: @ContractState) -> Option<Pending> {
            let at = self.pending.read();
            if at == 0 {
                return Option::None;
            }
            Option::Some(
                Pending {
                    guardians: self.load(at),
                    since: self.pending_since.read(),
                    recovery: self.pending_recovery.read(),
                },
            )
        }

        fn active(self: @ContractState) -> u64 {
            self.active.read()
        }

        fn made_at(self: @ContractState) -> u64 {
            self.made_at.read()
        }
    }

    #[generate_trait]
    impl Private of PrivateTrait {
        /// Moves everything at the deposit address of `commit` in here and tells how much that was.
        fn collect(ref self: ContractState, commit: u256) -> u256 {
            let settings = self.settings.read();
            let coin = ICoinDispatcher { contract_address: settings.coin };
            let before = coin.balance_of(get_contract_address());
            if self.deployed.entry(commit).read() {
                let address = self.deposit_address(commit);
                IDepositAddressDispatcher { contract_address: address }.flush();
            } else {
                self.deployed.entry(commit).write(true);
                let calldata = [settings.coin.into(), commit.high.into(), commit.low.into()];
                deploy_syscall(settings.deposit_class, 0, calldata.span(), false).unwrap_syscall();
            }
            coin.balance_of(get_contract_address()) - before
        }

        /// The digest of an order, if it is good now.
        fn order(
            self: @ContractState, action: Action, id: u256, expiry: u64, guardian_set: u32,
        ) -> u256 {
            let now = get_block_timestamp();
            assert(expiry >= now, 'expired');
            assert(expiry - now <= LONGEST, 'expiry too far');
            let vault: felt252 = get_contract_address().into();
            let coin: felt252 = self.settings.read().coin.into();
            let network = get_tx_info().chain_id.into();
            order_digest(
                Order {
                    action,
                    network,
                    vault: vault.into(),
                    coin: coin.into(),
                    id,
                    guardian_set,
                    expiry,
                },
            )
        }

        /// Both groups signed an order a few days ago at most, so they are there: nobody has to
        /// recover the vault from them.
        fn note_sign(ref self: ContractState) {
            self.active.write(get_block_timestamp());
            if self.pending_recovery.read() {
                self.forget();
                self.emit(RecoveryStopped {});
            }
        }

        fn name(ref self: ContractState, guardians: Guardians, groups_hash: u256, recovery: bool) {
            let at = self.store(guardians);
            self.pending.write(at);
            self.pending_since.write(get_block_timestamp());
            self.pending_recovery.write(recovery);
            self.emit(Proposed { groups_hash, recovery });
        }

        /// Nobody is pending any more.
        fn forget(ref self: ContractState) {
            self.pending.write(0);
            self.pending_since.write(0);
            self.pending_recovery.write(false);
        }

        fn store(ref self: ContractState, guardians: Guardians) -> u64 {
            let at = self.named.read();
            self.named.write(at + 1);
            let lists = self.lists.entry(at);
            for name in guardians.operators {
                lists.operators.push(name);
            }
            for name in guardians.cosigners {
                lists.cosigners.push(name);
            }
            for name in guardians.recovery {
                lists.recovery.push(name);
            }
            lists.operator_quorum.write(guardians.operator_quorum);
            lists.cosigner_quorum.write(guardians.cosigner_quorum);
            lists.recovery_quorum.write(guardians.recovery_quorum);
            at
        }

        fn load(self: @ContractState, at: u64) -> Guardians {
            let lists = self.lists.entry(at);
            Guardians {
                operators: names(lists.operators.as_path()),
                operator_quorum: lists.operator_quorum.read(),
                cosigners: names(lists.cosigners.as_path()),
                cosigner_quorum: lists.cosigner_quorum.read(),
                recovery: names(lists.recovery.as_path()),
                recovery_quorum: lists.recovery_quorum.read(),
            }
        }
    }

    fn check_both(digest: u256, guardians: @Guardians, operators: Signers, cosigners: Signers) {
        check_signatures(digest, guardians.operators.span(), *guardians.operator_quorum, operators);
        check_signatures(digest, guardians.cosigners.span(), *guardians.cosigner_quorum, cosigners);
    }

    fn check_signatures(digest: u256, group: Span<EthAddress>, quorum: u32, signers: Signers) {
        let Signers { bitmap, signatures } = signers;
        assert(signatures.len() == quorum, 'not a quorum');
        let mut bits = bitmap;
        let mut guardian = 0;
        let mut used = 0;
        while bits != 0 {
            if bits % 2 == 1 {
                assert(used < signatures.len(), 'too many signers');
                check_signature(digest, *signatures[used], *group[guardian]);
                used += 1;
            }
            bits /= 2;
            guardian += 1;
        }
        assert(used == quorum, 'not a quorum');
    }

    fn check_signature(digest: u256, signature: Signature, guardian: EthAddress) {
        let Signature { r, s, v } = signature;
        assert(v == 27 || v == 28, 'bad v');
        assert(s <= HALF_ORDER, 'high s');
        let signature = Ecdsa { r, s, y_parity: v == 28 };
        assert(is_eth_signature_valid(digest, signature, guardian).is_ok(), 'bad signature');
    }

    fn check_groups(guardians: @Guardians) {
        check_group(guardians.operators.span(), *guardians.operator_quorum);
        check_group(guardians.cosigners.span(), *guardians.cosigner_quorum);
        check_group(guardians.recovery.span(), *guardians.recovery_quorum);
        check_apart(guardians.operators.span(), guardians.cosigners.span());
        check_apart(guardians.operators.span(), guardians.recovery.span());
        check_apart(guardians.cosigners.span(), guardians.recovery.span());
    }

    /// At most 32, because a bitmap names them. Strictly ascending from above zero, so no name is
    /// zero or there twice.
    fn check_group(group: Span<EthAddress>, quorum: u32) {
        let size = group.len();
        assert(size <= 32, 'group too large');
        assert(quorum > size / 2 && quorum <= size, 'bad quorum');
        let mut last: u256 = 0;
        for name in group {
            let name: felt252 = (*name).into();
            let name: u256 = name.into();
            assert(last < name, 'guardians not ascending');
            last = name;
        }
    }

    fn check_apart(one: Span<EthAddress>, other: Span<EthAddress>) {
        for name in one {
            for another in other {
                assert(name != another, 'guardian in two groups');
            }
        }
    }

    fn names(group: StoragePath<Vec<EthAddress>>) -> Array<EthAddress> {
        let mut names = array![];
        for i in 0..group.len() {
            names.append(group.at(i).read());
        }
        names
    }

    /// Size of the next deposit of `rest` units: at most `maximum`, and without leaving less than
    /// `minimum` behind.
    fn first_part(rest: u128, minimum: u128, maximum: u128) -> u128 {
        if rest <= maximum {
            rest
        } else if rest - maximum < minimum {
            rest - minimum
        } else {
            maximum
        }
    }

    fn hash_array(data: Span<felt252>) -> felt252 {
        let mut hash = 0;
        for item in data {
            hash = pedersen(hash, *item);
        }
        pedersen(hash, data.len().into())
    }
}
