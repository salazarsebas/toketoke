//! Bitcoin as the bridge sees it: headers, difficulty, Merkle branches,
//! transactions, the scripts that hold the money and the payouts that move it.
//!
//! The contracts and every program around them use this one crate, so an address
//! or a payout can be computed again instead of trusted. No allocation and no
//! `std`. SHA-256 comes from outside: a contract asks its host, a program turns
//! on the feature `native`.
#![no_std]

#[cfg(test)]
extern crate std;

pub mod buf;
pub mod hash;
pub mod header;
pub mod merkle;
pub mod payout;
pub mod script;
pub mod signet;
pub mod tx;
pub mod u256;

#[cfg(all(doctest, feature = "native"))]
#[doc = include_str!("../README.md")]
struct Readme;
