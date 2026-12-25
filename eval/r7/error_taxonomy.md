# R7 map-cell error taxonomy (baseline 3a81a32)

Labels are from AI readers, not human. Source: eval/r7/labels_adjudicated.jsonl over the packet eval/r7/map_packet.jsonl (seed 20261225).

Non-correct cells: 26 (21 incorrect, 5 ambiguous) out of 62 sampled.

## Root-cause groups for Engineering

| Root cause | Cells (packet index) |
|---|---|
| frontend_gap | 7, 8, 24, 25, 26, 30, 44, 45, 57, 61 |
| relation_norm | 2, 3, 33, 36, 38 |
| rendering | 11, 12, 13, 51, 59, 60 |
| source_ambiguous | 32, 35, 40, 47, 48 |

Top engineering targets, by how many sampled cells they explain:

1. Native frontend span and site: checks found in native bodies are printed with the span of the next_account_info fetch and 'at attribute' (cells 11, 12, 13).
2. Native entrypoint checks are not propagated: light-protocol checks signer_account.is_signer at program/src/lib.rs:54 before dispatch, yet signer_account is unbound and two 'no signer' lines are printed (cells 25, 44, 45).
3. Match arms become instructions: light-protocol 'Err(_) => Err(...)' is emitted as 'instruction Err' (cells 24, 44, 61).
4. Relation normalisation drops polarity or the left-hand account, and assign-binding misreports the right-hand side (cells 2, 3, 33, 36, 38).
5. Checks in Validate impls behind #[access_control(ctx.accounts.validate())], and calls from one handler to another, are not attached (cells 7, 8, 57).
6. Disjunction constraints (||) are not counted as enforcing a relation (cell 30).
7. Unknown reasons misclassify std/library calls (usize::from, Pubkey::eq) and misname receivers (cells 48, 51, 59, 60).

## Every non-correct cell

### Cell 2 (1bc0b9fec8ca402c): incorrect / relation_norm

- Claim type: binding; framework: anchor
- Program: perpetuals (github.com/solana-labs/perpetuals @ ebfb4972ea5d1cde8580a7e8c7b9dbd1fdb2b002)
- Instruction: add_liquidity; account: lp_token_mint
- Source: programs/perpetuals/src/instructions/add_liquidity.rs:34 and :84-90
- Map output:

~~~
lp_token_mint Mint (owner spl_token|spl_token_2022) writable [programs/perpetuals/src/instructions/add_liquidity.rs:84]
constraint: mut [programs/perpetuals/src/instructions/add_liquidity.rs:84] at attribute
constraint: seeds = [b"lp_token_mint", pool . key () . as_ref ()], bump = <expr> [programs/perpetuals/src/instructions/add_liquidity.rs:84] at attribute
bound to: custody (field equality, declared on custody); lp_token_account (field equality, declared on lp_token_account); pool (PDA seeds)
~~~

- Expected: bound_to lists lp_token_account (field equality) and pool (PDA seeds); no custody field-equality binding
- Evidence: bound_to lists custody (field equality, declared on custody) but add_liquidity declares no custody/lp_token_mint field equality; line 34 is lp_token_account.mint == lp_token_mint.key()
- Suggested fix: bound_to attaches a field-equality relation declared on another account to the wrong account; check which account declares the constraint before adding the reverse edge

### Cell 3 (7a5d614bd2513737): incorrect / relation_norm

- Claim type: binding; framework: anchor
- Program: perpetuals (github.com/solana-labs/perpetuals @ ebfb4972ea5d1cde8580a7e8c7b9dbd1fdb2b002)
- Instruction: remove_liquidity; account: pool
- Source: programs/perpetuals/src/instructions/remove_liquidity.rs:132 and :234
- Map output:

~~~
pool Account<Pool> writable [programs/perpetuals/src/instructions/remove_liquidity.rs:52]
constraint: mut [programs/perpetuals/src/instructions/remove_liquidity.rs:52] at attribute
constraint: seeds = [b"pool", pool . name . as_bytes ()], bump = <expr> [programs/perpetuals/src/instructions/remove_liquidity.rs:52] at attribute
guard: pool.aum_usd, pool.key() [programs/perpetuals/src/instructions/remove_liquidity.rs:132] at helper
guard: pool.check_token_ratio (token_id, 0, withdrawal_amount, custody, &token_ema_price) ?, PerpetualsError::TokenRatioOutOfRange [programs/perpetuals/src/instructions/remove_liquidity.rs:183] at helper
guard: pool.aum_usd, pool.key() [programs/perpetuals/src/instructions/remove_liquidity.rs:234] at helper
bound to: custody (guard `require`); custody_token_account (PDA seeds, declared on custody_token_account); lp_token_mint (PDA seeds, declared on lp_token_mint)
~~~

- Expected: no assign-binding guard, or detail naming the assigned expression pool.get_assets_under_management_usd(...)
- Evidence: remove_liquidity.rs:132 pool.aum_usd = pool.get_assets_under_management_usd(...); guard detail says pool.aum_usd, pool.key() but the right-hand side is not pool.key()
- Suggested fix: assign-binding is recorded for pool.aum_usd = <method call> and prints the right-hand side as pool.key(); only record AssignBinding when the right-hand side is <account>.key()

### Cell 7 (c7796cea0957208e): incorrect / frontend_gap

- Claim type: binding; framework: anchor
- Program: quarry (github.com/QuarryProtocol/quarry @ df6a75aa7fe53236cf41fa8ba7f87657bd9ec7ae)
- Instruction: redeem_all_tokens; account: redeemer
- Source: programs/quarry-redeemer/src/lib.rs:78-81
- Map output:

~~~
redeemer Account<Redeemer> writable [programs/quarry-redeemer/src/lib.rs:120]
constraint: mut [programs/quarry-redeemer/src/lib.rs:120] at attribute
bound to: nothing
~~~

- Expected: redeemer carries the same cpi-callee spl_token::transfer guard that redeem_tokens shows, because redeem_all_tokens calls redeem_tokens(ctx, amount)
- Evidence: redeem_all_tokens calls redeem_tokens, whose body does the token CPI; redeem_tokens shows the cpi-callee guard on redeemer, redeem_all_tokens does not
- Suggested fix: follow intra-program calls from one #[program] handler to another handler with the same Context type

### Cell 8 (d3209a3fee2d47dc): incorrect / frontend_gap

- Claim type: binding; framework: anchor
- Program: quarry (github.com/QuarryProtocol/quarry @ df6a75aa7fe53236cf41fa8ba7f87657bd9ec7ae)
- Instruction: claim_rewards; account: rewards_token_mint
- Source: programs/quarry-mine/src/lib.rs:248 and programs/quarry-mine/src/instructions/claim_rewards.rs:163-196
- Map output:

~~~
rewards_token_mint Mint (owner spl_token|spl_token_2022) writable [programs/quarry-mine/src/instructions/claim_rewards.rs:113]
constraint: mut [programs/quarry-mine/src/instructions/claim_rewards.rs:113] at attribute
bound to: nothing
~~~

- Expected: rewards_token_mint lists the validate guards that compare it with mint_wrapper.token_mint, claim.rewarder.rewards_token_mint and mint_wrapper
- Evidence: claim_rewards has access_control validate (quarry-mine lib.rs:248); validate checks rewards_token_mint (claim_rewards.rs:170-183)
- Suggested fix: read #[access_control(ctx.accounts.validate())] and attach checks from the Validate impl to the instruction

### Cell 11 (663bb5cd7e74cf08): incorrect / rendering

- Claim type: binding; framework: native
- Program: token-vesting (github.com/Bonfida/token-vesting @ 6234f98229196d1c785dfd2198bb58afc60bca10)
- Instruction: Create; account: vesting_token_account
- Source: program/src/processor.rs:114-117
- Map output:

~~~
vesting_token_account AccountInfo read-only [program/src/processor.rs:84]
constraint: owner = vesting_token_account_data . owner != vesting_account_key [program/src/processor.rs:84] at attribute
bound to: nothing
~~~

- Expected: constraint: owner = ... [program/src/processor.rs:114] at handler; bound to vesting_account
- Evidence: the owner check text is right, but its span is the next_account_info line (processor.rs:84) and its site is attribute in a native program
- Suggested fix: native checks are reported with the span of the next_account_info fetch and site 'attribute'; use the span of the check and site 'handler'

### Cell 12 (873d8fddec8b5497): incorrect / rendering

- Claim type: binding; framework: native
- Program: token-vesting (github.com/Bonfida/token-vesting @ 6234f98229196d1c785dfd2198bb58afc60bca10)
- Instruction: Unlock; account: vesting_token_account
- Source: program/src/processor.rs:219-222
- Map output:

~~~
vesting_token_account AccountInfo read-only [program/src/processor.rs:195]
constraint: owner = vesting_token_account_data . owner != vesting_account_key [program/src/processor.rs:195] at attribute
bound to: nothing
~~~

- Expected: constraint: owner = ... [program/src/processor.rs:219] at handler; bound to vesting_account
- Evidence: the owner check text is right, but its span is the next_account_info line (processor.rs:195) and its site is attribute in a native program
- Suggested fix: same native span/site defect as Create

### Cell 13 (a54d9a0babd7334f): incorrect / rendering

- Claim type: binding; framework: native
- Program: token-vesting (github.com/Bonfida/token-vesting @ 6234f98229196d1c785dfd2198bb58afc60bca10)
- Instruction: ChangeDestination; account: destination_token_account_owner
- Source: program/src/processor.rs:300-303 and :307-310
- Map output:

~~~
destination_token_account_owner AccountInfo read-only, signer [program/src/processor.rs:279]
constraint: signer [program/src/processor.rs:279] at attribute
constraint: owner = destination_token_account . owner != * destination_token_account_owner . key [program/src/processor.rs:279] at attribute
guard: !destination_token_account_owner.is_signer [program/src/processor.rs:300] at helper
guard: destination_token_account.owner != *destination_token_account_owner.key [program/src/processor.rs:307] at helper
bound to: destination_token_account (guard `owner-eq`)
~~~

- Expected: constraint: signer [program/src/processor.rs:300] at handler; constraint: owner = ... [program/src/processor.rs:307] at handler
- Evidence: signer and owner checks are right in content, but spans point at the next_account_info line (processor.rs:279) and the site is attribute in a native program
- Suggested fix: same native span/site defect

### Cell 24 (69cae7211c021745): incorrect / frontend_gap

- Claim type: unbound; framework: native
- Program: light-protocol-v1 (github.com/Lightprotocol/light-protocol-v1 @ 9230a38975f6c6c279781c756f62572bfcfa847c)
- Instruction: Err; account: account_main
- Source: program/src/lib.rs:103-131 and program/src/instructions.rs:283
- Map output:

~~~
account_main AccountInfo read-only [program/src/instructions.rs:151]
accounts with no binding to anything: includes account_main
~~~

- Expected: account_main is bound by the PDA check in create_and_check_pda (derived_pubkey.0 != *passed_in_pda.key)
- Evidence: the Err arm at lib.rs:103-131 calls create_and_try_initialize_tmp_storage_pda, and create_and_check_pda checks the PDA key (instructions.rs:283)
- Suggested fix: the arm body calls a helper that checks account_main; follow helper calls from match-arm bodies

### Cell 25 (e0c01a81eaae308d): incorrect / frontend_gap

- Claim type: unbound; framework: native
- Program: light-protocol-v1 (github.com/Lightprotocol/light-protocol-v1 @ 9230a38975f6c6c279781c756f62572bfcfa847c)
- Instruction: Ok; account: signer_account
- Source: program/src/lib.rs:54-57
- Map output:

~~~
signer_account AccountInfo read-only [program/src/processor.rs:32]
accounts with no binding to anything: includes signer_account
~~~

- Expected: signer_account is checked as a signer in the entrypoint, so it is not unbound
- Evidence: light lib.rs:54 if !signer_account.is_signer; signer_account is checked as a signer in the entrypoint
- Suggested fix: propagate entrypoint checks that run before dispatch (is_signer on the first account) to every instruction arm

### Cell 26 (fd751d1c21fbe02d): incorrect / frontend_gap

- Claim type: unbound; framework: native
- Program: light-protocol-v1 (github.com/Lightprotocol/light-protocol-v1 @ 9230a38975f6c6c279781c756f62572bfcfa847c)
- Instruction: Ok; account: authority
- Source: program/src/processor.rs:68-74
- Map output:

~~~
authority AccountInfo read-only [program/src/processor.rs:67]
accounts with no binding to anything: includes authority
~~~

- Expected: authority bound by expected_authority_pubkey != *authority.key (PDA check)
- Evidence: processor.rs:69-74 expected_authority_pubkey != *authority.key checks authority against the program PDA
- Suggested fix: native frontend misses a key comparison against a find_program_address result stored in a local

### Cell 30 (5df4df5528a12f3e): incorrect / frontend_gap

- Claim type: disagreement; framework: anchor
- Program: clockwork (github.com/open-clockwork/clockwork @ 84f200aa089a0b1ac95223cb78d96482a9127e23)
- Instruction: None; account: None
- Source: programs/thread/src/instructions/thread_delete.rs:5
- Map output:

~~~
state type Thread; relation authority == authority.key(); enforced in: thread_instruction_add, thread_instruction_remove, thread_pause, thread_reset, thread_resume, thread_update, thread_withdraw; missing in: thread_exec, thread_delete, thread_kickoff; your code disagrees with itself here: at least one instruction enforces this relation and at least one writer of the same state type does not. Both sides are listed; this is not a finding.
~~~

- Expected: thread_delete is not in missing_in, or the relation notes the OR with thread.key()
- Evidence: thread_delete.rs:5 constraint = authority.key().eq(&thread.authority) || authority.key().eq(&thread.key()) enforces the authority relation, but thread_delete is listed in missing_in
- Suggested fix: a constraint joined by || that contains authority.key().eq(&thread.authority) is not counted as enforcing the authority relation

### Cell 32 (f407829eb509d2c2): ambiguous / source_ambiguous

- Claim type: disagreement; framework: anchor
- Program: clockwork (github.com/open-clockwork/clockwork @ 84f200aa089a0b1ac95223cb78d96482a9127e23)
- Instruction: None; account: None
- Source: programs/network/src/jobs/distribute_fees/process_entry.rs:22-26
- Map output:

~~~
state type Fee; relation seeds include worker.key(); enforced in: thread_exec, worker_create; missing in: distribute_fees_process_entry, distribute_fees_process_frame; your code disagrees with itself here: at least one instruction enforces this relation and at least one writer of the same state type does not. Both sides are listed; this is not a finding.
~~~

- Expected: either list the fee accounts as enforcing the worker binding through fee.worker + has_one = worker, or state the relation as syntactic seeds
- Evidence: missing_in fee accounts are seeded by fee.worker and has_one = worker; whether that enforces seeds include worker.key() depends on treating the stored field as the worker key
- Suggested fix: decide whether seeds through a stored field plus has_one count as the same relation

### Cell 33 (c9e811e719bcba4d): incorrect / relation_norm

- Claim type: disagreement; framework: anchor
- Program: perpetuals (github.com/solana-labs/perpetuals @ ebfb4972ea5d1cde8580a7e8c7b9dbd1fdb2b002)
- Instruction: None; account: None
- Source: programs/perpetuals/src/instructions/swap.rs:132
- Map output:

~~~
state type Custody; relation dispensing_custody.key() == receiving_custody.key(); enforced in: get_swap_amount_and_fees, swap; missing in: remove_custody, set_custody_config, withdraw_fees, add_liquidity, remove_liquidity, open_position, open_position, add_collateral, add_collateral, remove_collateral, remove_collateral, close_position, close_position, liquidate, liquidate; your code disagrees with itself here: at least one instruction enforces this relation and at least one writer of the same state type does not. Both sides are listed; this is not a finding.
~~~

- Expected: relation dispensing_custody.key() != receiving_custody.key()
- Evidence: swap.rs:132 and get_swap_amount_and_fees.rs:73 require_keys_neq!(receiving_custody.key(), dispensing_custody.key()); printed as ==
- Suggested fix: key-eq guards from require_keys_neq! lose the inequality and disagreements print them as ==

### Cell 35 (e627ac98d72d24ba): ambiguous / source_ambiguous

- Claim type: disagreement; framework: anchor
- Program: perpetuals (github.com/solana-labs/perpetuals @ ebfb4972ea5d1cde8580a7e8c7b9dbd1fdb2b002)
- Instruction: None; account: None
- Source: programs/perpetuals/src/instructions/add_liquidity.rs:34
- Map output:

~~~
state type Custody; relation mint == lp_token_mint.key(); enforced in: add_liquidity, remove_liquidity; missing in: remove_custody, set_custody_config, withdraw_fees, swap, swap, open_position, open_position, add_collateral, add_collateral, remove_collateral, remove_collateral, close_position, close_position, liquidate, liquidate; your code disagrees with itself here: at least one instruction enforces this relation and at least one writer of the same state type does not. Both sides are listed; this is not a finding.
~~~

- Expected: relation lp_token_account.mint == lp_token_mint.key()
- Evidence: relation printed as mint == lp_token_mint.key() under state type Custody; the source left side is lp_token_account.mint
- Suggested fix: relation text drops the account prefix of the left side

### Cell 36 (fd3406fcb91fbe14): incorrect / relation_norm

- Claim type: disagreement; framework: anchor
- Program: perpetuals (github.com/solana-labs/perpetuals @ ebfb4972ea5d1cde8580a7e8c7b9dbd1fdb2b002)
- Instruction: None; account: None
- Source: programs/perpetuals/src/instructions/liquidate.rs:43-49; add_collateral.rs:36-44
- Map output:

~~~
state type Position; relation owner == signer.key(); enforced in: liquidate; missing in: add_collateral, remove_collateral, close_position; your code disagrees with itself here: at least one instruction enforces this relation and at least one writer of the same state type does not. Both sides are listed; this is not a finding.
~~~

- Expected: liquidate does not enforce position.owner == signer.key(); add_collateral, remove_collateral and close_position do (has_one = owner and seeds owner.key())
- Evidence: liquidate.rs:43-49 seeds use position.owner and there is no owner signer; add_collateral.rs:37 and close_position.rs:36 have has_one = owner
- Suggested fix: seeds containing position.owner are read as owner == signer.key() on liquidate, and has_one = owner is not counted on the owner-signed instructions

### Cell 38 (b9041faac3d46959): incorrect / relation_norm

- Claim type: disagreement; framework: anchor
- Program: quarry (github.com/QuarryProtocol/quarry @ df6a75aa7fe53236cf41fa8ba7f87657bd9ec7ae)
- Instruction: None; account: None
- Source: programs/quarry-mine/src/instructions/rescue_tokens.rs:50
- Map output:

~~~
state type Miner; relation spl_token::transfer binds it to miner_token_account; enforced in: rescue_tokens; missing in: stake_primary_miner, stake_replica_miner, unstake_primary_miner, unstake_all_replica_miner, claim_rewards, claim_rewards, claim_rewards_v2, stake_tokens, withdraw_tokens; your code disagrees with itself here: at least one instruction enforces this relation and at least one writer of the same state type does not. Both sides are listed; this is not a finding.
~~~

- Expected: relation states the inequality, or the CPI binding is not merged with the neq validation
- Evidence: rescue_tokens validate asserts miner_token_account != miner.token_vault_key (rescue_tokens.rs:50); the disagreement relation drops the inequality
- Suggested fix: relation text omits polarity

### Cell 40 (a5af16754500b029): ambiguous / source_ambiguous

- Claim type: disagreement; framework: anchor
- Program: squads-mpl (github.com/Squads-Protocol/squads-mpl @ 3440b7435bd3a57b473b69477e42aa51455e48ad)
- Instruction: None; account: None
- Source: programs/roles/src/account.rs:393-404
- Map output:

~~~
state type MsTransaction; relation ms == multisig.key(); enforced in: activate_transaction, add_instruction, approve_transaction, cancel_transaction, execute_instruction, execute_transaction, reject_transaction; missing in: add_proxy, activate_proxy, approve_proxy, reject_proxy, execute_tx_proxy; your code disagrees with itself here: at least one instruction enforces this relation and at least one writer of the same state type does not. Both sides are listed; this is not a finding.
~~~

- Expected: proxy instructions that seed transaction with multisig.key() are recognised as binding transaction to multisig, or the disagreement states it compares only the ms field
- Evidence: proxy instructions bind transaction to multisig through PDA seeds that include multisig.key(), not through transaction.ms == multisig.key()
- Suggested fix: PDA-seed binding to multisig is not treated as equivalent to transaction.ms == multisig.key()

### Cell 44 (6423bb6dd0a20d2f): incorrect / frontend_gap

- Claim type: no_signer; framework: native
- Program: light-protocol-v1 (github.com/Lightprotocol/light-protocol-v1 @ 9230a38975f6c6c279781c756f62572bfcfa847c)
- Instruction: Err; account: None
- Source: program/src/lib.rs:54-57 and :132
- Map output:

~~~
no signer: this instruction calls another program, which may move tokens or lamports, and no account is declared or checked as a signer [program/src/instructions.rs:298-316]; sinks: invoke-signed
~~~

- Expected: no 'no signer' line: the entrypoint checks signer_account.is_signer; also the arm performs no CPI
- Evidence: light lib.rs:54 checks signer_account.is_signer; the Err arm at lib.rs:132 is an error return that performs no CPI
- Suggested fix: entrypoint signer check not propagated; match arm Err(_) treated as an instruction with a CPI sink

### Cell 45 (bf1dbf3caf9fa0af): incorrect / frontend_gap

- Claim type: no_signer; framework: native
- Program: light-protocol-v1 (github.com/Lightprotocol/light-protocol-v1 @ 9230a38975f6c6c279781c756f62572bfcfa847c)
- Instruction: Ok; account: None
- Source: program/src/lib.rs:54-57
- Map output:

~~~
no signer: this instruction calls another program, which may move tokens or lamports, and no account is declared or checked as a signer [program/src/instructions.rs:298-316]; sinks: invoke-signed, invoke-signed
~~~

- Expected: no 'no signer' line: the entrypoint checks signer_account.is_signer
- Evidence: light lib.rs:54-57 if !signer_account.is_signer runs before the Ok arm
- Suggested fix: entrypoint signer check not propagated to instruction arms

### Cell 47 (88c58a177dac059b): ambiguous / source_ambiguous

- Claim type: no_signer; framework: native
- Program: token-vesting (github.com/Bonfida/token-vesting @ 6234f98229196d1c785dfd2198bb58afc60bca10)
- Instruction: Init; account: None
- Source: program/src/processor.rs:52-68
- Map output:

~~~
no signer: this instruction calls another program, which may move tokens or lamports, and no account is declared or checked as a signer [program/src/processor.rs:60-68]; sinks: invoke-signed
~~~

- Expected: either no line, or a line that says the System Program requires the payer signature
- Evidence: process_init never reads payer.is_signer, but create_account fails unless payer signed; docs/map.md notes the line can be present where a called program checks a signature
- Suggested fix: cpi-callee table does not credit the system_instruction::create_account payer signer requirement

### Cell 48 (167d02ac1631f7b3): ambiguous / source_ambiguous

- Claim type: unknown; framework: anchor
- Program: clockwork (github.com/open-clockwork/clockwork @ 84f200aa089a0b1ac95223cb78d96482a9127e23)
- Instruction: thread_exec; account: None
- Source: programs/thread/src/instructions/thread_exec.rs:89
- Map output:

~~~
IR Unknown in thread_exec: method `eq` on an unresolved receiver; a crate method of that name exists [programs/thread/src/instructions/thread_exec.rs:89]
~~~

- Expected: no Unknown, or Unknown that names a library equality method
- Evidence: Pubkey::eq is a library method; the Unknown is true but the note that a crate method of that name exists is not checkable from this span
- Suggested fix: Pubkey::eq reported as a crate method

### Cell 51 (f3f978bcba06a589): incorrect / rendering

- Claim type: unknown; framework: anchor
- Program: clockwork (github.com/open-clockwork/clockwork @ 84f200aa089a0b1ac95223cb78d96482a9127e23)
- Instruction: delete_snapshot_process_frame; account: None
- Source: programs/network/src/jobs/delete_snapshot/process_frame.rs:67
- Map output:

~~~
IR Unknown in delete_snapshot_process_frame: unresolved method `SnapshotFrame::eq`; a write or sink may be hidden there [programs/network/src/jobs/delete_snapshot/process_frame.rs:67]
~~~

- Expected: reason names the integer receiver, e.g. method eq on u64
- Evidence: process_frame.rs:67 snapshot_frame.id.checked_add(1).unwrap().eq(...); receiver is an integer, not SnapshotFrame
- Suggested fix: receiver type in the Unknown reason is taken from a nearby account name

### Cell 57 (95db244c6b7646df): incorrect / frontend_gap

- Claim type: unknown; framework: anchor
- Program: quarry (github.com/QuarryProtocol/quarry @ df6a75aa7fe53236cf41fa8ba7f87657bd9ec7ae)
- Instruction: unstake_all_replica_miner; account: None
- Source: programs/quarry-merge-mine/src/account_validators.rs:141-143
- Map output:

~~~
IR Unknown in unstake_all_replica_miner: method `validate` on an unresolved receiver; a crate method of that name exists [programs/quarry-merge-mine/src/account_validators.rs:143]
~~~

- Expected: validate resolved to impl Validate for QuarryStake, and its checks attached
- Evidence: account_validators.rs:143 self.stake.validate()? resolves to the Validate impl for QuarryStake in the same file
- Suggested fix: self.stake.validate() inside a Validate impl is not resolved although the impl is in the same module

### Cell 59 (80735de7cf5cf5e5): incorrect / rendering

- Claim type: unknown; framework: anchor
- Program: squads-mpl (github.com/Squads-Protocol/squads-mpl @ 3440b7435bd3a57b473b69477e42aa51455e48ad)
- Instruction: reject_transaction; account: None
- Source: programs/squads-mpl/src/lib.rs:337
- Map output:

~~~
IR Unknown in reject_transaction: unresolved crate call `usize::from`; a write or sink may be hidden there [programs/squads-mpl/src/lib.rs:337]
~~~

- Expected: no Unknown for usize::from
- Evidence: squads-mpl lib.rs:337 usize::from is a std conversion, not a crate call that may hide a write
- Suggested fix: std conversion usize::from classified as unresolved crate call

### Cell 60 (a74e7db23b097240): incorrect / rendering

- Claim type: unknown; framework: anchor
- Program: squads-mpl (github.com/Squads-Protocol/squads-mpl @ 3440b7435bd3a57b473b69477e42aa51455e48ad)
- Instruction: cancel_transaction; account: None
- Source: programs/squads-mpl/src/lib.rs:362
- Map output:

~~~
IR Unknown in cancel_transaction: unresolved crate call `usize::from`; a write or sink may be hidden there [programs/squads-mpl/src/lib.rs:362]
~~~

- Expected: no Unknown for usize::from
- Evidence: squads-mpl lib.rs:362 usize::from is a std conversion, not a crate call that may hide a write
- Suggested fix: std conversion usize::from classified as unresolved crate call

### Cell 61 (6699d6eca1a1c754): incorrect / frontend_gap

- Claim type: unknown; framework: native
- Program: light-protocol-v1 (github.com/Lightprotocol/light-protocol-v1 @ 9230a38975f6c6c279781c756f62572bfcfa847c)
- Instruction: Err; account: None
- Source: program/src/lib.rs:132
- Map output:

~~~
IR Unknown in Err: instruction arm calls `Err`, which is not defined in this tree; its body was not examined [program/src/lib.rs:132]
~~~

- Expected: no instruction named Err; the arm returns an error
- Evidence: light lib.rs:132 Err(_) match arm is reported as an instruction; the Unknown reason is literally true but describes a non-instruction
- Suggested fix: native frontend turns a match arm Err(_) => Err(...) into an instruction entry point
