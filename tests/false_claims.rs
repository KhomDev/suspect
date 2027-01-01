mod support;

use serde_json::Value;
use support::{
    VAULT_AND_AUTHORITY, account, accounts, anchor, anchor_go, bound_to, instruction, map_of,
    summary_of,
};

fn is_unbound(map: &Value, instruction_name: &str, name: &str) -> bool {
    account(map, instruction_name, name)["unbound"] == true
}

fn partners(map: &Value, instruction_name: &str, name: &str) -> Vec<String> {
    let mut out: Vec<String> = account(map, instruction_name, name)["bound_to"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["account"].as_str().unwrap().to_string())
        .collect();
    out.sort();
    out.dedup();
    out
}

fn claims_no_signer(map: &Value, instruction_name: &str) -> bool {
    instruction(map, instruction_name)["no_signer"].is_object()
}

fn missing_relations(map: &Value, instruction_name: &str) -> Vec<String> {
    map["disagreements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| {
            d["missing_in"].as_array().unwrap().iter().any(|m| {
                m.as_str() == Some(instruction_name) || m["instruction"] == instruction_name
            })
        })
        .map(|d| d["relation"].as_str().unwrap().to_string())
        .collect()
}

fn crank(nested_list_attribute: &str) -> String {
    anchor(
        "pub fn direct(ctx: Context<Direct>) -> Result<()> { ctx.accounts.pool.total = 1; Ok(()) }
         pub fn nested(ctx: Context<Nested>) -> Result<()> { ctx.accounts.process() }",
        &[
            accounts(
                "Direct",
                "#[account(mut, has_one = treasury)] pub pool: Account<'info, Pool>,
                 #[account(mut, address = pool.system.list.account)] pub list: Account<'info, List>,
                 #[account(mut)] pub treasury: UncheckedAccount<'info>,",
            ),
            accounts(
                "Common",
                &format!(
                    "#[account(mut, has_one = treasury)] pub pool: Account<'info, Pool>,
                     {nested_list_attribute} pub list: Account<'info, List>,
                     #[account(mut)] pub treasury: UncheckedAccount<'info>,"
                ),
            ),
            accounts("Nested", "pub common: Common<'info>,"),
            "impl<'info> std::ops::Deref for Nested<'info> { type Target = Common<'info>;
               fn deref(&self) -> &Self::Target { &self.common } }
             impl<'info> Nested<'info> { fn process(&mut self) -> Result<()> { self.common.pool.total = 2; Ok(()) } }
             #[account] pub struct Pool { pub treasury: Pubkey, pub system: System, pub total: u64 }
             pub struct System { pub list: Inner }
             pub struct Inner { pub account: Pubkey }
             #[account] pub struct List { pub count: u64 }"
                .to_string(),
        ]
        .concat(),
    )
}

#[test]
fn row_a_a_relation_declared_inside_nested_accounts_is_not_missing() {
    let map = map_of(&crank(
        "#[account(mut, address = pool.system.list.account)]",
    ));
    assert_eq!(missing_relations(&map, "nested"), Vec::<String>::new());
    assert!(!is_unbound(&map, "nested", "common.treasury"));
    assert_eq!(partners(&map, "nested", "common.treasury"), ["common.pool"]);
    assert_eq!(partners(&map, "nested", "common.list"), ["common.pool"]);
}

#[test]
fn row_a_twin_a_nested_list_without_its_address_check_is_reported() {
    let map = map_of(&crank("#[account(mut)]"));
    let missing = missing_relations(&map, "nested");
    assert_eq!(missing.len(), 1, "{missing:?}");
    assert!(missing[0].contains("system.list.account"), "{missing:?}");
    assert!(partners(&map, "nested", "common.list").is_empty());
    assert!(missing_relations(&map, "direct").is_empty());
}

#[test]
fn row_a_twin_a_nested_account_no_check_names_is_unbound() {
    let source = crank("#[account(mut, address = pool.system.list.account)]").replace(
        "pub common: Common<'info>,",
        "pub common: Common<'info>, pub other: UncheckedAccount<'info>,",
    );
    let map = map_of(&source);
    assert!(is_unbound(&map, "nested", "other"));
}

#[test]
fn row_a_an_address_read_from_a_field_is_not_the_key_of_the_account_that_stores_it() {
    let map = map_of(&crank(
        "#[account(mut, address = pool.system.list.account)]",
    ));
    let printed = map.to_string();
    assert!(!printed.contains("list.key() == pool.key()"), "{printed}");
    assert!(!printed.contains("pool.key() == list.key()"), "{printed}");
}

const MARKET: &str =
    "#[account(zero_copy)] pub struct Market { pub oracle_a: MaybeKey, pub oracle_b: MaybeKey }
    pub struct MaybeKey { key: Pubkey }
    pub trait NonZeroKey { fn non_zero_key(&self) -> MaybeKey; }
    impl<T: Key> NonZeroKey for Option<T> {
        fn non_zero_key(&self) -> MaybeKey { self.as_ref().map(|this| this.key()).into() } }";

fn oracles(constraint_a: &str, constraint_b: &str) -> String {
    let fields = format!(
        "#[account(mut, {constraint_a} {constraint_b})] pub market: AccountLoader<'info, Market>,
         pub oracle_a: Option<UncheckedAccount<'info>>,
         pub oracle_b: Option<UncheckedAccount<'info>>,
         pub signer: Signer<'info>,"
    );
    format!("{}{MARKET}", anchor_go("", &fields))
}

const ORACLE_A: &str = "constraint = market.load()?.oracle_a == oracle_a.non_zero_key(),";
const ORACLE_B: &str = "constraint = market.load()?.oracle_b == oracle_b.non_zero_key(),";

#[test]
fn row_b_an_oracle_checked_through_a_trait_method_is_bound_to_the_market() {
    let map = map_of(&oracles(ORACLE_A, ORACLE_B));
    for oracle in ["oracle_a", "oracle_b"] {
        assert!(!is_unbound(&map, "go", oracle), "{oracle}");
        assert_eq!(partners(&map, "go", oracle), ["market"], "{oracle}");
    }
}

#[test]
fn row_b_twin_the_oracle_without_the_constraint_stays_unbound() {
    let map = map_of(&oracles(ORACLE_A, ""));
    assert!(!is_unbound(&map, "go", "oracle_a"));
    assert!(is_unbound(&map, "go", "oracle_b"));
    assert!(partners(&map, "go", "oracle_b").is_empty());
}

#[test]
fn row_c_an_account_whose_type_fixes_its_address_is_not_unbound() {
    let map = map_of(&anchor_go(
        "",
        "pub system_program: Program<'info, System>,
         pub token_program: Interface<'info, TokenInterface>,
         pub other_interface: Interface<'info, Swappers>,
         pub payer: SystemAccount<'info>,",
    ));
    for name in [
        "system_program",
        "token_program",
        "other_interface",
        "payer",
    ] {
        assert!(!is_unbound(&map, "go", name), "{name}");
    }
}

#[test]
fn row_c_twin_an_unchecked_program_account_is_unbound() {
    let map = map_of(&anchor_go(
        "",
        "/// CHECK: none
         pub some_program: UncheckedAccount<'info>, pub other: AccountInfo<'info>,",
    ));
    assert!(is_unbound(&map, "go", "some_program"));
    assert!(is_unbound(&map, "go", "other"));
}

fn nested_helper(check: &str) -> String {
    anchor(
        "pub fn initialize(ctx: Context<Initialize>) -> Result<()> { ctx.accounts.process() }",
        &[
            accounts(
                "Initialize",
                "#[account(zero)] pub state: Account<'info, Vault>, pub liq_pool: LiqPoolInitialize<'info>,",
            ),
            accounts(
                "LiqPoolInitialize",
                "/// CHECK: in code
                 pub sol_leg_pda: UncheckedAccount<'info>, /// CHECK: in code
                 pub lp_mint: UncheckedAccount<'info>,",
            ),
            format!(
                "impl<'info> Initialize<'info> {{ pub fn process(&mut self) -> Result<()> {{
                     LiqPoolInitialize::check_sol_leg(self)?; self.state.total = 0; Ok(()) }} }}
                 impl<'info> LiqPoolInitialize<'info> {{
                     pub fn check_sol_leg(parent: &Initialize) -> Result<()> {{ {check} Ok(()) }} }}
                 pub struct LiqPool;
                 impl LiqPool {{ pub fn find_sol_leg_address(state: &Pubkey) -> (Pubkey, u8) {{
                     Pubkey::find_program_address(&[&state.to_bytes()[..32], b\"liq_sol\"], &ID) }} }}"
            ),
        ]
        .concat(),
    )
}

#[test]
fn row_d_a_helper_that_takes_the_parent_accounts_checks_the_nested_account() {
    let map = map_of(&nested_helper(
        "let (address, _bump) = LiqPool::find_sol_leg_address(&parent.state.key());
         require_keys_eq!(parent.liq_pool.sol_leg_pda.key(), address);",
    ));
    assert!(!is_unbound(&map, "initialize", "liq_pool.sol_leg_pda"));
    assert_eq!(
        partners(&map, "initialize", "liq_pool.sol_leg_pda"),
        ["state"]
    );
    assert!(is_unbound(&map, "initialize", "liq_pool.lp_mint"));
}

#[test]
fn row_d_twin_a_helper_that_only_computes_the_address_checks_nothing() {
    let map = map_of(&nested_helper(
        "let (_address, _bump) = LiqPool::find_sol_leg_address(&parent.state.key());",
    ));
    assert!(is_unbound(&map, "initialize", "liq_pool.sol_leg_pda"));
}

fn validator_system(check: &str) -> String {
    anchor(
        "pub fn stake_reserve(ctx: Context<StakeReserve>, index: u32) -> Result<()> { ctx.accounts.process(index) }",
        &[
            accounts(
                "StakeReserve",
                "#[account(mut)] pub state: Account<'info, Pool>,
                 #[account(mut, address = state.system.list_account)] pub validator_list: Account<'info, List>,
                 /// CHECK: in code
                 #[account(mut)] pub validator_vote: UncheckedAccount<'info>,",
            ),
            format!(
                "impl<'info> StakeReserve<'info> {{ pub fn process(&mut self, index: u32) -> Result<()> {{
                     let record = self.state.system.get_checked(
                         &self.validator_list.to_account_info().data.as_ref().borrow(), index, self.validator_vote.key)?;
                     self.state.total = record.score; Ok(()) }} }}
                 impl System {{
                     pub fn get(&self, data: &[u8], index: u32) -> Result<Record> {{ self.list.get(data, index) }}
                     pub fn get_checked(&self, data: &[u8], index: u32, received: &Pubkey) -> Result<Record> {{
                         let record = self.get(data, index)?;
                         {check}
                         Ok(record) }} }}
                 impl Inner {{ pub fn get<I: AnchorDeserialize>(&self, data: &[u8], index: u32) -> Result<I> {{
                     let start = 8 + index as usize * 32;
                     I::deserialize(&mut &data[start..(start + 32)]).map_err(|err| err.into()) }} }}
                 #[account] pub struct Pool {{ pub system: System, pub total: u64 }}
                 pub struct System {{ pub list: Inner, pub list_account: Pubkey }}
                 pub struct Inner {{ pub count: u32 }}
                 pub struct Record {{ pub validator_account: Pubkey, pub score: u64 }}
                 #[account] pub struct List {{ pub count: u64 }}"
            ),
        ]
        .concat(),
    )
}

#[test]
fn row_e_a_key_checked_inside_a_state_getter_is_not_unbound() {
    let map = map_of(&validator_system(
        "require_keys_eq!(record.validator_account, *received);",
    ));
    assert!(!is_unbound(&map, "stake_reserve", "validator_vote"));
    assert_eq!(
        partners(&map, "stake_reserve", "validator_vote"),
        ["validator_list"]
    );
}

#[test]
fn row_e_twin_the_getter_without_the_comparison_leaves_the_account_unbound() {
    let map = map_of(&validator_system(""));
    assert!(is_unbound(&map, "stake_reserve", "validator_vote"));
}

const MOVE_LAMPORTS: &str = "**ctx.accounts.authority.try_borrow_mut_lamports()? -= 1;
     **ctx.accounts.to.try_borrow_mut_lamports()? += 1;";

#[test]
fn row_f_a_signature_required_in_the_body_counts_as_a_signer() {
    let map = map_of(&anchor_go(
        &format!(
            "if !ctx.accounts.authority.is_signer {{ return Err(ProgramError::MissingRequiredSignature.into()); }}
             {MOVE_LAMPORTS}"
        ),
        "#[account(mut)] pub authority: AccountInfo<'info>, #[account(mut)] pub to: AccountInfo<'info>,",
    ));
    assert_eq!(account(&map, "go", "authority")["signer"], true);
    assert!(!is_unbound(&map, "go", "authority"));
    assert!(is_unbound(&map, "go", "to"));
    assert!(!claims_no_signer(&map, "go"));
}

#[test]
fn row_f_twin_a_signature_that_is_only_logged_is_no_signer_check() {
    let map = map_of(&anchor_go(
        &format!("msg!(\"signed: {{}}\", ctx.accounts.authority.is_signer); {MOVE_LAMPORTS}"),
        "#[account(mut)] pub authority: AccountInfo<'info>, #[account(mut)] pub to: AccountInfo<'info>,",
    ));
    assert_eq!(account(&map, "go", "authority")["signer"], false);
    assert!(is_unbound(&map, "go", "authority"));
    assert!(claims_no_signer(&map, "go"));
}

#[test]
fn row_g_a_constraint_on_the_token_owner_binds_both_accounts() {
    let map = map_of(&anchor_go(
        "",
        "#[account(constraint = authority.key == &token.owner)] pub token: Account<'info, TokenAccount>,
         pub authority: Signer<'info>,",
    ));
    assert_eq!(partners(&map, "go", "token"), ["authority"]);
    assert_eq!(partners(&map, "go", "authority"), ["token"]);
}

#[test]
fn row_g_a_check_on_unpacked_account_data_binds_the_account_it_came_from() {
    let map = map_of(&anchor_go(
        "let token = SplTokenAccount::unpack(&ctx.accounts.token.data.borrow())?;
         if ctx.accounts.authority.key != &token.owner { return Err(ProgramError::InvalidAccountData.into()); }",
        "pub token: AccountInfo<'info>, pub authority: Signer<'info>,",
    ));
    assert_eq!(partners(&map, "go", "token"), ["authority"]);
    assert!(!is_unbound(&map, "go", "token"));
}

#[test]
fn row_g_twin_the_program_owner_of_a_raw_account_is_not_the_token_authority() {
    let map = map_of(&anchor_go(
        "if ctx.accounts.token.owner != &spl_token::ID { return Err(ProgramError::InvalidAccountData.into()); }",
        "pub token: AccountInfo<'info>, pub authority: Signer<'info>,",
    ));
    assert!(bound_to(&map, "go", "token").is_empty());
    assert!(bound_to(&map, "go", "authority").is_empty());
}

#[test]
fn row_g_twin_a_token_account_with_no_owner_constraint_is_bound_to_nothing() {
    let map = map_of(&anchor_go(
        "",
        "pub token: Account<'info, TokenAccount>, pub authority: Signer<'info>,",
    ));
    assert!(partners(&map, "go", "token").is_empty());
}

fn two_mints(second_attribute: &str, second_mint: &str) -> String {
    anchor(
        "pub fn stake(ctx: Context<Stake>) -> Result<()> { ctx.accounts.pool.total = 1; Ok(()) }
         pub fn add(ctx: Context<Add>) -> Result<()> { ctx.accounts.pool.total = 2; Ok(()) }",
        &[
            accounts(
                "Stake",
                "#[account(mut)] pub pool: Account<'info, Pool>,
                 #[account(mut, token::mint = pool.share_mint)] pub mint_to: Account<'info, TokenAccount>,",
            ),
            accounts(
                "Add",
                &format!(
                    "#[account(mut)] pub pool: Account<'info, Pool>,
                     #[account(mut{second_attribute}{second_mint})] pub mint_to: Account<'info, TokenAccount>,"
                ),
            ),
            "#[account] pub struct Pool { pub share_mint: Pubkey, pub lp_mint: Pubkey, pub total: u64 }"
                .to_string(),
        ]
        .concat(),
    )
}

#[test]
fn an_account_tied_to_another_field_of_the_same_state_is_not_missing_the_first_field() {
    let map = map_of(&two_mints(", token::mint = ", "pool.lp_mint"));
    assert_eq!(missing_relations(&map, "add"), Vec::<String>::new());
    assert_eq!(missing_relations(&map, "stake"), Vec::<String>::new());
}

#[test]
fn twin_an_account_tied_to_no_field_of_the_state_is_missing_the_relation() {
    let map = map_of(&two_mints("", ""));
    assert_eq!(
        missing_relations(&map, "add"),
        ["share_mint == mint_to.mint"]
    );
}

fn registry(list_attribute: &str) -> String {
    anchor(
        "pub fn open(ctx: Context<Open>) -> Result<()> { ctx.accounts.registry.total = 1; Ok(()) }
         pub fn close(ctx: Context<Close>) -> Result<()> { ctx.accounts.registry.total = 2; Ok(()) }",
        &[
            accounts(
                "Open",
                &format!(
                    "#[account(mut)] pub payer: Signer<'info>,
                     #[account(mut)] pub registry: Account<'info, Registry>,
                     #[account({list_attribute})] pub list: Account<'info, List>,
                     pub system_program: Program<'info, System>,"
                ),
            ),
            accounts(
                "Close",
                "#[account(mut, has_one = list)] pub registry: Account<'info, Registry>,
                 #[account(mut)] pub list: Account<'info, List>,",
            ),
            "#[account] pub struct Registry { pub list: Pubkey, pub total: u64 }
             #[account] pub struct List { pub count: u64 }"
                .to_string(),
        ]
        .concat(),
    )
}

#[test]
fn an_account_created_by_the_instruction_cannot_be_missing_a_stored_relation() {
    let map = map_of(&registry("init, payer = payer, space = 16"));
    assert_eq!(missing_relations(&map, "open"), Vec::<String>::new());
}

#[test]
fn twin_an_account_that_already_exists_is_missing_the_stored_relation() {
    let map = map_of(&registry("mut"));
    assert_eq!(missing_relations(&map, "open"), ["list == list.key()"]);
}

fn conditions(body: &str) -> Vec<String> {
    let map = map_of(&anchor_go(body, VAULT_AND_AUTHORITY));
    let mut out: Vec<String> = account(&map, "go", "vault")["bound_to"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            b["enforcement"]["condition"]
                .as_str()
                .unwrap_or("always")
                .to_string()
        })
        .collect();
    out.dedup();
    out
}

const CHECK_KEYS: &str =
    "require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());";

#[test]
fn a_check_after_an_early_success_is_said_to_run_on_every_other_path() {
    let body = format!(
        "if amount == 0 {{ return Ok(()); }}
         {CHECK_KEYS}
         if ctx.accounts.vault.total == 5 {{ return Ok(()); }}
         ctx.accounts.vault.total = 1;"
    );
    assert_eq!(conditions(&body), ["amount != 0"]);
}

#[test]
fn a_check_inside_two_conditions_names_both() {
    let body = format!("if amount == 1 {{ if ctx.accounts.vault.total == 5 {{ {CHECK_KEYS} }} }}");
    assert_eq!(conditions(&body), ["amount == 1 && vault.total == 5"]);
}

#[test]
fn a_check_on_two_of_three_paths_names_both_paths() {
    let body = format!(
        "if amount == 1 {{ {CHECK_KEYS} }} else if amount == 2 {{ {CHECK_KEYS} }} else {{ msg!(\"no\"); }}"
    );
    assert_eq!(conditions(&body), ["amount == 1 || amount == 2"]);
}

fn admin_and(user: &str, cpi: &str) -> String {
    anchor(
        &format!(
            "pub fn pause(ctx: Context<Pause>) -> Result<()> {{ ctx.accounts.vault.total = 1; Ok(()) }}
             pub fn pay_in(ctx: Context<PayIn>) -> Result<()> {{ ctx.accounts.vault.total = 2; {cpi} Ok(()) }}"
        ),
        &[
            accounts(
                "Pause",
                "#[account(mut, has_one = authority)] pub vault: Account<'info, Vault>,
                 pub authority: Signer<'info>,",
            ),
            accounts("PayIn", user),
        ]
        .concat(),
    )
}

const PAYER: &str = "#[account(mut)] pub vault: Account<'info, Vault>, pub user: Signer<'info>,
    #[account(mut)] pub from: Account<'info, TokenAccount>,
    #[account(mut)] pub to: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,";
const PAYS: &str = "token::transfer(CpiContext::new(ctx.accounts.token_program.to_account_info(),
    Transfer { from: ctx.accounts.from.to_account_info(), to: ctx.accounts.to.to_account_info(),
    authority: ctx.accounts.user.to_account_info() }), 1)?;";

#[test]
fn a_user_who_signs_for_their_own_payment_is_not_a_missing_authority() {
    let map = map_of(&admin_and(PAYER, PAYS));
    assert_eq!(missing_relations(&map, "pay_in"), Vec::<String>::new());
}

#[test]
fn twin_a_signer_with_no_role_may_be_the_unchecked_authority() {
    let map = map_of(&admin_and(PAYER, ""));
    assert_eq!(
        missing_relations(&map, "pay_in"),
        ["authority == authority.key()"]
    );
}

#[test]
fn twin_an_unchecked_account_with_the_name_of_the_authority_is_still_reported() {
    let map = map_of(&admin_and(
        &PAYER.replace("user:", "authority:"),
        &PAYS.replace("accounts.user", "accounts.authority"),
    ));
    assert_eq!(
        missing_relations(&map, "pay_in"),
        ["authority == authority.key()"]
    );
}

const ADMIN_OR_OWNER_BY_FLAG: &str = "let mut only_admin = false;
     for i in 0..8 { if amount & (1 << i) != 0 { only_admin = true; } }
     if only_admin {
         require!(ctx.accounts.vault.admin == ctx.accounts.authority.key(), ErrorCode::X);
     } else {
         require!(ctx.accounts.vault.admin == ctx.accounts.authority.key()
             || ctx.accounts.vault.owner == ctx.accounts.authority.key(), ErrorCode::X);
     }
     ctx.accounts.vault.total = 1;";

#[test]
fn a_condition_on_a_flag_set_in_a_loop_names_the_flag() {
    let body = format!(
        "let mut only_admin = false;
         for i in 0..8 {{ if amount & (1 << i) != 0 {{ only_admin = true; }} }}
         if only_admin {{ {CHECK_KEYS} }}"
    );
    assert_eq!(conditions(&body), ["only_admin"]);
}

#[test]
fn a_check_that_is_one_of_two_on_every_path_names_each_side_once() {
    let map = map_of(&anchor_go(ADMIN_OR_OWNER_BY_FLAG, VAULT_AND_AUTHORITY));
    let always: Vec<&str> = account(&map, "go", "vault")["guards"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| g["enforcement"]["state"] == "always")
        .map(|g| g["detail"].as_str().unwrap())
        .collect();
    assert_eq!(
        always,
        ["vault.admin == authority.key() || vault.owner == authority.key()"]
    );
}

fn vault_and_destination(destination: &str) -> String {
    anchor(
        "pub fn pay(ctx: Context<Pay>) -> Result<()> { Ok(()) }
         pub fn collect(ctx: Context<Collect>) -> Result<()> { Ok(()) }",
        &(accounts(
            "Pay",
            "#[account(mut, constraint = pool_tokens.owner == pool_signer.key())]
             pub pool_tokens: InterfaceAccount<'info, TokenLayout>,
             pub pool_signer: Signer<'info>,",
        ) + &accounts(
            "Collect",
            &format!(
                "#[account(mut)] pub {destination}: InterfaceAccount<'info, TokenLayout>,
                 pub pool_signer: Signer<'info>,"
            ),
        )),
    )
}

#[test]
fn accounts_of_a_shared_layout_with_different_roles_do_not_disagree() {
    let map = map_of(&vault_and_destination("user_tokens"));
    assert_eq!(map["disagreements"].as_array().unwrap().len(), 0, "{map}");
}

#[test]
fn twin_accounts_of_a_shared_layout_with_the_same_role_do_disagree() {
    let map = map_of(&vault_and_destination("pool_tokens"));
    assert_eq!(
        missing_relations(&map, "collect"),
        ["owner == pool_signer.key()"]
    );
}

#[test]
fn the_summary_does_not_call_a_check_on_some_paths_missing() {
    let go = |name: &str, body: &str| {
        format!(
            "pub fn {name}(ctx: Context<Go>, amount: u64) -> Result<()> {{ {body} ctx.accounts.vault.total = 1; Ok(()) }}\n"
        )
    };
    let source = anchor(
        &(go("one", CHECK_KEYS)
            + &go("two", CHECK_KEYS)
            + &go("three", &format!("if amount > 5 {{ {CHECK_KEYS} }}"))
            + &go("four", "")),
        &accounts("Go", VAULT_AND_AUTHORITY),
    );
    let summary = summary_of(&source);
    let line = summary
        .lines()
        .find(|l| l.contains("always enforced"))
        .unwrap_or_else(|| panic!("{summary}"));
    assert!(
        line.ends_with("always enforced in 2 place(s); not in: four; only on some paths in: three"),
        "{line}"
    );
}

fn vault_with_helper(helper_body: &str) -> String {
    let attribute = "#[account(mut, constraint = allowed(authority.key(), &vault))]
         pub vault: Account<'info, Vault>, pub authority: Signer<'info>,";
    anchor(
        "pub fn go(ctx: Context<Go>) -> Result<()> { Ok(()) }",
        &(accounts("Go", attribute)
            + &format!("pub fn allowed(who: Pubkey, vault: &Vault) -> bool {{ {helper_body} }}\n")),
    )
}

#[test]
fn a_comparison_that_only_picks_a_branch_of_a_helper_binds_nothing() {
    let map = map_of(&vault_with_helper(
        "if vault.authority == who { true } else { vault.total == 0 }",
    ));
    assert_eq!(partners(&map, "go", "vault"), Vec::<String>::new(), "{map}");
}

#[test]
fn twin_a_comparison_a_helper_requires_on_one_branch_binds_on_that_branch() {
    let source = anchor(
        "pub fn go(ctx: Context<Go>) -> Result<()> {
             allowed(ctx.accounts.authority.key(), &ctx.accounts.vault)?; Ok(()) }",
        &(accounts("Go", VAULT_AND_AUTHORITY)
            + "pub fn allowed(who: Pubkey, vault: &Vault) -> Result<()> {
                 if vault.total == 0 { require_keys_eq!(vault.authority, who); } Ok(()) }\n"),
    );
    let map = map_of(&source);
    let bound = &account(&map, "go", "vault")["bound_to"][0];
    assert_eq!(bound["account"], "authority");
    assert_eq!(bound["enforcement"]["condition"], "vault.total == 0");
}

#[test]
fn a_relation_is_named_after_the_partner_most_instructions_use() {
    let go = |name: &str| {
        format!(
            "pub fn {name}(ctx: Context<{name}>) -> Result<()> {{ ctx.accounts.vault.total = 1; Ok(()) }}\n"
        )
    };
    let with = |name: &str, attribute: &str, signer: &str| {
        accounts(
            name,
            &format!(
                "#[account(mut{attribute})] pub vault: Account<'info, Vault>, pub {signer}: Signer<'info>,"
            ),
        )
    };
    let owner_is = |signer: &str| format!(", constraint = vault.owner == {signer}.key()");
    let map = map_of(&anchor(
        &["A", "B", "C", "D"].map(go).concat(),
        &(with("A", &owner_is("old_owner"), "old_owner")
            + &with("B", &owner_is("owner"), "owner")
            + &with("C", &owner_is("owner"), "owner")
            + &with("D", "", "owner")),
    ));
    let rule = &map["disagreements"][0];
    assert_eq!(rule["relation"], "owner == owner.key()");
    assert_eq!(rule["enforced_in"][0]["partner"], "old_owner");
    assert!(rule["enforced_in"][1].get("partner").is_none(), "{rule}");
}
