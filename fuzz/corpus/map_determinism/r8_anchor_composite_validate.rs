0use anchor_lang::prelude::*;

declare_id!("Comp111111111111111111111111111111111111111");

#[program]
pub mod composite {
    use super::*;

    #[access_control(ctx.accounts.validate())]
    pub fn claim_rewards(ctx: Context<ClaimRewards>) -> Result<()> {
        ctx.accounts.stake.stake.rewards = 0;
        Ok(())
    }

    #[access_control(ctx.accounts.validate())]
    pub fn rescue_tokens(ctx: Context<RescueTokens>) -> Result<()> {
        ctx.accounts.stake.rewards = 0;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct ClaimRewards<'info> {
    pub stake: StakeAccounts<'info>,
    #[account(mut)]
    pub rewards_token_mint: AccountInfo<'info>,
    pub authority: Signer<'info>,
}

impl<'info> ClaimRewards<'info> {
    pub fn validate(&self) -> Result<()> {
        self.stake.validate()?;
        require_keys_eq!(self.rewards_token_mint.key(), self.stake.mint_wrapper.key());
        Ok(())
    }
}

#[derive(Accounts)]
pub struct StakeAccounts<'info> {
    #[account(mut, has_one = authority)]
    pub stake: Account<'info, Stake>,
    pub mint_wrapper: AccountInfo<'info>,
    pub authority: Signer<'info>,
}

impl<'info> StakeAccounts<'info> {
    pub fn validate(&self) -> Result<()> {
        require_keys_eq!(self.stake.mint, self.mint_wrapper.key());
        Ok(())
    }
}

#[derive(Accounts)]
pub struct RescueTokens<'info> {
    #[account(mut)]
    pub stake: Account<'info, Stake>,
    pub miner_token_account: AccountInfo<'info>,
    pub token_vault: AccountInfo<'info>,
    pub authority: Signer<'info>,
}

impl<'info> RescueTokens<'info> {
    pub fn validate(&self) -> Result<()> {
        assert_keys_neq!(self.miner_token_account.key(), self.token_vault.key());
        Ok(())
    }
}

#[account]
pub struct Stake {
    pub authority: Pubkey,
    pub mint: Pubkey,
    pub rewards: u64,
}
