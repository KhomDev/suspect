//! Synthetic Anchor example (first-party, written for this repo): two
//! instructions pay out of the same vault, and only one checks its owner.

use anchor_lang::prelude::*;

declare_id!("Tw0W1thdraws1111111111111111111111111111111");

#[program]
pub mod two_withdraws {
    use super::*;

    pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
        pay(&ctx.accounts.vault, &ctx.accounts.authority, amount)
    }

    pub fn withdraw_fees(ctx: Context<WithdrawFees>, amount: u64) -> Result<()> {
        pay(&ctx.accounts.vault, &ctx.accounts.authority, amount)
    }
}

fn pay(vault: &Account<Vault>, to: &Signer, amount: u64) -> Result<()> {
    **vault.to_account_info().try_borrow_mut_lamports()? -= amount;
    **to.to_account_info().try_borrow_mut_lamports()? += amount;
    Ok(())
}

#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(mut, has_one = authority)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub authority: Signer<'info>,
}

#[derive(Accounts)]
pub struct WithdrawFees<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub authority: Signer<'info>,
}

#[account]
pub struct Vault {
    pub authority: Pubkey,
}
