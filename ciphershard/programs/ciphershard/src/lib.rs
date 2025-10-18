use anchor_lang::prelude::*;

// -----------------------------------------------------------------------------
// 1. Program ID
// -----------------------------------------------------------------------------
declare_id!("DANszA46TQNdWJhhFbUHNFmMXknKk6PDoqfPej2fVptW");

// -----------------------------------------------------------------------------
// 2. Program module
// -----------------------------------------------------------------------------
#[program]
pub mod ciphershard {
    use super::*;

    pub fn initialize_vault(ctx: Context<InitializeVault>, _vault_seed: String) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        vault.owner = *ctx.accounts.user.key;
        vault.created_at = Clock::get()?.unix_timestamp;
        vault.threshold = 0;
        vault.total_shards = 0;
        vault.reward_pool = 0;
        vault.shard_indices = Vec::new(); // New: Initialize empty vector
        vault.bump = ctx.bumps.vault;
        msg!("Vault initialized for owner {}", vault.owner);
        Ok(())
    }

    pub fn setup_shards(
        ctx: Context<SetupShards>,
        _vault_seed: String,
        threshold: u8,
        total_shards: u8,
    ) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        require_keys_eq!(vault.owner, *ctx.accounts.user.key, CipherShardError::Unauthorized);
        require_eq!(vault.threshold, 0, CipherShardError::AlreadySetup);
        require_gt!(threshold, 0, CipherShardError::InvalidThreshold);
        require_gte!(total_shards, threshold, CipherShardError::InvalidThreshold);

        vault.threshold = threshold;
        vault.total_shards = total_shards;
        vault.reward_pool = **vault.to_account_info().lamports.borrow();

        msg!(
            "Shards setup: threshold {}, total {}, reward pool {}",
            threshold,
            total_shards,
            vault.reward_pool
        );
        Ok(())
    }

    pub fn register_shards(
        ctx: Context<RegisterShards>,
        _vault_seed: String,
        shard_indices: Vec<u8>,
    ) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        require_keys_eq!(vault.owner, *ctx.accounts.user.key, CipherShardError::Unauthorized);
        require_eq!(vault.shard_indices.len(), 0, CipherShardError::ShardsAlreadyRegistered);
        require_eq!(
            shard_indices.len() as u8,
            vault.total_shards,
            CipherShardError::InvalidShardCount
        );

        // Validate shard indices are unique and valid
        let mut unique_indices = std::collections::HashSet::new();
        for &index in &shard_indices {
            require!(index < vault.total_shards, CipherShardError::InvalidShardIndex);
            require!(unique_indices.insert(index), CipherShardError::DuplicateShardIndex);
        }

        vault.shard_indices = shard_indices.clone();

        // Reallocate space if needed
        let new_space = 8 + 32 + 8 + 1 + 1 + 8 + 4 + shard_indices.len() + 1 + 8;
        vault.to_account_info().realloc(new_space, false)?;
        
        // Transfer lamports for rent
        let rent = Rent::get()?;
        let required_lamports = rent.minimum_balance(new_space);
        let current_lamports = vault.to_account_info().lamports();
        
        if required_lamports > current_lamports {
            let diff = required_lamports - current_lamports;
            anchor_lang::system_program::transfer(
                CpiContext::new(
                    ctx.accounts.system_program.to_account_info(),
                    anchor_lang::system_program::Transfer {
                        from: ctx.accounts.user.to_account_info(),
                        to: vault.to_account_info(),
                    },
                ),
                diff,
            )?;
        }

        msg!("Registered {} shard indices", vault.shard_indices.len());
        Ok(())
    }
}

// -----------------------------------------------------------------------------
// 3. Account structs
// -----------------------------------------------------------------------------
#[derive(Accounts)]
#[instruction(vault_seed: String)]
pub struct InitializeVault<'info> {
    #[account(
        init,
        payer = user,
        space = 8   // discriminator
              + 32  // owner Pubkey
              + 8   // created_at i64
              + 1   // threshold u8
              + 1   // total_shards u8
              + 8   // reward_pool u64
              + 1   // bump u8
              + 4   // Vec<u8> length
              + 0   // Vec<u8> data (initially empty)
              + 8,  // padding
        seeds = [b"vault", user.key().as_ref(), vault_seed.as_bytes()],
        bump
    )]
    pub vault: Account<'info, Vault>,

    #[account(mut)]
    pub user: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(vault_seed: String)]
pub struct SetupShards<'info> {
    #[account(
        mut,
        seeds = [b"vault", user.key().as_ref(), vault_seed.as_bytes()],
        bump = vault.bump
    )]
    pub vault: Account<'info, Vault>,

    #[account(mut)]
    pub user: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(vault_seed: String)]
pub struct RegisterShards<'info> {
    #[account(
        mut,
        seeds = [b"vault", user.key().as_ref(), vault_seed.as_bytes()],
        bump = vault.bump
    )]
    pub vault: Account<'info, Vault>,

    #[account(mut)]
    pub user: Signer<'info>,

    pub system_program: Program<'info, System>,
}

// -----------------------------------------------------------------------------
// 4. Vault data structure
// -----------------------------------------------------------------------------
#[account]
pub struct Vault {
    pub owner: Pubkey,
    pub created_at: i64,
    pub threshold: u8,
    pub total_shards: u8,
    pub reward_pool: u64,
    pub shard_indices: Vec<u8>,
    pub bump: u8,
}

// -----------------------------------------------------------------------------
// 5. Custom error codes
// -----------------------------------------------------------------------------
#[error_code]
pub enum CipherShardError {
    #[msg("Vault already initialized")]
    AlreadyInitialized,
    #[msg("Shards already setup")]
    AlreadySetup,
    #[msg("Unauthorized: Only owner can call this")]
    Unauthorized,
    #[msg("Invalid threshold: Must be >0 and <= total_shards")]
    InvalidThreshold,
    #[msg("Shards already registered")]
    ShardsAlreadyRegistered,
    #[msg("Invalid number of shards")]
    InvalidShardCount,
    #[msg("Invalid shard index")]
    InvalidShardIndex,
    #[msg("Duplicate shard index")]
    DuplicateShardIndex,
}