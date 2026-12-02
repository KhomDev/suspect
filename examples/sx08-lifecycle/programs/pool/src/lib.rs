use anchor_lang::prelude::*;

declare_id!("SX08MustFire111111111111111111111111111111");

#[program]
pub mod lifecycle {
    use super::*;

    // init_if_needed over live state: a second call re-initialises it.
    pub fn deposit(ctx: Context<Deposit>, amount: u64) -> Result<()> {
        ctx.accounts.vault.total += amount;
        Ok(())
    }

    // `init` on a PDA with no lamport guard: anyone can pre-fund the address.
    pub fn create_pool(ctx: Context<CreatePool>) -> Result<()> {
        ctx.accounts.pool.authority = ctx.accounts.authority.key();
        Ok(())
    }

    // Close without a body write, and `create_pool` can init the same type.
    pub fn close_pool(ctx: Context<ClosePool>) -> Result<()> {
        Ok(())
    }

    // Realloc with no write to the account.
    pub fn grow(ctx: Context<Grow>) -> Result<()> {
        Ok(())
    }
}

#[derive(Accounts)]
pub struct Deposit<'info> {
    #[account(init_if_needed, payer = payer, space = 8 + Vault::LEN)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub payer: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct CreatePool<'info> {
    #[account(init, payer = payer, space = 8 + Pool::LEN, seeds = [b"pool"], bump)]
    pub pool: Account<'info, Pool>,
    #[account(mut)]
    pub payer: Signer<'info>,
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct ClosePool<'info> {
    #[account(mut, close = payer, has_one = authority)]
    pub pool: Account<'info, Pool>,
    #[account(mut)]
    pub payer: Signer<'info>,
    pub authority: Signer<'info>,
}

#[derive(Accounts)]
pub struct Grow<'info> {
    #[account(mut, realloc = 8 + Pool::LEN + 64, realloc::payer = payer, realloc::zero = true)]
    pub pool: Account<'info, Pool>,
    #[account(mut)]
    pub payer: Signer<'info>,
}

#[account]
pub struct Vault {
    pub total: u64,
}

impl Vault {
    pub const LEN: usize = 8;
}

#[account]
pub struct Pool {
    pub authority: Pubkey,
}

impl Pool {
    pub const LEN: usize = 32;
}
