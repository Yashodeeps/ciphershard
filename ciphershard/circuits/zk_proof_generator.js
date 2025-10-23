const snarkjs = require("snarkjs");
const fs = require("fs");
const path = require("path");

class ZKProofGenerator {
    constructor() {
        this.wasmPath = path.join(__dirname, "simple_identity.wasm");
        this.zkeyPath = path.join(__dirname, "simple_identity.zkey");
        this.vkeyPath = path.join(__dirname, "verification_key.json");
    }

    // Generate a ZK proof for identity verification
    async generateProof(secret, salt, vaultId, publicHash) {
        try {
            // Check if compiled circuit exists
            if (!fs.existsSync(this.wasmPath) || !fs.existsSync(this.zkeyPath)) {
                throw new Error("Circuit not compiled. Run compileCircuit() first.");
            }

            // Prepare inputs
            const inputs = {
                secret: secret,
                salt: salt,
                vaultId: vaultId,
                publicHash: publicHash
            };

            console.log("Generating ZK proof with inputs:", inputs);

            // Generate proof
            const { proof, publicSignals } = await snarkjs.groth16.fullProve(
                inputs,
                this.wasmPath,
                this.zkeyPath
            );

            console.log("ZK proof generated successfully!");
            console.log("Public signals:", publicSignals);

            return {
                proof: proof,
                publicSignals: publicSignals
            };
        } catch (error) {
            console.error("Error generating ZK proof:", error);
            throw error;
        }
    }

    // Verify a ZK proof
    async verifyProof(proof, publicSignals) {
        try {
            if (!fs.existsSync(this.vkeyPath)) {
                throw new Error("Verification key not found. Run compileCircuit() first.");
            }

            const vkey = JSON.parse(fs.readFileSync(this.vkeyPath, "utf8"));
            const res = await snarkjs.groth16.verify(vkey, publicSignals, proof);
            
            console.log("ZK proof verification result:", res);
            return res;
        } catch (error) {
            console.error("Error verifying ZK proof:", error);
            throw error;
        }
    }

    // Compile the circuit (this would normally be done with circom CLI)
    async compileCircuit() {
        console.log("Circuit compilation would be done with circom CLI:");
        console.log("circom simple_identity.circom --r1cs --wasm --sym");
        console.log("snarkjs powersoftau new bn128 12 pot12_0000.ptau -v");
        console.log("snarkjs powersoftau contribute pot12_0000.ptau pot12_0001.ptau --name='First contribution' -v");
        console.log("snarkjs powersoftau prepare phase2 pot12_0001.ptau pot12_final.ptau -v");
        console.log("snarkjs groth16 setup simple_identity.r1cs pot12_final.ptau simple_identity.zkey");
        console.log("snarkjs zkey export verificationkey simple_identity.zkey verification_key.json");
        
        // For demo purposes, we'll create mock files
        this.createMockFiles();
    }

    // Create mock files for demo (in production, use real compilation)
    createMockFiles() {
        const mockProof = {
            pi_a: ["123456789", "987654321", "1"],
            pi_b: [["111111111", "222222222"], ["333333333", "444444444"], ["1", "0"]],
            pi_c: ["555555555", "666666666", "1"]
        };

        const mockVkey = {
            protocol: "groth16",
            curve: "bn128",
            nPublic: 1,
            vk_alpha_1: ["1", "2"],
            vk_beta_2: [["3", "4"], ["5", "6"]],
            vk_gamma_2: [["7", "8"], ["9", "10"]],
            vk_delta_2: [["11", "12"], ["13", "14"]],
            vk_alphabeta_12: [[["15", "16"], ["17", "18"]], [["19", "20"], ["21", "22"]]],
            IC: [["23", "24"], ["25", "26"]]
        };

        // Write mock files
        fs.writeFileSync(this.wasmPath, "mock wasm content");
        fs.writeFileSync(this.zkeyPath, "mock zkey content");
        fs.writeFileSync(this.vkeyPath, JSON.stringify(mockVkey, null, 2));

        console.log("Mock circuit files created for demo");
    }

    // Generate a demo proof for testing
    async generateDemoProof(vaultId) {
        const secret = 12345; // User's secret (e.g., SSN hash)
        const salt = 67890;   // Random salt
        const publicHash = (secret + salt + vaultId) % 21888242871839275222246405745257275088548364400416034343698204186575808495617;
        
        console.log(`Generating demo proof for vault ${vaultId}`);
        console.log(`Secret: ${secret}, Salt: ${salt}, Public Hash: ${publicHash}`);
        
        return await this.generateProof(secret, salt, vaultId, publicHash);
    }
}

module.exports = ZKProofGenerator;
