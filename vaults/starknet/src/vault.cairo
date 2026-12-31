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
}

#[derive(Drop, Serde)]
pub struct Guardians {
    pub operators: Array<EthAddress>,
    pub operator_quorum: u32,
    pub cosigners: Array<EthAddress>,
    pub cosigner_quorum: u32,
}

#[derive(Drop, Copy, Serde)]
pub struct Signature {
    pub r: u256,
    pub s: u256,
    pub v: u8,
}

#[starknet::interface]
pub trait IVault<T> {
    fn sweep(ref self: T, commit: u256);
    fn release(
        ref self: T,
        id: u256,
        recipient: ContractAddress,
        units: u128,
        operators: u32,
        operator_signatures: Array<Signature>,
        cosigners: u32,
        cosigner_signatures: Array<Signature>,
    );
    fn deposit_address(self: @T, commit: u256) -> ContractAddress;
    /// Units at the address of each commit, so that one call asks for many.
    fn waiting(self: @T, commits: Array<u256>) -> Array<u128>;
    fn is_released(self: @T, id: u256) -> bool;
    /// What could be released now.
    fn available(self: @T) -> u128;
    fn settings(self: @T) -> Settings;
    fn guardians(self: @T) -> Guardians;
    /// The block that the vault was made in, from which on its events are read.
    fn made_at(self: @T) -> u64;
}

#[starknet::contract]
pub mod Vault {
    use core::pedersen::pedersen;
    use starknet::eth_signature::is_eth_signature_valid;
    use starknet::secp256_trait::Signature as Ecdsa;
    use starknet::storage::{
        Map, MutableVecTrait, StorageBase, StoragePathEntry, StoragePointerReadAccess,
        StoragePointerWriteAccess, Vec, VecTrait,
    };
    use starknet::syscalls::deploy_syscall;
    use starknet::{
        ContractAddress, EthAddress, SyscallResultTrait, get_block_number, get_block_timestamp,
        get_contract_address, get_tx_info,
    };
    use crate::coin::{ICoinDispatcher, ICoinDispatcherTrait};
    use crate::deposit_address::{IDepositAddressDispatcher, IDepositAddressDispatcherTrait};
    use crate::digest::{Release, release_digest};
    use super::{Guardians, Settings, Signature};

    /// One unit of the token on Stellar, in fri.
    const UNIT: u256 = 100_000_000_000;
    const SECONDS_PER_DAY: u256 = 86_400;
    /// Half of the order of secp256k1. Of the two `s` that fit a message only the lower one counts.
    const HALF_ORDER: u256 = 0x7fffffffffffffffffffffffffffffff5d576e7357a4501ddfe92f46681b20a0;
    /// Contract addresses are below 2^251 - 256.
    const ADDRESS_BOUND: u256 = 0x7ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff00;

    #[storage]
    struct Storage {
        settings: Settings,
        operators: Vec<EthAddress>,
        operator_quorum: u32,
        cosigners: Vec<EthAddress>,
        cosigner_quorum: u32,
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

    #[constructor]
    fn constructor(
        ref self: ContractState,
        settings: Settings,
        operators: Array<EthAddress>,
        operator_quorum: u32,
        cosigners: Array<EthAddress>,
        cosigner_quorum: u32,
    ) {
        assert(settings.minimum > 0, 'bad minimum');
        // What is left when an amount is split still has to be a deposit.
        assert(settings.maximum / 2 >= settings.minimum, 'bad maximum');
        assert(settings.burst >= settings.maximum, 'bad burst');
        assert(settings.per_day > 0, 'bad per day');
        check_group(operators.span(), operator_quorum);
        check_group(cosigners.span(), cosigner_quorum);
        for operator in operators.span() {
            for cosigner in cosigners.span() {
                assert(operator != cosigner, 'guardian in both groups');
            }
        }
        for operator in operators {
            self.operators.push(operator);
        }
        for cosigner in cosigners {
            self.cosigners.push(cosigner);
        }
        self.operator_quorum.write(operator_quorum);
        self.cosigner_quorum.write(cosigner_quorum);
        self.settings.write(settings);
        self.bucket.write(settings.burst);
        self.refilled_at.write(get_block_timestamp());
        self.made_at.write(get_block_number());
    }

    #[abi(embed_v0)]
    impl VaultImpl of super::IVault<ContractState> {
        fn sweep(ref self: ContractState, commit: u256) {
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
            let taken = (coin.balance_of(get_contract_address()) - before) / UNIT;
            let mut rest: u128 = taken.try_into().expect('too much');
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

        fn release(
            ref self: ContractState,
            id: u256,
            recipient: ContractAddress,
            units: u128,
            operators: u32,
            operator_signatures: Array<Signature>,
            cosigners: u32,
            cosigner_signatures: Array<Signature>,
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
                },
            );
            let guardians = self.guardians();
            check_signatures(
                digest,
                guardians.operators.span(),
                guardians.operator_quorum,
                operators,
                operator_signatures.span(),
            );
            check_signatures(
                digest,
                guardians.cosigners.span(),
                guardians.cosigner_quorum,
                cosigners,
                cosigner_signatures.span(),
            );

            self.released.entry(id).write(true);
            let available = self.available();
            assert(units <= available, 'too fast');
            self.bucket.write(available - units);
            self.refilled_at.write(get_block_timestamp());
            let coin = ICoinDispatcher { contract_address: settings.coin };
            assert(coin.transfer(recipient, units.into() * UNIT), 'transfer failed');
            self.emit(Released { id, recipient, units });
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
            Guardians {
                operators: names(self.operators),
                operator_quorum: self.operator_quorum.read(),
                cosigners: names(self.cosigners),
                cosigner_quorum: self.cosigner_quorum.read(),
            }
        }

        fn made_at(self: @ContractState) -> u64 {
            self.made_at.read()
        }
    }

    /// Exactly `quorum` signatures. Bit i of `signers` names guardian i, and they are in that
    /// order.
    fn check_signatures(
        digest: u256,
        group: Span<EthAddress>,
        quorum: u32,
        signers: u32,
        signatures: Span<Signature>,
    ) {
        assert(signatures.len() == quorum, 'not a quorum');
        let mut bits = signers;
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

    /// At most 32, because a bitmap names them.
    fn check_group(mut group: Span<EthAddress>, quorum: u32) {
        let size = group.len();
        assert(size <= 32, 'group too large');
        assert(quorum > size / 2 && quorum <= size, 'bad quorum');
        let mut last: Option<u256> = Option::None;
        for name in group {
            let name: felt252 = (*name).into();
            let name: u256 = name.into();
            if let Option::Some(last) = last {
                assert(last < name, 'guardians not ascending');
            }
            last = Option::Some(name);
        }
    }

    fn names(group: StorageBase<Vec<EthAddress>>) -> Array<EthAddress> {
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
