//! tkXLM as a standard ERC20.
//!
//! The interface is the SDK's, which has no implementation to use, only one among its examples, which this follows.
//! Changes of balances add up, so transfers of one block do not get into each other's way, except where an entry begins or
//! ends. Nobody is the owner, and the two methods of the interface that would need one always fail.
//!
//! Transfers cost nothing but gas, so that every wallet can make them. That they open entries which nobody pays for is why
//! an address holds nothing or at least `smallest`.

use crate::{Bridge, Error, Settings, TransferEvent, deposit};
use thruput_erc20_if::{
    AllowanceChangeEvent, AllowanceDeleteEvent, Amount, Difference, ERC20, ERC20Error, check_amount,
};
use thruput_erc20_metadata_if::{ERC20Metadata, Name, Symbol};
use thruput_sdk::storage::Deletable;
use thruput_sdk::{ContractAddress, NoneIfMissing, OrThrow, contract, ensure, get_caller, throw};

/// As many as Stellar's assets have.
pub const DECIMALS: u32 = 7;
const NAME: &str = "toketoke XLM";
const SYMBOL: &str = "tkXLM";

impl Bridge {
    /// Nothing if there is no entry. Whoever holds something has one.
    pub(crate) fn held(&self, settings: &Settings, who: &ContractAddress) -> Option<Amount> {
        let above = self.balances.at(who).try_get().none_if_missing();
        above.map(|above| above + settings.smallest)
    }

    fn send(&mut self, from: &ContractAddress, to: &ContractAddress, amount: Amount) {
        let settings = self.settings.get();
        let held = self.held(&settings, from).unwrap_or(0);
        ensure(amount <= held, ERC20Error::TooLarge);
        // Nothing and a transfer to oneself change nothing, whatever the balance is.
        if amount > 0 && from != to {
            let left = held - amount;
            ensure(left == 0 || left >= settings.smallest, Error::TooSmall);
            // Also if there is an entry. A credit to a remainder is exclusive, so whoever sends one unit in each block could
            // keep a mint to that address from happening. This way one transfer ends the remainder.
            let has = self.held(&settings, to).unwrap_or(0);
            ensure(has + amount >= settings.smallest, Error::TooSmall);
            self.debit(&settings, from, held, amount);
            self.credit(&settings, to, amount);
        }
        TransferEvent::new(from, to, amount).log();
    }

    /// Not held to `smallest`: whoever wants to leave should not have to stay because of a remainder. This cannot be used
    /// to make entries for little, because a burn is paid for and has a `minimum`.
    pub(crate) fn destroy(&mut self, settings: &Settings, from: &ContractAddress, amount: Amount) {
        let held = self.held(settings, from).unwrap_or(0);
        ensure(amount <= held, ERC20Error::TooLarge);
        self.debit(settings, from, held, amount);
        self.supply
            .try_decrease(amount)
            .or_throw(ERC20Error::TooLarge);
    }

    fn debit(&mut self, settings: &Settings, from: &ContractAddress, held: Amount, amount: Amount) {
        let above = held - amount - settings.smallest;
        if held == amount {
            // Exclusive, so that no credit of the same block is lost.
            self.balances.at_mut(from).delete_exclusive();
        } else if above < 0 {
            self.balances.at_mut_exclusive(from).set(above);
        } else {
            self.balances
                .at_mut(from)
                .try_strict_inc(-amount)
                .or_throw(ERC20Error::TooLarge);
        }
    }

    pub(crate) fn credit(&mut self, settings: &Settings, to: &ContractAddress, amount: Amount) {
        let held = self.held(settings, to).unwrap_or(0);
        if held >= settings.smallest {
            self.balances.at_mut(to).inc(amount);
        } else {
            // Exclusive, because two that begin an entry do not add up, nor do two that lift one over zero.
            self.balances
                .at_mut_exclusive(to)
                .set(held + amount - settings.smallest);
        }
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
        if amount > 0 {
            self.allowances
                .at_mut(owner)
                .at_mut(&get_caller())
                .try_strict_inc(-amount)
                .or_throw(ERC20Error::TooLarge);
        }
        self.send(owner, receiver, amount);
    }

    fn adjust_allowance(&mut self, spender: &ContractAddress, difference: Difference) {
        let owner = get_caller();
        let mut of_owner = self.allowances.at_mut(&owner);
        let mut allowance = of_owner.at_mut(spender);
        let is_new = allowance.try_get().none_if_missing().is_none();
        if difference != 0 {
            allowance
                .try_strict_inc(difference)
                .or_throw(ERC20Error::TooLarge);
            if is_new {
                deposit::take(self.settings.get().deposits.allowance);
            }
        }
        AllowanceChangeEvent::new(&owner, spender, difference).log();
    }

    fn delete_allowance(&mut self, spender: &ContractAddress) {
        let owner = get_caller();
        let mut of_owner = self.allowances.at_mut(&owner);
        let mut allowance = of_owner.at_mut(spender);
        let removed = allowance.try_get().none_if_missing();
        // Exclusive, so that no spending of the same block comes on top, and of two only one is paid back.
        allowance.delete_exclusive();
        AllowanceDeleteEvent::new(&owner, spender, removed.unwrap_or(0)).log();
        if removed.is_some() {
            deposit::give_back(self.settings.get().deposits.allowance);
        }
    }

    fn delete_balance(&mut self) {
        // An empty balance has no entry already, so there is nothing to delete.
        ensure(self.get_balance() == 0, ERC20Error::BalanceNotZero);
    }

    fn allowance(&self, owner: &ContractAddress, spender: &ContractAddress) -> Amount {
        let of_owner = self.allowances.at(owner);
        let allowance = of_owner.at(spender).try_get();
        allowance.none_if_missing().unwrap_or(0)
    }

    fn get_balance_of(&self, addr: &ContractAddress) -> Amount {
        self.held(&self.settings.get(), addr).unwrap_or(0)
    }

    fn get_balance(&self) -> Amount {
        self.get_balance_of(&get_caller())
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
