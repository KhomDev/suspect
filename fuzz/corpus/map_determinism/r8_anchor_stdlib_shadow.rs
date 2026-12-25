0use anchor_lang::prelude::*;

declare_id!("Shdw111111111111111111111111111111111111111");

#[program]
pub mod shadow {
    use super::*;

    pub fn add_liquidity(ctx: Context<AddLiquidity>, amount: u64) -> Result<()> {
        let pool = &mut ctx.accounts.pool;
        let slot = pool
            .custodies
            .iter()
            .position(|c| c.mint == ctx.accounts.custody_mint.key());
        let index = slot.ok_or(ErrorCode::Missing)?;
        let maybe = pool.custodies.get(index).map(|c| c.amount);
        pool.total = pool
            .total
            .checked_add(maybe.ok_or(ErrorCode::Missing)?)
            .ok_or(ErrorCode::Missing)?;
        pool.total = pool.total.checked_add(amount).ok_or(ErrorCode::Missing)?;
        Ok(())
    }

    pub fn approve_transaction(ctx: Context<Approve>) -> Result<()> {
        let tx = &mut ctx.accounts.transaction;
        let approved = tx
            .signers
            .iter()
            .position(|s| *s == ctx.accounts.member.key())
            .ok_or(ErrorCode::Missing)?;
        tx.approved[approved] = true;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct AddLiquidity<'info> {
    #[account(mut, has_one = authority)]
    pub pool: Account<'info, Pool>,
    pub custody_mint: AccountInfo<'info>,
    pub authority: Signer<'info>,
}

#[derive(Accounts)]
pub struct Approve<'info> {
    #[account(mut)]
    pub transaction: Account<'info, MsTransaction>,
    pub member: Signer<'info>,
}

#[account]
pub struct Pool {
    pub authority: Pubkey,
    pub total: u64,
    pub custodies: Vec<Custody>,
}

impl Pool {
    pub fn position(&self, mint: Pubkey) -> Option<usize> {
        self.custodies.iter().position(|c| c.mint == mint)
    }
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct Custody {
    pub mint: Pubkey,
    pub amount: u64,
}

#[account]
pub struct MsTransaction {
    pub signers: Vec<Pubkey>,
    pub approved: Vec<bool>,
}

impl MsTransaction {
    pub fn ok(&self) -> bool {
        self.approved.iter().all(|a| *a)
    }
}

#[error_code]
pub enum ErrorCode {
    Missing,
}
