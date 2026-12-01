//! Synthetic Anchor fixture (first-party, written for this repo).
//!
//! Deliberately contains one deviant co-update (SX06) and one write that skips
//! the `has_one` its siblings enforce (SX01). The fixed twin under
//! `examples/vault-anchor-fixed/` removes both; a test asserts the hypotheses
//! disappear, which is fix sensitivity in miniature.

use anchor_lang::prelude::*;

declare_id!("Vau1t1111111111111111111111111111111111111");

#[program]
pub mod vault {
    use super::*;

    pub fn initialize(ctx: Context<Init>, amount: u64) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        vault.authority = ctx.accounts.authority.key();
        vault.total_shares = amount;
        vault.total_assets = amount;
        Ok(())
    }

    pub fn deposit(ctx: Context<Mutate>, amount: u64) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        vault.total_shares += amount;
        vault.total_assets += amount;
        token::transfer(ctx.accounts.cpi(), amount)?;
        Ok(())
    }

    pub fn withdraw(ctx: Context<Mutate>, amount: u64) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        vault.total_shares -= amount;
        vault.total_assets -= amount;
        token::transfer(ctx.accounts.cpi(), amount)?;
        Ok(())
    }

    pub fn claim(ctx: Context<Mutate>, amount: u64) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        vault.total_shares += amount;
        Ok(())
    }

    pub fn skim(ctx: Context<Skim>, amount: u64) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        vault.total_assets += amount;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct Init<'info> {
    #[account(init, payer = authority, space = 8 + 64)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct Mutate<'info> {
    #[account(mut, has_one = authority)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}

#[derive(Accounts)]
pub struct Skim<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}

#[account]
pub struct Vault {
    pub authority: Pubkey,
    pub total_shares: u64,
    pub total_assets: u64,
}
