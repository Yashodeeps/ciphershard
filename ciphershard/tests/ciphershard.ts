import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { Ciphershard } from "../target/types/ciphershard";
import { PublicKey, SystemProgram, Transaction } from "@solana/web3.js";
import assert from "assert";

describe("ciphershard", () => {
  const provider = anchor.AnchorProvider.env();
  provider.connection = new anchor.web3.Connection(
    "https://api.devnet.solana.com",
    "confirmed"
  );
  anchor.setProvider(provider);

  const program = anchor.workspace.Ciphershard as Program<Ciphershard>;
  const vaultSeed = "test-vault-" + Math.random().toString(36).slice(2);

  const [vaultPDA, bump] = PublicKey.findProgramAddressSync(
    [Buffer.from("vault"), provider.wallet.publicKey.toBuffer(), Buffer.from(vaultSeed)],
    program.programId
  );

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
  });

  it("Sets up shards and deposits reward", async () => {
    const threshold = 3;
    const totalShards = 5;
    const rewardLamports = 1_000_000_000; // 1 SOL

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
    const shardIndices = Buffer.from([0, 1, 2, 3, 4]); // Matches total_shards = 5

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
});