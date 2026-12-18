import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  MAX_INDEX_BYTES,
  MAX_WASM_BYTES,
  validateWorkspaceArtifacts,
} from "./lib/validate-core.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, "..");

try {
  const report = validateWorkspaceArtifacts(rootDir);
  console.log("UClip plugin market validation passed:");
  for (const pkg of report.packages) {
    console.log(
      `  - ${pkg.id}@${pkg.version}: wasm=${pkg.wasmSize}/${MAX_WASM_BYTES} bytes, imports=${pkg.importCount}, exports=[${pkg.exports.join(", ")}]`,
    );
  }
  console.log(
    `  - market/index.json: ${report.indexSize}/${MAX_INDEX_BYTES} bytes`,
  );
} catch (error) {
  console.error(`Validation failed: ${error.message}`);
  process.exit(1);
}
