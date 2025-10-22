import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { Ciphershard } from "../target/types/ciphershard";
import { PublicKey, SystemProgram, Transaction, Keypair } from "@solana/web3.js";
import assert from "assert";

describe("ciphershard", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);

  const program = anchor.workspace.Ciphershard as Program<Ciphershard>;
  const vaultSeed = "test-vault-" + Math.random().toString(36).slice(2);
  const guardian = Keypair.generate();

  const [vaultPDA, vaultBump] = PublicKey.findProgramAddressSync(
    [Buffer.from("vault"), provider.wallet.publicKey.toBuffer(), Buffer.from(vaultSeed)],
    program.programId
  );

  const [guardianStakePDA, guardianBump] = PublicKey.findProgramAddressSync(
    [
      Buffer.from("guardian_stake"),
      vaultPDA.toBuffer(),
      guardian.publicKey.toBuffer(),
      Buffer.from([0]),
    ],
    program.programId
  );

  const [recoveryRequestPDA, recoveryBump] = PublicKey.findProgramAddressSync(
    [
      Buffer.from("recovery_request"),
      vaultPDA.toBuffer(),
      provider.wallet.publicKey.toBuffer(),
    ],
    program.programId
  );

  before(async () => {
    // Fund guardian and user wallets
    await provider.connection.requestAirdrop(provider.wallet.publicKey, 2_000_000_000);
    await provider.connection.requestAirdrop(guardian.publicKey, 1_000_000_000);
    await new Promise(resolve => setTimeout(resolve, 2000));
  });

  it("Initializes a vault if not exists", async () => {
    let vaultExists = false;
    try {
      await program.account.vault.fetch(vaultPDA);
      vaultExists = true;
      console.log("Vault already exists, skipping initialization");
    } catch (err) {
      console.log("Vault doesn't exist, creating it");
    }

    if (!vaultExists) {
      const tx = await program.methods
        .initializeVault(vaultSeed)
        .accounts({
          vault: vaultPDA,
          user: provider.wallet.publicKey,
          systemProgram: SystemProgram.programId,
        })
        .rpc();
      console.log("Init transaction signature:", tx);
      await new Promise(resolve => setTimeout(resolve, 2000));
    }

    const vaultAccount = await program.account.vault.fetch(vaultPDA);
    assert.equal(vaultAccount.owner.toBase58(), provider.wallet.publicKey.toBase58());
    assert.ok(vaultAccount.createdAt.toNumber() > 0);
    assert.equal(vaultAccount.threshold, 0);
    assert.equal(vaultAccount.totalShards, 0);
    assert.equal(vaultAccount.rewardPool.toNumber(), 0);
    assert.equal(vaultAccount.shardIndices.length, 0);
    assert.equal(vaultAccount.guardianKeys.length, 0);
    assert.equal(vaultAccount.recoveryActive, false);
  });

  it("Sets up shards and deposits reward", async () => {
    const threshold = 3;
    const totalShards = 5;
    const rewardLamports = 1_000_000_000;

    const transferIx = SystemProgram.transfer({
      fromPubkey: provider.wallet.publicKey,
      toPubkey: vaultPDA,
      lamports: rewardLamports,
    });

    const setupIx = await program.methods
      .setupShards(vaultSeed, threshold, totalShards)
      .accounts({
        vault: vaultPDA,
        user: provider.wallet.publicKey,
        systemProgram: SystemProgram.programId,
      })
      .instruction();

    const tx = new Transaction().add(transferIx).add(setupIx);
    const sig = await provider.sendAndConfirm(tx);
    console.log("Setup transaction signature:", sig);

    await new Promise(resolve => setTimeout(resolve, 2000));

    const vaultAccount = await program.account.vault.fetch(vaultPDA);
    assert.equal(vaultAccount.threshold, threshold);
    assert.equal(vaultAccount.totalShards, totalShards);
    assert.ok(vaultAccount.rewardPool.toNumber() >= rewardLamports);
  });

  it("Registers shard indices", async () => {
    const shardIndices = Buffer.from([0, 1, 2, 3, 4]);

    const tx = await program.methods
      .registerShards(vaultSeed, shardIndices)
      .accounts({
        vault: vaultPDA,
        user: provider.wallet.publicKey,
        systemProgram: SystemProgram.programId,
      })
      .rpc();
    console.log("Register shards transaction signature:", tx);

    await new Promise(resolve => setTimeout(resolve, 2000));

    const vaultAccount = await program.account.vault.fetch(vaultPDA);
    assert.deepEqual(Array.from(vaultAccount.shardIndices), Array.from(shardIndices));
    console.log("Shard indices:", vaultAccount.shardIndices);
  });

  it("Stakes shard as guardian", async () => {
    const shardIndex = 0;
    const stakeLamports = 100_000_000;

    const transferIx = SystemProgram.transfer({
      fromPubkey: guardian.publicKey,
      toPubkey: guardianStakePDA,
      lamports: stakeLamports,
    });

    const stakeIx = await program.methods
      .stakeShard(vaultSeed, shardIndex)
      .accounts({
        vault: vaultPDA,
        guardianStake: guardianStakePDA,
        guardian: guardian.publicKey,
        user: provider.wallet.publicKey,
        systemProgram: SystemProgram.programId,
      })
      .signers([guardian])
      .instruction();

    const tx = new Transaction().add(transferIx).add(stakeIx);
    const sig = await provider.sendAndConfirm(tx, [guardian]);
    console.log("Stake shard transaction signature:", sig);

    await new Promise(resolve => setTimeout(resolve, 2000));

    const vaultAccount = await program.account.vault.fetch(vaultPDA);
    const guardianStakeAccount = await program.account.guardianStake.fetch(guardianStakePDA);

    assert.equal(vaultAccount.guardianKeys[shardIndex].toBase58(), guardian.publicKey.toBase58());
    assert.equal(guardianStakeAccount.vault.toBase58(), vaultPDA.toBase58());
    assert.equal(guardianStakeAccount.guardian.toBase58(), guardian.publicKey.toBase58());
    assert.equal(guardianStakeAccount.shardIndex, shardIndex);
    assert.equal(guardianStakeAccount.stakeAmount.toNumber(), stakeLamports);
    assert.ok(guardianStakeAccount.createdAt.toNumber() > 0);
  });

  it("Requests recovery", async () => {
    // Stake additional guardians to meet threshold
    for (let i = 1; i < 3; i++) {
      const newGuardian = Keypair.generate();
      const [newGuardianStakePDA] = PublicKey.findProgramAddressSync(
        [
          Buffer.from("guardian_stake"),
          vaultPDA.toBuffer(),
          newGuardian.publicKey.toBuffer(),
          Buffer.from([i]),
        ],
        program.programId
      );

      await provider.connection.requestAirdrop(newGuardian.publicKey, 1_000_000_000);
      await new Promise(resolve => setTimeout(resolve, 2000));

      const transferIx = SystemProgram.transfer({
        fromPubkey: newGuardian.publicKey,
        toPubkey: newGuardianStakePDA,
        lamports: 100_000_000,
      });

      const stakeIx = await program.methods
        .stakeShard(vaultSeed, i)
        .accounts({
          vault: vaultPDA,
          guardianStake: newGuardianStakePDA,
          guardian: newGuardian.publicKey,
          user: provider.wallet.publicKey,
          systemProgram: SystemProgram.programId,
        })
        .signers([newGuardian])
        .instruction();

      const tx = new Transaction().add(transferIx).add(stakeIx);
      await provider.sendAndConfirm(tx, [newGuardian]);
      await new Promise(resolve => setTimeout(resolve, 2000));
    }

    const tx = await program.methods
      .requestRecovery(vaultSeed)
      .accounts({
        vault: vaultPDA,
        recoveryRequest: recoveryRequestPDA,
        user: provider.wallet.publicKey,
        systemProgram: SystemProgram.programId,
      })
      .rpc();
    console.log("Recovery request transaction signature:", tx);

    await new Promise(resolve => setTimeout(resolve, 2000));

    const vaultAccount = await program.account.vault.fetch(vaultPDA);
    const recoveryRequestAccount = await program.account.recoveryRequest.fetch(recoveryRequestPDA);

    assert.equal(vaultAccount.recoveryActive, true);
    assert.equal(recoveryRequestAccount.vault.toBase58(), vaultPDA.toBase58());
    assert.equal(recoveryRequestAccount.requester.toBase58(), provider.wallet.publicKey.toBase58());
    assert.ok(recoveryRequestAccount.createdAt.toNumber() > 0);
    assert.ok(recoveryRequestAccount.status.pending !== undefined);
  });
});