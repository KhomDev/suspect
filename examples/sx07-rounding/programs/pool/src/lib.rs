//! Synthetic Anchor fixture (first-party, written for this repo).
//!
//! Must-fire twin for SX07 (`rounding-precision`). `stake` is a value path (it
//! moves tokens), and the share amount it credits is computed by
//! `sol_to_franksol`, which divides before it multiplies:
//!
//!     (sol_in / total_sol) * supply      <- truncates the quotient first
//!     (sol_in * supply) / total_sol      <- the multiply-first form
//!
//! In any realistic pool `sol_in < total_sol`, so the first form rounds the
//! minted amount down by up to `supply - 1` units, and a caller who stakes
//! repeatedly loses the remainder every time. The fixed twin under
//! `examples/sx07-rounding-fixed/` multiplies first and converts with a checked
//! `try_from`, and a test asserts the hypothesis disappears.
//!
//! The program is not compiled by CI; it is parsed and scanned. It is not
//! third-party code.

use anchor_lang::prelude::*;

declare_id!("SX07Rounding111111111111111111111111111111");

#[program]
pub mod rounding {
    use super::*;

    pub fn initialize(ctx: Context<Init>, amount: u64) -> Result<()> {
        let pool = &mut ctx.accounts.pool;
        pool.total_sol = amount;
        pool.supply = amount;
        Ok(())
    }

    // A value path: the caller's lamports move into the vault and shares are
    // minted against them.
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
pub fn sol_to_franksol(sol_in: u64, total_sol: u64, supply: u64) -> Result<u64> {
    if sol_in == 0 {
        return Err(Error::InvalidAmount.into());
    }
    if supply == 0 || total_sol == 0 {
        return Ok(sol_in);
    }
    let out = (sol_in as u128)
        .checked_div(total_sol as u128)
        .ok_or(Error::MathOverflow)?
        .checked_mul(supply as u128)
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
