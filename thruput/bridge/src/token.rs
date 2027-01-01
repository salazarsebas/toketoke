//! tkXLM as a standard ERC20.
//!
//! The interface is the SDK's, which has no implementation to use, only one among its examples, which this follows.
//! Changes of balances add up, so transfers of one block do not get into each other's way. Nobody is the owner, and the
//! two methods of the interface that would need one always fail.

use crate::{Bridge, TransferEvent};
use thruput_erc20_if::{
    AllowanceChangeEvent, AllowanceDeleteEvent, Amount, Difference, ERC20, ERC20Error, check_amount,
};
use thruput_erc20_metadata_if::{ERC20Metadata, Name, Symbol};
use thruput_sdk::storage::Deletable;
use thruput_sdk::{ContractAddress, OrThrow, contract, ensure, get_caller, throw};

/// As many as Stellar's assets have.
pub const DECIMALS: u32 = 7;
const NAME: &str = "toketoke XLM";
const SYMBOL: &str = "tkXLM";

impl Bridge {
    /// The debit is checked now, the credit adds up with others of the block.
    fn send(&mut self, from: &ContractAddress, to: &ContractAddress, amount: Amount) {
        self.balances
            .at_mut(from)
            .try_decrease(amount)
            .or_throw(ERC20Error::TooLarge);
        self.balances
            .at_mut(to)
            .try_lazy_increase(amount)
            .or_throw(ERC20Error::TooLarge);
        TransferEvent::new(from, to, amount).log();
    }

    pub(crate) fn destroy(&mut self, from: &ContractAddress, amount: Amount) {
        self.balances
            .at_mut(from)
            .try_decrease(amount)
            .or_throw(ERC20Error::TooLarge);
        self.supply
            .try_decrease(amount)
            .or_throw(ERC20Error::TooLarge);
    }
}

#[contract]
impl ERC20 for Bridge {
    fn initialize(&mut self, _administrator: &ContractAddress) {
        throw(ERC20Error::AlreadyInitialized)
    }

    fn mint(&mut self, _receiver: &ContractAddress, _amount: Amount) {
        throw(ERC20Error::MustBeContractOwner)
    }

    fn transfer(&mut self, receiver: &ContractAddress, amount: Amount) {
        check_amount(amount);
        self.send(&get_caller(), receiver, amount);
    }

    fn transfer_from(
        &mut self,
        owner: &ContractAddress,
        receiver: &ContractAddress,
        amount: Amount,
    ) {
        check_amount(amount);
        self.allowances
            .at_mut(owner)
            .at_mut(&get_caller())
            .try_decrease(amount)
            .or_throw(ERC20Error::TooLarge);
        self.send(owner, receiver, amount);
    }

    fn adjust_allowance(&mut self, spender: &ContractAddress, difference: Difference) {
        let owner = get_caller();
        let mut of_owner = self.allowances.at_mut(&owner);
        let mut allowance = of_owner.at_mut(spender);
        let changed = if difference >= 0 {
            allowance.try_increase(difference)
        } else {
            allowance.try_decrease(difference.checked_neg().or_throw(ERC20Error::TooLarge))
        };
        changed.or_throw(ERC20Error::TooLarge);
        AllowanceChangeEvent::new(&owner, spender, difference).log();
    }

    fn delete_allowance(&mut self, spender: &ContractAddress) {
        let owner = get_caller();
        let mut of_owner = self.allowances.at_mut(&owner);
        let mut allowance = of_owner.at_mut(spender);
        let removed = allowance.get();
        // Exclusive, so that no spending of the same block comes on top.
        allowance.delete_exclusive();
        AllowanceDeleteEvent::new(&owner, spender, removed).log();
    }

    fn delete_balance(&mut self) {
        let mut balance = self.balances.at_mut(&get_caller());
        ensure(balance.get() == 0, ERC20Error::BalanceNotZero);
        // Exclusive, so that no credit of the same block is lost.
        balance.delete_exclusive();
    }

    fn allowance(&self, owner: &ContractAddress, spender: &ContractAddress) -> Amount {
        self.allowances.at(owner).at(spender).get()
    }

    fn get_balance_of(&self, addr: &ContractAddress) -> Amount {
        self.balances.at(addr).get()
    }

    fn get_balance(&self) -> Amount {
        self.balances.at(&get_caller()).get()
    }

    fn total_supply(&self) -> Amount {
        self.supply.get()
    }
}

#[contract]
impl ERC20Metadata for Bridge {
    fn initialize(
        &mut self,
        _administrator: &ContractAddress,
        _name: Option<Name>,
        _symbol: Option<Symbol>,
        _decimals: Option<u32>,
    ) {
        throw(ERC20Error::AlreadyInitialized)
    }

    fn name(&self) -> Option<Name> {
        NAME.try_into().ok()
    }

    fn symbol(&self) -> Option<Symbol> {
        SYMBOL.try_into().ok()
    }

    fn decimals(&self) -> Option<u32> {
        Some(DECIMALS)
    }
}
