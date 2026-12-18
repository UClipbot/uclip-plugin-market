import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  PROTOCOL_SCHEMA,
  validatePackageObject,
  validateWorkspaceArtifacts,
} from "./lib/validate-core.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, "..");

function pluginWorkspace() {
  const workspace = JSON.parse(
    execFileSync(
      "cargo",
      ["metadata", "--locked", "--format-version", "1", "--no-deps"],
      { cwd: rootDir, encoding: "utf8" },
    ),
  );
  const plugins = workspace.packages
    .filter(
      (pkg) =>
        path.dirname(path.dirname(pkg.manifest_path)) ===
        path.join(rootDir, "plugins"),
    )
    .map((pkg) => {
      const target = pkg.targets.find((t) => t.crate_types.includes("cdylib"));
      if (!target) throw new Error(`${pkg.name} must define a cdylib target`);
      return {
        dir: path.dirname(pkg.manifest_path),
        wasmFileName: `${target.name}.wasm`,
      };
    });
  return { plugins, target: workspace.target_directory };
}

function buildWasmPlugins() {
  // TOML enables additional serde_core features, while the other JSON
  // tools require arbitrary_precision. Keep the config build isolated so
  // Cargo feature unification cannot change existing package digests.
  const config = "uclip-plugin-config";
  for (const packages of [["--workspace", "--exclude", config], ["-p", config]]) {
    execFileSync(
      "cargo",
      ["build", "--locked", ...packages, "--release", "--target", "wasm32-unknown-unknown"],
      { cwd: rootDir, stdio: "inherit" },
    );
  }
}

function packagePlugins() {
  const { plugins, target } = pluginWorkspace();
  const releaseDir = path.join(target, "wasm32-unknown-unknown", "release");
  const distDir = path.join(rootDir, "dist");
  const marketDir = path.join(rootDir, "market");

  fs.mkdirSync(distDir, { recursive: true });
  fs.mkdirSync(marketDir, { recursive: true });

  for (const entry of fs.readdirSync(distDir)) {
    if (entry.endsWith(".uclip-plugin")) {
      fs.unlinkSync(path.join(distDir, entry));
    }
  }

  const packages = [];
  for (const plugin of plugins) {
    const manifestPath = path.join(plugin.dir, "manifest.json");
    const wasmPath = path.join(releaseDir, plugin.wasmFileName);

    const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
    const wasmBytes = fs.readFileSync(wasmPath);
    const sha256 = crypto.createHash("sha256").update(wasmBytes).digest("hex");
    const wasm = wasmBytes.toString("base64");

    const pkg = { manifest, sha256, wasm };
    validatePackageObject(pkg, plugin.dir);
    packages.push(pkg);
  }

  packages.sort((a, b) => a.manifest.id.localeCompare(b.manifest.id));

  for (const pkg of packages) {
    const outPath = path.join(distDir, `${pkg.manifest.id}.uclip-plugin`);
    fs.writeFileSync(outPath, `${JSON.stringify(pkg, null, 2)}\n`, "utf8");
  }

  const indexObj = {
    schema: PROTOCOL_SCHEMA,
    packages,
  };
  const indexPath = path.join(marketDir, "index.json");
  fs.writeFileSync(indexPath, `${JSON.stringify(indexObj, null, 2)}\n`, "utf8");
}

function main() {
  buildWasmPlugins();
  packagePlugins();
  const report = validateWorkspaceArtifacts(rootDir);

  console.log("Built and validated UClip plugin market artifacts:");
  for (const pkg of report.packages) {
    console.log(
      `  - ${pkg.id}@${pkg.version}: wasm=${pkg.wasmSize} bytes, imports=${pkg.importCount}`,
    );
  }
  console.log(`  - market/index.json: ${report.indexSize} bytes`);
}

main();
