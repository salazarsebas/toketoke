//! Who creates an entry pays for it.
//!
//! Thruput takes the deposit of an entry from the contract that holds it, never from the caller. Without this, strangers
//! could use up what the contracts were funded with. So a call that creates an entry takes a fixed amount of Thruput's coin
//! from its caller, more than the deposit, and the call that deletes the entry gets exactly that amount.
//!
//! An entry that can be paid back has to be deleted with an exclusive write. All calls of a block see the state before it,
//! so without that two of them could delete the same entry, and both would be paid.

use thruput_erc20_if::ERC20Client;
use thruput_sdk::genesis_addresses::ADDRESS_NATIVE_TOKEN;
use thruput_sdk::{get_caller, get_current_address};

/// Needs an allowance of the caller for this contract.
pub fn take(units: i64) {
    coin().transfer_from(&get_caller(), &get_current_address(), units.into());
}

pub fn give_back(units: i64) {
    coin().transfer(&get_caller(), units.into());
}

fn coin() -> ERC20Client {
    ERC20Client::new(&ADDRESS_NATIVE_TOKEN)
}
