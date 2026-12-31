use starknet::ContractAddress;

/// What the vault needs of an ERC-20.
#[starknet::interface]
pub trait ICoin<T> {
    fn balance_of(self: @T, account: ContractAddress) -> u256;
    fn transfer(ref self: T, recipient: ContractAddress, amount: u256) -> bool;
}
