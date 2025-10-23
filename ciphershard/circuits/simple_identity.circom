pragma circom 2.0.0;

// Simple Identity Verification Circuit
// Proves knowledge of a secret without revealing it
template IdentityVerification() {
    // Private inputs (witnesses)
    signal private input secret;     // The secret number
    signal private input salt;       // Random salt
    
    // Public inputs
    signal input publicHash;        // The public hash that should match
    signal input vaultId;           // Vault identifier
    
    // Output
    signal output verified;         // 1 if verification passes, 0 otherwise
    
    // Simple hash: (secret + salt + vaultId) mod p
    // This is a simplified hash for demo - in production use Poseidon or SHA256
    signal hash;
    hash <== (secret + salt + vaultId) % 21888242871839275222246405745257275088548364400416034343698204186575808495617;
    
    // Verify the hash matches the expected public hash
    signal diff;
    diff <== hash - publicHash;
    
    // Check if difference is zero
    signal inv;
    inv <== diff != 0 ? 1/diff : 0;
    verified <== 1 - (diff * inv);
}

component main = IdentityVerification();
