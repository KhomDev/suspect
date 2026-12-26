# R8 Blind Human-Auditor Calibration Packet (25 Cells)

- Tool commit: `55c4695d259bbe31f9695b6396b9a6a4377aad34`
- Sampling seed: `2026122625` (stratified across Anchor + Native and all 5 claim types)
- Purpose: Independent human security-auditor calibration against AI readers (Amendment 11 section 3).
- Blinding: This packet contains `suspect`'s emitted map claims and the corresponding Rust source excerpts ONLY. No AI verdicts, reader labels, or root causes are included.

## Scoring Rubric

For each cell (`calibration_index` 0..24), inspect the claim against the full Rust source at the pinned commit and record one verdict in `eval/r8/human_calibration_sheet.jsonl`:

- `correct`: The claim accurately reflects the program's source code (account mutability/signer/constraints/guards/bindings for `binding`; genuinely no cross-account binding for `unbound`; both enforced and missing writer sides accurate for `disagreement`; instruction mutates/sinks state with no signer check for `no_signer`; call/receiver genuinely unresolved or ambiguous for `unknown`).
- `incorrect`: The claim makes a factually false statement (wrong mutability/signer, misattributed constraint, fabricated line span, missed helper PDA check on an `unbound` account, or misnamed stdlib/trait method on an `unknown`).
- `ambiguous`: The claim is syntactically true or defensible, but semantic equivalence (e.g., indirect signer seeds, `has_one` + stored seed, or conditional branch equality/inequality) makes a binary judgment unclear.

For any non-`correct` verdict, set `root_cause` to one of: `frontend_gap`, `rendering`, `source_ambiguous`, `other`, and cite exact `file:line` evidence in `notes`.

## Stratification Summary

| Claim Type | Total | Anchor | Native |
|---|---:|---:|---:|
| `binding` | 6 | 4 | 2 |
| `unbound` | 5 | 3 | 2 |
| `disagreement` | 5 | 5 | 0 |
| `no_signer` | 4 | 2 | 2 |
| `unknown` | 5 | 5 | 0 |

---

### Cell 00 — `binding` | `clockwork` (anchor)

- **Cell ID:** `701550ed862250d0`
- **Repo:** `github.com/open-clockwork/clockwork` @ `84f200aa089a`
- **Instruction:** `delegation_create` (`programs/network/src/lib.rs:32-34`)
- **Account:** `delegation_tokens`
- **Reported Span:** `programs/network/src/instructions/delegation_create.rs:38`

**Claim under audit:**
```text
delegation_tokens TokenAccount (owner spl_token|spl_token_2022) writable [programs/network/src/instructions/delegation_create.rs:38]
constraint: init [programs/network/src/instructions/delegation_create.rs:38] at attribute
constraint: payer = authority [programs/network/src/instructions/delegation_create.rs:38] at attribute
constraint: associated_token::authority = delegation [programs/network/src/instructions/delegation_create.rs:38] at attribute
constraint: associated_token::mint = mint [programs/network/src/instructions/delegation_create.rs:38] at attribute
bound to: delegation (token authority); mint (token mint)
```

**Source Excerpt (`programs/network/src/instructions/delegation_create.rs:32-52`):**
```rust
  32 |         bump,
  33 |         payer = authority,
  34 |         space = 8 + size_of::<Delegation>(),
  35 |     )]
  36 |     pub delegation: Account<'info, Delegation>,
  37 | 
  38 |     #[account(
  39 |         init,
  40 |         payer = authority,
  41 |         associated_token::authority = delegation,
  42 |         associated_token::mint = mint,
  43 |     )]
  44 |     pub delegation_tokens: Account<'info, TokenAccount>,
  45 | 
  46 |     #[account(address = config.mint)]
  47 |     pub mint: Account<'info, Mint>,
  48 | 
  49 |     #[account(address = sysvar::rent::ID)]
  50 |     pub rent: Sysvar<'info, Rent>,
  51 | 
  52 |     #[account(address = system_program::ID)]
```

---

### Cell 01 — `binding` | `clockwork` (anchor)

- **Cell ID:** `88289f06479f6ef5`
- **Repo:** `github.com/open-clockwork/clockwork` @ `84f200aa089a`
- **Instruction:** `thread_withdraw` (`programs/thread/src/lib.rs:95-97`)
- **Account:** `authority`
- **Reported Span:** `programs/thread/src/instructions/thread_withdraw.rs:10`

**Claim under audit:**
```text
authority Signer read-only, signer [programs/thread/src/instructions/thread_withdraw.rs:10]
bound to: thread (field equality, declared on thread)
```

**Source Excerpt (`programs/thread/src/instructions/thread_withdraw.rs:4-24`):**
```rust
   4 | };
   5 | 
   6 | /// Accounts required by the `thread_withdraw` instruction.
   7 | #[derive(Accounts)]
   8 | #[instruction(amount: u64)]
   9 | pub struct ThreadWithdraw<'info> {
  10 |     /// The authority (owner) of the thread.
  11 |     #[account()]
  12 |     pub authority: Signer<'info>,
  13 | 
  14 |     /// The account to withdraw lamports to.
  15 |     #[account(mut)]
  16 |     pub pay_to: SystemAccount<'info>,
  17 | 
  18 |     /// The thread to be.
  19 |     #[account(
  20 |         mut,
  21 |         seeds = [
  22 |             SEED_THREAD,
  23 |             thread.authority.as_ref(),
  24 |             thread.id.as_slice(),
```

---

### Cell 02 — `binding` | `perpetuals` (anchor)

- **Cell ID:** `c70785232e16878a`
- **Repo:** `github.com/solana-labs/perpetuals` @ `ebfb4972ea5d`
- **Instruction:** `get_remove_liquidity_amount_and_fee` (`programs/perpetuals/src/lib.rs:175-180`)
- **Account:** `pool`
- **Reported Span:** `programs/perpetuals/src/instructions/get_remove_liquidity_amount_and_fee.rs:26`

**Claim under audit:**
```text
pool Account<Pool> read-only [programs/perpetuals/src/instructions/get_remove_liquidity_amount_and_fee.rs:26]
constraint: seeds = [b"pool", pool . name . as_bytes ()], bump = <expr> [programs/perpetuals/src/instructions/get_remove_liquidity_amount_and_fee.rs:26] at attribute
bound to: custody (PDA seeds, declared on custody); lp_token_mint (PDA seeds, declared on lp_token_mint)
```

**Source Excerpt (`programs/perpetuals/src/instructions/get_remove_liquidity_amount_and_fee.rs:20-40`):**
```rust
  20 |     #[account(
  21 |         seeds = [b"perpetuals"],
  22 |         bump = perpetuals.perpetuals_bump
  23 |     )]
  24 |     pub perpetuals: Box<Account<'info, Perpetuals>>,
  25 | 
  26 |     #[account(
  27 |         seeds = [b"pool",
  28 |                  pool.name.as_bytes()],
  29 |         bump = pool.bump
  30 |     )]
  31 |     pub pool: Box<Account<'info, Pool>>,
  32 | 
  33 |     #[account(
  34 |         seeds = [b"custody",
  35 |                  pool.key().as_ref(),
  36 |                  custody.mint.as_ref()],
  37 |         bump = custody.bump
  38 |     )]
  39 |     pub custody: Box<Account<'info, Custody>>,
  40 | 
```

---

### Cell 03 — `binding` | `squads-mpl` (anchor)

- **Cell ID:** `3ca08e24ac1caaa0`
- **Repo:** `github.com/Squads-Protocol/squads-mpl` @ `3440b7435bd3`
- **Instruction:** `close_managed_program_account` (`programs/program-manager/src/lib.rs:65-67`)
- **Account:** `authority`
- **Reported Span:** `programs/program-manager/src/lib.rs:360`

**Claim under audit:**
```text
authority Signer writable, signer [programs/program-manager/src/lib.rs:360]
constraint: mut [programs/program-manager/src/lib.rs:360] at attribute
constraint: seeds::program = squads_mpl :: ID [programs/program-manager/src/lib.rs:360] at attribute
constraint: seeds = [b"squad", multisig . key () . as_ref (), & transaction . authority_index . to_le_bytes (), b"authority"], bump = <expr> [programs/program-manager/src/lib.rs:360] at attribute
bound to: multisig (PDA seeds)
```

**Source Excerpt (`programs/program-manager/src/lib.rs:354-374`):**
```rust
 354 |         ],
 355 |         bump = transaction.bump,
 356 |         seeds::program = squads_mpl::ID,
 357 |     )]
 358 |     pub transaction: Account<'info, MsTransaction>,
 359 | 
 360 |     #[account(
 361 |         mut,
 362 |         seeds = [
 363 |             b"squad",
 364 |             multisig.key().as_ref(),
 365 |             &transaction.authority_index.to_le_bytes(),
 366 |             b"authority"
 367 |         ],
 368 |         bump = transaction.authority_bump,
 369 |         seeds::program = squads_mpl::ID,
 370 |     )]
 371 |     pub authority: Signer<'info>,
 372 | }
 373 | 
 374 | #[derive(Accounts)]
```

---

### Cell 04 — `binding` | `token-vesting` (native)

- **Cell ID:** `ce3098fec13c5d8a`
- **Repo:** `github.com/Bonfida/token-vesting` @ `6234f9822919`
- **Instruction:** `Unlock` (`program/src/processor.rs:336-339`)
- **Account:** `vesting_account`
- **Reported Span:** `program/src/processor.rs:194`

**Claim under audit:**
```text
vesting_account AccountInfo writable [program/src/processor.rs:194]
constraint: address = vesting_account_key != * vesting_account . key [program/src/processor.rs:199] at helper
constraint: mut [program/src/processor.rs:194] at helper
guard: vesting_account_key != *vesting_account.key [program/src/processor.rs:199] at helper
guard: vesting_account.writable [program/src/processor.rs:0] at handler
bound to: nothing
```

**Source Excerpt (`program/src/processor.rs:188-208`):**
```rust
 188 |         seeds: [u8; 32],
 189 |     ) -> ProgramResult {
 190 |         let accounts_iter = &mut _accounts.iter();
 191 | 
 192 |         let spl_token_account = next_account_info(accounts_iter)?;
 193 |         let clock_sysvar_account = next_account_info(accounts_iter)?;
 194 |         let vesting_account = next_account_info(accounts_iter)?;
 195 |         let vesting_token_account = next_account_info(accounts_iter)?;
 196 |         let destination_token_account = next_account_info(accounts_iter)?;
 197 | 
 198 |         let vesting_account_key = Pubkey::create_program_address(&[&seeds], program_id)?;
 199 |         if vesting_account_key != *vesting_account.key {
 200 |             msg!("Invalid vesting account key");
 201 |             return Err(ProgramError::InvalidArgument);
 202 |         }
 203 | 
 204 |         if spl_token_account.key != &spl_token::id() {
 205 |             msg!("The provided spl token program account is invalid");
 206 |             return Err(ProgramError::InvalidArgument)
 207 |         }
 208 | 
```

---

### Cell 05 — `binding` | `token-vesting` (native)

- **Cell ID:** `dcae8d3b18da071f`
- **Repo:** `github.com/Bonfida/token-vesting` @ `6234f9822919`
- **Instruction:** `Create` (`program/src/processor.rs:344-359`)
- **Account:** `source_token_account_owner`
- **Reported Span:** `program/src/processor.rs:85`

**Claim under audit:**
```text
source_token_account_owner AccountInfo read-only, signer [program/src/processor.rs:85]
constraint: signer [program/src/processor.rs:94-97] at helper
guard: source_token_account_owner.is_signer [program/src/processor.rs:94-97] at helper
bound to: nothing
```

**Source Excerpt (`program/src/processor.rs:79-99`):**
```rust
  79 |     ) -> ProgramResult {
  80 |         let accounts_iter = &mut accounts.iter();
  81 | 
  82 |         let spl_token_account = next_account_info(accounts_iter)?;
  83 |         let vesting_account = next_account_info(accounts_iter)?;
  84 |         let vesting_token_account = next_account_info(accounts_iter)?;
  85 |         let source_token_account_owner = next_account_info(accounts_iter)?;
  86 |         let source_token_account = next_account_info(accounts_iter)?;
  87 | 
  88 |         let vesting_account_key = Pubkey::create_program_address(&[&seeds], program_id)?;
  89 |         if vesting_account_key != *vesting_account.key {
  90 |             msg!("Provided vesting account is invalid");
  91 |             return Err(ProgramError::InvalidArgument);
  92 |         }
  93 | 
  94 |         if !source_token_account_owner.is_signer {
  95 |             msg!("Source token account owner should be a signer.");
  96 |             return Err(ProgramError::InvalidArgument);
  97 |         }
  98 | 
  99 |         if *vesting_account.owner != *program_id {
```

---

### Cell 06 — `unbound` | `quarry` (anchor)

- **Cell ID:** `590319b73e8c748e`
- **Repo:** `github.com/QuarryProtocol/quarry` @ `df6a75aa7fe5`
- **Instruction:** `claim_rewards` (`programs/quarry-merge-mine/src/lib.rs:145-147`)
- **Account:** `claim.unused_miner_vault`
- **Reported Span:** `programs/quarry-mine/src/instructions/claim_rewards.rs:148`

**Claim under audit:**
```text
claim.unused_miner_vault UncheckedAccount read-only [programs/quarry-mine/src/instructions/claim_rewards.rs:148]
accounts with no binding to anything: includes claim.unused_miner_vault
```

**Source Excerpt (`programs/quarry-mine/src/instructions/claim_rewards.rs:142-162`):**
```rust
 142 |     pub miner: Account<'info, Miner>,
 143 | 
 144 |     /// Quarry to claim from.
 145 |     #[account(mut)]
 146 |     pub quarry: Account<'info, Quarry>,
 147 | 
 148 |     /// Placeholder for the miner vault.
 149 |     /// CHECK: OK
 150 |     pub unused_miner_vault: UncheckedAccount<'info>,
 151 | 
 152 |     /// Placeholder for the user's staked token account.
 153 |     /// CHECK: OK
 154 |     pub unused_token_account: UncheckedAccount<'info>,
 155 | 
 156 |     /// Token program
 157 |     pub token_program: Program<'info, Token>,
 158 | 
 159 |     /// Rewarder
 160 |     pub rewarder: Account<'info, Rewarder>,
 161 | }
 162 | 
```

---

### Cell 07 — `unbound` | `quarry` (anchor)

- **Cell ID:** `da1824a92f78efc0`
- **Repo:** `github.com/QuarryProtocol/quarry` @ `df6a75aa7fe5`
- **Instruction:** `new_pool_v2` (`programs/quarry-merge-mine/src/lib.rs:57-59`)
- **Account:** `system_program`
- **Reported Span:** `programs/quarry-merge-mine/src/lib.rs:194`

**Claim under audit:**
```text
system_program Program<System> read-only [programs/quarry-merge-mine/src/lib.rs:194]
accounts with no binding to anything: includes system_program
```

**Source Excerpt (`programs/quarry-merge-mine/src/lib.rs:188-208`):**
```rust
 188 |     #[account(mut)]
 189 |     pub payer: Signer<'info>,
 190 | 
 191 |     /// [Token] program.
 192 |     pub token_program: Program<'info, Token>,
 193 | 
 194 |     /// [System] program.
 195 |     pub system_program: Program<'info, System>,
 196 | 
 197 |     /// [Rent] sysvar.
 198 |     pub rent: Sysvar<'info, Rent>,
 199 | }
 200 | 
 201 | /// [quarry_merge_mine::init_merge_miner] accounts
 202 | #[derive(Accounts)]
 203 | pub struct InitMergeMiner<'info> {
 204 |     /// [MergePool] of the underlying LP token.
 205 |     pub pool: Account<'info, MergePool>,
 206 | 
 207 |     /// Owner of the [MergeMiner].
 208 |     /// CHECK: Ok
```

---

### Cell 08 — `unbound` | `quarry` (anchor)

- **Cell ID:** `fe03c06a27c1f8ee`
- **Repo:** `github.com/QuarryProtocol/quarry` @ `df6a75aa7fe5`
- **Instruction:** `redeem_tokens` (`programs/quarry-redeemer/src/lib.rs:48-75`)
- **Account:** `token_program`
- **Reported Span:** `programs/quarry-redeemer/src/lib.rs:140`

**Claim under audit:**
```text
token_program Program<Token> read-only [programs/quarry-redeemer/src/lib.rs:140]
accounts with no binding to anything: includes token_program
```

**Source Excerpt (`programs/quarry-redeemer/src/lib.rs:134-154`):**
```rust
 134 |     #[account(mut)]
 135 |     pub redemption_vault: Account<'info, TokenAccount>,
 136 |     /// Destination of the IOU tokens.
 137 |     #[account(mut, constraint = redemption_destination.key() != redemption_vault.key())]
 138 |     pub redemption_destination: Account<'info, TokenAccount>,
 139 | 
 140 |     /// The spl_token program corresponding to [Token].
 141 |     pub token_program: Program<'info, Token>,
 142 | }
 143 | 
 144 | // --------------------------------
 145 | // Events
 146 | // --------------------------------
 147 | 
 148 | #[event]
 149 | /// Emitted when tokens are redeemed.
 150 | pub struct RedeemTokensEvent {
 151 |     /// User which redeemed.
 152 |     #[index]
 153 |     pub user: Pubkey,
 154 |     /// IOU
```

---

### Cell 09 — `unbound` | `light-protocol-v1` (native)

- **Cell ID:** `bfb4ed2a543881b8`
- **Repo:** `github.com/Lightprotocol/light-protocol-v1` @ `9230a38975f6`
- **Instruction:** `Ok` (`program/src/lib.rs:133-213`)
- **Account:** `rent_sysvar_info`
- **Reported Span:** `program/src/processor.rs:64`

**Claim under audit:**
```text
rent_sysvar_info AccountInfo read-only [program/src/processor.rs:64]
accounts with no binding to anything: includes rent_sysvar_info
```

**Source Excerpt (`program/src/processor.rs:58-78`):**
```rust
  58 |         let nullifier0_pda = next_account_info(account)?;
  59 |         let nullifier1_pda = next_account_info(account)?;
  60 |         let merkle_tree_pda = next_account_info(account)?;
  61 |         let merkle_tree_pda_token = next_account_info(account)?;
  62 |         let system_program_account = next_account_info(account)?;
  63 |         let token_program_account = next_account_info(account)?;
  64 |         let rent_sysvar_info = next_account_info(account)?;
  65 |         let rent = &Rent::from_account_info(rent_sysvar_info)?;
  66 | 
  67 |         let authority = next_account_info(account)?;
  68 |         let authority_seed = program_id.to_bytes();
  69 |         let (expected_authority_pubkey, authority_bump_seed) =
  70 |             Pubkey::find_program_address(&[&authority_seed], program_id);
  71 | 
  72 |         if expected_authority_pubkey != *authority.key {
  73 |             msg!("Invalid passed-in authority.");
  74 |             return Err(ProgramError::InvalidArgument);
  75 |         }
  76 | 
  77 |         if tmp_storage_pda_data.found_root != 1u8 {
  78 |             msg!("Root was not found. {}", tmp_storage_pda_data.found_root);
```

---

### Cell 10 — `unbound` | `token-vesting` (native)

- **Cell ID:** `9db939e82b7e000b`
- **Repo:** `github.com/Bonfida/token-vesting` @ `6234f9822919`
- **Instruction:** `Unlock` (`program/src/processor.rs:336-339`)
- **Account:** `clock_sysvar_account`
- **Reported Span:** `program/src/processor.rs:193`

**Claim under audit:**
```text
clock_sysvar_account AccountInfo read-only [program/src/processor.rs:193]
accounts with no binding to anything: includes clock_sysvar_account
```

**Source Excerpt (`program/src/processor.rs:187-207`):**
```rust
 187 |         _accounts: &[AccountInfo],
 188 |         seeds: [u8; 32],
 189 |     ) -> ProgramResult {
 190 |         let accounts_iter = &mut _accounts.iter();
 191 | 
 192 |         let spl_token_account = next_account_info(accounts_iter)?;
 193 |         let clock_sysvar_account = next_account_info(accounts_iter)?;
 194 |         let vesting_account = next_account_info(accounts_iter)?;
 195 |         let vesting_token_account = next_account_info(accounts_iter)?;
 196 |         let destination_token_account = next_account_info(accounts_iter)?;
 197 | 
 198 |         let vesting_account_key = Pubkey::create_program_address(&[&seeds], program_id)?;
 199 |         if vesting_account_key != *vesting_account.key {
 200 |             msg!("Invalid vesting account key");
 201 |             return Err(ProgramError::InvalidArgument);
 202 |         }
 203 | 
 204 |         if spl_token_account.key != &spl_token::id() {
 205 |             msg!("The provided spl token program account is invalid");
 206 |             return Err(ProgramError::InvalidArgument)
 207 |         }
```

---

### Cell 11 — `disagreement` | `clockwork` (anchor)

- **Cell ID:** `524f1b3aacaabfdc`
- **Repo:** `github.com/open-clockwork/clockwork` @ `84f200aa089a`

**Claim under audit:**
```text
state type Worker; relation authority == authority.key(); enforced in: worker_claim, worker_update; missing in: delegation_create, distribute_fees_process_frame; your code disagrees with itself here: at least one instruction enforces this relation and at least one writer of the same state type does not. Both sides are listed; this is not a finding.
```

**Referenced Instruction Spans:**
- `delegation_create`: `programs/network/src/lib.rs:32-34`
- `distribute_fees_process_frame`: `programs/network/src/lib.rs:100-104`
- `worker_claim`: `programs/network/src/lib.rs:76-78`
- `worker_update`: `programs/network/src/lib.rs:84-86`

---

### Cell 12 — `disagreement` | `clockwork` (anchor)

- **Cell ID:** `61a64a1f193e3c27`
- **Repo:** `github.com/open-clockwork/clockwork` @ `84f200aa089a`

**Claim under audit:**
```text
state type SnapshotFrame; relation worker == worker.key(); enforced in: distribute_fees_process_entry, distribute_fees_process_frame, pool_rotate; missing in: take_snapshot_create_entry, delete_snapshot_process_frame, delete_snapshot_process_entry; your code disagrees with itself here: at least one instruction enforces this relation and at least one writer of the same state type does not. Both sides are listed; this is not a finding.
```

**Referenced Instruction Spans:**
- `delete_snapshot_process_entry`: `programs/network/src/lib.rs:178-182`
- `delete_snapshot_process_frame`: `programs/network/src/lib.rs:172-176`
- `distribute_fees_process_entry`: `programs/network/src/lib.rs:94-98`
- `distribute_fees_process_frame`: `programs/network/src/lib.rs:100-104`
- `pool_rotate`: `programs/network/src/lib.rs:56-58`
- `take_snapshot_create_entry`: `programs/network/src/lib.rs:136-140`

---

### Cell 13 — `disagreement` | `quarry` (anchor)

- **Cell ID:** `1a31d7743054ab1c`
- **Repo:** `github.com/QuarryProtocol/quarry` @ `df6a75aa7fe5`

**Claim under audit:**
```text
state type Rewarder; relation claim_fee_token_account == claim_fee_token_account.key(); enforced in: extract_fees; missing in: set_pause_authority, pause, unpause, transfer_authority, accept_authority, set_annual_rewards, create_quarry, create_quarry_v2, set_rewards_share, create_operator, create_operator_v2, delegate_set_annual_rewards, delegate_create_quarry, delegate_create_quarry_v2, delegate_set_rewards_share, delegate_set_famine; your code disagrees with itself here: at least one instruction enforces this relation and at least one writer of the same state type does not. Both sides are listed; this is not a finding.
```

**Referenced Instruction Spans:**
- `accept_authority`: `programs/quarry-mine/src/lib.rs:120-126`
- `create_operator`: `programs/quarry-operator/src/lib.rs:39-41`
- `create_operator_v2`: `programs/quarry-operator/src/lib.rs:47-49`
- `create_quarry`: `programs/quarry-mine/src/lib.rs:157-159`
- `create_quarry_v2`: `programs/quarry-mine/src/lib.rs:166-168`
- `delegate_create_quarry`: `programs/quarry-operator/src/lib.rs:113-115`
- `delegate_create_quarry_v2`: `programs/quarry-operator/src/lib.rs:119-121`
- `delegate_set_annual_rewards`: `programs/quarry-operator/src/lib.rs:89-109`
- `delegate_set_famine`: `programs/quarry-operator/src/lib.rs:150-168`
- `delegate_set_rewards_share`: `programs/quarry-operator/src/lib.rs:125-146`
- `extract_fees`: `programs/quarry-mine/src/lib.rs:366-385`
- `pause`: `programs/quarry-mine/src/lib.rs:93-97`
- `set_annual_rewards`: `programs/quarry-mine/src/lib.rs:130-147`
- `set_pause_authority`: `programs/quarry-mine/src/lib.rs:85-89`
- `set_rewards_share`: `programs/quarry-mine/src/lib.rs:172-192`
- `transfer_authority`: `programs/quarry-mine/src/lib.rs:109-116`
- `unpause`: `programs/quarry-mine/src/lib.rs:101-105`

---

### Cell 14 — `disagreement` | `quarry` (anchor)

- **Cell ID:** `21afab48daa4073e`
- **Repo:** `github.com/QuarryProtocol/quarry` @ `df6a75aa7fe5`

**Claim under audit:**
```text
state type Miner; relation seeds include authority.key(); enforced in: create_miner, create_miner_v2; missing in: stake_primary_miner, stake_replica_miner, unstake_primary_miner, unstake_all_replica_miner, claim_rewards, claim_rewards, claim_rewards_v2, stake_tokens, withdraw_tokens; your code disagrees with itself here: at least one instruction enforces this relation and at least one writer of the same state type does not. Both sides are listed; this is not a finding.
```

**Referenced Instruction Spans:**
- `claim_rewards`: `programs/quarry-merge-mine/src/lib.rs:145-147`, `programs/quarry-mine/src/lib.rs:249-251`
- `claim_rewards_v2`: `programs/quarry-mine/src/lib.rs:257-259`
- `create_miner`: `programs/quarry-mine/src/lib.rs:232-234`
- `create_miner_v2`: `programs/quarry-mine/src/lib.rs:242-244`
- `stake_primary_miner`: `programs/quarry-merge-mine/src/lib.rs:99-101`
- `stake_replica_miner`: `programs/quarry-merge-mine/src/lib.rs:107-109`
- `stake_tokens`: `programs/quarry-mine/src/lib.rs:263-296`
- `unstake_all_replica_miner`: `programs/quarry-merge-mine/src/lib.rs:123-125`
- `unstake_primary_miner`: `programs/quarry-merge-mine/src/lib.rs:117-119`
- `withdraw_tokens`: `programs/quarry-merge-mine/src/lib.rs:129-131`, `programs/quarry-mine/src/lib.rs:300-348`

---

### Cell 15 — `disagreement` | `quarry` (anchor)

- **Cell ID:** `3cc46381ee996bcc`
- **Repo:** `github.com/QuarryProtocol/quarry` @ `df6a75aa7fe5`

**Claim under audit:**
```text
state type MergeMiner; relation seeds include pool.key(); enforced in: init_merge_miner, init_merge_miner_v2; missing in: stake_primary_miner, stake_replica_miner, unstake_primary_miner, unstake_all_replica_miner, withdraw_tokens; your code disagrees with itself here: at least one instruction enforces this relation and at least one writer of the same state type does not. Both sides are listed; this is not a finding.
```

**Referenced Instruction Spans:**
- `init_merge_miner`: `programs/quarry-merge-mine/src/lib.rs:65-67`
- `init_merge_miner_v2`: `programs/quarry-merge-mine/src/lib.rs:74-76`
- `stake_primary_miner`: `programs/quarry-merge-mine/src/lib.rs:99-101`
- `stake_replica_miner`: `programs/quarry-merge-mine/src/lib.rs:107-109`
- `unstake_all_replica_miner`: `programs/quarry-merge-mine/src/lib.rs:123-125`
- `unstake_primary_miner`: `programs/quarry-merge-mine/src/lib.rs:117-119`
- `withdraw_tokens`: `programs/quarry-merge-mine/src/lib.rs:129-131`, `programs/quarry-mine/src/lib.rs:300-348`

---

### Cell 16 — `no_signer` | `multisig` (anchor)

- **Cell ID:** `9f878970cb1e3f0b`
- **Repo:** `github.com/coral-xyz/multisig` @ `435d6eb15f10`
- **Instruction:** `execute_transaction` (`programs/multisig/src/lib.rs:151-192`)
- **Reported Span:** `programs/multisig/src/lib.rs:186`

**Claim under audit:**
```text
no signer: this instruction calls another program, which may move tokens or lamports, and no account is declared or checked as a signer [programs/multisig/src/lib.rs:186]; sinks: invoke-signed
```

**Source Excerpt (`programs/multisig/src/lib.rs:180-200`):**
```rust
 180 |             })
 181 |             .collect();
 182 |         let multisig_key = ctx.accounts.multisig.key();
 183 |         let seeds = &[multisig_key.as_ref(), &[ctx.accounts.multisig.nonce]];
 184 |         let signer = &[&seeds[..]];
 185 |         let accounts = ctx.remaining_accounts;
 186 |         solana_program::program::invoke_signed(&ix, accounts, signer)?;
 187 | 
 188 |         // Burn the transaction to ensure one time use.
 189 |         ctx.accounts.transaction.did_execute = true;
 190 | 
 191 |         Ok(())
 192 |     }
 193 | }
 194 | 
 195 | #[derive(Accounts)]
 196 | pub struct CreateMultisig<'info> {
 197 |     #[account(zero, signer)]
 198 |     multisig: Box<Account<'info, Multisig>>,
 199 | }
 200 | 
```

---

### Cell 17 — `no_signer` | `quarry` (anchor)

- **Cell ID:** `02c5ebf1c814f758`
- **Repo:** `github.com/QuarryProtocol/quarry` @ `df6a75aa7fe5`
- **Instruction:** `extract_fees` (`programs/quarry-mine/src/lib.rs:366-385`)
- **Reported Span:** `programs/quarry-mine/src/lib.rs:371`

**Claim under audit:**
```text
no signer: this instruction moves tokens or lamports, and no account is declared or checked as a signer [programs/quarry-mine/src/lib.rs:371]; sinks: token-transfer, invoke-signed
```

**Source Excerpt (`programs/quarry-mine/src/lib.rs:365-385`):**
```rust
 365 |     #[access_control(ctx.accounts.validate())]
 366 |     pub fn extract_fees(ctx: Context<ExtractFees>) -> Result<()> {
 367 |         let seeds = gen_rewarder_signer_seeds!(ctx.accounts.rewarder);
 368 |         let signer_seeds = &[&seeds[..]];
 369 | 
 370 |         // Transfer the tokens to the DAO address.
 371 |         token::transfer(
 372 |             CpiContext::new_with_signer(
 373 |                 ctx.accounts.token_program.to_account_info(),
 374 |                 token::Transfer {
 375 |                     from: ctx.accounts.claim_fee_token_account.to_account_info(),
 376 |                     to: ctx.accounts.fee_to_token_account.to_account_info(),
 377 |                     authority: ctx.accounts.rewarder.to_account_info(),
 378 |                 },
 379 |                 signer_seeds,
 380 |             ),
 381 |             ctx.accounts.claim_fee_token_account.amount,
 382 |         )?;
 383 | 
 384 |         Ok(())
 385 |     }
```

---

### Cell 18 — `no_signer` | `token-vesting` (native)

- **Cell ID:** `077f7baf81546bed`
- **Repo:** `github.com/Bonfida/token-vesting` @ `6234f9822919`
- **Instruction:** `Unlock` (`program/src/processor.rs:336-339`)
- **Reported Span:** `program/src/processor.rs:250-259`

**Claim under audit:**
```text
no signer: this instruction calls another program, which may move tokens or lamports, and no account is declared or checked as a signer [program/src/processor.rs:250-259]; sinks: invoke-signed
```

**Source Excerpt (`program/src/processor.rs:244-273`):**
```rust
 244 |             destination_token_account.key,
 245 |             &vesting_account_key,
 246 |             &[],
 247 |             total_amount_to_transfer,
 248 |         )?;
 249 | 
 250 |         invoke_signed(
 251 |             &transfer_tokens_from_vesting_account,
 252 |             &[
 253 |                 spl_token_account.clone(),
 254 |                 vesting_token_account.clone(),
 255 |                 destination_token_account.clone(),
 256 |                 vesting_account.clone(),
 257 |             ],
 258 |             &[&[&seeds]],
 259 |         )?;
 260 | 
 261 |         // Reset released amounts to 0. This makes the simple unlock safe with complex scheduling contracts
 262 |         pack_schedules_into_slice(
 263 |             schedules,
 264 |             &mut packed_state.borrow_mut()[VestingScheduleHeader::LEN..],
 265 |         );
 266 | 
 267 |         Ok(())
 268 |     }
 269 | 
 270 |     pub fn process_change_destination(
 271 |         program_id: &Pubkey,
 272 |         accounts: &[AccountInfo],
 273 |         seeds: [u8; 32],
```

---

### Cell 19 — `no_signer` | `token-vesting` (native)

- **Cell ID:** `88c58a177dac059b`
- **Repo:** `github.com/Bonfida/token-vesting` @ `6234f9822919`
- **Instruction:** `Init` (`program/src/processor.rs:329-335`)
- **Reported Span:** `program/src/processor.rs:60-68`

**Claim under audit:**
```text
no signer: this instruction calls another program, which may move tokens or lamports, and no account is declared or checked as a signer [program/src/processor.rs:60-68]; sinks: invoke-signed
```

**Source Excerpt (`program/src/processor.rs:54-82`):**
```rust
  54 |             &vesting_account_key,
  55 |             rent.minimum_balance(state_size),
  56 |             state_size as u64,
  57 |             &program_id,
  58 |         );
  59 | 
  60 |         invoke_signed(
  61 |             &init_vesting_account,
  62 |             &[
  63 |                 system_program_account.clone(),
  64 |                 payer.clone(),
  65 |                 vesting_account.clone(),
  66 |             ],
  67 |             &[&[&seeds]],
  68 |         )?;
  69 |         Ok(())
  70 |     }
  71 | 
  72 |     pub fn process_create(
  73 |         program_id: &Pubkey,
  74 |         accounts: &[AccountInfo],
  75 |         seeds: [u8; 32],
  76 |         mint_address: &Pubkey,
  77 |         destination_token_address: &Pubkey,
  78 |         schedules: Vec<Schedule>,
  79 |     ) -> ProgramResult {
  80 |         let accounts_iter = &mut accounts.iter();
  81 | 
  82 |         let spl_token_account = next_account_info(accounts_iter)?;
```

---

### Cell 20 — `unknown` | `clockwork` (anchor)

- **Cell ID:** `7e7c0d05c896aed8`
- **Repo:** `github.com/open-clockwork/clockwork` @ `84f200aa089a`
- **Instruction:** `take_snapshot_create_frame` (`programs/network/src/lib.rs:142-146`)
- **Reported Span:** `programs/network/src/jobs/take_snapshot/create_frame.rs:98`

**Claim under audit:**
```text
IR Unknown in take_snapshot_create_frame: external method `gt` on an unresolved receiver; not examined [programs/network/src/jobs/take_snapshot/create_frame.rs:98]
```

**Source Excerpt (`programs/network/src/jobs/take_snapshot/create_frame.rs:92-112`):**
```rust
  92 |         .total_stake
  93 |         .checked_add(worker_stake.amount)
  94 |         .unwrap();
  95 |     snapshot.total_frames = snapshot.total_frames.checked_add(1).unwrap();
  96 | 
  97 |     // Build the next instruction for the thread.
  98 |     let dynamic_instruction = if worker.total_delegations.gt(&0) {
  99 |         // This worker has delegations. Create a snapshot entry for each delegation associated with this worker.
 100 |         let zeroth_delegation_pubkey = Delegation::pubkey(worker.pubkey(), 0);
 101 |         let zeroth_snapshot_entry_pubkey = SnapshotEntry::pubkey(snapshot_frame.key(), 0);
 102 |         Some(
 103 |             Instruction {
 104 |                 program_id: crate::ID,
 105 |                 accounts: crate::accounts::TakeSnapshotCreateEntry {
 106 |                     config: config.key(),
 107 |                     delegation: zeroth_delegation_pubkey,
 108 |                     payer: PAYER_PUBKEY,
 109 |                     registry: registry.key(),
 110 |                     snapshot: snapshot.key(),
 111 |                     snapshot_entry: zeroth_snapshot_entry_pubkey,
 112 |                     snapshot_frame: snapshot_frame.key(),
```

---

### Cell 21 — `unknown` | `clockwork` (anchor)

- **Cell ID:** `bfb114b9e019fac7`
- **Repo:** `github.com/open-clockwork/clockwork` @ `84f200aa089a`
- **Instruction:** `distribute_fees_process_frame` (`programs/network/src/lib.rs:100-104`)
- **Reported Span:** `programs/network/src/jobs/distribute_fees/process_frame.rs:90`

**Claim under audit:**
```text
IR Unknown in distribute_fees_process_frame: external method `gt` on an unresolved receiver; not examined [programs/network/src/jobs/distribute_fees/process_frame.rs:90]
```

**Source Excerpt (`programs/network/src/jobs/distribute_fees/process_frame.rs:84-104`):**
```rust
  84 |         .unwrap();
  85 | 
  86 |     // Record the balance that is distributable to delegations.
  87 |     fee.distributable_balance = fee_usable_balance.checked_sub(commission_balance).unwrap();
  88 | 
  89 |     // Build next instruction for the thread.
  90 |     let dynamic_instruction = if snapshot_frame.total_entries.gt(&0) {
  91 |         // This snapshot frame has entries. Distribute fees to the delegations associated with the entries.
  92 |         let delegation_pubkey = Delegation::pubkey(worker.key(), 0);
  93 |         let snapshot_entry_pubkey = SnapshotEntry::pubkey(snapshot_frame.key(), 0);
  94 |         Some(
  95 |             Instruction {
  96 |                 program_id: crate::ID,
  97 |                 accounts: crate::accounts::DistributeFeesProcessEntry {
  98 |                     config: config.key(),
  99 |                     delegation: delegation_pubkey,
 100 |                     fee: fee.key(),
 101 |                     registry: registry.key(),
 102 |                     snapshot: snapshot.key(),
 103 |                     snapshot_entry: snapshot_entry_pubkey.key(),
 104 |                     snapshot_frame: snapshot_frame.key(),
```

---

### Cell 22 — `unknown` | `perpetuals` (anchor)

- **Cell ID:** `dcd50faf269fc2c6`
- **Repo:** `github.com/solana-labs/perpetuals` @ `ebfb4972ea5d`
- **Instruction:** `remove_liquidity` (`programs/perpetuals/src/lib.rs:134-139`)
- **Reported Span:** `programs/perpetuals/src/instructions/remove_liquidity.rs:164`

**Claim under audit:**
```text
IR Unknown in remove_liquidity: method `get_token_amount` on an unresolved receiver; a crate method of that name exists [programs/perpetuals/src/instructions/remove_liquidity.rs:164]
```

**Source Excerpt (`programs/perpetuals/src/instructions/remove_liquidity.rs:158-178`):**
```rust
 158 |     // compute amount of tokens to return
 159 |     let remove_amount_usd = math::checked_as_u64(math::checked_div(
 160 |         math::checked_mul(pool_amount_usd, params.lp_amount_in as u128)?,
 161 |         ctx.accounts.lp_token_mint.supply as u128,
 162 |     )?)?;
 163 | 
 164 |     let remove_amount = max_price.get_token_amount(remove_amount_usd, custody.decimals)?;
 165 | 
 166 |     // calculate fee
 167 |     let fee_amount =
 168 |         pool.get_remove_liquidity_fee(token_id, remove_amount, custody, &token_ema_price)?;
 169 |     msg!("Collected fee: {}", fee_amount);
 170 | 
 171 |     let transfer_amount = math::checked_sub(remove_amount, fee_amount)?;
 172 |     msg!("Amount out: {}", transfer_amount);
 173 | 
 174 |     require!(
 175 |         transfer_amount >= params.min_amount_out,
 176 |         PerpetualsError::MaxPriceSlippage
 177 |     );
 178 | 
```

---

### Cell 23 — `unknown` | `perpetuals` (anchor)

- **Cell ID:** `e80f53e2d6685ed0`
- **Repo:** `github.com/solana-labs/perpetuals` @ `ebfb4972ea5d`
- **Instruction:** `close_position` (`programs/perpetuals/src/lib.rs:156-158`)
- **Reported Span:** `programs/perpetuals/src/state/custody.rs:589`

**Claim under audit:**
```text
IR Unknown in close_position: method `get_collective_position` on an unresolved receiver; a crate method of that name exists [programs/perpetuals/src/state/custody.rs:589]
```

**Source Excerpt (`programs/perpetuals/src/state/custody.rs:583-603`):**
```rust
 583 |         )?;
 584 |         stats.total_quantity = math::checked_sub(stats.total_quantity, quantity)?;
 585 | 
 586 |         // update collateral custody for interest tracking
 587 |         if let Some(custody) = collateral_custody {
 588 |             // compute accumulated interest
 589 |             let collective_position = custody.get_collective_position(position.side)?;
 590 |             let interest_usd = custody.get_interest_amount_usd(&collective_position, curtime)?;
 591 | 
 592 |             let stats = if position.side == Side::Long {
 593 |                 &mut custody.long_positions
 594 |             } else {
 595 |                 &mut custody.short_positions
 596 |             };
 597 | 
 598 |             if stats.open_positions == 1 {
 599 |                 *stats = PositionStats::default();
 600 |                 return Ok(());
 601 |             }
 602 | 
 603 |             stats.cumulative_interest_usd =
```

---

### Cell 24 — `unknown` | `perpetuals` (anchor)

- **Cell ID:** `f37abeaf026461ba`
- **Repo:** `github.com/solana-labs/perpetuals` @ `ebfb4972ea5d`
- **Instruction:** `remove_liquidity` (`programs/perpetuals/src/lib.rs:134-139`)
- **Reported Span:** `programs/perpetuals/src/state/pool.rs:780`

**Claim under audit:**
```text
IR Unknown in remove_liquidity: method `get_collective_position` on an unresolved receiver; a crate method of that name exists [programs/perpetuals/src/state/pool.rs:780]
```

**Source Excerpt (`programs/perpetuals/src/state/pool.rs:774-794`):**
```rust
 774 |                     let interest_usd =
 775 |                         custody.get_interest_amount_usd(&collective_position, curtime)?;
 776 |                     pool_amount_usd = math::checked_add(pool_amount_usd, interest_usd as u128)?;
 777 |                 } else {
 778 |                     // compute aggregate unrealized pnl
 779 |                     let (long_profit, long_loss, _) = self.get_pnl_usd(
 780 |                         &custody.get_collective_position(Side::Long)?,
 781 |                         &token_price,
 782 |                         &token_ema_price,
 783 |                         &custody,
 784 |                         &token_price,
 785 |                         &token_ema_price,
 786 |                         &custody,
 787 |                         curtime,
 788 |                         false,
 789 |                     )?;
 790 |                     let (short_profit, short_loss, _) = self.get_pnl_usd(
 791 |                         &custody.get_collective_position(Side::Short)?,
 792 |                         &token_price,
 793 |                         &token_ema_price,
 794 |                         &custody,
```

