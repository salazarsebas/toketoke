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
mod state;

use digest::Action;
use settings::{Group, Groups, Settings};
use state::{GROUPS, PENDING, Pending, SETTINGS, SIZE, State, VAULT};

type Word = [u8; 32];

/// One unit of the token on Stellar.
const LAMPORTS_PER_UNIT: u64 = 100;
const SECONDS_PER_DAY: u128 = 86_400;
/// The longest that signatures wait, except those of a release.
const EXPIRY_MAX: u64 = 7 * 86_400;

/// First byte of a record, where a vault has `VAULT`. A paid mark has no bytes at all.
const RECORD: u8 = 2;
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
    Expired = 10,
    NothingPending = 11,
    TooEarly = 12,
    AlreadyPending = 13,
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
        3 => refund(program, accounts, data),
        4 => propose(program, accounts, data),
        5 => accept(program, accounts, data),
        6 => recover(program, accounts, data),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}

/// The next bytes of the arguments.
fn next<const N: usize>(data: &mut &[u8]) -> Result<[u8; N], ProgramError> {
    let (first, rest) = data
        .split_first_chunk::<N>()
        .ok_or(ProgramError::InvalidInstructionData)?;
    *data = rest;
    Ok(*first)
}

/// Accounts: payer, vault, system program. Arguments: the settings and the first groups.
fn create(program: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    let [payer, vault, system, ..] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    check_caller(payer, system)?;
    let (settings, rest) = Settings::parse(data).ok_or(Refusal::BadSettings)?;
    let (groups, rest) = Groups::parse(rest).ok_or(Refusal::BadSettings)?;
    demand(rest.is_empty(), Refusal::BadSettings)?;
    // What a sweep leaves at an address is at least this, and a system account needs its rent.
    demand(
        settings.minimum * LAMPORTS_PER_UNIT >= rent(0)?,
        Refusal::BadSettings,
    )?;

    // Of the first groups too, so that nobody can take the place of a vault with other keys. The address stays when the
    // groups change.
    let hash = digest::sha256(data);
    let (address, bump) = find(&[b"vault", &hash], program);
    demand(vault.address() == &address, Refusal::BadAccount)?;
    let bump = [bump];
    let seeds = [Seed::from(b"vault"), Seed::from(&hash), Seed::from(&bump)];
    claim(program, payer, vault, SIZE, &Signer::from(&seeds))?;

    let mut bytes = vault.try_borrow_mut()?;
    let now = now()?;
    State {
        available: settings.burst,
        refilled: now,
        active: now,
        set: 1,
        pending: Pending::None,
        since: 0,
    }
    .write(&mut bytes);
    let fixed = data.len() - groups.bytes.len();
    bytes[SETTINGS..GROUPS].copy_from_slice(&data[..fixed]);
    state::put(&mut bytes, GROUPS, groups.bytes);
    Ok(())
}

/// Accounts: payer, vault, deposit address, record, system program and, after the first deposit of a commit, the record
/// before this one. Arguments: commit, number, expiry, the two bitmaps and the signatures.
///
/// Both groups sign, so that coins only enter when the guardians are there to credit them. Until then they are at an
/// address that `refund` empties.
fn sweep(program: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    let [payer, vault, deposit, record, system, before @ ..] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    check_caller(payer, system)?;
    let mut data = data;
    let commit = &next::<32>(&mut data)?;
    let number: [u8; 4] = next(&mut data)?;
    let expiry = u64::from_le_bytes(next(&mut data)?);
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

    let (units, lamports) = {
        let mut bytes = open(program, vault)?;
        let (settings, groups, mut state) = read(&bytes)?;
        let (units, lamports) = take(deposit.lamports(), settings.minimum, settings.maximum);
        demand(units >= settings.minimum, Refusal::TooLittle)?;
        let now = check_expiry(expiry)?;
        let digest = digest::own(&settings, &id, Action::Sweep, state.set, commit, expiry);
        check_guardians(&digest, &groups, data)?;
        state.alive(now);
        state.write(&mut bytes);
        (units, lamports)
    };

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
    let mut data = data;
    let id = &next::<32>(&mut data)?;
    let to = &next::<32>(&mut data)?;
    let units = u64::from_le_bytes(next(&mut data)?);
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

    {
        let mut bytes = open(program, vault)?;
        let (settings, groups, mut state) = read(&bytes)?;
        let digest = digest::release(&settings, &address, state.set, id, to, units);
        check_guardians(&digest, &groups, data)?;
        refill(&mut state, &settings, now()?)?;
        state.available = state.available.checked_sub(units).ok_or(Refusal::TooFast)?;
        // No sign of life: it never expires, so one that somebody held back says nothing about the guardians of today.
        state.write(&mut bytes);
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

/// Accounts: caller, vault, deposit address, system program. Arguments: the inner commit.
///
/// Only coins inside the vault are ever credited, so what is still at a deposit address belongs to the one who sent it.
/// The commit names its refund address, and that one takes all of it, whenever it wants and without anybody else. The
/// vault is only a name here: this works before anything was swept, and changes nothing in it.
fn refund(program: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    let [caller, vault, deposit, system, ..] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    check_caller(caller, system)?;
    let inner: &[u8; 32] = data
        .try_into()
        .map_err(|_| ProgramError::InvalidInstructionData)?;
    let commit = digest::keccak(&[inner, caller.address().as_array()]);
    let id = vault.address().to_bytes();
    let (address, bump) = find(&[b"deposit", &id, &commit], program);
    demand(
        deposit.address() == &address && deposit.is_writable() && is_free(deposit),
        Refusal::BadAccount,
    )?;
    let lamports = deposit.lamports();
    demand(lamports > 0, Refusal::TooLittle)?;
    let bump = [bump];
    let seeds = [
        Seed::from(b"deposit"),
        Seed::from(&id),
        Seed::from(&commit),
        Seed::from(&bump),
    ];
    Transfer {
        from: deposit,
        to: caller,
        lamports,
    }
    .invoke_signed(&[Signer::from(&seeds)])
}

/// Accounts: vault. Arguments: expiry, the two bitmaps, the new groups and the signatures of the current ones.
///
/// The new groups can take over at once, with `accept`. They replace whatever was pending.
fn propose(program: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    let [vault, ..] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    let mut data = data;
    let expiry = u64::from_le_bytes(next(&mut data)?);
    let bitmaps = [next(&mut data)?, next(&mut data)?];
    let (new, signatures) = Groups::parse(data).ok_or(Refusal::BadSettings)?;
    let id = vault.address().to_bytes();

    let mut bytes = open(program, vault)?;
    let (settings, groups, mut state) = read(&bytes)?;
    let now = check_expiry(expiry)?;
    let hash = new.hash();
    let digest = digest::own(&settings, &id, Action::Propose, state.set, &hash, expiry);
    let current = [groups.operators, groups.cosigners];
    check_quorums(&digest, &current, &bitmaps, signatures)?;
    state.alive(now);
    state.pending = Pending::Guardians;
    state.since = now;
    state.write(&mut bytes);
    state::put(&mut bytes, PENDING, new.bytes);
    Ok(())
}

/// Accounts: vault. Arguments: expiry, the two bitmaps and the signatures of the pending groups.
///
/// The new ones sign, so that nobody gets a vault who cannot sign for it. With the next set number, all that was signed
/// before is worth nothing.
fn accept(program: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    let [vault, ..] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    let mut data = data;
    let expiry = u64::from_le_bytes(next(&mut data)?);
    let id = vault.address().to_bytes();

    let mut bytes = open(program, vault)?;
    let (settings, _, mut state) = read(&bytes)?;
    demand(state.pending != Pending::None, Refusal::NothingPending)?;
    let now = check_expiry(expiry)?;
    demand(
        state.pending != Pending::Recovery || now >= later(state.since, settings.delay),
        Refusal::TooEarly,
    )?;
    let (new, _) = Groups::parse(&bytes[PENDING..]).ok_or(Refusal::BadAccount)?;
    let set = state
        .set
        .checked_add(1)
        .ok_or(ProgramError::ArithmeticOverflow)?;
    let digest = digest::own(&settings, &id, Action::Accept, set, &new.hash(), expiry);
    check_guardians(&digest, &new, data)?;
    state.alive(now);
    state.set = set;
    state.pending = Pending::None;
    state.since = 0;
    state.write(&mut bytes);
    bytes.copy_within(PENDING..SIZE, GROUPS);
    state::put(&mut bytes, PENDING, &[]);
    Ok(())
}

/// Accounts: vault. Arguments: expiry, the bitmap of the recovery holders, the new groups and the signatures.
///
/// For guardians who are gone: only after `quiet` seconds without a sign of them, and a sign during the `delay` seconds
/// that follow ends it.
fn recover(program: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    let [vault, ..] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    let mut data = data;
    let expiry = u64::from_le_bytes(next(&mut data)?);
    let bitmap = next(&mut data)?;
    let (new, signatures) = Groups::parse(data).ok_or(Refusal::BadSettings)?;
    let id = vault.address().to_bytes();

    let mut bytes = open(program, vault)?;
    let (settings, groups, mut state) = read(&bytes)?;
    let now = check_expiry(expiry)?;
    demand(
        now >= later(state.active, settings.quiet),
        Refusal::TooEarly,
    )?;
    let hash = new.hash();
    let digest = digest::own(&settings, &id, Action::Recover, state.set, &hash, expiry);
    check_quorums(&digest, &[groups.recovery], &[bitmap], signatures)?;
    // Otherwise anybody could bring the same signatures again and have the delay start anew.
    demand(
        state.pending != Pending::Recovery || !bytes[PENDING..].starts_with(new.bytes),
        Refusal::AlreadyPending,
    )?;
    state.pending = Pending::Recovery;
    state.since = now;
    state.write(&mut bytes);
    state::put(&mut bytes, PENDING, new.bytes);
    Ok(())
}

/// `seconds` after `time`. More than the clock can show is never.
fn later(time: i64, seconds: u64) -> i64 {
    time.saturating_add_unsigned(seconds)
}

/// The time, if signatures that say `expiry` still count and do not wait for longer than they may.
fn check_expiry(expiry: u64) -> Result<i64, ProgramError> {
    let now = now()?;
    let time = u64::try_from(now).map_err(|_| ProgramError::UnsupportedSysvar)?;
    demand(
        time <= expiry && expiry <= time.saturating_add(EXPIRY_MAX),
        Refusal::Expired,
    )?;
    Ok(now)
}

/// The signatures of the operators and co-signers of `groups`, after their two bitmaps.
fn check_guardians(digest: &Word, groups: &Groups, data: &[u8]) -> ProgramResult {
    let mut data = data;
    let bitmaps = [next(&mut data)?, next(&mut data)?];
    check_quorums(
        digest,
        &[groups.operators, groups.cosigners],
        &bitmaps,
        data,
    )
}

/// Each group signs with exactly its quorum, and its signatures follow in the order of the bits.
fn check_quorums(
    digest: &Word,
    groups: &[Group],
    bitmaps: &[[u8; 2]],
    signatures: &[u8],
) -> ProgramResult {
    let (mut signatures, rest) = signatures.as_chunks::<65>();
    let wanted: usize = groups.iter().map(|group| group.quorum).sum();
    demand(
        rest.is_empty() && signatures.len() == wanted,
        Refusal::Quorum,
    )?;
    for (group, bitmap) in groups.iter().zip(bitmaps) {
        let bitmap = u32::from(u16::from_le_bytes(*bitmap));
        demand(
            bitmap >> group.names.len() == 0 && bitmap.count_ones() as usize == group.quorum,
            Refusal::Quorum,
        )?;
        for (i, name) in group.names.iter().enumerate() {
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

/// Puts into the bucket what came in until `now`.
fn refill(state: &mut State, settings: &Settings, now: i64) -> ProgramResult {
    // The clock of the cluster is an estimate and may step back.
    let seconds = u64::try_from(now.saturating_sub(state.refilled)).unwrap_or(0);
    let added = u128::from(settings.per_day) * u128::from(seconds) / SECONDS_PER_DAY;
    let full = u128::from(settings.burst).min(u128::from(state.available) + added);
    state.available = u64::try_from(full).map_err(|_| ProgramError::ArithmeticOverflow)?;
    state.refilled = now.max(state.refilled);
    Ok(())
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
    vault: &'a mut AccountView,
) -> Result<pinocchio::account::RefMut<'a, [u8]>, ProgramError> {
    demand(
        vault.owned_by(program) && vault.is_writable(),
        Refusal::BadAccount,
    )?;
    let bytes = vault.try_borrow_mut()?;
    demand(
        bytes.len() == SIZE && bytes[0] == VAULT,
        Refusal::BadAccount,
    )?;
    Ok(bytes)
}

/// What is in the bytes of a vault.
fn read(bytes: &[u8]) -> Result<(Settings<'_>, Groups<'_>, State), ProgramError> {
    let (settings, _) = Settings::parse(&bytes[SETTINGS..]).ok_or(Refusal::BadAccount)?;
    let (groups, _) = Groups::parse(&bytes[GROUPS..]).ok_or(Refusal::BadAccount)?;
    Ok((settings, groups, State::read(bytes)?))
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
