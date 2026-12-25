1use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    program_error::ProgramError,
    pubkey::Pubkey,
};

solana_program::entrypoint!(process_instruction);

pub fn process_instruction(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    instruction_data: &[u8],
) -> ProgramResult {
    match instruction_data[0] {
        0 => init_tree(program_id, accounts),
        1 => append_leaves(program_id, accounts),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}

fn create_and_check_pda<'a>(
    program_id: &Pubkey,
    seeds: &[&[u8]],
    passed_in_pda: &AccountInfo<'a>,
) -> Result<u8, ProgramError> {
    let (derived_pubkey, bump) = Pubkey::find_program_address(seeds, program_id);
    if derived_pubkey != *passed_in_pda.key {
        return Err(ProgramError::InvalidSeeds);
    }
    Ok(bump)
}

fn create_and_try_initialize_tmp_storage_pda<'a>(
    program_id: &Pubkey,
    tree: &AccountInfo<'a>,
    authority: &AccountInfo<'a>,
) -> ProgramResult {
    create_and_check_pda(program_id, &[b"tree", authority.key.as_ref()], tree)?;
    Ok(())
}

fn init_tree(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let tree = next_account_info(iter)?;
    let authority = next_account_info(iter)?;
    if !authority.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    create_and_try_initialize_tmp_storage_pda(program_id, tree, authority)
}

fn append_leaves(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let tree = next_account_info(iter)?;
    let authority = next_account_info(iter)?;
    let (expected, _bump) =
        Pubkey::find_program_address(&[b"tree", authority.key.as_ref()], program_id);
    if expected != *tree.key {
        return Err(ProgramError::InvalidSeeds);
    }
    if !authority.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    Ok(())
}
