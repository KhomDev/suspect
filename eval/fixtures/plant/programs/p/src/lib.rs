use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Big>) -> Result<()> {
        let a = &ctx.accounts;
        require_keys_eq!(a.s0.authority, a.auth0.key());
        require_keys_eq!(a.s1.authority, a.auth1.key());
        require_keys_eq!(a.s2.authority, a.auth2.key());
        require_keys_eq!(a.s3.authority, a.auth3.key());
        require_keys_eq!(a.s4.authority, a.auth4.key());
        require_keys_eq!(a.s5.authority, a.auth5.key());
        require_keys_eq!(a.s6.authority, a.auth6.key());
        require_keys_eq!(a.s7.authority, a.auth7.key());
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Big<'info> {
    #[account(mut, has_one = auth0)]
    pub a0: Account<'info, Rec>,
    pub auth0: Signer<'info>,
    #[account(mut, constraint = a1.authority == auth1.key())]
    pub a1: Account<'info, Rec>,
    pub auth1: Signer<'info>,
    #[account(seeds = [b"seed2", auth2.key().as_ref()], bump)]
    pub a2: Account<'info, Rec>,
    pub auth2: Signer<'info>,
    #[account(mut, close = auth3)]
    pub a3: Account<'info, Rec>,
    pub auth3: Signer<'info>,
    #[account(mut, has_one = auth4)]
    pub a4: Account<'info, Rec>,
    pub auth4: Signer<'info>,
    #[account(mut, constraint = a5.authority == auth5.key())]
    pub a5: Account<'info, Rec>,
    pub auth5: Signer<'info>,
    #[account(seeds = [b"seed6", auth6.key().as_ref()], bump)]
    pub a6: Account<'info, Rec>,
    pub auth6: Signer<'info>,
    #[account(mut, close = auth7)]
    pub a7: Account<'info, Rec>,
    pub auth7: Signer<'info>,
    #[account(mut, has_one = auth8)]
    pub a8: Account<'info, Rec>,
    pub auth8: Signer<'info>,
    #[account(mut, constraint = a9.authority == auth9.key())]
    pub a9: Account<'info, Rec>,
    pub auth9: Signer<'info>,
    #[account(seeds = [b"seed10", auth10.key().as_ref()], bump)]
    pub a10: Account<'info, Rec>,
    pub auth10: Signer<'info>,
    #[account(mut, close = auth11)]
    pub a11: Account<'info, Rec>,
    pub auth11: Signer<'info>,
    #[account(mut, has_one = auth12)]
    pub a12: Account<'info, Rec>,
    pub auth12: Signer<'info>,
    #[account(mut, constraint = a13.authority == auth13.key())]
    pub a13: Account<'info, Rec>,
    pub auth13: Signer<'info>,
    #[account(seeds = [b"seed14", auth14.key().as_ref()], bump)]
    pub a14: Account<'info, Rec>,
    pub auth14: Signer<'info>,
    #[account(mut, close = auth15)]
    pub a15: Account<'info, Rec>,
    pub auth15: Signer<'info>,
}
#[account]
pub struct Rec { pub authority: Pubkey }

#[derive(Accounts)]
pub struct Create16<'info> {
    #[account(init, payer = payer16, space = 40)]
    pub a16: Account<'info, Rec>,
    #[account(mut)]
    pub payer16: Signer<'info>,
    pub system_program: Program<'info, System>,
}
