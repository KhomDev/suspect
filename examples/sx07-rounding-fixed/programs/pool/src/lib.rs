//! Synthetic Anchor fixture (first-party, written for this repo).
//!
//! Must-not-fire twin for SX07 (`rounding-precision`): the same program as
//! `examples/sx07-rounding/`, with the rounding order fixed.
//!
//! `sol_to_franksol` now multiplies first and divides afterwards
//! (`(sol_in * supply) / total_sol`), so the only truncation is the final one
//! the formula requires, and the narrowed conversion uses `u64::try_from`
//! instead of an unchecked `as u64`. A test asserts SX07 emits nothing here,
//! which is fix sensitivity in miniature.

use anchor_lang::prelude::*;

declare_id!("SX07RoundingFixed1111111111111111111111111");

#[program]
pub mod rounding_fixed {
    use super::*;

    pub fn initialize(ctx: Context<Init>, amount: u64) -> Result<()> {
        let pool = &mut ctx.accounts.pool;
        pool.total_sol = amount;
        pool.supply = amount;
        Ok(())
    }

    pub fn stake(ctx: Context<Stake>, amount_sol: u64) -> Result<()> {
        let pool = &mut ctx.accounts.pool;
        let minted = sol_to_franksol(amount_sol, pool.total_sol, pool.supply)?;
        pool.total_sol = pool.total_sol.checked_add(amount_sol).ok_or(Error::MathOverflow)?;
        pool.supply = pool.supply.checked_add(minted).ok_or(Error::MathOverflow)?;
        token::transfer(ctx.accounts.transfer_ctx(), amount_sol)?;
        Ok(())
    }
}

/// Converts a SOL amount to shares using the pool's current rate.
///
/// Multiply first, divide once: the u128 intermediate holds `u64::MAX^2`, so the
/// scaling cannot overflow and the only rounding is the division the formula
/// needs.
pub fn sol_to_franksol(sol_in: u64, total_sol: u64, supply: u64) -> Result<u64> {
    if sol_in == 0 {
        return Err(Error::InvalidAmount.into());
    }
    if supply == 0 || total_sol == 0 {
        return Ok(sol_in);
    }
    let out = (sol_in as u128)
        .checked_mul(supply as u128)
        .ok_or(Error::MathOverflow)?
        .checked_div(total_sol as u128)
        .ok_or(Error::MathOverflow)?;
    u64::try_from(out).map_err(|_| Error::MathOverflow.into())
}

#[derive(Accounts)]
pub struct Init<'info> {
    #[account(init, payer = payer, space = 8 + Pool::LEN)]
    pub pool: Account<'info, Pool>,
    #[account(mut)]
    pub payer: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct Stake<'info> {
    #[account(mut)]
    pub pool: Account<'info, Pool>,
    #[account(mut)]
    pub user: Signer<'info>,
    #[account(mut)]
    pub vault: SystemAccount<'info>,
}

#[account]
pub struct Pool {
    pub total_sol: u64,
    pub supply: u64,
}

impl Pool {
    pub const LEN: usize = 16;
}

#[error_code]
pub enum Error {
    #[msg("amount must be positive")]
    InvalidAmount,
    #[msg("arithmetic overflow")]
    MathOverflow,
}
