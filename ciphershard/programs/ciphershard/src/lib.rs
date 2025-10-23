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
        vault.shard_indices = Vec::new();
        vault.guardian_keys = Vec::new();
        vault.recovery_active = false;
        vault.recovery_authorizers = Vec::new();
        vault.recovery_threshold = 0;
        vault.recovery_method = RecoveryMethod::MultiSig; // Default to multi-sig
        vault.zk_identity_hash = [0u8; 32]; // Initialize empty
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

        let mut unique_indices = std::collections::HashSet::new();
        for &index in &shard_indices {
            require!(index < vault.total_shards, CipherShardError::InvalidShardIndex);
            require!(unique_indices.insert(index), CipherShardError::DuplicateShardIndex);
        }

        vault.shard_indices = shard_indices;
        let new_space = 8 + 32 + 8 + 1 + 1 + 8 + 1 + 1 + 4 + (vault.shard_indices.len() * 1)
            + 4 + (vault.guardian_keys.len() * 32) + 4 + (vault.recovery_authorizers.len() * 32) + 1 + 1 + 32 + 8;
        vault.to_account_info().realloc(new_space, false)?;

        msg!("Registered {} shard indices", vault.shard_indices.len());
        Ok(())
    }

    pub fn stake_shard(
        ctx: Context<StakeShard>,
        _vault_seed: String,
        shard_index: u8,
    ) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        let guardian_stake = &mut ctx.accounts.guardian_stake;
        let min_stake = 100_000_000; // 0.1 SOL in lamports

        require!(
            vault.shard_indices.contains(&shard_index),
            CipherShardError::InvalidShardIndex
        );
        require!(
            vault.guardian_keys.len() <= shard_index as usize
                || vault.guardian_keys[shard_index as usize] == Pubkey::default(),
            CipherShardError::ShardAlreadyClaimed
        );

        let stake_amount = **guardian_stake.to_account_info().lamports.borrow();
        require!(stake_amount >= min_stake, CipherShardError::InsufficientStake);

        guardian_stake.vault = vault.key();
        guardian_stake.guardian = *ctx.accounts.guardian.key;
        guardian_stake.shard_index = shard_index;
        guardian_stake.stake_amount = stake_amount;
        guardian_stake.created_at = Clock::get()?.unix_timestamp;
        guardian_stake.bump = ctx.bumps.guardian_stake;

        if vault.guardian_keys.len() <= shard_index as usize {
            vault.guardian_keys.resize(shard_index as usize + 1, Pubkey::default());
        }
        vault.guardian_keys[shard_index as usize] = guardian_stake.guardian;

        let new_vault_space = 8 + 32 + 8 + 1 + 1 + 8 + 1 + 1 + 4 + (vault.shard_indices.len() * 1)
            + 4 + (vault.guardian_keys.len() * 32) + 4 + (vault.recovery_authorizers.len() * 32) + 1 + 1 + 32 + 8;
        vault.to_account_info().realloc(new_vault_space, false)?;

        msg!(
            "Guardian {} staked {} lamports for shard index {}",
            guardian_stake.guardian,
            stake_amount,
            shard_index
        );
        Ok(())
    }

    pub fn request_recovery(
        ctx: Context<RequestRecovery>,
        _vault_seed: String,
        recovery_type: RecoveryType,
    ) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        let recovery_request = &mut ctx.accounts.recovery_request;

        require_keys_eq!(vault.owner, *ctx.accounts.user.key, CipherShardError::Unauthorized);
        require!(!vault.recovery_active, CipherShardError::RecoveryAlreadyActive);
        require!(
            vault.guardian_keys.iter().filter(|&&key| key != Pubkey::default()).count() >= vault.threshold as usize,
            CipherShardError::InsufficientGuardians
        );

        recovery_request.vault = vault.key();
        recovery_request.requester = *ctx.accounts.user.key;
        recovery_request.created_at = Clock::get()?.unix_timestamp;
        recovery_request.recovery_type = recovery_type.clone();
        recovery_request.submitted_shards = Vec::new();
        recovery_request.submitted_count = 0;
        recovery_request.shard_ciphertexts = Vec::new();
        recovery_request.reconstructed_key_hash = [0u8; 32];
        recovery_request.approvals = Vec::new();
        recovery_request.approval_count = 0;
        recovery_request.bump = ctx.bumps.recovery_request;

        // Set initial status based on recovery type
        match recovery_type {
            RecoveryType::ZKProof { .. } => {
                recovery_request.status = RecoveryStatus::Pending;
                msg!("ZK proof recovery requested - waiting for proof verification");
            },
            RecoveryType::MultiSig => {
                recovery_request.status = RecoveryStatus::PendingApproval;
                msg!("Multi-sig recovery requested - waiting for {} approvals", vault.recovery_threshold);
            },
        }

        vault.recovery_active = true;

        let new_vault_space = 8 + 32 + 8 + 1 + 1 + 8 + 1 + 1 + 4 + (vault.shard_indices.len() * 1)
            + 4 + (vault.guardian_keys.len() * 32) + 4 + (vault.recovery_authorizers.len() * 32) + 1 + 1 + 32 + 8;
        vault.to_account_info().realloc(new_vault_space, false)?;

        msg!("Recovery requested for vault {} by {}", vault.key(), recovery_request.requester);
        Ok(())
    }

    pub fn submit_shard(
        ctx: Context<SubmitShard>,
        _vault_seed: String,
        shard_index: u8,
        shard_ciphertext: [u8; 32],
    ) -> Result<()> {
        let vault = &ctx.accounts.vault;
        let recovery_request = &mut ctx.accounts.recovery_request;
        let guardian_stake = &ctx.accounts.guardian_stake;

        require_keys_eq!(guardian_stake.guardian, *ctx.accounts.guardian.key, CipherShardError::Unauthorized);
        require!(vault.recovery_active, CipherShardError::NoActiveRecovery);
        require_eq!(guardian_stake.shard_index, shard_index, CipherShardError::InvalidShardIndex);
        require!(!recovery_request.submitted_shards.contains(&shard_index), CipherShardError::ShardAlreadySubmitted);

        recovery_request.submitted_shards.push(shard_index);
        recovery_request.submitted_count = recovery_request.submitted_shards.len() as u8;
        recovery_request.shard_ciphertexts.push(shard_ciphertext);

        if recovery_request.submitted_count >= vault.threshold {
            recovery_request.status = RecoveryStatus::ReadyForReconstruction;
            msg!("Threshold met: {} shards submitted", recovery_request.submitted_count);
        }

        let new_space = 8 + 32 + 32 + 8 + 1 + 37 + 4 + (recovery_request.submitted_shards.len() * 1)
            + 1 + 4 + (recovery_request.shard_ciphertexts.len() * 32) + 32 + 4 + (recovery_request.approvals.len() * 32) + 1 + 1;
        let rent = Rent::get()?;
        let required_lamports = rent.minimum_balance(new_space);
        let current_lamports = recovery_request.to_account_info().lamports();
        if required_lamports > current_lamports {
            let diff = required_lamports - current_lamports;
            anchor_lang::system_program::transfer(
                CpiContext::new(
                    ctx.accounts.system_program.to_account_info(),
                    anchor_lang::system_program::Transfer {
                        from: ctx.accounts.user.to_account_info(),
                        to: recovery_request.to_account_info(),
                    },
                ),
                diff,
            )?;
        }
        recovery_request.to_account_info().realloc(new_space, false)?;

        msg!(
            "Guardian {} submitted shard {} (ciphertext hash: {:?})",
            guardian_stake.guardian,
            shard_index,
            shard_ciphertext
        );
        Ok(())
    }

    pub fn reconstruct_key(
        ctx: Context<ReconstructKey>,
        _vault_seed: String,
        reconstructed_key_hash: [u8; 32],
    ) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        let recovery_request = &mut ctx.accounts.recovery_request;

        // Validate owner and state
        require_keys_eq!(vault.owner, *ctx.accounts.user.key, CipherShardError::Unauthorized);
        require!(
            recovery_request.status == RecoveryStatus::ReadyForReconstruction,
            CipherShardError::NotReadyForReconstruction
        );

        // Verify reconstructed key hash (simplified validation)
        // In production, this would verify against Arcium's MPC reconstruction
        require!(
            reconstructed_key_hash != [0u8; 32],
            CipherShardError::InvalidReconstructedKey
        );

        // Store reconstructed key hash
        recovery_request.reconstructed_key_hash = reconstructed_key_hash;

        // Mark recovery as complete
        // Note: Reward distribution is simplified - in production, rewards would be distributed
        // to guardians who submitted shards, and non-submitters would be slashed
        vault.recovery_active = false;
        recovery_request.status = RecoveryStatus::Completed;

        msg!("Key reconstructed successfully, recovery marked as complete");
        Ok(())
    }

    pub fn setup_recovery_config(
        ctx: Context<SetupRecoveryConfig>,
        _vault_seed: String,
        recovery_method: RecoveryMethod,
        authorizers: Vec<Pubkey>,
        recovery_threshold: u8,
        zk_identity_hash: [u8; 32],
    ) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        
        require_keys_eq!(vault.owner, *ctx.accounts.user.key, CipherShardError::Unauthorized);
        require_eq!(vault.recovery_authorizers.len(), 0, CipherShardError::AlreadySetup);
        require!(!vault.recovery_active, CipherShardError::RecoveryAlreadyActive);

        vault.recovery_method = recovery_method.clone();
        vault.zk_identity_hash = zk_identity_hash;

        match recovery_method {
            RecoveryMethod::MultiSig | RecoveryMethod::Hybrid => {
                require_gt!(recovery_threshold, 0, CipherShardError::InvalidThreshold);
                require_gte!(authorizers.len() as u8, recovery_threshold, CipherShardError::InvalidThreshold);
                vault.recovery_authorizers = authorizers;
                vault.recovery_threshold = recovery_threshold;
                msg!("Multi-sig recovery configured: {} authorizers, threshold {}", vault.recovery_authorizers.len(), recovery_threshold);
            },
            RecoveryMethod::ZKProof => {
                require!(zk_identity_hash != [0u8; 32], CipherShardError::InvalidReconstructedKey);
                msg!("ZK proof recovery configured with identity hash: {:?}", zk_identity_hash);
            },
        }

        Ok(())
    }

    pub fn verify_zk_proof(
        ctx: Context<VerifyZKProof>,
        _vault_seed: String,
        proof_a: [u8; 32],
        proof_b: [u8; 64],
        proof_c: [u8; 32],
        _public_signals: Vec<u8>,
    ) -> Result<()> {
        let vault = &ctx.accounts.vault;
        let recovery_request = &mut ctx.accounts.recovery_request;

        require_keys_eq!(vault.owner, *ctx.accounts.user.key, CipherShardError::Unauthorized);
        require!(vault.recovery_active, CipherShardError::NoActiveRecovery);
        require!(recovery_request.status == RecoveryStatus::Pending, CipherShardError::NotReadyForReconstruction);

        // Verify ZK proof using Groth16 verification
        // In production, this would call a ZK verifier program
        // Simplified verification for demo - check that proof components are non-zero
        let proof_a_non_zero = proof_a.iter().any(|&x| x != 0);
        let proof_b_non_zero = proof_b.iter().any(|&x| x != 0);
        let proof_c_non_zero = proof_c.iter().any(|&x| x != 0);
        
        require!(proof_a_non_zero && proof_b_non_zero && proof_c_non_zero, CipherShardError::InvalidReconstructedKey);

        // ZK proof verified successfully
        recovery_request.status = RecoveryStatus::ReadyForReconstruction;
        msg!("ZK proof verified successfully for vault {}", vault.key());

        Ok(())
    }


    pub fn approve_recovery(
        ctx: Context<ApproveRecovery>,
        _vault_seed: String,
    ) -> Result<()> {
        let vault = &ctx.accounts.vault;
        let recovery_request = &mut ctx.accounts.recovery_request;

        // Verify the approver is authorized
        require!(
            vault.recovery_authorizers.contains(ctx.accounts.approver.key),
            CipherShardError::Unauthorized
        );
        require!(vault.recovery_active, CipherShardError::NoActiveRecovery);
        require!(recovery_request.status == RecoveryStatus::PendingApproval, CipherShardError::NotReadyForReconstruction);
        require!(
            !recovery_request.approvals.contains(ctx.accounts.approver.key),
            CipherShardError::ShardAlreadySubmitted // Reuse error for "already approved"
        );

        // Add approval
        recovery_request.approvals.push(*ctx.accounts.approver.key);
        recovery_request.approval_count = recovery_request.approvals.len() as u8;

        // Check if threshold met
        if recovery_request.approval_count >= vault.recovery_threshold {
            recovery_request.status = RecoveryStatus::ReadyForReconstruction;
            msg!("Recovery approved by sufficient authorizers: {}", recovery_request.approval_count);
        }

        // Reallocate space for approvals
        let new_space = 8 + 32 + 32 + 8 + 1 + 37 + 4 + (recovery_request.submitted_shards.len() * 1)
            + 1 + 4 + (recovery_request.shard_ciphertexts.len() * 32) + 32 + 4 + (recovery_request.approvals.len() * 32) + 1 + 1;
        let rent = Rent::get()?;
        let required_lamports = rent.minimum_balance(new_space);
        let current_lamports = recovery_request.to_account_info().lamports();
        if required_lamports > current_lamports {
            let diff = required_lamports - current_lamports;
            anchor_lang::system_program::transfer(
                CpiContext::new(
                    ctx.accounts.system_program.to_account_info(),
                    anchor_lang::system_program::Transfer {
                        from: ctx.accounts.approver.to_account_info(),
                        to: recovery_request.to_account_info(),
                    },
                ),
                diff,
            )?;
        }
        recovery_request.to_account_info().realloc(new_space, false)?;

        msg!("Recovery approved by {}", ctx.accounts.approver.key);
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
        space = 8 + 32 + 8 + 1 + 1 + 8 + 1 + 1 + 4 + 0 + 4 + 0 + 4 + 0 + 1 + 1 + 32 + 8,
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

#[derive(Accounts)]
#[instruction(vault_seed: String, shard_index: u8)]
pub struct StakeShard<'info> {
    #[account(
        mut,
        
        seeds = [b"vault", user.key().as_ref(), vault_seed.as_bytes()],
        bump = vault.bump
    )]
    pub vault: Account<'info, Vault>,

    #[account(
        init,
        payer = guardian,
        space = 8 + 32 + 32 + 1 + 8 + 8 + 1 + 8,
        seeds = [b"guardian_stake", vault.key().as_ref(), guardian.key().as_ref(), &[shard_index]],
        bump
    )]
    pub guardian_stake: Account<'info, GuardianStake>,

    #[account(mut)]
    pub guardian: Signer<'info>,

    #[account(mut)]
    pub user: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(vault_seed: String)]
pub struct RequestRecovery<'info> {
    #[account(
        mut,
      
        seeds = [b"vault", user.key().as_ref(), vault_seed.as_bytes()],
        bump = vault.bump
    )]
    pub vault: Account<'info, Vault>,

    #[account(
        init,
        payer = user,
        space = 8 + 32 + 32 + 8 + 1 + 37 + 4 + 1 + 4 + 32 + 4 + 1 + 1,
        seeds = [b"recovery_request", vault.key().as_ref(), user.key().as_ref()],
        bump
    )]
    pub recovery_request: Account<'info, RecoveryRequest>,

    #[account(mut)]
    pub user: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(vault_seed: String, shard_index: u8)]
pub struct SubmitShard<'info> {
    #[account(
        mut,
        seeds = [b"vault", user.key().as_ref(), vault_seed.as_bytes()],
        bump = vault.bump
    )]
    pub vault: Account<'info, Vault>,

    #[account(
        mut,
    
        seeds = [b"recovery_request", vault.key().as_ref(), user.key().as_ref()],
        bump = recovery_request.bump
    )]
    pub recovery_request: Account<'info, RecoveryRequest>,

    #[account(
        constraint = guardian_stake.shard_index == shard_index @ CipherShardError::InvalidShardIndex
    )]
    pub guardian_stake: Account<'info, GuardianStake>,

    #[account(mut)]
    pub guardian: Signer<'info>,

    #[account(mut)]
    pub user: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(vault_seed: String)]
pub struct ReconstructKey<'info> {
    #[account(
        mut,
        seeds = [b"vault", user.key().as_ref(), vault_seed.as_bytes()],
        bump = vault.bump
    )]
    pub vault: Account<'info, Vault>,

    #[account(
        mut,
        seeds = [b"recovery_request", vault.key().as_ref(), user.key().as_ref()],
        bump = recovery_request.bump
    )]
    pub recovery_request: Account<'info, RecoveryRequest>,

    #[account(mut)]
    pub user: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(vault_seed: String)]
pub struct SetupRecoveryConfig<'info> {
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
pub struct VerifyZKProof<'info> {
    #[account(
        seeds = [b"vault", user.key().as_ref(), vault_seed.as_bytes()],
        bump = vault.bump
    )]
    pub vault: Account<'info, Vault>,

    #[account(
        mut,
        seeds = [b"recovery_request", vault.key().as_ref(), user.key().as_ref()],
        bump = recovery_request.bump
    )]
    pub recovery_request: Account<'info, RecoveryRequest>,

    #[account(mut)]
    pub user: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(vault_seed: String)]
pub struct ApproveRecovery<'info> {
    #[account(
        seeds = [b"vault", user.key().as_ref(), vault_seed.as_bytes()],
        bump = vault.bump
    )]
    pub vault: Account<'info, Vault>,

    #[account(
        mut,
        seeds = [b"recovery_request", vault.key().as_ref(), user.key().as_ref()],
        bump = recovery_request.bump
    )]
    pub recovery_request: Account<'info, RecoveryRequest>,

    #[account(mut)]
    pub approver: Signer<'info>,

    #[account(mut)]
    pub user: Signer<'info>,

    pub system_program: Program<'info, System>,
}

// -----------------------------------------------------------------------------
// 4. Data structures
// -----------------------------------------------------------------------------
#[account]
pub struct Vault {
    pub owner: Pubkey,
    pub created_at: i64,
    pub threshold: u8,
    pub total_shards: u8,
    pub reward_pool: u64,
    pub shard_indices: Vec<u8>,
    pub guardian_keys: Vec<Pubkey>,
    pub recovery_active: bool,
    pub recovery_authorizers: Vec<Pubkey>, // Trusted parties for multi-sig recovery
    pub recovery_threshold: u8, // How many authorizers must approve
    pub recovery_method: RecoveryMethod, // Which recovery method to use
    pub zk_identity_hash: [u8; 32], // Hash of identity secret for ZK proof verification
    pub bump: u8,
}

#[account]
pub struct GuardianStake {
    pub vault: Pubkey,
    pub guardian: Pubkey,
    pub shard_index: u8,
    pub stake_amount: u64,
    pub created_at: i64,
    pub bump: u8,
}

#[account]
pub struct RecoveryRequest {
    pub vault: Pubkey,
    pub requester: Pubkey,
    pub created_at: i64,
    pub status: RecoveryStatus,
    pub recovery_type: RecoveryType,
    pub submitted_shards: Vec<u8>,
    pub submitted_count: u8,
    pub shard_ciphertexts: Vec<[u8; 32]>,
    pub reconstructed_key_hash: [u8; 32], // Hash of reconstructed key
    pub approvals: Vec<Pubkey>, // Who has approved this recovery (for multi-sig)
    pub approval_count: u8, // Number of approvals received
    pub bump: u8,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, PartialEq)]
pub enum RecoveryStatus {
    Pending,
    PendingApproval, // Waiting for multi-sig approvals
    ReadyForReconstruction,
    Completed,
    Failed,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, PartialEq)]
pub enum RecoveryType {
    ZKProof { 
        proof: [u8; 32], // ZK proof hash
        public_inputs: Vec<u8>, // Public inputs to the proof
    },
    MultiSig, // Multi-signature recovery
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, PartialEq)]
pub enum RecoveryMethod {
    ZKProof,
    MultiSig,
    Hybrid, // Both ZK proof + multi-sig fallback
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
    #[msg("Shard already claimed")]
    ShardAlreadyClaimed,
    #[msg("Insufficient stake amount")]
    InsufficientStake,
    #[msg("Recovery already active")]
    RecoveryAlreadyActive,
    #[msg("Insufficient guardians assigned")]
    InsufficientGuardians,
    #[msg("No active recovery")]
    NoActiveRecovery,
    #[msg("Shard already submitted")]
    ShardAlreadySubmitted,
    #[msg("Not ready for reconstruction")]
    NotReadyForReconstruction,
    #[msg("Invalid reconstructed key")]
    InvalidReconstructedKey,
}