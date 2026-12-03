use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

declare_id!("Vau1t11111111111111111111111111111111111111");

#[program]
pub mod vault {
    use super::*;

    // The SPL Token callee itself validates `authority.key == from.owner` and
    // `to.mint == from.mint`, so those pairs are bound by the callee.
    pub fn pay_out(ctx: Context<PayOut>, amount: u64) -> Result<()> {
        let cpi = Transfer {
            from: ctx.accounts.pool.to_account_info(),
            to: ctx.accounts.recipient.to_account_info(),
            authority: ctx.accounts.pool_authority.to_account_info(),
        };
        token::transfer(CpiContext::new(ctx.accounts.token_program.to_account_info(), cpi), amount)
    }
}

#[derive(Accounts)]
pub struct PayOut<'info> {
    #[account(mut)]
    pub pool: Account<'info, TokenAccount>,
    #[account(mut)]
    pub recipient: Account<'info, TokenAccount>,
    pub pool_authority: Signer<'info>,
    pub token_program: Program<'info, Token>,
}
