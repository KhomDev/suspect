//! Synthetic Anchor fixture (first-party, written for this repo).
//!
//! Must-not-fire twin for SX22 (`account-mutability`): the same program as
//! `examples/sx22-mutability/`, fixed.
//!
//! The yield CPI now receives `vault` through `cpi_handle_mut()`, because it
//! debits it, and `config` is declared `#[account(mut)]` because `set_limit`
//! writes it. A test asserts SX22 emits nothing here, which is fix sensitivity
//! in miniature.

use anchor_lang::prelude::*;

declare_id!("SX22MutabilityFixed111111111111111111111");

#[program]
pub mod mutability_fixed {
    use super::*;

    pub fn initialize(ctx: &mut Context<Init>) -> Result<()> {
        let pool = &mut ctx.accounts.pool;
        pool.total_sol = 0;
        pool.deployed_sol = 0;
        Ok(())
    }

    pub fn deploy(ctx: &mut Context<Deploy>, amount: u64) -> Result<()> {
        let pool = &mut ctx.accounts.pool;
        let cpi = CpiContext::new(
            ctx.accounts.yield_program.address(),
            yield_strategy::cpi::accounts::Deposit {
                state: ctx.accounts.yield_state.cpi_handle_mut(),
                position: ctx.accounts.yield_position.cpi_handle_mut(),
                source_vault: ctx.accounts.vault.cpi_handle_mut(),
                yield_vault: ctx.accounts.yield_vault.cpi_handle_mut(),
            },
        );
        yield_strategy::cpi::deposit(cpi, amount)?;
        pool.deployed_sol = pool.deployed_sol.checked_add(amount).ok_or(Error::MathOverflow)?;
        Ok(())
    }

    pub fn set_limit(ctx: &mut Context<SetLimit>, limit: u64) -> Result<()> {
        let config = &mut ctx.accounts.config;
        config.limit = limit;
        token::transfer(ctx.accounts.transfer_ctx(), limit)?;
        Ok(())
    }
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
pub struct Deploy {
    #[account(mut)]
    pub pool: Account<Pool>,
    /// CHECK: the strategy vault, debited by the callee, so it is handed over writable.
    #[account(mut)]
    pub vault: UncheckedAccount,
    #[account(mut)]
    pub yield_state: Account<YieldState>,
    /// CHECK: the position PDA, created by the callee.
    #[account(mut)]
    pub yield_position: UncheckedAccount,
    /// CHECK: the strategy's own vault.
    #[account(mut)]
    pub yield_vault: UncheckedAccount,
    /// CHECK: the strategy program id.
    pub yield_program: UncheckedAccount,
}

#[derive(Accounts)]
pub struct SetLimit<'info> {
    #[account(mut)]
    pub config: Account<'info, Config>,
    #[account(mut)]
    pub user: Signer<'info>,
}

#[account]
pub struct Pool {
    pub total_sol: u64,
    pub deployed_sol: u64,
}

impl Pool {
    pub const LEN: usize = 16;
}

#[account]
pub struct YieldState {
    pub authority: Pubkey,
}

#[account]
pub struct Config {
    pub limit: u64,
}

#[error_code]
pub enum Error {
    #[msg("arithmetic overflow")]
    MathOverflow,
}
