# Human Review Packet — Unseen-Repo Evaluation (50 Cells)

- **Status:** `PENDING_HUMAN_REVIEW` (0/50 scored by a human reviewer; blank for independent human adjudication)
- **Packet file:** `eval/audit-remediation/unseen_packet.jsonl` (seed `2026122699`, SHA256 locked in `eval/audit-remediation/unseen_packet.sha256`)
- **Instructions for reviewer:** For each cell below, read the pinned source lines at `repo@commit` (`source_span`), compare against `Claim`, and record `correct`, `incorrect`, or `ambiguous` plus a short note in `eval/audit-remediation/human_review_packet.jsonl` (replacing `PENDING_HUMAN_REVIEW`). Automated pass verdicts are intentionally omitted here to keep human review blind.

## Cell 0 — `solana` / `stake-pool`

- **Claim type:** `binding`

- **Cell ID:** `ab825dfb9b376c5a`
- **Repo:** https://github.com/solana-program/stake-pool @ `5492b68b37a10a13c7c662f0cc819048514ecb62`
- **Instruction:** `DecreaseValidatorStake`
- **Account / State:** `validator_stake_account_info`
- **Source span:** `program/src/processor.rs:1189`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
validator_stake_account_info AccountInfo read-only [program/src/processor.rs:1189]
constraint: address = validator_stake_address == * validator_stake_account_info . key [program/src/processor.rs:68-78] at helper
guard: validator_stake_address == *validator_stake_account_info.key [program/src/processor.rs:68-78] at helper
bound to: nothing
```

**Pinned source snippet:**
```text
1185:         let validator_list_info = next_account_info(account_info_iter)?;
1186:         let maybe_reserve_stake_info = fund_rent_exempt_reserve
1187:             .then(|| next_account_info(account_info_iter))
1188:             .transpose()?;
1189:         let validator_stake_account_info = next_account_info(account_info_iter)?;
1190:         let maybe_ephemeral_stake_account_info = maybe_ephemeral_stake_seed
1191:             .map(|_| next_account_info(account_info_iter))
1192:             .transpose()?;
1193:         let transient_stake_account_info = next_account_info(account_info_iter)?;
1194:         let clock_info = next_account_info(account_info_iter)?;
1195:         let clock = &Clock::from_account_info(clock_info)?;
1196:         let (rent, maybe_stake_history_info) =
1197:             if maybe_ephemeral_stake_seed.is_some() || fund_rent_exempt_reserve {
1198:                 (Rent::get()?, Some(next_account_info(account_info_iter)?))
1199:             } else {
1200:                 // legacy instruction takes the rent account
1201:                 let rent_info = next_account_info(account_info_iter)?;
1202:                 (Rent::from_account_info(rent_info)?, None)
1203:             };
1204:         let system_program_info = next_account_info(account_info_iter)?;
1205:         let stake_program_info = next_account_info(account_info_iter)?;
1206: 
1207:         check_system_program(system_program_info.key)?;
```

## Cell 1 — `solana` / `stake-pool`

- **Claim type:** `binding`

- **Cell ID:** `aaecbff6050bc927`
- **Repo:** https://github.com/solana-program/stake-pool @ `5492b68b37a10a13c7c662f0cc819048514ecb62`
- **Instruction:** `DecreaseValidatorStake`
- **Account / State:** `stake_pool_info`
- **Source span:** `program/src/processor.rs:1182`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
stake_pool_info AccountInfo read-only [program/src/processor.rs:1182]
constraint: owner = * program_id == * stake_pool_info . owner [program/src/processor.rs:180-189] at helper
guard: *program_id == *stake_pool_info.owner [program/src/processor.rs:180-189] at helper
bound to: nothing
```

**Pinned source snippet:**
```text
1178:         maybe_ephemeral_stake_seed: Option<u64>,
1179:         fund_rent_exempt_reserve: bool,
1180:     ) -> ProgramResult {
1181:         let account_info_iter = &mut accounts.iter();
1182:         let stake_pool_info = next_account_info(account_info_iter)?;
1183:         let staker_info = next_account_info(account_info_iter)?;
1184:         let withdraw_authority_info = next_account_info(account_info_iter)?;
1185:         let validator_list_info = next_account_info(account_info_iter)?;
1186:         let maybe_reserve_stake_info = fund_rent_exempt_reserve
1187:             .then(|| next_account_info(account_info_iter))
1188:             .transpose()?;
1189:         let validator_stake_account_info = next_account_info(account_info_iter)?;
1190:         let maybe_ephemeral_stake_account_info = maybe_ephemeral_stake_seed
1191:             .map(|_| next_account_info(account_info_iter))
1192:             .transpose()?;
1193:         let transient_stake_account_info = next_account_info(account_info_iter)?;
1194:         let clock_info = next_account_info(account_info_iter)?;
1195:         let clock = &Clock::from_account_info(clock_info)?;
1196:         let (rent, maybe_stake_history_info) =
1197:             if maybe_ephemeral_stake_seed.is_some() || fund_rent_exempt_reserve {
1198:                 (Rent::get()?, Some(next_account_info(account_info_iter)?))
1199:             } else {
1200:                 // legacy instruction takes the rent account
```

## Cell 2 — `solana` / `stake-pool`

- **Claim type:** `binding`

- **Cell ID:** `bfc39ea7a9f79e40`
- **Repo:** https://github.com/solana-program/stake-pool @ `5492b68b37a10a13c7c662f0cc819048514ecb62`
- **Instruction:** `SetFundingAuthority`
- **Account / State:** `stake_pool_info`
- **Source span:** `program/src/processor.rs:3534`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
stake_pool_info AccountInfo writable [program/src/processor.rs:3534]
constraint: mut [program/src/processor.rs:3553] at helper
constraint: owner = * program_id == * stake_pool_info . owner [program/src/processor.rs:180-189] at helper
guard: stake_pool_info.writable [program/src/processor.rs:3556] at helper
guard: *program_id == *stake_pool_info.owner [program/src/processor.rs:180-189] at helper
bound to: nothing
```

**Pinned source snippet:**
```text
3530:         accounts: &[AccountInfo],
3531:         funding_type: FundingType,
3532:     ) -> ProgramResult {
3533:         let account_info_iter = &mut accounts.iter();
3534:         let stake_pool_info = next_account_info(account_info_iter)?;
3535:         let manager_info = next_account_info(account_info_iter)?;
3536: 
3537:         let new_authority = next_account_info(account_info_iter)
3538:             .ok()
3539:             .map(|new_authority_account_info| *new_authority_account_info.key);
3540: 
3541:         check_account_owner(stake_pool_info, program_id)?;
3542:         let mut stake_pool = try_from_slice_unchecked::<StakePool>(&stake_pool_info.data.borrow())?;
3543:         if !stake_pool.is_valid() {
3544:             return Err(StakePoolError::InvalidState.into());
3545:         }
3546:         stake_pool.check_manager(manager_info)?;
3547:         match funding_type {
3548:             FundingType::StakeDeposit => {
3549:                 stake_pool.stake_deposit_authority = new_authority.unwrap_or(
3550:                     find_deposit_authority_program_address(program_id, stake_pool_info.key).0,
3551:                 );
3552:             }
```

## Cell 3 — `solana` / `stake-pool`

- **Claim type:** `binding`

- **Cell ID:** `85e0065fa01c0c06`
- **Repo:** https://github.com/solana-program/stake-pool @ `5492b68b37a10a13c7c662f0cc819048514ecb62`
- **Instruction:** `WithdrawStakeWithSlippage`
- **Account / State:** `validator_list_info`
- **Source span:** `program/src/processor.rs:2802`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
validator_list_info AccountInfo writable [program/src/processor.rs:2802]
constraint: mut [program/src/processor.rs:2845] at helper
constraint: owner = * program_id == * validator_list_info . owner [program/src/processor.rs:180-189] at helper
guard: validator_list_info.writable [program/src/processor.rs:2845] at helper
guard: *program_id == *validator_list_info.owner [program/src/processor.rs:180-189] at helper
bound to: nothing
```

**Pinned source snippet:**
```text
2798:         minimum_lamports_out: Option<u64>,
2799:     ) -> ProgramResult {
2800:         let account_info_iter = &mut accounts.iter();
2801:         let stake_pool_info = next_account_info(account_info_iter)?;
2802:         let validator_list_info = next_account_info(account_info_iter)?;
2803:         let withdraw_authority_info = next_account_info(account_info_iter)?;
2804:         let stake_split_from = next_account_info(account_info_iter)?;
2805:         let stake_split_to = next_account_info(account_info_iter)?;
2806:         let user_stake_authority_info = next_account_info(account_info_iter)?;
2807:         let user_transfer_authority_info = next_account_info(account_info_iter)?;
2808:         let burn_from_pool_info = next_account_info(account_info_iter)?;
2809:         let manager_fee_info = next_account_info(account_info_iter)?;
2810:         let pool_mint_info = next_account_info(account_info_iter)?;
2811:         let clock_info = next_account_info(account_info_iter)?;
2812:         let clock = &Clock::from_account_info(clock_info)?;
2813:         let token_program_info = next_account_info(account_info_iter)?;
2814:         let stake_program_info = next_account_info(account_info_iter)?;
2815: 
2816:         let rent = Rent::get()?;
2817: 
2818:         check_stake_program(stake_program_info.key)?;
2819:         check_account_owner(stake_pool_info, program_id)?;
2820:         let mut stake_pool = try_from_slice_unchecked::<StakePool>(&stake_pool_info.data.borrow())?;
```

## Cell 4 — `solana` / `stake-pool`

- **Claim type:** `unbound`

- **Cell ID:** `fec0e9af2c605da7`
- **Repo:** https://github.com/solana-program/stake-pool @ `5492b68b37a10a13c7c662f0cc819048514ecb62`
- **Instruction:** `DepositStakeWithSlippage`
- **Account / State:** `referrer_fee_info`
- **Source span:** `program/src/processor.rs:2396`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
referrer_fee_info AccountInfo read-only [program/src/processor.rs:2396]
accounts with no binding to anything: includes referrer_fee_info
```

**Pinned source snippet:**
```text
2392:         let validator_stake_account_info = next_account_info(account_info_iter)?;
2393:         let reserve_stake_account_info = next_account_info(account_info_iter)?;
2394:         let dest_user_pool_info = next_account_info(account_info_iter)?;
2395:         let manager_fee_info = next_account_info(account_info_iter)?;
2396:         let referrer_fee_info = next_account_info(account_info_iter)?;
2397:         let pool_mint_info = next_account_info(account_info_iter)?;
2398:         let clock_info = next_account_info(account_info_iter)?;
2399:         let clock = &Clock::from_account_info(clock_info)?;
2400:         let stake_history_info = next_account_info(account_info_iter)?;
2401:         let token_program_info = next_account_info(account_info_iter)?;
2402:         let stake_program_info = next_account_info(account_info_iter)?;
2403: 
2404:         check_stake_program(stake_program_info.key)?;
2405: 
2406:         check_account_owner(stake_pool_info, program_id)?;
2407:         let mut stake_pool = try_from_slice_unchecked::<StakePool>(&stake_pool_info.data.borrow())?;
2408:         if !stake_pool.is_valid() {
2409:             return Err(StakePoolError::InvalidState.into());
2410:         }
2411: 
2412:         stake_pool.check_authority_withdraw(
2413:             withdraw_authority_info.key,
2414:             program_id,
```

## Cell 5 — `solana` / `stake-pool`

- **Claim type:** `unbound`

- **Cell ID:** `b3a65dc2d81c6749`
- **Repo:** https://github.com/solana-program/stake-pool @ `5492b68b37a10a13c7c662f0cc819048514ecb62`
- **Instruction:** `DecreaseValidatorStake`
- **Account / State:** `clock_info`
- **Source span:** `program/src/processor.rs:1194`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
clock_info AccountInfo read-only [program/src/processor.rs:1194]
accounts with no binding to anything: includes clock_info
```

**Pinned source snippet:**
```text
1190:         let maybe_ephemeral_stake_account_info = maybe_ephemeral_stake_seed
1191:             .map(|_| next_account_info(account_info_iter))
1192:             .transpose()?;
1193:         let transient_stake_account_info = next_account_info(account_info_iter)?;
1194:         let clock_info = next_account_info(account_info_iter)?;
1195:         let clock = &Clock::from_account_info(clock_info)?;
1196:         let (rent, maybe_stake_history_info) =
1197:             if maybe_ephemeral_stake_seed.is_some() || fund_rent_exempt_reserve {
1198:                 (Rent::get()?, Some(next_account_info(account_info_iter)?))
1199:             } else {
1200:                 // legacy instruction takes the rent account
1201:                 let rent_info = next_account_info(account_info_iter)?;
1202:                 (Rent::from_account_info(rent_info)?, None)
1203:             };
1204:         let system_program_info = next_account_info(account_info_iter)?;
1205:         let stake_program_info = next_account_info(account_info_iter)?;
1206: 
1207:         check_system_program(system_program_info.key)?;
1208:         check_stake_program(stake_program_info.key)?;
1209:         check_account_owner(stake_pool_info, program_id)?;
1210: 
1211:         let stake_pool = try_from_slice_unchecked::<StakePool>(&stake_pool_info.data.borrow())?;
1212:         if !stake_pool.is_valid() {
```

## Cell 6 — `solana` / `stake-pool`

- **Claim type:** `no_signer`

- **Cell ID:** `be63c94db6eac738`
- **Repo:** https://github.com/solana-program/stake-pool @ `5492b68b37a10a13c7c662f0cc819048514ecb62`
- **Instruction:** `WithdrawStakeWithSlippage`
- **Account / State:** `null`
- **Source span:** `program/src/processor.rs:581`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
no signer: this instruction calls another program, which may move tokens or lamports, and no account is declared or checked as a signer [program/src/processor.rs:581]; sinks: invoke
```

**Pinned source snippet:**
```text
 577:             &[],
 578:             amount,
 579:         )?;
 580: 
 581:         invoke(&ix, &[burn_account, mint, authority])
 582:     }
 583: 
 584:     /// Issue a SPL Token `MintTo` instruction.
 585:     #[allow(clippy::too_many_arguments)]
 586:     fn token_mint_to<'a>(
 587:         stake_pool: &Pubkey,
 588:         token_program: AccountInfo<'a>,
 589:         mint: AccountInfo<'a>,
 590:         destination: AccountInfo<'a>,
 591:         authority: AccountInfo<'a>,
 592:         authority_type: &[u8],
 593:         bump_seed: u8,
 594:         amount: u64,
 595:     ) -> Result<(), ProgramError> {
 596:         let authority_signature_seeds = [stake_pool.as_ref(), authority_type, &[bump_seed]];
 597:         let signers = &[&authority_signature_seeds[..]];
 598: 
 599:         let ix = spl_token_2022_interface::instruction::mint_to(
```

## Cell 7 — `solana` / `stake-pool`

- **Claim type:** `no_signer`

- **Cell ID:** `2f27e423cf038ac8`
- **Repo:** https://github.com/solana-program/stake-pool @ `5492b68b37a10a13c7c662f0cc819048514ecb62`
- **Instruction:** `DepositStakeWithSlippage`
- **Account / State:** `null`
- **Source span:** `program/src/processor.rs:500-508`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
no signer: this instruction calls another program, which may move tokens or lamports, and no account is declared or checked as a signer [program/src/processor.rs:500-508]; sinks: invoke-signed
```

**Pinned source snippet:**
```text
 496:             stake::state::StakeAuthorize::Staker,
 497:             None,
 498:         );
 499: 
 500:         invoke_signed(
 501:             &authorize_instruction,
 502:             &[
 503:                 stake_account.clone(),
 504:                 clock.clone(),
 505:                 stake_authority.clone(),
 506:             ],
 507:             signers,
 508:         )?;
 509: 
 510:         let authorize_instruction = stake::instruction::authorize(
 511:             stake_account.key,
 512:             stake_authority.key,
 513:             new_stake_authority,
 514:             stake::state::StakeAuthorize::Withdrawer,
 515:             None,
 516:         );
 517:         invoke_signed(
 518:             &authorize_instruction,
 519:             &[stake_account, clock, stake_authority],
 520:             signers,
 521:         )
 522:     }
 523: 
 524:     /// Issue stake::instruction::withdraw instruction to move additional
 525:     /// lamports
 526:     #[allow(clippy::too_many_arguments)]
```

## Cell 8 — `solana` / `stake-pool`

- **Claim type:** `binding`

- **Cell ID:** `c50bc71dcb6c282f`
- **Repo:** https://github.com/solana-program/stake-pool @ `5492b68b37a10a13c7c662f0cc819048514ecb62`
- **Instruction:** `UpdateValidatorListBalance`
- **Account / State:** `validator_list_info`
- **Source span:** `program/src/processor.rs:1854`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
validator_list_info AccountInfo writable [program/src/processor.rs:1854]
constraint: mut [program/src/processor.rs:1895] at helper
constraint: owner = * program_id == * validator_list_info . owner [program/src/processor.rs:180-189] at helper
guard: validator_list_info.writable [program/src/processor.rs:1895] at helper
guard: *program_id == *validator_list_info.owner [program/src/processor.rs:180-189] at helper
bound to: nothing
```

**Pinned source snippet:**
```text
1850:     ) -> ProgramResult {
1851:         let account_info_iter = &mut accounts.iter();
1852:         let stake_pool_info = next_account_info(account_info_iter)?;
1853:         let withdraw_authority_info = next_account_info(account_info_iter)?;
1854:         let validator_list_info = next_account_info(account_info_iter)?;
1855:         let reserve_stake_info = next_account_info(account_info_iter)?;
1856:         let clock_info = next_account_info(account_info_iter)?;
1857:         let clock = &Clock::from_account_info(clock_info)?;
1858:         let stake_history_info = next_account_info(account_info_iter)?;
1859:         let stake_program_info = next_account_info(account_info_iter)?;
1860:         let validator_stake_accounts = account_info_iter.as_slice();
1861: 
1862:         let rent = Rent::get()?;
1863: 
1864:         check_account_owner(stake_pool_info, program_id)?;
1865:         let stake_pool = try_from_slice_unchecked::<StakePool>(&stake_pool_info.data.borrow())?;
1866:         if !stake_pool.is_valid() {
1867:             return Err(StakePoolError::InvalidState.into());
1868:         }
1869:         stake_pool.check_validator_list(validator_list_info)?;
1870:         stake_pool.check_authority_withdraw(
1871:             withdraw_authority_info.key,
1872:             program_id,
```

## Cell 9 — `solana` / `stake-pool`

- **Claim type:** `binding`

- **Cell ID:** `0afae8c05279d052`
- **Repo:** https://github.com/solana-program/stake-pool @ `5492b68b37a10a13c7c662f0cc819048514ecb62`
- **Instruction:** `UpdateTokenMetadata`
- **Account / State:** `stake_pool_info`
- **Source span:** `program/src/processor.rs:3381`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
stake_pool_info AccountInfo read-only [program/src/processor.rs:3381]
constraint: owner = * program_id == * stake_pool_info . owner [program/src/processor.rs:180-189] at helper
guard: *program_id == *stake_pool_info.owner [program/src/processor.rs:180-189] at helper
bound to: nothing
```

**Pinned source snippet:**
```text
3377:         uri: String,
3378:     ) -> ProgramResult {
3379:         let account_info_iter = &mut accounts.iter();
3380: 
3381:         let stake_pool_info = next_account_info(account_info_iter)?;
3382:         let manager_info = next_account_info(account_info_iter)?;
3383:         let withdraw_authority_info = next_account_info(account_info_iter)?;
3384:         let metadata_info = next_account_info(account_info_iter)?;
3385:         let mpl_token_metadata_program_info = next_account_info(account_info_iter)?;
3386: 
3387:         check_account_owner(stake_pool_info, program_id)?;
3388: 
3389:         check_mpl_metadata_program(mpl_token_metadata_program_info.key)?;
3390: 
3391:         let stake_pool = try_from_slice_unchecked::<StakePool>(&stake_pool_info.data.borrow())?;
3392:         if !stake_pool.is_valid() {
3393:             return Err(StakePoolError::InvalidState.into());
3394:         }
3395: 
3396:         stake_pool.check_manager(manager_info)?;
3397:         stake_pool.check_authority_withdraw(
3398:             withdraw_authority_info.key,
3399:             program_id,
```

## Cell 10 — `foundry` / `eas-contracts`

- **Claim type:** `binding`

- **Cell ID:** `0ef0e2b80a35b878`
- **Repo:** https://github.com/ethereum-attestation-service/eas-contracts @ `e6e970286ff18bbdfc5d8eff2742c5ece46040e4`
- **Instruction:** `EIP712Proxy::revokeByDelegation`
- **Account / State:** `self`
- **Source span:** `contracts/eip712/proxy/EIP712Proxy.sol:285-292`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
self Account<EIP712Proxy> writable [contracts/eip712/proxy/EIP712Proxy.sol:285-292]
constraint: mut [contracts/eip712/proxy/EIP712Proxy.sol:285-292] at attribute
guard: self._signatures [packedSignature] [contracts/eip712/proxy/EIP712Proxy.sol:439] at helper
bound to: nothing
```

**Pinned source snippet:**
```text
 281:     ///         },
 282:     ///         revoker: '0x244934dd3e31bE2c81f84ECf0b3E6329F5381992',
 283:     ///         deadline: 1673891048
 284:     ///     })
 285:     function revokeByDelegation(DelegatedProxyRevocationRequest calldata delegatedRequest) public payable virtual {
 286:         _verifyRevoke(delegatedRequest);
 287: 
 288:         return
 289:             _eas.revoke{ value: msg.value }(
 290:                 RevocationRequest({ schema: delegatedRequest.schema, data: delegatedRequest.data })
 291:             );
 292:     }
 293: 
 294:     /// @notice Revokes existing attestations to multiple schemas via provided EIP712 signatures.
 295:     /// @param multiDelegatedRequests The arguments of the delegated multi revocation attestation requests. The requests
 296:     ///     should be grouped by distinct schema ids to benefit from the best batching optimization.
 297:     ///
 298:     /// Example:
 299:     ///     multiRevokeByDelegation([{
 300:     ///         schema: '0x8e72f5bc0a8d4be6aa98360baa889040c50a0e51f32dbf0baa5199bd93472ebc',
 301:     ///         data: [{
 302:     ///             uid: '0x211296a1ca0d7f9f2cfebf0daaa575bea9b20e968d81aef4e743d699c6ac4b25',
 303:     ///             value: 1000
 304:     ///         },
 305:     ///         {
 306:     ///             uid: '0xe160ac1bd3606a287b4d53d5d1d6da5895f65b4b4bab6d93aaf5046e48167ade',
 307:     ///             value: 0
 308:     ///         }],
 309:     ///         signatures: [{
 310:     ///             v: 28,
```

## Cell 11 — `foundry` / `seaport`

- **Claim type:** `binding`

- **Cell ID:** `5112e269135adf2c`
- **Repo:** https://github.com/ProjectOpenSea/seaport @ `cb29ff3fe46784761669a02daa7c990e3eb969a1`
- **Instruction:** `PausableZoneController::createZone`
- **Account / State:** `self`
- **Source span:** `contracts/zones/PausableZoneController.sol:81-116`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
self Account<PausableZoneController> read-only [contracts/zones/PausableZoneController.sol:81-116]
constraint: constraint = self._owner == msg_sender.key() [contracts/zones/PausableZoneController.sol:81-116] at attribute
guard: msg_sender != self._owner [contracts/zones/PausableZoneController.sol:85] at handler
bound to: msg_sender (field equality); msg_sender (guard `signer`)
```

**Pinned source snippet:**
```text
  77:      * @param salt The salt to be used to derive the zone address
  78:      *
  79:      * @return derivedAddress The derived address for the zone.
  80:      */
  81:     function createZone(
  82:         bytes32 salt
  83:     ) external override returns (address derivedAddress) {
  84:         // Ensure the caller is the owner.
  85:         if (msg.sender != _owner) {
  86:             revert CallerIsNotOwner();
  87:         }
  88: 
  89:         // Derive the PausableZone address.
  90:         // This expression demonstrates address computation but is not required.
  91:         derivedAddress = address(
  92:             uint160(
  93:                 uint256(
  94:                     keccak256(
  95:                         abi.encodePacked(
  96:                             bytes1(0xff),
  97:                             address(this),
  98:                             salt,
  99:                             zoneCreationCode
 100:                         )
 101:                     )
 102:                 )
 103:             )
 104:         );
 105: 
 106:         // Revert if a zone is already deployed to the derived address.
 107:         if (derivedAddress.code.length != 0) {
 108:             revert ZoneAlreadyExists(derivedAddress);
 109:         }
 110: 
 111:         // Deploy the zone using the supplied salt.
 112:         new PausableZone{ salt: salt }();
 113: 
 114:         // Emit an event signifying that the zone was created.
 115:         emit ZoneCreated(derivedAddress, salt);
 116:     }
 117: 
 118:     /**
 119:      * @notice Pause orders on a given zone.
 120:      *
 121:      * @param zone The address of the zone to be paused.
 122:      *
 123:      * @return success A boolean indicating the zone has been paused.
 124:      */
 125:     function pause(
 126:         address zone
 127:     ) external override isPauser returns (bool success) {
 128:         // Call pause on the given zone.
 129:         PausableZone(zone).pause();
 130: 
 131:         // Return a boolean indicating the pause was successful.
 132:         success = true;
 133:     }
 134: 
```

## Cell 12 — `foundry` / `eas-contracts`

- **Claim type:** `binding`

- **Cell ID:** `6032c78d800ffcc3`
- **Repo:** https://github.com/ethereum-attestation-service/eas-contracts @ `e6e970286ff18bbdfc5d8eff2742c5ece46040e4`
- **Instruction:** `EAS::multiAttestByDelegation`
- **Account / State:** `self`
- **Source span:** `contracts/EAS.sol:168-235`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
self Account<EAS> writable [contracts/EAS.sol:168-235]
constraint: mut [contracts/EAS.sol:168-235] at attribute
bound to: nothing
```

**Pinned source snippet:**
```text
 164:         return _mergeUIDs(totalUIDs, totalUIDCount);
 165:     }
 166: 
 167:     /// @inheritdoc IEAS
 168:     function multiAttestByDelegation(
 169:         MultiDelegatedAttestationRequest[] calldata multiDelegatedRequests
 170:     ) external payable returns (bytes32[] memory) {
 171:         // Since a multi-attest call is going to make multiple attestations for multiple schemas, we'd need to collect
 172:         // all the returned UIDs into a single list.
 173:         uint256 length = multiDelegatedRequests.length;
 174:         bytes32[][] memory totalUIDs = new bytes32[][](length);
 175:         uint256 totalUIDCount = 0;
 176: 
 177:         // We are keeping track of the total available ETH amount that can be sent to resolvers and will keep deducting
 178:         // from it to verify that there isn't any attempt to send too much ETH to resolvers. Please note that unless
 179:         // some ETH was stuck in the contract by accident (which shouldn't happen in normal conditions), it won't be
 180:         // possible to send too much ETH anyway.
 181:         uint256 availableValue = msg.value;
 182: 
 183:         for (uint256 i = 0; i < length; ++i) {
 184:             // The last batch is handled slightly differently: if the total available ETH wasn't spent in full and there
 185:             // is a remainder - it will be refunded back to the attester (something that we can only verify during the
 186:             // last and final batch).
 187:             bool last;
 188:             unchecked {
 189:                 last = i == length - 1;
 190:             }
 191: 
 192:             MultiDelegatedAttestationRequest calldata multiDelegatedRequest = multiDelegatedRequests[i];
 193:             AttestationRequestData[] calldata data = multiDelegatedRequest.data;
 194: 
 195:             // Ensure that no inputs are missing.
 196:             uint256 dataLength = data.length;
 197:             if (dataLength == 0 || dataLength != multiDelegatedRequest.signatures.length) {
 198:                 revert InvalidLength();
 199:             }
 200: 
 201:             // Verify signatures. Please note that the signatures are assumed to be signed with increasing nonces.
 202:             for (uint256 j = 0; j < dataLength; ++j) {
 203:                 _verifyAttest(
 204:                     DelegatedAttestationRequest({
 205:                         schema: multiDelegatedRequest.schema,
 206:                         data: data[j],
 207:                         signature: multiDelegatedRequest.signatures[j],
 208:                         attester: multiDelegatedRequest.attester,
 209:                         deadline: multiDelegatedRequest.deadline
 210:                     })
 211:                 );
 212:             }
 213: 
 214:             // Process the current batch of attestations.
 215:             AttestationsResult memory res = _attest(
 216:                 multiDelegatedRequest.schema,
 217:                 data,
 218:                 multiDelegatedRequest.attester,
 219:                 availableValue,
 220:                 last
 221:             );
 222: 
 223:             // Ensure to deduct the ETH that was forwarded to the resolver during the processing of this batch.
 224:             availableValue -= res.usedValue;
 225: 
 226:             // Collect UIDs (and merge them later).
 227:             totalUIDs[i] = res.uids;
 228:             unchecked {
 229:                 totalUIDCount += res.uids.length;
 230:             }
 231:         }
 232: 
 233:         // Merge all the collected UIDs and return them as a flatten array.
 234:         return _mergeUIDs(totalUIDs, totalUIDCount);
 235:     }
 236: 
 237:     /// @inheritdoc IEAS
 238:     function revoke(RevocationRequest calldata request) external payable {
 239:         RevocationRequestData[] memory data = new RevocationRequestData[](1);
 240:         data[0] = request.data;
 241: 
 242:         _revoke(request.schema, data, msg.sender, msg.value, true);
 243:     }
 244: 
 245:     /// @inheritdoc IEAS
 246:     function revokeByDelegation(DelegatedRevocationRequest calldata delegatedRequest) external payable {
 247:         _verifyRevoke(delegatedRequest);
 248: 
 249:         RevocationRequestData[] memory data = new RevocationRequestData[](1);
 250:         data[0] = delegatedRequest.data;
 251: 
 252:         _revoke(delegatedRequest.schema, data, delegatedRequest.revoker, msg.value, true);
 253:     }
```

## Cell 13 — `foundry` / `seaport`

- **Claim type:** `binding`

- **Cell ID:** `2336e737a29e087e`
- **Repo:** https://github.com/ProjectOpenSea/seaport @ `cb29ff3fe46784761669a02daa7c990e3eb969a1`
- **Instruction:** `PausableZone::executeMatchAdvancedOrders`
- **Account / State:** `self`
- **Source span:** `contracts/zones/PausableZone.sol:210-231`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
self Account<PausableZone> read-only [contracts/zones/PausableZone.sol:210-231]
constraint: constraint = self._controller == msg_sender.key() [contracts/zones/PausableZone.sol:210-231] at attribute
constraint: constraint = self.operator == msg_sender.key() [contracts/zones/PausableZone.sol:210-231] at attribute
guard: msg_sender != self.operator && msg_sender != self._controller [contracts/zones/PausableZone.sol:57] at helper
guard: self.isPaused [contracts/zones/PausableZone.sol:70] at helper
bound to: msg_sender (field equality); msg_sender (guard `signer`)
```

**Pinned source snippet:**
```text
 206:      * @return executions An array of elements indicating the sequence of
 207:      *                    transfers performed as part of matching the given
 208:      *                    orders.
 209:      */
 210:     function executeMatchAdvancedOrders(
 211:         SeaportInterface seaport,
 212:         AdvancedOrder[] calldata orders,
 213:         CriteriaResolver[] calldata criteriaResolvers,
 214:         Fulfillment[] calldata fulfillments
 215:     )
 216:         external
 217:         payable
 218:         override
 219:         isOperator
 220:         isNotPaused
 221:         returns (Execution[] memory executions)
 222:     {
 223:         // Call matchAdvancedOrders on Seaport and return the sequence of
 224:         // transfers performed as part of matching the given orders.
 225:         executions = seaport.matchAdvancedOrders{ value: msg.value }(
 226:             orders,
 227:             criteriaResolvers,
 228:             fulfillments,
 229:             msg.sender
 230:         );
 231:     }
 232: 
 233:     function authorizeOrder(
 234:         ZoneParameters calldata
 235:     ) external view isNotPaused returns (bytes4) {
 236:         return this.authorizeOrder.selector;
 237:     }
 238: 
 239:     /**
 240:      * @notice Check if a given order including extraData is currently valid.
 241:      *
 242:      * @dev This function is called by Seaport whenever any extraData is
 243:      *      provided by the caller.
 244:      *
 245:      * @custom:param zoneParameters A struct that provides context about the
 246:      *                              order fulfillment and any supplied
 247:      *                              extraData, as well as all order hashes
 248:      *                              fulfilled in a call to a match or
 249:      *                              fulfillAvailable method.
```

## Cell 14 — `foundry` / `seaport`

- **Claim type:** `unbound`

- **Cell ID:** `3a1cb56e1bac031e`
- **Repo:** https://github.com/ProjectOpenSea/seaport @ `cb29ff3fe46784761669a02daa7c990e3eb969a1`
- **Instruction:** `ReferenceConsideration::validate`
- **Account / State:** `orders`
- **Source span:** `reference/ReferenceConsideration.sol:550`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
orders Other<Order [ ]> read-only [reference/ReferenceConsideration.sol:550]
accounts with no binding to anything: includes orders
```

**Pinned source snippet:**
```text
 546:      *
 547:      * @return validated A boolean indicating whether the supplied orders have
 548:      *         been successfully validated.
 549:      */
 550:     function validate(Order[] calldata orders)
 551:         external
 552:         override
 553:         notEntered
 554:         returns (bool validated)
 555:     {
 556:         // Validate the orders.
 557:         validated = _validate(orders);
 558:     }
 559: 
 560:     /**
 561:      * @notice Cancel all orders from a given offerer with a given zone in bulk
 562:      *         by incrementing a counter. Note that only the offerer may
 563:      *         increment the counter.
 564:      *
 565:      * @return newCounter The new counter.
 566:      */
 567:     function incrementCounter()
 568:         external
```

## Cell 15 — `foundry` / `eas-contracts`

- **Claim type:** `unbound`

- **Cell ID:** `8189d3197abf98b4`
- **Repo:** https://github.com/ethereum-attestation-service/eas-contracts @ `e6e970286ff18bbdfc5d8eff2742c5ece46040e4`
- **Instruction:** `SchemaRegistry::register`
- **Account / State:** `resolver`
- **Source span:** `contracts/SchemaRegistry.sol:23`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
resolver Other<ISchemaResolver> read-only [contracts/SchemaRegistry.sol:23]
accounts with no binding to anything: includes resolver
```

**Pinned source snippet:**
```text
  19:     /// @dev Creates a new SchemaRegistry instance.
  20:     constructor() Semver(1, 4, 0) {}
  21: 
  22:     /// @inheritdoc ISchemaRegistry
  23:     function register(string calldata schema, ISchemaResolver resolver, bool revocable) external returns (bytes32) {
  24:         SchemaRecord memory schemaRecord = SchemaRecord({
  25:             uid: EMPTY_UID,
  26:             schema: schema,
  27:             resolver: resolver,
  28:             revocable: revocable
  29:         });
  30: 
  31:         bytes32 uid = _getUID(schemaRecord);
  32:         if (_registry[uid].uid != EMPTY_UID) {
  33:             revert AlreadyExists();
  34:         }
  35: 
  36:         schemaRecord.uid = uid;
  37:         _registry[uid] = schemaRecord;
  38: 
  39:         emit Registered(uid, msg.sender, schemaRecord);
  40: 
  41:         return uid;
```

## Cell 16 — `foundry` / `seaport`

- **Claim type:** `disagreement`

- **Cell ID:** `15479f0bef0c8d0d`
- **Repo:** https://github.com/ProjectOpenSea/seaport @ `cb29ff3fe46784761669a02daa7c990e3eb969a1`
- **Instruction:** `PausableZoneController::acceptOwnership`
- **Account / State:** `PausableZoneController`
- **Source span:** `contracts/zones/PausableZoneController.sol:291-308`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
disagreement on PausableZoneController: _owner == msg_sender.key()
enforced in: PausableZoneController::assignOperator, PausableZoneController::assignPauser, PausableZoneController::cancelOrders, PausableZoneController::cancelOwnershipTransfer, PausableZoneController::createZone, PausableZoneController::executeMatchAdvancedOrders, PausableZoneController::executeMatchOrders, PausableZoneController::pause, PausableZoneController::transferOwnership
missing in: PausableZoneController::acceptOwnership
```

**Pinned source snippet:**
```text
 287:      * @notice Accept ownership of this contract. Only the account that the
 288:      *         current owner has set as the new potential owner may call this
 289:      *         function.
 290:      */
 291:     function acceptOwnership() external override {
 292:         // Ensure the caller is the potential owner.
 293:         if (msg.sender != _potentialOwner) {
 294:             revert CallerIsNotPotentialOwner();
 295:         }
 296: 
 297:         // Emit an event indicating that the potential owner has been cleared.
 298:         emit PotentialOwnerUpdated(address(0));
 299: 
 300:         // Clear the current new potential owner
 301:         delete _potentialOwner;
 302: 
 303:         // Emit an event indicating ownership has been transferred.
 304:         emit OwnershipTransferred(_owner, msg.sender);
 305: 
 306:         // Set the caller as the owner of this contract.
 307:         _owner = msg.sender;
 308:     }
 309: 
 310:     /**
 311:      * @notice Assign the given address with the ability to pause the zone.
 312:      *
 313:      * @param pauserToAssign The address to assign the pauser role.
 314:      */
 315:     function assignPauser(address pauserToAssign) external override {
 316:         // Ensure the caller is the owner.
 317:         if (msg.sender != _owner) {
 318:             revert CallerIsNotOwner();
 319:         }
 320:         // Ensure the pauser to assign is not an invalid address.
 321:         if (pauserToAssign == address(0)) {
 322:             revert PauserCanNotBeSetAsZero();
 323:         }
 324: 
 325:         // Set the given account as the pauser.
 326:         _pauser = pauserToAssign;
```

## Cell 17 — `foundry` / `seaport`

- **Claim type:** `disagreement`

- **Cell ID:** `05cf49f43968041f`
- **Repo:** https://github.com/ProjectOpenSea/seaport @ `cb29ff3fe46784761669a02daa7c990e3eb969a1`
- **Instruction:** `PausableZoneController::transferOwnership`
- **Account / State:** `PausableZoneController`
- **Source span:** `contracts/zones/PausableZoneController.sol:252-267`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
disagreement on PausableZoneController: _potentialOwner == msg_sender.key()
enforced in: PausableZoneController::acceptOwnership
missing in: PausableZoneController::transferOwnership, PausableZoneController::cancelOwnershipTransfer, PausableZoneController::assignPauser
```

**Pinned source snippet:**
```text
 248:      *
 249:      * @param newPotentialOwner The address for which to initiate ownership
 250:      *                          transfer to.
 251:      */
 252:     function transferOwnership(address newPotentialOwner) external override {
 253:         // Ensure the caller is the owner.
 254:         if (msg.sender != _owner) {
 255:             revert CallerIsNotOwner();
 256:         }
 257:         // Ensure the new potential owner is not an invalid address.
 258:         if (newPotentialOwner == address(0)) {
 259:             revert OwnerCanNotBeSetAsZero();
 260:         }
 261: 
 262:         // Emit an event indicating that the potential owner has been updated.
 263:         emit PotentialOwnerUpdated(newPotentialOwner);
 264: 
 265:         // Set the new potential owner as the potential owner.
 266:         _potentialOwner = newPotentialOwner;
 267:     }
 268: 
 269:     /**
 270:      * @notice Clear the currently set potential owner, if any.
 271:      *         Only the owner of this contract may call this function.
 272:      */
 273:     function cancelOwnershipTransfer() external override {
 274:         // Ensure the caller is the current owner.
 275:         if (msg.sender != _owner) {
 276:             revert CallerIsNotOwner();
 277:         }
 278: 
 279:         // Emit an event indicating that the potential owner has been cleared.
 280:         emit PotentialOwnerUpdated(address(0));
 281: 
 282:         // Clear the current new potential owner.
 283:         delete _potentialOwner;
 284:     }
 285: 
```

## Cell 18 — `foundry` / `seaport`

- **Claim type:** `no_signer`

- **Cell ID:** `f9c66765c8afc234`
- **Repo:** https://github.com/ProjectOpenSea/seaport @ `cb29ff3fe46784761669a02daa7c990e3eb969a1`
- **Instruction:** `SeaportRouter::fulfillAvailableAdvancedOrders`
- **Account / State:** `null`
- **Source span:** `contracts/helpers/SeaportRouter.sol:243`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
no signer: this instruction moves tokens or lamports, and no account is declared or checked as a signer [contracts/helpers/SeaportRouter.sol:243]; sinks: call-value
```

**Pinned source snippet:**
```text
 239:      *      ether sent is more than the amount required to fulfill the order.
 240:      */
 241:     function _returnExcessEther() private {
 242:         // Send received funds back to msg.sender.
 243:         (bool success, bytes memory data) = payable(msg.sender).call{
 244:             value: address(this).balance
 245:         }("");
 246: 
 247:         // Revert with an error if the ether transfer failed.
 248:         if (!success) {
 249:             revert EtherReturnTransferFailed(
 250:                 msg.sender,
 251:                 address(this).balance,
 252:                 data
 253:             );
 254:         }
 255:     }
 256: }
```

## Cell 19 — `foundry` / `seaport`

- **Claim type:** `binding`

- **Cell ID:** `e047be51f05a0e0d`
- **Repo:** https://github.com/ProjectOpenSea/seaport @ `cb29ff3fe46784761669a02daa7c990e3eb969a1`
- **Instruction:** `PausableZoneController::assignPauser`
- **Account / State:** `self`
- **Source span:** `contracts/zones/PausableZoneController.sol:315-330`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
self Account<PausableZoneController> writable [contracts/zones/PausableZoneController.sol:315-330]
constraint: mut [contracts/zones/PausableZoneController.sol:315-330] at attribute
constraint: constraint = self._owner == msg_sender.key() [contracts/zones/PausableZoneController.sol:315-330] at attribute
guard: msg_sender != self._owner [contracts/zones/PausableZoneController.sol:317] at handler
bound to: msg_sender (field equality); msg_sender (guard `signer`)
```

**Pinned source snippet:**
```text
 311:      * @notice Assign the given address with the ability to pause the zone.
 312:      *
 313:      * @param pauserToAssign The address to assign the pauser role.
 314:      */
 315:     function assignPauser(address pauserToAssign) external override {
 316:         // Ensure the caller is the owner.
 317:         if (msg.sender != _owner) {
 318:             revert CallerIsNotOwner();
 319:         }
 320:         // Ensure the pauser to assign is not an invalid address.
 321:         if (pauserToAssign == address(0)) {
 322:             revert PauserCanNotBeSetAsZero();
 323:         }
 324: 
 325:         // Set the given account as the pauser.
 326:         _pauser = pauserToAssign;
 327: 
 328:         // Emit an event indicating the pauser has been assigned.
 329:         emit PauserUpdated(pauserToAssign);
 330:     }
 331: 
 332:     /**
 333:      * @notice Assign the given address with the ability to operate the
 334:      *         given zone.
 335:      *
 336:      * @param pausableZoneAddress The zone address to assign operator role.
 337:      * @param operatorToAssign    The address to assign as operator.
 338:      */
 339:     function assignOperator(
 340:         address pausableZoneAddress,
 341:         address operatorToAssign
 342:     ) external override {
 343:         // Ensure the caller is the owner.
 344:         if (msg.sender != _owner) {
 345:             revert CallerIsNotOwner();
 346:         }
 347:         // Create a zone object from the zone address.
 348:         PausableZone zone = PausableZone(pausableZoneAddress);
```

## Cell 20 — `vyper` / `curve-xdao`

- **Claim type:** `binding`

- **Cell ID:** `e49ef2213461db36`
- **Repo:** https://github.com/curvefi/curve-xdao @ `14a4d1ba8e7b011e4a2dcf6060e39cfee9786da2`
- **Instruction:** `LayerZeroBridgeCRV::retry`
- **Account / State:** `self`
- **Source span:** `contracts/bridges/LayerZeroBridgeCRV.vy:205-248`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
self Account<LayerZeroBridgeCRV> writable [contracts/bridges/LayerZeroBridgeCRV.vy:205-248]
constraint: mut [contracts/bridges/LayerZeroBridgeCRV.vy:205-248] at attribute
constraint: constraint = self.is_killed == msg_sender.key() [contracts/bridges/LayerZeroBridgeCRV.vy:205-248] at attribute
constraint: constraint = self.owner == msg_sender.key() [contracts/bridges/LayerZeroBridgeCRV.vy:205-248] at attribute
guard: not self.is_killed or msg_sender == self.owner [contracts/bridges/LayerZeroBridgeCRV.vy:210] at handler
guard: self.delayed[_nonce] == keccak256(_abi_encode(_timestamp, _receiver, _amount)) [contracts/bridges/LayerZeroBridgeCRV.vy:211] at handler
bound to: _receiver (guard `key-eq`); msg_sender (field equality); msg_sender (guard `signer`)
```

**Pinned source snippet:**
```text
 201:         ERC20(TOKEN).transfer(receiver, amount)
 202:         log BridgeReceived(receiver, amount)
 203: 
 204: 
 205: @external
 206: def retry(_nonce: uint64, _timestamp: uint256, _receiver: address, _amount: uint256):
 207:     """
 208:     @notice Retry a delayed bridge attempt.
 209:     """
 210:     assert not self.is_killed or msg.sender == self.owner
 211:     assert self.delayed[_nonce] == keccak256(_abi_encode(_timestamp, _receiver, _amount))
 212: 
 213:     self.delayed[_nonce] = empty(bytes32)
 214: 
 215:     period: uint256 = self.period
 216:     assert block.timestamp >= _timestamp + period
 217: 
 218:     cache: uint256 = self.cache
 219:     ts: uint256 = cache >> 192
 220:     available: uint256 = cache & convert(max_value(uint192), uint256)
 221: 
 222:     limit: uint256 = self.limit
 223: 
 224:     if period <= (block.timestamp - ts):
 225:         available = limit
 226:     else:
 227:         available = min(available + (limit * (block.timestamp - ts) / period), limit)
 228: 
 229:     amount: uint256 = _amount
 230:     if amount > available:
 231:         remainder: uint256 = amount - available
 232:         amount = available
 233:         available = 0
 234: 
 235:         # delay the remainder with the waiting period removed
 236:         self.delayed[_nonce] = keccak256(_abi_encode(_timestamp, _receiver, remainder))
 237:         log Delayed(_nonce, _receiver, remainder)
 238:     else:
 239:         available -= amount
 240: 
 241:     self.cache = (block.timestamp << 192) + available
 242: 
 243:     if amount != 0:
 244:         self.integrate_fraction[self] += amount
 245: 
 246:         Minter(MINTER).mint(self)
 247:         ERC20(TOKEN).transfer(_receiver, amount)
 248:         log BridgeReceived(_receiver, amount)
 249: 
 250: 
 251: @view
 252: @external
 253: def quote() -> uint256:
 254:     """
 255:     @notice Quote the cost to bridge tokens.
 256:     """
 257:     return LZEndpoint(LZ_ENDPOINT).estimateFees(
 258:         LZ_CHAIN_ID,
 259:         self,
 260:         _abi_encode(self, block.timestamp),
 261:         False,
 262:         concat(b"\x00\x01", convert(self.gas_limit, bytes32)),
 263:     )
 264: 
 265: 
 266: @view
```

## Cell 21 — `vyper` / `curve-xdao`

- **Claim type:** `binding`

- **Cell ID:** `b7f93e5aece074be`
- **Repo:** https://github.com/curvefi/curve-xdao @ `14a4d1ba8e7b011e4a2dcf6060e39cfee9786da2`
- **Instruction:** `CRVUSDLayerZeroBridgeETH::set_delay`
- **Account / State:** `self`
- **Source span:** `contracts/bridges/CRVUSDLayerZeroBridgeETH.vy:251-259`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
self Account<CRVUSDLayerZeroBridgeETH> writable [contracts/bridges/CRVUSDLayerZeroBridgeETH.vy:251-259]
constraint: mut [contracts/bridges/CRVUSDLayerZeroBridgeETH.vy:251-259] at attribute
constraint: constraint = self.owner == msg_sender.key() [contracts/bridges/CRVUSDLayerZeroBridgeETH.vy:251-259] at attribute
guard: msg_sender == self.owner [contracts/bridges/CRVUSDLayerZeroBridgeETH.vy:256] at handler
bound to: msg_sender (field equality); msg_sender (guard `signer`)
```

**Pinned source snippet:**
```text
 247:         adapter_params
 248:     )
 249: 
 250: 
 251: @external
 252: def set_delay(_delay: uint256):
 253:     """
 254:     @notice Set the delay for retrying a delayed bridge attempt
 255:     """
 256:     assert msg.sender == self.owner
 257: 
 258:     self.delay = _delay
 259:     log SetDelay(_delay)
 260: 
 261: 
 262: @external
 263: def set_limit(_limit: uint256):
 264:     """
 265:     @notice Set the issuance limit for the issuance interval
 266:     """
 267:     assert msg.sender == self.owner
 268: 
 269:     self.limit = _limit
 270:     log SetLimit(_limit)
 271: 
 272: 
 273: @external
 274: def set_killed(_killed: bool):
 275:     """
 276:     @notice Set the kill status of this side of the bridge
 277:     """
```

## Cell 22 — `vyper` / `curve-xdao`

- **Claim type:** `binding`

- **Cell ID:** `77c9d50335ef268a`
- **Repo:** https://github.com/curvefi/curve-xdao @ `14a4d1ba8e7b011e4a2dcf6060e39cfee9786da2`
- **Instruction:** `CCIPReceiver::ccipReceive`
- **Account / State:** `_message`
- **Source span:** `contracts/messengers/CCIPReceiver.vy:35`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
_message Other<Any2EVMMessage> read-only [contracts/messengers/CCIPReceiver.vy:35]
constraint: constraint = checked(_message) [contracts/messengers/CCIPReceiver.vy:35] at attribute
guard: _message.source_chain_selector == ROOT_CHAIN_SELECTOR [contracts/messengers/CCIPReceiver.vy:37] at handler
guard: _abi_decode(_message.sender, address) == ROOT_SENDER [contracts/messengers/CCIPReceiver.vy:38] at handler
bound to: nothing
```

**Pinned source snippet:**
```text
  31:     CCIP_ROUTER = _ccip_router
  32: 
  33: 
  34: @external
  35: def ccipReceive(_message: Any2EVMMessage):
  36:     assert msg.sender == CCIP_ROUTER
  37:     assert _message.source_chain_selector == ROOT_CHAIN_SELECTOR
  38:     assert _abi_decode(_message.sender, address) == ROOT_SENDER
  39: 
  40:     _: bool = raw_call(
  41:         ORACLE,
  42:         concat(method_id("commit_block_hash(uint256,bytes32)"), _message.data),
  43:         revert_on_failure=False
  44:     )
  45: 
  46: 
  47: @view
  48: @external
  49: def supportsInterface(_interface_id: bytes4) -> bool:
  50:     if _interface_id == 0xffffffff:
  51:         return False
  52:     return True
```

## Cell 23 — `vyper` / `curve-xdao`

- **Claim type:** `binding`

- **Cell ID:** `2b6593d89d392338`
- **Repo:** https://github.com/curvefi/curve-xdao @ `14a4d1ba8e7b011e4a2dcf6060e39cfee9786da2`
- **Instruction:** `MinterProxy::mint`
- **Account / State:** `msg_sender`
- **Source span:** `contracts/MinterProxy.vy:31-35`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
msg_sender Signer read-only, signer [contracts/MinterProxy.vy:31-35]
constraint: signer [contracts/MinterProxy.vy:31-35] at attribute
guard: self.is_minter[msg_sender] [contracts/MinterProxy.vy:33] at handler
bound to: self (guard `signer`)
```

**Pinned source snippet:**
```text
  27: 
  28:     self.owner = msg.sender
  29: 
  30: 
  31: @external
  32: def mint(_to: address, _value: uint256):
  33:     assert self.is_minter[msg.sender]
  34:     
  35:     MERC20(TOKEN).mint(_to, _value)
  36: 
  37: 
  38: @external
  39: def set_minter(_minter: address, _is_approved: bool):
  40:     assert msg.sender == self.owner
  41: 
  42:     self.is_minter[_minter] = _is_approved
  43: 
  44: 
  45: @external
  46: def commit_transfer_ownership(_future_owner: address):
  47:     """
  48:     @notice Transfer ownership to `_future_owner`
  49:     @param _future_owner The account to commit as the future owner
  50:     """
  51:     assert msg.sender == self.owner  # dev: only owner
  52: 
  53:     self.future_owner = _future_owner
```

## Cell 24 — `vyper` / `curve-xdao`

- **Claim type:** `unbound`

- **Cell ID:** `1b605fd314860ef0`
- **Repo:** https://github.com/curvefi/curve-xdao @ `14a4d1ba8e7b011e4a2dcf6060e39cfee9786da2`
- **Instruction:** `CCIPSender::set_router`
- **Account / State:** `_ccip_router`
- **Source span:** `contracts/messengers/CCIPSender.vy:134`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
_ccip_router UncheckedAccount read-only [contracts/messengers/CCIPSender.vy:134]
accounts with no binding to anything: includes _ccip_router
```

**Pinned source snippet:**
```text
 130:     log SetReceiver(_destination_chain_selector, _receiver)
 131: 
 132: 
 133: @external
 134: def set_router(_ccip_router: address):
 135:     """
 136:     @notice Set the CCIP router
 137:     @dev Necessary for any potential upgrades to the router tech
 138:     """
 139:     assert msg.sender == self.owner
 140: 
 141:     self.router = _ccip_router
 142:     log SetRouter(_ccip_router)
 143: 
 144: 
 145: @external
 146: def commit_transfer_ownership(_future_owner: address):
 147:     """
 148:     @notice Transfer ownership to `_future_owner`
 149:     @param _future_owner The account to commit as the future owner
 150:     """
 151:     assert msg.sender == self.owner  # dev: only owner
 152: 
```

## Cell 25 — `vyper` / `curve-xdao`

- **Claim type:** `unbound`

- **Cell ID:** `4eaa5ad6d9a23179`
- **Repo:** https://github.com/curvefi/curve-xdao @ `14a4d1ba8e7b011e4a2dcf6060e39cfee9786da2`
- **Instruction:** `GaugeTypeOracle::set_gauge_type`
- **Account / State:** `_gauge`
- **Source span:** `contracts/oracles/GaugeTypeOracle.vy:44`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
_gauge UncheckedAccount read-only [contracts/oracles/GaugeTypeOracle.vy:44]
accounts with no binding to anything: includes _gauge
```

**Pinned source snippet:**
```text
  40:     return self.gauge_type[_gauge] - 1
  41: 
  42: 
  43: @external
  44: def set_gauge_type(_gauge: address, _type: uint256):
  45:     """
  46:     @notice Set the gauge type of an account
  47:     @dev This method will increment the value of `_type` by 1 prior to storing,
  48:         since a value of 0 signifies an invalid gauge.
  49:     """
  50:     assert msg.sender in [self.owner, self.verifier]  # dev: only owner
  51: 
  52:     self.gauge_type[_gauge] = _type + 1
  53:     log SetGaugeType(_gauge, _type)
  54: 
  55: 
  56: @external
  57: def set_verifier(_verifier: address):
  58:     """
  59:     @notice Set the account with verifier permissions.
  60:     """
  61:     assert msg.sender == self.owner
  62: 
```

## Cell 26 — `vyper` / `curve-xdao`

- **Claim type:** `disagreement`

- **Cell ID:** `adb02117c6ec69c1`
- **Repo:** https://github.com/curvefi/curve-xdao @ `14a4d1ba8e7b011e4a2dcf6060e39cfee9786da2`
- **Instruction:** `MinterProxy::set_minter`
- **Account / State:** `MinterProxy`
- **Source span:** `contracts/MinterProxy.vy:38-42`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
disagreement on MinterProxy: is_minter == msg_sender.key()
enforced in: MinterProxy::mint
missing in: MinterProxy::set_minter, MinterProxy::commit_transfer_ownership, MinterProxy::accept_transfer_ownership
```

**Pinned source snippet:**
```text
  34:     
  35:     MERC20(TOKEN).mint(_to, _value)
  36: 
  37: 
  38: @external
  39: def set_minter(_minter: address, _is_approved: bool):
  40:     assert msg.sender == self.owner
  41: 
  42:     self.is_minter[_minter] = _is_approved
  43: 
  44: 
  45: @external
  46: def commit_transfer_ownership(_future_owner: address):
  47:     """
  48:     @notice Transfer ownership to `_future_owner`
  49:     @param _future_owner The account to commit as the future owner
  50:     """
  51:     assert msg.sender == self.owner  # dev: only owner
  52: 
  53:     self.future_owner = _future_owner
  54: 
  55: 
  56: @external
  57: def accept_transfer_ownership():
  58:     """
  59:     @notice Accept the transfer of ownership
  60:     @dev Only the committed future owner can call this function
```

## Cell 27 — `vyper` / `curve-xdao`

- **Claim type:** `disagreement`

- **Cell ID:** `edcd44311e9c2063`
- **Repo:** https://github.com/curvefi/curve-xdao @ `14a4d1ba8e7b011e4a2dcf6060e39cfee9786da2`
- **Instruction:** `CRVUSDLayerZeroBridge::retry`
- **Account / State:** `CRVUSDLayerZeroBridge`
- **Source span:** `contracts/bridges/CRVUSDLayerZeroBridge.vy:183-199`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
disagreement on CRVUSDLayerZeroBridge: LZ_ENDPOINT == msg_sender.key()
enforced in: CRVUSDLayerZeroBridge::lzReceive
missing in: CRVUSDLayerZeroBridge::retry, CRVUSDLayerZeroBridge::set_delay, CRVUSDLayerZeroBridge::set_limit, CRVUSDLayerZeroBridge::set_killed, CRVUSDLayerZeroBridge::commit_transfer_ownership, CRVUSDLayerZeroBridge::accept_transfer_ownership
```

**Pinned source snippet:**
```text
 179: 
 180:         log Issued(_nonce, receiver, amount)
 181: 
 182: 
 183: @external
 184: def retry(_nonce: uint64, _timestamp: uint256, _receiver: address, _amount: uint256):
 185:     """
 186:     @notice Retry a previously delayed bridge attempt
 187:     """
 188:     assert not self.is_killed  # dev: dead
 189: 
 190:     assert _timestamp + self.delay < block.timestamp  # dev: too soon
 191:     assert self.delayed[_nonce] == keccak256(
 192:         _abi_encode(_timestamp, _abi_encode(_receiver, _amount))
 193:     )  # dev: incorrect
 194: 
 195:     self.delayed[_nonce] = empty(bytes32)
 196: 
 197:     Minter(MINTER).mint(_receiver, _amount)
 198: 
 199:     log Issued(_nonce, _receiver, _amount)
 200: 
 201: 
 202: @view
 203: @external
 204: def quote(_native_amount: uint256 = 0) -> uint256:
 205:     """
 206:     @notice Quote the cost of calling the `bridge` method
 207:     """
 208:     adapter_params: Bytes[86] = b""
 209:     if _native_amount == 0:
 210:         adapter_params = concat(
 211:             b"\x00\x01",
 212:             convert(500_000, bytes32)
 213:         )
 214:     else:
 215:         adapter_params = concat(
 216:             b"\x00\x02",
 217:             convert(500_000, bytes32),
```

## Cell 28 — `vyper` / `curve-xdao`

- **Claim type:** `no_signer`

- **Cell ID:** `f09f259e1c1ce954`
- **Repo:** https://github.com/curvefi/curve-xdao @ `14a4d1ba8e7b011e4a2dcf6060e39cfee9786da2`
- **Instruction:** `CRVUSDLayerZeroBridgeETH::recover`
- **Account / State:** `null`
- **Source span:** `contracts/bridges/CRVUSDLayerZeroBridgeETH.vy:208`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
no signer: this instruction moves tokens or lamports, and no account is declared or checked as a signer [contracts/bridges/CRVUSDLayerZeroBridgeETH.vy:208]; sinks: call-value
```

**Pinned source snippet:**
```text
 204: 
 205:     assert self.failed[_nonce] == keccak256(_abi_encode(_receiver, _amount))
 206:     self.failed[_nonce] = empty(bytes32)
 207: 
 208:     Endpoint(LZ_ENDPOINT).send(
 209:         LZ_CHAIN_ID,
 210:         LZ_ADDRESS,
 211:         _abi_encode(_receiver, _amount),
 212:         msg.sender,
 213:         empty(address),
 214:         concat(
 215:             b"\x00\x01",
 216:             convert(500_000, bytes32)
 217:         ),
 218:         value=msg.value
 219:     )
 220: 
 221: 
 222: @view
 223: @external
 224: def quote(_native_amount: uint256 = 0) -> uint256:
 225:     """
 226:     @notice Quote the cost of calling the `bridge` method
```

## Cell 29 — `vyper` / `curve-xdao`

- **Claim type:** `no_signer`

- **Cell ID:** `f5e174c41b665f84`
- **Repo:** https://github.com/curvefi/curve-xdao @ `14a4d1ba8e7b011e4a2dcf6060e39cfee9786da2`
- **Instruction:** `CRVUSDLayerZeroBridgeETH::retry`
- **Account / State:** `null`
- **Source span:** `contracts/bridges/CRVUSDLayerZeroBridgeETH.vy:195`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
no signer: this instruction moves tokens or lamports, and no account is declared or checked as a signer [contracts/bridges/CRVUSDLayerZeroBridgeETH.vy:195]; sinks: erc20-transfer
```

**Pinned source snippet:**
```text
 191:     )  # dev: incorrect
 192: 
 193:     self.delayed[_nonce] = empty(bytes32)
 194: 
 195:     ERC20(CRVUSD).transfer(_receiver, _amount)
 196: 
 197:     log Issued(_nonce, _receiver, _amount)
 198: 
 199: 
 200: @payable
 201: @external
 202: def recover(_nonce: uint64, _receiver: address, _amount: uint256):
 203:     assert not self.is_killed  # dev: dead
 204: 
 205:     assert self.failed[_nonce] == keccak256(_abi_encode(_receiver, _amount))
 206:     self.failed[_nonce] = empty(bytes32)
 207: 
 208:     Endpoint(LZ_ENDPOINT).send(
 209:         LZ_CHAIN_ID,
 210:         LZ_ADDRESS,
 211:         _abi_encode(_receiver, _amount),
 212:         msg.sender,
 213:         empty(address),
```

## Cell 30 — `move` / `suins-contracts`

- **Claim type:** `binding`

- **Cell ID:** `472c65892cf5ad67`
- **Repo:** https://github.com/MystenLabs/suins-contracts @ `8992da1ff2f887d4b8880c8b2888ea7e39940b76`
- **Instruction:** `suins::assert_app_is_authorized`
- **Account / State:** `self`
- **Source span:** `packages/suins/sources/suins.move:143`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
self Account<SuiNS> read-only [packages/suins/sources/suins.move:143]
guard: self.is_app_authorized<App>() [packages/suins/sources/suins.move:144] at handler
bound to: nothing
```

**Pinned source snippet:**
```text
 139: }
 140: 
 141: /// Assert that an application is authorized to access protected features of
 142: /// the SuiNS. Aborts with `EAppNotAuthorized` if not.
 143: public fun assert_app_is_authorized<App: drop>(self: &SuiNS) {
 144:     assert!(self.is_app_authorized<App>(), EAppNotAuthorized);
 145: }
 146: 
 147: // === Protected features ===
 148: 
 149: /// Adds balance to the SuiNS.
 150: public fun app_add_balance<App: drop>(_: App, self: &mut SuiNS, balance: Balance<SUI>) {
 151:     self.assert_app_is_authorized<App>();
 152:     self.balance.join(balance);
 153: }
 154: 
 155: /// Adds a balance of type `T` to the SuiNS protocol as an authorized app.
 156: public fun app_add_custom_balance<App: drop, T>(self: &mut SuiNS, _: App, balance: Balance<T>) {
 157:     self.assert_app_is_authorized<App>();
 158:     let key = BalanceKey<T> {};
 159:     if (self.id.exists_(key)) {
 160:         let balances: &mut Balance<T> = self.id.borrow_mut(key);
 161:         balances.join(balance);
```

## Cell 31 — `move` / `suins-contracts`

- **Claim type:** `binding`

- **Cell ID:** `467da51542fb2831`
- **Repo:** https://github.com/MystenLabs/suins-contracts @ `8992da1ff2f887d4b8880c8b2888ea7e39940b76`
- **Instruction:** `payments::handle_payment_pro`
- **Account / State:** `payment`
- **Source span:** `packages/payments/sources/payments.move:130`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
payment Coin writable [packages/payments/sources/payments.move:130]
constraint: constraint = checked(payment) [packages/payments/sources/payments.move:130] at attribute
guard: payment.value() == target_currency_amount [packages/payments/sources/payments.move:145] at handler
bound to: nothing
```

**Pinned source snippet:**
```text
 126: public fun handle_payment_pro<T>(
 127:     suins: &mut SuiNS,
 128:     bbb_vault: &mut BBBVault,
 129:     mut intent: PaymentIntent,
 130:     mut payment: Coin<T>,
 131:     clock: &Clock,
 132:     price_info_object: &ProPriceInfoObject,
 133:     user_price_guard: u64,
 134:     ctx: &mut TxContext,
 135: ): Receipt {
 136:     let type_config = suins.get_config_for_type<T>();
 137:     type_config.apply_discount_if_eligible(suins, &mut intent);
 138: 
 139:     let target_currency_amount = calculate_price_pro<T>(
 140:         suins,
 141:         intent.request_data().base_amount(),
 142:         clock,
 143:         price_info_object,
 144:     );
 145:     assert!(payment.value() == target_currency_amount, EInsufficientPayment);
 146:     assert!(user_price_guard >= target_currency_amount, ESafeguardViolation); // price guard should be larger than the payment amount
 147: 
 148:     deposit_into_bbb_vault(suins, bbb_vault, &mut payment, ctx);
```

## Cell 32 — `move` / `suins-contracts`

- **Claim type:** `binding`

- **Cell ID:** `463dde0a248268d0`
- **Repo:** https://github.com/MystenLabs/suins-contracts @ `8992da1ff2f887d4b8880c8b2888ea7e39940b76`
- **Instruction:** `auction::place_bid`
- **Account / State:** `clock`
- **Source span:** `packages/suins/sources/deprecated/auction.move:133`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
clock Sysvar<Clock> read-only [packages/suins/sources/deprecated/auction.move:133]
guard: clock.timestamp_ms() <= end_timestamp_ms, EAuctionEnded [packages/suins/sources/deprecated/auction.move:151] at handler
bound to: nothing
```

**Pinned source snippet:**
```text
 129: public fun place_bid(
 130:     self: &mut AuctionHouse,
 131:     domain_name: String,
 132:     bid: Coin<SUI>,
 133:     clock: &Clock,
 134:     ctx: &mut TxContext,
 135: ) {
 136:     let domain = domain::new(domain_name);
 137:     let bidder = ctx.sender();
 138: 
 139:     assert!(self.auctions.contains(domain), EAuctionNotStarted);
 140: 
 141:     let Auction {
 142:         domain,
 143:         start_timestamp_ms,
 144:         mut end_timestamp_ms,
 145:         winner,
 146:         current_bid,
 147:         nft,
 148:     } = self.auctions.remove(domain);
 149: 
 150:     // Ensure that the auction is not over
 151:     assert!(clock.timestamp_ms() <= end_timestamp_ms, EAuctionEnded);
```

## Cell 33 — `move` / `suins-contracts`

- **Claim type:** `binding`

- **Cell ID:** `17526efacf633b51`
- **Repo:** https://github.com/MystenLabs/suins-contracts @ `8992da1ff2f887d4b8880c8b2888ea7e39940b76`
- **Instruction:** `bbb_cetus_registry::add`
- **Account / State:** `_cap`
- **Source span:** `packages/bbb/sources/cetus_registry.move:64`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
_cap Signer read-only, signer [packages/bbb/sources/cetus_registry.move:64]
constraint: signer [packages/bbb/sources/cetus_registry.move:64] at attribute
constraint: capability = BBBAdminCap [packages/bbb/sources/cetus_registry.move:64] at attribute
guard: _cap (BBBAdminCap) authorizes self [packages/bbb/sources/cetus_registry.move:64] at handler
guard: _cap (BBBAdminCap) authorizes swap [packages/bbb/sources/cetus_registry.move:64] at handler
bound to: self (guard `key-eq`); swap (guard `key-eq`)
```

**Pinned source snippet:**
```text
  60: // === admin functions ===
  61: 
  62: /// Add a swap to the registry.
  63: /// Errors if the coin pair already exists in the registry.
  64: public fun add(self: &mut CetusRegistry, _cap: &BBBAdminCap, swap: CetusSwap) {
  65:     let (new_in, new_out) = swap.input_output_types();
  66:     let already_exists = self.swaps.any!(|old| {
  67:         let (old_in, old_out) = old.input_output_types();
  68:         new_in == old_in && new_out == old_out
  69:     });
  70:     assert!(!already_exists, ECetusSwapAlreadyExists);
  71:     self.swaps.push_back(swap);
  72: }
  73: 
  74: /// Remove a swap from the registry.
  75: /// Errors if the coin pair doesn't exist in the registry.
  76: public fun remove<CoinIn, CoinOut>(self: &mut CetusRegistry, _cap: &BBBAdminCap) {
  77:     let type_in = type_name::get<CoinIn>();
  78:     let type_out = type_name::get<CoinOut>();
  79:     let idx = self.swaps.find_index!(|swap| {
  80:         let (swap_in, swap_out) = swap.input_output_types();
  81:         type_in == swap_in && type_out == swap_out
  82:     });
```

## Cell 34 — `move` / `suins-contracts`

- **Claim type:** `unbound`

- **Cell ID:** `cb8d89d4f33e4482`
- **Repo:** https://github.com/MystenLabs/suins-contracts @ `8992da1ff2f887d4b8880c8b2888ea7e39940b76`
- **Instruction:** `registry::unset_reverse_lookup`
- **Account / State:** `address`
- **Source span:** `packages/suins/sources/registry.move:273`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
address UncheckedAccount read-only [packages/suins/sources/registry.move:273]
accounts with no binding to anything: includes address
```

**Pinned source snippet:**
```text
 269:     record.set_target_address(new_target);
 270:     self.handle_invalidate_reverse_record(&domain, old_target, new_target);
 271: }
 272: 
 273: public fun unset_reverse_lookup(self: &mut Registry, address: address) {
 274:     self.reverse_registry.remove(address);
 275: }
 276: 
 277: /// Reverse lookup can only be set for the record that has the target address.
 278: public fun set_reverse_lookup(self: &mut Registry, address: address, domain: Domain) {
 279:     let record = &self.registry[domain];
 280:     let target = record.target_address();
 281: 
 282:     assert!(target.is_some(), ETargetNotSet);
 283:     assert!(some(address) == target, ERecordMismatch);
 284: 
 285:     if (self.reverse_registry.contains(address)) {
 286:         *self.reverse_registry.borrow_mut(address) = domain;
 287:     } else {
 288:         self.reverse_registry.add(address, domain);
 289:     };
 290: }
 291: 
```

## Cell 35 — `move` / `suins-contracts`

- **Claim type:** `unbound`

- **Cell ID:** `f92110c1bcaea2a7`
- **Repo:** https://github.com/MystenLabs/suins-contracts @ `8992da1ff2f887d4b8880c8b2888ea7e39940b76`
- **Instruction:** `config::is_valid_label`
- **Account / State:** `config`
- **Source span:** `packages/subdomains/sources/config.move:93`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
config Account<SubDomainConfig> read-only [packages/subdomains/sources/config.move:93]
accounts with no binding to anything: includes config
```

**Pinned source snippet:**
```text
  89: 
  90: /// Validate that the subdomain label (e.g. `sub` in `sub.example.sui`) is valid.
  91: /// We do not need to check for max length (64), as this is already checked
  92: /// in the `Domain` construction.
  93: public fun is_valid_label(domain: &Domain, config: &SubDomainConfig): bool {
  94:     // our label is the last vector element, as labels are stored in reverse order.
  95:     let label = domain.label(domain.number_of_levels() - 1);
  96:     label.length() >= (config.min_label_size as u64)
  97: }
```

## Cell 36 — `move` / `suins-contracts`

- **Claim type:** `disagreement`

- **Cell ID:** `ded295f12f5ec017`
- **Repo:** https://github.com/MystenLabs/suins-contracts @ `8992da1ff2f887d4b8880c8b2888ea7e39940b76`
- **Instruction:** `day_one::mint`
- **Account / State:** `DropList`
- **Source span:** `packages/day_one/sources/day_one.move:55-80`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
disagreement on DropList: capability == cap.key()
enforced in: day_one::setup
missing in: day_one::mint
```

**Pinned source snippet:**
```text
  51: 
  52: /// Mint the DayOne objects for the recipients. Can be triggered by anyone.
  53: /// The only functionality it has is mint the DayOne & send it to the an address
  54: /// that is part of the list.
  55: public fun mint(self: &mut DropList, mut recipients: vector<address>, ctx: &mut TxContext) {
  56:     let bytes = bcs::to_bytes(&recipients);
  57:     let hash = hash::blake2b256(&bytes);
  58: 
  59:     // fails if not found.
  60:     let lookup = df::remove_if_exists(&mut self.id, sui::address::from_bytes(hash));
  61:     assert!(lookup.is_some<bool>(), ENotFound);
  62: 
  63:     let mut i: u32 = self.total_minted;
  64: 
  65:     while (vector::length(&recipients) > 0) {
  66:         let recipient = recipients.pop_back();
  67:         transfer::public_transfer(
  68:             DayOne {
  69:                 id: object::new(ctx),
  70:                 active: false,
  71:                 serial: i + 1,
  72:             },
  73:             recipient,
  74:         );
  75:         i = i + 1;
  76:     };
  77: 
  78:     // assign i to total_minted.
  79:     self.total_minted = i
  80: }
  81: 
  82: /// Setup the airdrop module. This is called by the publisher.
  83: /// Hashes can be a vector of up to 1000 elements.
  84: /// Hashes needs to be generated by the `buffer` module.
  85: public fun setup(self: &mut DropList, cap: SetupCap, mut hashes: vector<address>) {
  86:     // verify we only pass less than 1000 hashes at the setup.
  87:     // That's the max amount of DFs we can create in a single run.
  88:     assert!(hashes.length() <= 1000, ETooManyHashes);
  89: 
  90:     let SetupCap { id } = cap;
  91:     id.delete();
  92: 
  93:     // attach every hash as a dynamic field to the `DropList` object;
  94:     while (hashes.length() > 0) {
  95:         df::add(&mut self.id, hashes.pop_back(), true);
  96:     };
  97: }
  98: 
```

## Cell 37 — `move` / `suins-contracts`

- **Claim type:** `disagreement`

- **Cell ID:** `33cf8c92b6cc708f`
- **Repo:** https://github.com/MystenLabs/suins-contracts @ `8992da1ff2f887d4b8880c8b2888ea7e39940b76`
- **Instruction:** `proposal_v2::vote`
- **Account / State:** `ProposalV2`
- **Source span:** `packages/voting/sources/early_voting/proposal_v2.move:142-197`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
disagreement on ProposalV2: capability == _.key()
enforced in: early_voting::add_proposal_v2
missing in: proposal_v2::vote, proposal_v2::finalize, proposal_v2::distribute_rewards, proposal_v2::claim_reward
```

**Pinned source snippet:**
```text
 138:     }
 139: }
 140: 
 141: /// Vote for a given proposal.
 142: public fun vote(
 143:     proposal: &mut ProposalV2,
 144:     config: &StakingConfig,
 145:     stats: &mut Stats,
 146:     batch: &mut StakingBatch,
 147:     opt: String,
 148:     clock: &Clock,
 149:     ctx: &mut TxContext,
 150: ) {
 151:     let sender = ctx.sender();
 152:     let option = voting_option::new(opt);
 153:     assert!(proposal.votes.contains(&option), ENotAvailableOption);
 154:     assert!(!proposal.is_end_time_reached(clock), EVotingPeriodExpired);
 155: 
 156:     // batches that have requested (or completed) cooldown can't vote
 157:     assert!(!batch.is_cooldown_requested(), EBatchInCooldown);
 158: 
 159:     // prevent double voting
 160:     assert!(!batch.is_voting(clock), EBatchIsVoting);
 161:     batch.set_voting_until_ms(proposal.end_time_ms, clock);
 162:     batch.set_last_vote(opt);
 163: 
 164:     // update proposal power
 165:     let batch_power = batch.power(config, clock);
 166:     proposal.total_power = proposal.total_power + batch_power;
 167: 
 168:     // update option power
 169:     let option_power = proposal.votes.get_mut(&option);
 170:     *option_power = *option_power + batch_power;
 171: 
 172:     // add new voter
 173:     if (!proposal.voters.contains(sender)) {
 174:         proposal.voter_powers.push_back(sender, 0);
 175:         proposal.voters.push_back(sender, vec_map::empty());
 176:     };
 177: 
 178:     // update user total power
 179:     let user_power = proposal.voter_powers.borrow_mut(sender);
 180:     *user_power = *user_power + batch_power;
 181: 
 182:     // update user power per option
 183:     let user_votes = proposal.voters.borrow_mut(sender);
 184:     if (!user_votes.contains(&option)) {
 185:         user_votes.insert(option, batch_power);
 186:     } else {
 187:         let vote = user_votes.get_mut(&option);
 188:         *vote = *vote + batch_power;
 189:     };
 190: 
 191:     // update option leaderboard
 192:     let leaderboard = proposal.vote_leaderboards.get_mut(&option);
 193:     leaderboard.add_if_eligible(sender, *user_votes.get(&option));
 194: 
 195:     // update user stats
 196:     stats.add_user_vote(sender, proposal.id.to_address(), batch_power, ctx);
 197: }
 198: 
 199: /// Finalize the proposal after the end time is reached and the threshold is
 200: /// reached. The winning option is the one with the highest votes, except for
 201: /// the abstain option which is ignored.
 202: public fun finalize(proposal: &mut ProposalV2, clock: &Clock, ctx: &mut TxContext) {
 203:     assert!(proposal.winning_option.is_none(), EProposalAlreadyFinalized);
 204:     proposal.finalize_internal(clock, ctx);
 205: }
 206: 
 207: /// Distribute NS rewards to all voters once voting has ended.
 208: /// Also finalize the proposal if needed.
 209: #[allow(lint(self_transfer))]
 210: public fun distribute_rewards(
 211:     proposal: &mut ProposalV2,
 212:     stats: &mut Stats,
 213:     clock: &Clock,
 214:     ctx: &mut TxContext,
 215: ) {
```

## Cell 38 — `move` / `suins-contracts`

- **Claim type:** `no_signer`

- **Cell ID:** `2333be792664fbe7`
- **Repo:** https://github.com/MystenLabs/suins-contracts @ `8992da1ff2f887d4b8880c8b2888ea7e39940b76`
- **Instruction:** `staking_batch::keep`
- **Account / State:** `null`
- **Source span:** `packages/voting/sources/staking/batch.move:91`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
no signer: this instruction moves tokens or lamports, and no account is declared or checked as a signer [packages/voting/sources/staking/batch.move:91]; sinks: token-transfer
```

**Pinned source snippet:**
```text
  87: }
  88: 
  89: /// transfer the batch to the sender
  90: public fun keep(batch: StakingBatch, ctx: &TxContext) {
  91:     transfer::transfer(batch, ctx.sender());
  92: }
  93: 
  94: /// Lock a staked batch, or extend the lock duration of a locked batch
  95: public fun lock(
  96:     batch: &mut StakingBatch,
  97:     config: &StakingConfig,
  98:     new_lock_months: u64,
  99:     clock: &Clock,
 100: ) {
 101:     assert!(!batch.is_voting(clock), EBatchIsVoting);
 102:     assert!(!batch.is_cooldown_requested(), ECooldownAlreadyRequested);
 103: 
 104:     assert!(new_lock_months <= config.max_lock_months(), ELockPeriodAboveMax);
 105: 
 106:     let old_unlock_ms = batch.unlock_ms;
 107:     let old_lock_months = (old_unlock_ms - batch.start_ms) / month_ms!();
 108:     assert!(new_lock_months > old_lock_months, ELockPeriodNotAboveCurrent);
 109: 
```

## Cell 39 — `move` / `suins-contracts`

- **Claim type:** `no_signer`

- **Cell ID:** `3a3ccc8b937dca9e`
- **Repo:** https://github.com/MystenLabs/suins-contracts @ `8992da1ff2f887d4b8880c8b2888ea7e39940b76`
- **Instruction:** `auction::place_bid`
- **Account / State:** `null`
- **Source span:** `packages/suins/sources/deprecated/auction.move:162`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
no signer: this instruction moves tokens or lamports, and no account is declared or checked as a signer [packages/suins/sources/deprecated/auction.move:162]; sinks: token-transfer
```

**Pinned source snippet:**
```text
 158:     let bid_amount = bid.value();
 159:     assert!(bid_amount > current_winning_bid, EBidAmountTooLow);
 160: 
 161:     // Return the previous winner their bid
 162:     sui::transfer::public_transfer(current_bid, winner);
 163: 
 164:     event::emit(BidEvent {
 165:         domain,
 166:         bid: bid_amount,
 167:         bidder,
 168:     });
 169: 
 170:     // If there is less than `AUCTION_MIN_QUIET_PERIOD_MS` time left on the
 171:     // auction
 172:     // then extend the auction so that there is `AUCTION_MIN_QUIET_PERIOD_MS`
 173:     // left.
 174:     // Auctions can't be finished until there is at least
 175:     // `AUCTION_MIN_QUIET_PERIOD_MS`
 176:     // time where there are no bids.
 177:     if (end_timestamp_ms - clock.timestamp_ms() < AUCTION_MIN_QUIET_PERIOD_MS) {
 178:         let new_end_timestamp_ms = clock.timestamp_ms() + AUCTION_MIN_QUIET_PERIOD_MS;
 179: 
 180:         // Only extend the auction if the new auction end time is before
```

## Cell 40 — `cosmwasm` / `cw-tokens`

- **Claim type:** `binding`

- **Cell ID:** `a9ea8b04cd80cd5e`
- **Repo:** https://github.com/CosmWasm/cw-tokens @ `1db4b7387953538d7a0123d3732385981d18db57`
- **Instruction:** `cw20-merkle-airdrop::execute::claim`
- **Account / State:** `info_sender`
- **Source span:** `contracts/cw20-merkle-airdrop/src/contract.rs:217-350`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
info_sender Signer read-only, signer [contracts/cw20-merkle-airdrop/src/contract.rs:217-350]
constraint: signer [contracts/cw20-merkle-airdrop/src/contract.rs:217-350] at attribute
guard: sig.extract_addr == info_sender.key() [contracts/cw20-merkle-airdrop/src/contract.rs:256-258] at handler
bound to: sig (guard `key-eq`)
```

**Pinned source snippet:**
```text
 213:         attr("total_amount", amount),
 214:     ]))
 215: }
 216: 
 217: pub fn execute_claim(
 218:     deps: DepsMut,
 219:     env: Env,
 220:     info: MessageInfo,
 221:     stage: u8,
 222:     amount: Uint128,
 223:     proof: Vec<String>,
 224:     sig_info: Option<SignatureInfo>,
 225: ) -> Result<Response, ContractError> {
 226:     // airdrop begun
 227:     let start = STAGE_START.may_load(deps.storage, stage)?;
 228:     if let Some(start) = start {
 229:         if !start.is_triggered(&env.block) {
 230:             return Err(ContractError::StageNotBegun { stage, start });
 231:         }
 232:     }
 233:     // not expired
 234:     let expiration = STAGE_EXPIRATION.load(deps.storage, stage)?;
 235:     if expiration.is_expired(&env.block) {
 236:         return Err(ContractError::StageExpired { stage, expiration });
 237:     }
 238: 
 239:     let is_paused = STAGE_PAUSED.load(deps.storage, stage)?;
 240:     if is_paused {
 241:         return Err(ContractError::StagePaused { stage });
 242:     }
 243: 
 244:     // if present verify signature and extract external address or use info.sender as proof
 245:     // if signature is not present in the message, verification will fail since info.sender is not present in the merkle root
 246:     let proof_addr = match sig_info {
 247:         None => info.sender.to_string(),
 248:         Some(sig) => {
 249:             // verify signature
 250:             let cosmos_signature: CosmosSignature = from_binary(&sig.signature)?;
 251:             cosmos_signature.verify(deps.as_ref(), &sig.claim_msg)?;
 252:             // get airdrop stage bech32 prefix and derive proof address from public key
 253:             let hrp = HRP.load(deps.storage, stage)?;
 254:             let proof_addr = cosmos_signature.derive_addr_from_pubkey(hrp.as_str())?;
 255: 
 256:             if sig.extract_addr()? != info.sender {
 257:                 return Err(ContractError::VerificationFailed {});
 258:             }
 259: 
 260:             // Save external address index
 261:             STAGE_ACCOUNT_MAP.save(
 262:                 deps.storage,
 263:                 (stage, proof_addr.clone()),
 264:                 &info.sender.to_string(),
 265:             )?;
 266: 
 267:             proof_addr
 268:         }
 269:     };
 270: 
 271:     // verify not claimed
 272:     let claimed = CLAIM.may_load(deps.storage, (proof_addr.clone(), stage))?;
 273:     if claimed.is_some() {
 274:         return Err(ContractError::Claimed {});
 275:     }
 276: 
 277:     // verify merkle root
 278:     let config = CONFIG.load(deps.storage)?;
 279:     let merkle_root = MERKLE_ROOT.load(deps.storage, stage)?;
 280: 
 281:     let user_input = format!("{}{}", proof_addr, amount);
 282:     let hash = sha2::Sha256::digest(user_input.as_bytes())
 283:         .as_slice()
 284:         .try_into()
 285:         .map_err(|_| ContractError::WrongLength {})?;
 286: 
 287:     let hash = proof.into_iter().try_fold(hash, |hash, p| {
 288:         let mut proof_buf = [0; 32];
 289:         hex::decode_to_slice(p, &mut proof_buf)?;
 290:         let mut hashes = [hash, proof_buf];
 291:         hashes.sort_unstable();
 292:         sha2::Sha256::digest(&hashes.concat())
 293:             .as_slice()
 294:             .try_into()
 295:             .map_err(|_| ContractError::WrongLength {})
 296:     })?;
 297: 
 298:     let mut root_buf: [u8; 32] = [0; 32];
 299:     hex::decode_to_slice(merkle_root, &mut root_buf)?;
 300:     if root_buf != hash {
 301:         return Err(ContractError::VerificationFailed {});
 302:     }
 303: 
 304:     // Update claim index to the current stage
 305:     CLAIM.save(deps.storage, (proof_addr, stage), &true)?;
 306: 
 307:     // Update total claimed to reflect
 308:     let mut claimed_amount = STAGE_AMOUNT_CLAIMED.load(deps.storage, stage)?;
 309:     claimed_amount += amount;
 310:     STAGE_AMOUNT_CLAIMED.save(deps.storage, stage, &claimed_amount)?;
 311: 
 312:     let message: CosmosMsg = match (config.cw20_token_address, config.native_token) {
 313:         (Some(cw20_addr), None) => {
 314:             let msg = Cw20ExecuteMsg::Transfer {
 315:                 recipient: info.sender.to_string(),
 316:                 amount,
 317:             };
 318:             Cw20Contract(cw20_addr)
 319:                 .call(msg)
 320:                 .map_err(ContractError::Std)
 321:         }
 322:         (None, Some(native)) => {
 323:             let balance = deps
 324:                 .querier
 325:                 .query_balance(env.contract.address, native.clone())?;
 326:             if balance.amount < amount {
 327:                 return Err(ContractError::InsufficientFunds {
 328:                     balance: balance.amount,
 329:                     amount,
 330:                 });
 331:             }
 332:             let msg = BankMsg::Send {
 333:                 to_address: info.sender.to_string(),
 334:                 amount: vec![Coin {
 335:                     denom: native,
 336:                     amount,
 337:                 }],
 338:             };
 339:             Ok(CosmosMsg::Bank(msg))
 340:         }
 341:         _ => Err(ContractError::InvalidTokenType {}),
 342:     }?;
 343:     let res = Response::new().add_message(message).add_attributes(vec![
 344:         attr("action", "claim"),
 345:         attr("stage", stage.to_string()),
 346:         attr("address", info.sender.to_string()),
 347:         attr("amount", amount),
 348:     ]);
 349:     Ok(res)
 350: }
 351: 
 352: pub fn execute_burn(
 353:     deps: DepsMut,
 354:     env: Env,
 355:     info: MessageInfo,
 356:     stage: u8,
 357: ) -> Result<Response, ContractError> {
 358:     // authorize owner
 359:     let cfg = CONFIG.load(deps.storage)?;
 360:     let owner = cfg.owner.ok_or(ContractError::Unauthorized {})?;
 361:     if info.sender != owner {
 362:         return Err(ContractError::Unauthorized {});
 363:     }
 364: 
 365:     // make sure is expired if the stage is not paused
 366:     let is_paused = STAGE_PAUSED.load(deps.storage, stage)?;
 367:     if !is_paused {
 368:         let expiration = STAGE_EXPIRATION.load(deps.storage, stage)?;
```

## Cell 41 — `cosmwasm` / `nois-contracts`

- **Claim type:** `binding`

- **Cell ID:** `e58f418c7baed6db`
- **Repo:** https://github.com/noislabs/nois-contracts @ `86dba9a6929de1597bb8a5bd2ff6691aa69a76a0`
- **Instruction:** `nois-proxy::instantiate`
- **Account / State:** `allowlist`
- **Source span:** `contracts/nois-proxy/src/contract.rs:82`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
allowlist Account<u8> writable [contracts/nois-proxy/src/contract.rs:82]
constraint: mut [contracts/nois-proxy/src/contract.rs:82] at attribute
bound to: nothing
```

**Pinned source snippet:**
```text
  78: 
  79:     // Save addresses to allow list.
  80:     for addr in allowlist {
  81:         let addr = deps.api.addr_validate(&addr)?;
  82:         ALLOWLIST.save(deps.storage, &addr, &ALLOWLIST_MARKER)?;
  83:     }
  84: 
  85:     set_contract_version(
  86:         deps.storage,
  87:         env!("CARGO_PKG_NAME"),
  88:         env!("CARGO_PKG_VERSION"),
  89:     )?;
  90: 
  91:     Ok(Response::new()
  92:         .add_attribute(ATTR_ACTION, "instantiate")
  93:         .add_attribute("test_mode", test_mode.to_string()))
  94: }
  95: 
  96: #[cfg_attr(not(feature = "library"), ::cosmwasm_std::entry_point)]
  97: pub fn migrate(deps: DepsMut, env: Env, _msg: Empty) -> StdResult<Response> {
  98:     let mut config = CONFIG.load(deps.storage)?;
  99: 
 100:     // If unset, set min_after and max_after to now and now+10y
```

## Cell 42 — `cosmwasm` / `nois-contracts`

- **Claim type:** `binding`

- **Cell ID:** `c23de3c5102726b1`
- **Repo:** https://github.com/noislabs/nois-contracts @ `86dba9a6929de1597bb8a5bd2ff6691aa69a76a0`
- **Instruction:** `nois-drand::execute::set_config`
- **Account / State:** `config`
- **Source span:** `contracts/nois-drand/src/contract.rs:529`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
config Account<Config> writable [contracts/nois-drand/src/contract.rs:529]
constraint: mut [contracts/nois-drand/src/contract.rs:529] at attribute
constraint: constraint = config.manager == info_sender.key() [contracts/nois-drand/src/contract.rs:529] at attribute
guard: config.manager == info_sender.key() [contracts/nois-drand/src/contract.rs:507] at handler
bound to: info_sender (field equality); info_sender (guard `key-eq`)
```

**Pinned source snippet:**
```text
 525:         incentive_point_price,
 526:         incentive_denom,
 527:     };
 528: 
 529:     CONFIG.save(deps.storage, &new_config)?;
 530: 
 531:     Ok(Response::default())
 532: }
 533: 
 534: /// Returns true if this round is incentivized for the given `sender`.
 535: /// Being incentivized for the bot is a basic property of a round a bot
 536: /// should check. However, it does not guarantee an incentive. Further checks
 537: /// like bot registration and allowlisting, available balance and order of
 538: /// submissions are applied after that.
 539: fn is_incentivized(deps: Deps, sender: &Addr, round: u64, min_round: u64) -> StdResult<bool> {
 540:     if round < min_round {
 541:         return Ok(false);
 542:     }
 543: 
 544:     if INCENTIVIZED_BY_GATEWAY.has(deps.storage, round) || drand_common::is_incentivized(round) {
 545:         return Ok(group(sender) == eligible_group(round));
 546:     }
 547: 
```

## Cell 43 — `cosmwasm` / `cw-tokens`

- **Claim type:** `binding`

- **Cell ID:** `6c904095cb61740c`
- **Repo:** https://github.com/CosmWasm/cw-tokens @ `1db4b7387953538d7a0123d3732385981d18db57`
- **Instruction:** `cw20-merkle-airdrop::execute::claim`
- **Account / State:** `stage_amount_claimed`
- **Source span:** `contracts/cw20-merkle-airdrop/src/contract.rs:310`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
stage_amount_claimed Account<Uint128> writable [contracts/cw20-merkle-airdrop/src/contract.rs:310]
constraint: mut [contracts/cw20-merkle-airdrop/src/contract.rs:310] at attribute
bound to: nothing
```

**Pinned source snippet:**
```text
 306: 
 307:     // Update total claimed to reflect
 308:     let mut claimed_amount = STAGE_AMOUNT_CLAIMED.load(deps.storage, stage)?;
 309:     claimed_amount += amount;
 310:     STAGE_AMOUNT_CLAIMED.save(deps.storage, stage, &claimed_amount)?;
 311: 
 312:     let message: CosmosMsg = match (config.cw20_token_address, config.native_token) {
 313:         (Some(cw20_addr), None) => {
 314:             let msg = Cw20ExecuteMsg::Transfer {
 315:                 recipient: info.sender.to_string(),
 316:                 amount,
 317:             };
 318:             Cw20Contract(cw20_addr)
 319:                 .call(msg)
 320:                 .map_err(ContractError::Std)
 321:         }
 322:         (None, Some(native)) => {
 323:             let balance = deps
 324:                 .querier
 325:                 .query_balance(env.contract.address, native.clone())?;
 326:             if balance.amount < amount {
 327:                 return Err(ContractError::InsufficientFunds {
 328:                     balance: balance.amount,
```

## Cell 44 — `cosmwasm` / `cw-tokens`

- **Claim type:** `unbound`

- **Cell ID:** `a5244e8e872675c7`
- **Repo:** https://github.com/CosmWasm/cw-tokens @ `1db4b7387953538d7a0123d3732385981d18db57`
- **Instruction:** `cw20-merkle-airdrop::execute::withdraw_all`
- **Account / State:** `address`
- **Source span:** `contracts/cw20-merkle-airdrop/src/contract.rs:584`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
address UncheckedAccount read-only [contracts/cw20-merkle-airdrop/src/contract.rs:584]
accounts with no binding to anything: includes address
```

**Pinned source snippet:**
```text
 580: pub fn execute_withdraw_all(
 581:     deps: DepsMut,
 582:     env: Env,
 583:     info: MessageInfo,
 584:     address: String,
 585:     amount: Option<Uint128>,
 586: ) -> Result<Response, ContractError> {
 587:     // authorize owner
 588:     let cfg = CONFIG.load(deps.storage)?;
 589:     let owner = cfg.owner.ok_or(ContractError::Unauthorized {})?;
 590:     if info.sender != owner {
 591:         return Err(ContractError::Unauthorized {});
 592:     }
 593: 
 594:     // make sure all the stages are either paused or expired
 595:     let latest_stage = LATEST_STAGE.load(deps.storage)?;
 596:     for stage_id in 1..=latest_stage {
 597:         let is_paused = STAGE_PAUSED.load(deps.storage, stage_id)?;
 598:         if !is_paused {
 599:             let expiration = STAGE_EXPIRATION.load(deps.storage, stage_id)?;
 600:             if !expiration.is_expired(&env.block) {
 601:                 return Err(ContractError::StageNotExpired {
 602:                     stage: stage_id,
```

## Cell 45 — `cosmwasm` / `nois-contracts`

- **Claim type:** `unbound`

- **Cell ID:** `82e3bd092ae7e9d0`
- **Repo:** https://github.com/noislabs/nois-contracts @ `86dba9a6929de1597bb8a5bd2ff6691aa69a76a0`
- **Instruction:** `nois-proxy::execute::get_randomness_after`
- **Account / State:** `config`
- **Source span:** `contracts/nois-proxy/src/contract.rs:204`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
config Account<Config> read-only [contracts/nois-proxy/src/contract.rs:204]
accounts with no binding to anything: includes config
```

**Pinned source snippet:**
```text
 200:     info: MessageInfo,
 201:     after: Timestamp,
 202:     job_id: String,
 203: ) -> Result<Response, ContractError> {
 204:     let config = CONFIG.load(deps.storage)?;
 205: 
 206:     execute_get_randomness_impl(
 207:         deps,
 208:         env,
 209:         info,
 210:         "execute_get_randomness_after",
 211:         config,
 212:         after,
 213:         job_id,
 214:     )
 215: }
 216: 
 217: pub fn execute_get_randomness_impl(
 218:     deps: DepsMut,
 219:     env: Env,
 220:     info: MessageInfo,
 221:     action: &str,
 222:     config: Config,
```

## Cell 46 — `cosmwasm` / `cw-tokens`

- **Claim type:** `disagreement`

- **Cell ID:** `01a2566fb21b5abe`
- **Repo:** https://github.com/CosmWasm/cw-tokens @ `1db4b7387953538d7a0123d3732385981d18db57`
- **Instruction:** `cw20-escrow::execute::top_up`
- **Account / State:** `Escrow`
- **Source span:** `contracts/cw20-escrow/src/contract.rs:151-176`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
disagreement on Escrow: arbiter == info_sender.key()
enforced in: cw20-escrow::execute::approve, cw20-escrow::execute::set_recipient
missing in: cw20-escrow::execute::top_up
```

**Pinned source snippet:**
```text
 147:         ("recipient", recipient.as_str()),
 148:     ]))
 149: }
 150: 
 151: pub fn execute_top_up(
 152:     deps: DepsMut,
 153:     id: String,
 154:     balance: Balance,
 155: ) -> Result<Response, ContractError> {
 156:     if balance.is_empty() {
 157:         return Err(ContractError::EmptyBalance {});
 158:     }
 159:     // this fails is no escrow there
 160:     let mut escrow = ESCROWS.load(deps.storage, &id)?;
 161: 
 162:     if let Balance::Cw20(token) = &balance {
 163:         // ensure the token is on the whitelist
 164:         if !escrow.cw20_whitelist.iter().any(|t| t == &token.address) {
 165:             return Err(ContractError::NotInWhitelist {});
 166:         }
 167:     };
 168: 
 169:     escrow.balance.add_tokens(balance);
 170: 
 171:     // and save
 172:     ESCROWS.save(deps.storage, &id, &escrow)?;
 173: 
 174:     let res = Response::new().add_attributes(vec![("action", "top_up"), ("id", id.as_str())]);
 175:     Ok(res)
 176: }
 177: 
 178: pub fn execute_approve(
 179:     deps: DepsMut,
 180:     env: Env,
 181:     info: MessageInfo,
 182:     id: String,
 183: ) -> Result<Response, ContractError> {
 184:     // this fails is no escrow there
 185:     let escrow = ESCROWS.load(deps.storage, &id)?;
 186: 
 187:     if info.sender != escrow.arbiter {
 188:         return Err(ContractError::Unauthorized {});
 189:     }
 190:     if escrow.is_expired(&env) {
 191:         return Err(ContractError::Expired {});
 192:     }
 193: 
 194:     let recipient = escrow.recipient.ok_or(ContractError::RecipientNotSet {})?;
```

## Cell 47 — `cosmwasm` / `nois-contracts`

- **Claim type:** `disagreement`

- **Cell ID:** `97a9075d1e4d1089`
- **Repo:** https://github.com/noislabs/nois-contracts @ `86dba9a6929de1597bb8a5bd2ff6691aa69a76a0`
- **Instruction:** `nois-icecube::instantiate`
- **Account / State:** `Config`
- **Source span:** `contracts/nois-icecube/src/contract.rs:14-33`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
disagreement on Config: manager == info_sender.key()
enforced in: nois-icecube::execute::delegate, nois-icecube::execute::redelegate, nois-icecube::execute::set_drand_addr, nois-icecube::execute::set_manager_addr, nois-icecube::execute::undelegate
missing in: nois-icecube::instantiate
```

**Pinned source snippet:**
```text
  10: 
  11: // The staking, unbonding, redelegating, claim denom. It can be the same as the incentive denom
  12: const STAKING_DENOM: &str = "unois";
  13: 
  14: #[entry_point]
  15: pub fn instantiate(
  16:     deps: DepsMut,
  17:     _env: Env,
  18:     _info: MessageInfo,
  19:     msg: InstantiateMsg,
  20: ) -> StdResult<Response> {
  21:     let manager = deps.api.addr_validate(&msg.manager)?;
  22:     let config = Config {
  23:         manager,
  24:         drand: None,
  25:     };
  26:     CONFIG.save(deps.storage, &config)?;
  27:     set_contract_version(
  28:         deps.storage,
  29:         env!("CARGO_PKG_NAME"),
  30:         env!("CARGO_PKG_VERSION"),
  31:     )?;
  32:     Ok(Response::default())
  33: }
  34: 
  35: #[entry_point]
  36: pub fn migrate(deps: DepsMut, _env: Env, _msg: Empty) -> StdResult<Response> {
  37:     set_contract_version(
  38:         deps.storage,
  39:         env!("CARGO_PKG_NAME"),
  40:         env!("CARGO_PKG_VERSION"),
  41:     )?;
  42:     Ok(Response::default())
  43: }
  44: 
  45: #[entry_point]
  46: pub fn execute(
  47:     deps: DepsMut,
  48:     env: Env,
  49:     info: MessageInfo,
  50:     msg: ExecuteMsg,
  51: ) -> Result<Response, ContractError> {
```

## Cell 48 — `cosmwasm` / `nois-contracts`

- **Claim type:** `no_signer`

- **Cell ID:** `eed163c2f007bc5e`
- **Repo:** https://github.com/noislabs/nois-contracts @ `86dba9a6929de1597bb8a5bd2ff6691aa69a76a0`
- **Instruction:** `nois-proxy::sudo::withdraw`
- **Account / State:** `null`
- **Source span:** `contracts/nois-proxy/src/contract.rs:498-501`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
no signer: this instruction moves tokens or lamports, and no account is declared or checked as a signer [contracts/nois-proxy/src/contract.rs:498-501]; sinks: token-transfer
```

**Pinned source snippet:**
```text
 494:         Some(amount) => Coin { denom, amount },
 495:         None => deps.querier.query_balance(env.contract.address, denom)?,
 496:     };
 497: 
 498:     let msg = BankMsg::Send {
 499:         to_address: address.into(),
 500:         amount: vec![amount.clone()],
 501:     };
 502:     let res = Response::new()
 503:         .add_message(msg)
 504:         .add_attribute(ATTR_ACTION, action)
 505:         .add_attribute("amount", amount.to_string());
 506:     Ok(res)
 507: }
 508: 
 509: #[allow(unused)]
 510: fn withdraw_to_community_pool_unchecked(
 511:     deps: DepsMut,
 512:     env: Env,
 513:     action: &str,
 514:     denom: String,
 515:     amount: Option<Uint128>,
 516: ) -> Result<Response, ContractError> {
 517:     let amount: Coin = match amount {
 518:         Some(amount) => Coin { denom, amount },
 519:         None => deps
```

## Cell 49 — `cosmwasm` / `nois-contracts`

- **Claim type:** `no_signer`

- **Cell ID:** `0a3917eb950a5c52`
- **Repo:** https://github.com/noislabs/nois-contracts @ `86dba9a6929de1597bb8a5bd2ff6691aa69a76a0`
- **Instruction:** `nois-drand::execute::add_round`
- **Account / State:** `null`
- **Source span:** `contracts/nois-drand/src/contract.rs:474-477`
- **Human verdict:** `PENDING_HUMAN_REVIEW`

**Claim:**
```text
no signer: this instruction moves tokens or lamports, and no account is declared or checked as a signer [contracts/nois-drand/src/contract.rs:474-477]; sinks: token-transfer
```

**Pinned source snippet:**
```text
 470: 
 471:     attributes.push(Attribute::new(ATTR_REWARD_PAYOUT, payout.to_string()));
 472:     if !payout.amount.is_zero() {
 473:         out_msgs.push(
 474:             BankMsg::Send {
 475:                 to_address: info.sender.to_string(),
 476:                 amount: vec![payout],
 477:             }
 478:             .into(),
 479:         );
 480:     }
 481: 
 482:     if !BEACONS.has(deps.storage, round) {
 483:         // Round is new
 484:         BEACONS.save(deps.storage, round, beacon)?;
 485:     } else {
 486:         // Round has already been verified and must not be overriden to not
 487:         // get a wrong `verified` timestamp.
 488:     }
 489: 
 490:     Ok(Response::new()
 491:         .add_messages(out_msgs)
 492:         .add_attributes(attributes))
 493: }
 494: 
 495: fn execute_set_config(
```

