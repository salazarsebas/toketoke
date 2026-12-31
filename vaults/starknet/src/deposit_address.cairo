#[starknet::interface]
pub trait IDepositAddress<T> {
    fn flush(ref self: T);
}

/// The address that coins for one commit are sent to. The vault deploys it, and it can only send to
/// the vault.
#[starknet::contract]
pub mod DepositAddress {
    use starknet::storage::{StoragePointerReadAccess, StoragePointerWriteAccess};
    use starknet::{ContractAddress, get_caller_address, get_contract_address};
    use crate::coin::{ICoinDispatcher, ICoinDispatcherTrait};

    #[storage]
    struct Storage {
        coin: ContractAddress,
        vault: ContractAddress,
    }

    /// The commit is only there to give each commit its own address.
    #[constructor]
    fn constructor(
        ref self: ContractState, coin: ContractAddress, _commit_high: u128, _commit_low: u128,
    ) {
        self.coin.write(coin);
        self.vault.write(get_caller_address());
        send(@self);
    }

    #[abi(embed_v0)]
    impl DepositAddressImpl of super::IDepositAddress<ContractState> {
        /// Only the vault: coins that reached it any other way would have no record.
        fn flush(ref self: ContractState) {
            assert(get_caller_address() == self.vault.read(), 'not the vault');
            send(@self);
        }
    }

    fn send(self: @ContractState) {
        let coin = ICoinDispatcher { contract_address: self.coin.read() };
        let balance = coin.balance_of(get_contract_address());
        assert(coin.transfer(self.vault.read(), balance), 'transfer failed');
    }
}
