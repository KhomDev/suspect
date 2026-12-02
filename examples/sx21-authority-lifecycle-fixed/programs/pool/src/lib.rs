use anchor_lang::prelude::*;
use anchor_spl::token::{self, Mint, SetAuthority, Token};
use spl_token::instruction::AuthorityType;

declare_id!("SX21Fixed111111111111111111111111111111111");

#[program]
pub mod authority_lifecycle_fixed {
    use super::*;

    pub fn create_pool(ctx: Context<CreatePool>, fee_bps: u16) -> Result<()> {
        let pool = &mut ctx.accounts.pool;
        pool.authority = ctx.accounts.authority.key();
        pool.fee_bps = fee_bps;
        let cpi = CpiContext::new(
            ctx.accounts.token_program.to_account_info(),
            SetAuthority {
                current_authority: ctx.accounts.pool.to_account_info(),
                account_or_mint: ctx.accounts.mint.to_account_info(),
            },
        );
        token::set_authority(cpi, AuthorityType::FreezeAccount, None)?;
        Ok(())
    }

    // The stored authority is bound to the present signer.
    pub fn set_authority(ctx: Context<SetAuthorityCtx>, new_authority: Pubkey) -> Result<()> {
        ctx.accounts.pool.authority = new_authority;
        Ok(())
    }

    pub fn set_fee(ctx: Context<SetFee>, fee_bps: u16) -> Result<()> {
        ctx.accounts.pool.fee_bps = fee_bps;
        Ok(())
    }

    pub fn migrate(ctx: Context<Migrate>) -> Result<()> {
        revoke_freeze(ctx.accounts.pool.to_account_info(), ctx.accounts.mint.to_account_info(), ctx.accounts.token_program.to_account_info())?;
        Ok(())
    }
}

fn revoke_freeze<'info>(
    pool: AccountInfo<'info>,
    mint: AccountInfo<'info>,
    token_program: AccountInfo<'info>,
) -> Result<()> {
    let cpi = CpiContext::new(
        token_program,
        SetAuthority {
            current_authority: pool,
            account_or_mint: mint,
        },
    );
    token::set_authority(cpi, AuthorityType::FreezeAccount, None)?;
    Ok(())
}

#[derive(Accounts)]
pub struct CreatePool<'info> {
    #[account(init, payer = payer, space = 8 + Pool::LEN, seeds = [b"pool"], bump)]
    pub pool: Account<'info, Pool>,
    #[account(init, payer = payer, mint::decimals = 6, mint::authority = pool, mint::freeze_authority = pool)]
    pub mint: Account<'info, Mint>,
    #[account(mut)]
    pub payer: Signer<'info>,
    pub authority: Signer<'info>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct SetAuthorityCtx<'info> {
    #[account(mut, has_one = authority)]
    pub pool: Account<'info, Pool>,
    pub authority: Signer<'info>,
}

#[derive(Accounts)]
pub struct SetFee<'info> {
    #[account(mut, has_one = authority)]
    pub pool: Account<'info, Pool>,
    pub authority: Signer<'info>,
}

#[derive(Accounts)]
pub struct Migrate<'info> {
    #[account(mut, has_one = authority)]
    pub pool: Account<'info, Pool>,
    #[account(mut)]
    pub mint: Account<'info, Mint>,
    pub authority: Signer<'info>,
    pub token_program: Program<'info, Token>,
}

#[account]
pub struct Pool {
    pub authority: Pubkey,
    pub fee_bps: u16,
    pub vault: Pubkey,
}

impl Pool {
    pub const LEN: usize = 32 + 2 + 32;
}
