//! A vault that holds SOL for toketoke. Many vaults live in one program, each at the address that its settings give,
//! and nobody owns any of them. `README.md` has the accounts and the instructions.

use pinocchio::{
    AccountView, Address, ProgramResult,
    cpi::{Seed, Signer},
    error::ProgramError,
    sysvars::{Sysvar, clock::Clock, get_sysvar, rent::RENT_ID},
};
use pinocchio_system::instructions::{Allocate, Assign, Transfer};

#[cfg(target_os = "solana")]
pinocchio::entrypoint!(process, 8);

mod digest;
mod settings;

use settings::{GROUPS_MAX, Group, Settings};

type Word = [u8; 32];

/// One unit of the token on Stellar.
const LAMPORTS_PER_UNIT: u64 = 100;
const SECONDS_PER_DAY: u128 = 86_400;

/// First byte of an account of the program. A paid mark has no bytes at all.
const VAULT: u8 = 1;
const RECORD: u8 = 2;

/// A vault is this header and then its settings as they came.
const HEADER: usize = 17;
const RECORD_SIZE: usize = 73;

/// What the program says no with. The client names them.
#[derive(Clone, Copy)]
enum Refusal {
    BadSettings = 1,
    BadAccount = 2,
    TooLittle = 3,
    Used = 4,
    Quorum = 5,
    BadSignature = 6,
    TooFast = 7,
    NotHeld = 8,
    Gap = 9,
}

impl From<Refusal> for ProgramError {
    fn from(refusal: Refusal) -> Self {
        ProgramError::Custom(refusal as u32)
    }
}

fn demand(ok: bool, otherwise: Refusal) -> ProgramResult {
    if ok { Ok(()) } else { Err(otherwise.into()) }
}

/// The first byte says which instruction, the rest are its arguments.
pub fn process(program: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    let (&which, data) = data
        .split_first()
        .ok_or(ProgramError::InvalidInstructionData)?;
    match which {
        0 => create(program, accounts, data),
        1 => sweep(program, accounts, data),
        2 => release(program, accounts, data),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}

/// Accounts: payer, vault, system program.
fn create(program: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    let [payer, vault, system, ..] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    check_caller(payer, system)?;
    let settings = Settings::parse(data).ok_or(Refusal::BadSettings)?;
    // What a sweep leaves at an address is at least this, and a system account needs its rent.
    demand(
        settings.minimum * LAMPORTS_PER_UNIT >= rent(0)?,
        Refusal::BadSettings,
    )?;

    let hash = digest::sha256(data);
    let (address, bump) = find(&[b"vault", &hash], program);
    demand(vault.address() == &address, Refusal::BadAccount)?;
    let bump = [bump];
    let seeds = [Seed::from(b"vault"), Seed::from(&hash), Seed::from(&bump)];
    let space = HEADER + data.len();
    claim(program, payer, vault, space, &Signer::from(&seeds))?;

    let mut bytes = vault.try_borrow_mut()?;
    bytes[0] = VAULT;
    bytes[1..9].copy_from_slice(&settings.burst.to_le_bytes());
    bytes[9..17].copy_from_slice(&now()?.to_le_bytes());
    bytes[HEADER..].copy_from_slice(data);
    Ok(())
}

/// Accounts: payer, vault, deposit address, record, system program and, after the first deposit of a commit, the record
/// before this one. Arguments: commit, number.
fn sweep(program: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    let [payer, vault, deposit, record, system, before @ ..] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    check_caller(payer, system)?;
    let (commit, number) = data
        .split_first_chunk::<32>()
        .ok_or(ProgramError::InvalidInstructionData)?;
    let number: [u8; 4] = number
        .try_into()
        .map_err(|_| ProgramError::InvalidInstructionData)?;
    let (minimum, maximum) = {
        let bytes = open(program, vault)?;
        let settings = Settings::parse(&bytes[HEADER..]).ok_or(Refusal::BadAccount)?;
        (settings.minimum, settings.maximum)
    };
    let id = vault.address().to_bytes();

    let (address, deposit_bump) = find(&[b"deposit", &id, commit], program);
    demand(deposit.address() == &address, Refusal::BadAccount)?;
    demand(
        deposit.is_writable() && is_free(deposit),
        Refusal::BadAccount,
    )?;
    let (address, record_bump) = find(&[b"record", &id, commit, &number], program);
    demand(record.address() == &address, Refusal::BadAccount)?;
    // Numbers have no gaps. The server looks for the next one only, so a deposit under any other would be lost to it.
    if let Some(previous) = u32::from_le_bytes(number).checked_sub(1) {
        let previous = previous.to_le_bytes();
        let (address, _) = find(&[b"record", &id, commit, &previous], program);
        demand(
            before
                .first()
                .is_some_and(|r| r.address() == &address && r.owned_by(program)),
            Refusal::Gap,
        )?;
    }

    let (units, lamports) = take(deposit.lamports(), minimum, maximum);
    demand(units >= minimum, Refusal::TooLittle)?;

    let bump = [deposit_bump];
    let seeds = [
        Seed::from(b"deposit"),
        Seed::from(&id),
        Seed::from(commit),
        Seed::from(&bump),
    ];
    Transfer {
        from: deposit,
        to: vault,
        lamports,
    }
    .invoke_signed(&[Signer::from(&seeds)])?;

    let bump = [record_bump];
    let seeds = [
        Seed::from(b"record"),
        Seed::from(&id),
        Seed::from(commit),
        Seed::from(&number),
        Seed::from(&bump),
    ];
    claim(program, payer, record, RECORD_SIZE, &Signer::from(&seeds))?;

    let mut bytes = record.try_borrow_mut()?;
    bytes[0] = RECORD;
    bytes[1..33].copy_from_slice(&id);
    bytes[33..65].copy_from_slice(commit);
    bytes[65..].copy_from_slice(&units.to_le_bytes());
    Ok(())
}

/// How many units a sweep records and how many lamports it moves, of `held` lamports at a deposit address.
fn take(held: u64, minimum: u64, maximum: u64) -> (u64, u64) {
    let units = held / LAMPORTS_PER_UNIT;
    // All of it, also what is below one unit: a system account cannot keep so little.
    if units <= maximum {
        return (units, held);
    }
    // What stays is at least `minimum`, so it is a deposit of its own and pays its own rent. Settings keep `maximum`
    // twice as large, so this one is not too small either.
    let units = maximum.min(units - minimum);
    (units, units * LAMPORTS_PER_UNIT)
}

/// Accounts: payer, vault, recipient, paid mark, system program. Arguments: id, recipient, units, the two bitmaps and
/// the signatures of the operators and then of the co-signers.
fn release(program: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    let [payer, vault, recipient, mark, system, ..] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    check_caller(payer, system)?;
    let short = ProgramError::InvalidInstructionData;
    let (id, data) = data.split_first_chunk::<32>().ok_or(short.clone())?;
    let (to, data) = data.split_first_chunk::<32>().ok_or(short.clone())?;
    let (units, data) = data.split_first_chunk::<8>().ok_or(short.clone())?;
    let (operators, data) = data.split_first_chunk::<2>().ok_or(short.clone())?;
    let (cosigners, signatures) = data.split_first_chunk::<2>().ok_or(short.clone())?;
    let units = u64::from_le_bytes(*units);
    let address = vault.address().to_bytes();

    demand(recipient.address().as_array() == to, Refusal::BadAccount)?;
    demand(recipient.is_writable(), Refusal::BadAccount)?;
    // Paid to itself, the coins would stay and the withdrawal would count as paid.
    demand(
        to != &address && to != mark.address().as_array(),
        Refusal::BadAccount,
    )?;
    let (expected, bump) = find(&[b"paid", &address, id], program);
    demand(mark.address() == &expected, Refusal::BadAccount)?;
    demand(is_free(mark), Refusal::Used)?;

    let available = {
        let bytes = open(program, vault)?;
        let settings = Settings::parse(&bytes[HEADER..]).ok_or(Refusal::BadAccount)?;
        let digest = digest::release(&settings, &address, id, to, units);
        check_quorums(
            &digest,
            [
                (settings.operators, u16::from_le_bytes(*operators)),
                (settings.cosigners, u16::from_le_bytes(*cosigners)),
            ],
            signatures,
        )?;
        refilled(&bytes, &settings, now()?)?
    };
    let left = available.0.checked_sub(units).ok_or(Refusal::TooFast)?;
    {
        let mut bytes = vault.try_borrow_mut()?;
        bytes[1..9].copy_from_slice(&left.to_le_bytes());
        bytes[9..17].copy_from_slice(&available.1.to_le_bytes());
    }

    let bump = [bump];
    let seeds = [
        Seed::from(b"paid"),
        Seed::from(&address),
        Seed::from(id),
        Seed::from(&bump),
    ];
    claim(program, payer, mark, 0, &Signer::from(&seeds))?;

    let lamports = units
        .checked_mul(LAMPORTS_PER_UNIT)
        .ok_or(Refusal::NotHeld)?;
    // The vault's own rent is not held, and never leaves.
    let rest = vault
        .lamports()
        .checked_sub(lamports)
        .filter(|rest| rent(vault.data_len()).is_ok_and(|rent| *rest >= rent))
        .ok_or(Refusal::NotHeld)?;
    vault.set_lamports(rest);
    let paid = recipient
        .lamports()
        .checked_add(lamports)
        .ok_or(ProgramError::ArithmeticOverflow)?;
    recipient.set_lamports(paid);
    Ok(())
}

/// Each group signs with exactly its quorum, and its signatures follow in the order of the bits.
fn check_quorums(digest: &Word, groups: [(Group, u16); 2], signatures: &[u8]) -> ProgramResult {
    let (mut signatures, rest) = signatures.as_chunks::<65>();
    let wanted: usize = groups.iter().map(|(group, _)| group.quorum).sum();
    demand(
        rest.is_empty() && signatures.len() == wanted,
        Refusal::Quorum,
    )?;
    for (group, bitmap) in groups {
        let bitmap = u32::from(bitmap);
        demand(
            bitmap >> group.names.len() == 0 && bitmap.count_ones() as usize == group.quorum,
            Refusal::Quorum,
        )?;
        for (i, name) in group.names.iter().enumerate().take(GROUPS_MAX) {
            if bitmap & (1 << i) == 0 {
                continue;
            }
            let (signature, others) = signatures.split_first().ok_or(Refusal::Quorum)?;
            signatures = others;
            demand(
                digest::signer(digest, signature).as_ref() == Some(name),
                Refusal::BadSignature,
            )?;
        }
    }
    Ok(())
}

/// What the bucket holds at `now`, and the time to store with it.
fn refilled(vault: &[u8], settings: &Settings, now: i64) -> Result<(u64, i64), ProgramError> {
    let read = |at: usize| -> Result<[u8; 8], ProgramError> {
        vault[at..at + 8]
            .try_into()
            .map_err(|_| ProgramError::InvalidAccountData)
    };
    let available = u64::from_le_bytes(read(1)?);
    let at = i64::from_le_bytes(read(9)?);
    // The clock of the cluster is an estimate and may step back.
    let seconds = u64::try_from(now.saturating_sub(at)).unwrap_or(0);
    let added = u128::from(settings.per_day) * u128::from(seconds) / SECONDS_PER_DAY;
    let full = u128::from(settings.burst).min(u128::from(available) + added);
    let full = u64::try_from(full).map_err(|_| ProgramError::ArithmeticOverflow)?;
    Ok((full, now.max(at)))
}

fn check_caller(payer: &AccountView, system: &AccountView) -> ProgramResult {
    if !payer.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    demand(
        payer.is_writable() && system.address() == &pinocchio_system::ID,
        Refusal::BadAccount,
    )
}

/// The bytes of a vault of this program.
fn open<'a>(
    program: &Address,
    vault: &'a AccountView,
) -> Result<pinocchio::account::Ref<'a, [u8]>, ProgramError> {
    demand(
        vault.owned_by(program) && vault.is_writable(),
        Refusal::BadAccount,
    )?;
    let bytes = vault.try_borrow()?;
    demand(
        bytes.len() > HEADER && bytes[0] == VAULT,
        Refusal::BadAccount,
    )?;
    Ok(bytes)
}

/// Nothing was made at this address. Somebody may have sent it coins.
fn is_free(account: &AccountView) -> bool {
    account.owned_by(&pinocchio_system::ID) && account.is_data_empty()
}

/// Makes the account at a derived address. `CreateAccount` fails if the address has coins, so that anybody could block
/// it by sending one lamport: top up, allocate and assign instead.
fn claim(
    program: &Address,
    payer: &AccountView,
    account: &AccountView,
    space: usize,
    signer: &Signer,
) -> ProgramResult {
    demand(account.is_writable(), Refusal::BadAccount)?;
    demand(is_free(account), Refusal::Used)?;
    let missing = rent(space)?.saturating_sub(account.lamports());
    if missing > 0 {
        Transfer {
            from: payer,
            to: account,
            lamports: missing,
        }
        .invoke()?;
    }
    if space > 0 {
        Allocate {
            account,
            space: space as u64,
        }
        .invoke_signed(core::slice::from_ref(signer))?;
    }
    Assign {
        account,
        owner: program,
    }
    .invoke_signed(core::slice::from_ref(signer))
}

/// Lamports that an account of `space` bytes needs. Read by hand because a cluster counts two years of the rate until
/// it has switched to a rate per byte, which `pinocchio` takes for granted.
fn rent(space: usize) -> Result<u64, ProgramError> {
    let mut bytes = [0; 16];
    get_sysvar(&mut bytes, &RENT_ID, 0)?;
    let (rate, years) = bytes.split_at(8);
    let rate = u64::from_le_bytes(
        rate.try_into()
            .map_err(|_| ProgramError::UnsupportedSysvar)?,
    );
    let years = match u64::from_le_bytes(
        years
            .try_into()
            .map_err(|_| ProgramError::UnsupportedSysvar)?,
    ) {
        ONE => 1,
        TWO => 2,
        _ => return Err(ProgramError::UnsupportedSysvar),
    };
    (space as u64)
        .checked_add(128)
        .and_then(|size| size.checked_mul(rate))
        .and_then(|lamports| lamports.checked_mul(years))
        .ok_or(ProgramError::ArithmeticOverflow)
}

/// The bits of 1.0 and 2.0 as the sysvar holds them.
const ONE: u64 = 1.0_f64.to_bits();
const TWO: u64 = 2.0_f64.to_bits();

fn now() -> Result<i64, ProgramError> {
    Ok(Clock::get()?.unix_timestamp)
}

/// The derived address with the canonical bump.
fn find(seeds: &[&[u8]], program: &Address) -> (Address, u8) {
    #[cfg(target_os = "solana")]
    return Address::find_program_address(seeds, program);
    // Only the built program runs. The build for the host is for the linter.
    #[cfg(not(target_os = "solana"))]
    {
        let _ = seeds;
        (*program, 0)
    }
}
