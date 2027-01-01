use anchor_lang::prelude::*;

declare_id!("SX08Fixed111111111111111111111111111111111");

#[program]
pub mod lifecycle_fixed {
    use super::*;

    pub fn deposit(ctx: Context<Deposit>, amount: u64) -> Result<()> {
        ctx.accounts.vault.total += amount;
        Ok(())
    }

    pub fn create_pool(ctx: Context<CreatePool>) -> Result<()> {
        let space = 8 + Pool::LEN;
        let lamports = Rent::get()?.minimum_balance(space);
        let signer_seeds: &[&[&[u8]]] = &[&[b"pool", &[ctx.bumps.pool]]];
        anchor_lang::system_program::create_account(
            CpiContext::new_with_signer(
                ctx.accounts.system_program.to_account_info(),
                anchor_lang::system_program::CreateAccount {
                    from: ctx.accounts.payer.to_account_info(),
                    to: ctx.accounts.pool.to_account_info(),
                },
                signer_seeds,
            ),
            lamports,
            space as u64,
            ctx.program_id,
        )?;
        let mut data = ctx.accounts.pool.try_borrow_mut_data()?;
        let pool = Pool {
            authority: ctx.accounts.authority.key(),
        };
        let mut cursor = std::io::Cursor::new(&mut data[..]);
        pool.try_serialize(&mut cursor)?;
        Ok(())
    }

    // The account is zeroed before it is closed.
    pub fn close_pool(ctx: Context<ClosePool>) -> Result<()> {
        ctx.accounts.pool.authority = Pubkey::default();
        Ok(())
    }

    // The new bytes are written in the same instruction.
    pub fn grow(ctx: Context<Grow>) -> Result<()> {
        ctx.accounts.pool.authority = ctx.accounts.payer.key();
        Ok(())
    }
}

#[derive(Accounts)]
pub struct Deposit<'info> {
    #[account(init, payer = payer, space = 8 + Vault::LEN, seeds = [b"vault"], bump, constraint = vault.lamports == 0)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub payer: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct CreatePool<'info> {
    /// CHECK: pre-funding guard runs before manual PDA creation
    #[account(mut, seeds = [b"pool"], bump, constraint = pool.lamports() == 0)]
    pub pool: UncheckedAccount<'info>,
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
