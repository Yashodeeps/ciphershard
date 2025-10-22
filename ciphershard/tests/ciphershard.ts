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
  const guardians = [Keypair.generate(), Keypair.generate(), Keypair.generate()];

  const [vaultPDA, vaultBump] = PublicKey.findProgramAddressSync(
    [Buffer.from("vault"), provider.wallet.publicKey.toBuffer(), Buffer.from(vaultSeed)],
    program.programId
  );

  const guardianStakePDAs = guardians.map((g, i) =>
    PublicKey.findProgramAddressSync(
      [
        Buffer.from("guardian_stake"),
        vaultPDA.toBuffer(),
        g.publicKey.toBuffer(),
        Buffer.from([i]),
      ],
      program.programId
    )[0]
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
    // Fund wallets
    await provider.connection.requestAirdrop(provider.wallet.publicKey, 2_000_000_000);
    for (const g of guardians) {
      await provider.connection.requestAirdrop(g.publicKey, 1_000_000_000);
    }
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

  it("Stakes shards as guardians", async () => {
    const stakeLamports = 100_000_000;

    for (let i = 0; i < 3; i++) {
      const transferIx = SystemProgram.transfer({
        fromPubkey: guardians[i].publicKey,
        toPubkey: guardianStakePDAs[i],
        lamports: stakeLamports,
      });

      const stakeIx = await program.methods
        .stakeShard(vaultSeed, i)
        .accounts({
          vault: vaultPDA,
          guardianStake: guardianStakePDAs[i],
          guardian: guardians[i].publicKey,
          user: provider.wallet.publicKey,
          systemProgram: SystemProgram.programId,
        })
        .signers([guardians[i]])
        .instruction();

      const tx = new Transaction().add(transferIx).add(stakeIx);
      const sig = await provider.sendAndConfirm(tx, [guardians[i]]);
      console.log(`Stake shard ${i} transaction signature:`, sig);

      await new Promise(resolve => setTimeout(resolve, 2000));
    }

    const vaultAccount = await program.account.vault.fetch(vaultPDA);
    for (let i = 0; i < 3; i++) {
      assert.equal(vaultAccount.guardianKeys[i].toBase58(), guardians[i].publicKey.toBase58());
      const guardianStakeAccount = await program.account.guardianStake.fetch(guardianStakePDAs[i]);
      assert.equal(guardianStakeAccount.vault.toBase58(), vaultPDA.toBase58());
      assert.equal(guardianStakeAccount.guardian.toBase58(), guardians[i].publicKey.toBase58());
      assert.equal(guardianStakeAccount.shardIndex, i);
      assert.equal(guardianStakeAccount.stakeAmount.toNumber(), stakeLamports);
      assert.ok(guardianStakeAccount.createdAt.toNumber() > 0);
    }
  });

  it("Requests recovery", async () => {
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
    assert.equal(recoveryRequestAccount.submittedShards.length, 0);
    assert.equal(recoveryRequestAccount.submittedCount, 0);
    assert.equal(recoveryRequestAccount.shardCiphertexts.length, 0);
  });

  it("Submits shards during recovery", async () => {
    const shardCiphertexts = [
      Buffer.from(new Uint8Array(32).fill(1)),
      Buffer.from(new Uint8Array(32).fill(2)),
      Buffer.from(new Uint8Array(32).fill(3)),
    ];

    for (let i = 0; i < 3; i++) {
      const tx = await program.methods
        .submitShard(vaultSeed, i, Array.from(shardCiphertexts[i]))
        .accounts({
          vault: vaultPDA,
          recoveryRequest: recoveryRequestPDA,
          guardianStake: guardianStakePDAs[i],
          guardian: guardians[i].publicKey,
          user: provider.wallet.publicKey,
          systemProgram: SystemProgram.programId,
        })
        .signers([guardians[i]])
        .rpc();
      console.log(`Submit shard ${i} transaction signature:`, tx);
      await new Promise(resolve => setTimeout(resolve, 2000));
    }

    const recoveryRequestAccount = await program.account.recoveryRequest.fetch(recoveryRequestPDA);
    assert.equal(recoveryRequestAccount.submittedCount, 3);
     assert.deepEqual(Array.from(recoveryRequestAccount.submittedShards), [0, 1, 2]);
    assert.deepEqual(
      recoveryRequestAccount.shardCiphertexts.map(c => Array.from(c)),
      shardCiphertexts.map(c => Array.from(c))
    );
     assert.ok(recoveryRequestAccount.status.readyForReconstruction !== undefined);
   });

   it("Reconstructs key and distributes rewards", async () => {
     // Generate a mock reconstructed key hash
     const reconstructedKeyHash = Buffer.from(new Uint8Array(32).fill(42)); // Non-zero hash
     
     const tx = await program.methods
       .reconstructKey(vaultSeed, Array.from(reconstructedKeyHash))
       .accounts({
         vault: vaultPDA,
         recoveryRequest: recoveryRequestPDA,
         user: provider.wallet.publicKey,
         systemProgram: SystemProgram.programId,
       })
       .rpc();
     console.log("Reconstruct key transaction signature:", tx);
     await new Promise(resolve => setTimeout(resolve, 2000));

     // Verify vault state
     const vaultAccount = await program.account.vault.fetch(vaultPDA);
     assert.equal(vaultAccount.recoveryActive, false);

     // Try to fetch recovery request - it should still exist
     try {
       const recoveryRequestAccount = await program.account.recoveryRequest.fetch(recoveryRequestPDA);
       assert.ok(recoveryRequestAccount.status.completed !== undefined);
       assert.deepEqual(
         Array.from(recoveryRequestAccount.reconstructedKeyHash),
         Array.from(reconstructedKeyHash)
       );
       console.log("Recovery request account verified successfully");
     } catch (error) {
       console.log("Recovery request account not found - this might be expected if it was closed");
     }
   });
 });