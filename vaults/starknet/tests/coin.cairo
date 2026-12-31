//! A coin that lets anybody mint, and that can be told to refuse transfers.

use starknet::ContractAddress;

#[starknet::interface]
pub trait IMock<T> {
    fn mint(ref self: T, account: ContractAddress, amount: u256);
    fn refuse(ref self: T);
}

#[starknet::contract]
pub mod MockCoin {
    use starknet::storage::{
        Map, StoragePathEntry, StoragePointerReadAccess, StoragePointerWriteAccess,
    };
    use starknet::{ContractAddress, get_caller_address};
    use toketoke_vault::coin::ICoin;

    #[storage]
    struct Storage {
        balances: Map<ContractAddress, u256>,
        refusing: bool,
    }

    #[abi(embed_v0)]
    impl CoinImpl of ICoin<ContractState> {
        fn balance_of(self: @ContractState, account: ContractAddress) -> u256 {
            self.balances.entry(account).read()
        }

        fn transfer(ref self: ContractState, recipient: ContractAddress, amount: u256) -> bool {
            if self.refusing.read() {
                return false;
            }
            let from = self.balances.entry(get_caller_address());
            from.write(from.read() - amount);
            let to = self.balances.entry(recipient);
            to.write(to.read() + amount);
            true
        }
    }

    #[abi(embed_v0)]
    impl MockImpl of super::IMock<ContractState> {
        fn mint(ref self: ContractState, account: ContractAddress, amount: u256) {
            let balance = self.balances.entry(account);
            balance.write(balance.read() + amount);
        }

        fn refuse(ref self: ContractState) {
            self.refusing.write(true);
        }
    }
}
