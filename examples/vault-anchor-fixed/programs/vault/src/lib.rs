//! Synthetic Anchor fixture, the fixed twin of `examples/vault-anchor/`.
//!
//! Every write re-checks the `has_one` relation, and `claim`/`skim` keep the
//! two accounting quantities in step, so SX01, SX02 and SX06 must not fire.

use anchor_lang::prelude::*;

declare_id!("F1xed1111111111111111111111111111111111111");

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
        vault.total_assets += amount;
        Ok(())
    }

    pub fn skim(ctx: Context<Mutate>, amount: u64) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        vault.total_shares += amount;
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

#[account]
pub struct Vault {
    pub authority: Pubkey,
    pub total_shares: u64,
    pub total_assets: u64,
}
