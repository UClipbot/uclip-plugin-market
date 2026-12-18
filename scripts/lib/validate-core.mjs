import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

export const PROTOCOL_SCHEMA = 1;
export const PROTOCOL_API_VERSION = 2;
export const MAX_WASM_BYTES = 1024 * 1024; // 1 MiB
export const MAX_INDEX_BYTES = 4 * 1024 * 1024; // 4 MiB

const ALLOWED_IO_TYPES = new Set(["text", "image"]);
const ALLOWED_PACKAGE_KEYS = new Set(["manifest", "sha256", "wasm"]);
const ALLOWED_INDEX_KEYS = new Set(["schema", "packages"]);
const ALLOWED_MANIFEST_KEYS = new Set([
  "apiVersion",
  "id",
  "version",
  "author",
  "name",
  "description",
  "input",
  "actions",
]);
const ALLOWED_ACTION_KEYS = new Set(["id", "name", "output"]);
const ITEM_ACTION_KEYS = new Set([...ALLOWED_ACTION_KEYS, "input"]);
const ALLOWED_LOCALE_KEYS = new Set(["zh", "en"]);

const REQUIRED_EXPORTS = [
  ["memory", "memory"],
  ["uclip_alloc", "function"],
  ["uclip_run", "function"],
];

const PLUGIN_ID_RE = /^[a-z][a-z0-9-]*(?:\.[a-z][a-z0-9-]*)+$/;
const ACTION_ID_RE = /^[a-z][a-z0-9-]*(?:\.[a-z][a-z0-9-]*)*$/;
const SEMVER_RE = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;
const SHA256_RE = /^[0-9a-f]{64}$/;
const BASE64_RE = /^[A-Za-z0-9+/]+={0,2}$/;
const WASM_MAGIC = Buffer.from([0x00, 0x61, 0x73, 0x6d]);

function assert(condition, message) {
  if (!condition) {
    throw new Error(message);
  }
}

function assertPlainObject(value, label) {
  assert(
    value !== null && typeof value === "object" && !Array.isArray(value),
    `${label} must be a JSON object`,
  );
}

function assertExactKeys(obj, allowedKeys, label) {
  const keys = Object.keys(obj);
  for (const key of keys) {
    assert(allowedKeys.has(key), `${label} contains unknown field "${key}"`);
  }
  for (const requiredKey of allowedKeys) {
    assert(
      Object.prototype.hasOwnProperty.call(obj, requiredKey),
      `${label} is missing required field "${requiredKey}"`,
    );
  }
}

function assertNonEmptyString(value, label, maxBytes) {
  assert(
    typeof value === "string" &&
      value.trim().length > 0 &&
      Buffer.byteLength(value) <= maxBytes &&
      !/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/u.test(value),
    `${label} must be a non-empty string without control characters up to ${maxBytes} bytes`,
  );
}

function validateLocalizedText(value, label, maxBytes = 160) {
  assertPlainObject(value, label);
  assertExactKeys(value, ALLOWED_LOCALE_KEYS, label);
  assertNonEmptyString(value.zh, `${label}.zh`, maxBytes);
  assertNonEmptyString(value.en, `${label}.en`, maxBytes);
}

export function validateManifest(manifest, label = "manifest") {
  assertPlainObject(manifest, label);
  assertExactKeys(manifest, ALLOWED_MANIFEST_KEYS, label);

  const itemApi = manifest.apiVersion === PROTOCOL_API_VERSION;
  assert(
    manifest.apiVersion === 1 || itemApi,
    `${label}.apiVersion must be 1 or 2, got ${String(manifest.apiVersion)}`,
  );
  assert(
    typeof manifest.id === "string" &&
      manifest.id.length <= 96 &&
      PLUGIN_ID_RE.test(manifest.id),
    `${label}.id "${String(manifest.id)}" is not a valid plugin ID`,
  );
  assert(
    typeof manifest.version === "string" &&
      manifest.version.length <= 40 &&
      SEMVER_RE.test(manifest.version),
    `${label}.version "${String(manifest.version)}" is not valid SemVer`,
  );
  assertNonEmptyString(manifest.author, `${label}.author`, 120);
  validateLocalizedText(manifest.name, `${label}.name`);
  validateLocalizedText(manifest.description, `${label}.description`, 800);
  assert(
    itemApi ? manifest.input === "item" : ALLOWED_IO_TYPES.has(manifest.input),
    `${label}.input "${String(manifest.input)}" is unsupported for API v${manifest.apiVersion}`,
  );

  assert(
    Array.isArray(manifest.actions) &&
      manifest.actions.length > 0 &&
      manifest.actions.length <= 12,
    `${label}.actions must be a non-empty array`,
  );

  const seenActionIds = new Set();
  manifest.actions.forEach((action, index) => {
    const actionLabel = `${label}.actions[${index}]`;
    assertPlainObject(action, actionLabel);
    assertExactKeys(action, itemApi ? ITEM_ACTION_KEYS : ALLOWED_ACTION_KEYS, actionLabel);
    if (itemApi) {
      assert(
        action.input === "item" || action.input === "text" ||
          (action.input === "image" && action.output === "bytes"),
        `${actionLabel}.input is unsupported`,
      );
    }
    assert(
      typeof action.id === "string" &&
        action.id.length <= 96 &&
        ACTION_ID_RE.test(action.id),
      `${actionLabel}.id "${String(action.id)}" is not a valid action ID`,
    );
    assert(
      !seenActionIds.has(action.id),
      `${label}.actions contains duplicate action ID "${action.id}"`,
    );
    seenActionIds.add(action.id);
    validateLocalizedText(action.name, `${actionLabel}.name`, 120);
    assert(
      itemApi
        ? action.output === "text" || action.output === "bytes"
        : ALLOWED_IO_TYPES.has(action.output),
      `${actionLabel}.output "${String(action.output)}" is unsupported for API v${manifest.apiVersion}`,
    );
  });
}

export function validatePackageObject(pkg, label = "package") {
  assertPlainObject(pkg, label);
  assertExactKeys(pkg, ALLOWED_PACKAGE_KEYS, label);

  validateManifest(pkg.manifest, `${label}.manifest`);

  assert(
    typeof pkg.sha256 === "string" && SHA256_RE.test(pkg.sha256),
    `${label}.sha256 must be a 64-character lowercase hex string`,
  );
  assert(
    typeof pkg.wasm === "string" &&
      pkg.wasm.length > 0 &&
      pkg.wasm.length % 4 === 0 &&
      BASE64_RE.test(pkg.wasm),
    `${label}.wasm must be standard padded Base64`,
  );

  const wasmBytes = Buffer.from(pkg.wasm, "base64");
  assert(
    wasmBytes.toString("base64") === pkg.wasm,
    `${label}.wasm is not canonical padded Base64`,
  );
  assert(wasmBytes.byteLength > 0, `${label}.wasm decoded to 0 bytes`);
  assert(
    wasmBytes.byteLength <= MAX_WASM_BYTES,
    `${label}.wasm size ${wasmBytes.byteLength} bytes exceeds ${MAX_WASM_BYTES} bytes (1 MiB) limit`,
  );
  assert(
    wasmBytes.byteLength >= 4 && wasmBytes.subarray(0, 4).equals(WASM_MAGIC),
    `${label}.wasm does not start with valid WebAssembly magic bytes`,
  );

  const actualSha256 = crypto
    .createHash("sha256")
    .update(wasmBytes)
    .digest("hex");
  assert(
    actualSha256 === pkg.sha256,
    `${label}.sha256 mismatch: expected ${pkg.sha256}, actual ${actualSha256}`,
  );

  const module = new WebAssembly.Module(wasmBytes);
  const imports = WebAssembly.Module.imports(module);
  assert(
    imports.length === 0,
    `${label}.wasm must have 0 imports, found ${imports.length}: ${imports
      .map((item) => `${item.module}.${item.name}`)
      .join(", ")}`,
  );

  const exportMap = new Map(
    WebAssembly.Module.exports(module).map((item) => [item.name, item.kind]),
  );
  for (const [exportName, expectedKind] of REQUIRED_EXPORTS) {
    assert(
      exportMap.get(exportName) === expectedKind,
      `${label}.wasm missing required ${expectedKind} export "${exportName}"`,
    );
  }

  return {
    id: pkg.manifest.id,
    version: pkg.manifest.version,
    wasmBytes,
    wasmSize: wasmBytes.byteLength,
    importCount: imports.length,
    exports: [...exportMap.keys()],
    module,
  };
}

export function validateMarketIndex(indexObj, rawIndexBytes = null) {
  if (rawIndexBytes !== null) {
    assert(
      rawIndexBytes.byteLength <= MAX_INDEX_BYTES,
      `market/index.json size ${rawIndexBytes.byteLength} bytes exceeds ${MAX_INDEX_BYTES} bytes (4 MiB) limit`,
    );
  }

  assertPlainObject(indexObj, "market/index.json");
  assertExactKeys(indexObj, ALLOWED_INDEX_KEYS, "market/index.json");
  assert(
    indexObj.schema === PROTOCOL_SCHEMA,
    `market/index.json.schema must be ${PROTOCOL_SCHEMA}, got ${String(indexObj.schema)}`,
  );
  assert(
    Array.isArray(indexObj.packages) &&
      indexObj.packages.length > 0 &&
      indexObj.packages.length <= 32,
    "market/index.json.packages must be a non-empty array",
  );

  const seenIds = new Set();
  const validatedPackages = [];
  indexObj.packages.forEach((pkg, index) => {
    const info = validatePackageObject(
      pkg,
      `market/index.json.packages[${index}]`,
    );
    assert(
      !seenIds.has(info.id),
      `market/index.json contains duplicate plugin ID "${info.id}"`,
    );
    seenIds.add(info.id);
    validatedPackages.push({ info, pkg });
  });

  return validatedPackages;
}

export function validateWorkspaceArtifacts(rootDir) {
  const distDir = path.join(rootDir, "dist");
  const indexPath = path.join(rootDir, "market", "index.json");

  assert(fs.existsSync(indexPath), `Missing index file: ${indexPath}`);
  assert(fs.existsSync(distDir), `Missing dist directory: ${distDir}`);

  const rawIndexBytes = fs.readFileSync(indexPath);
  const indexObj = JSON.parse(rawIndexBytes.toString("utf8"));
  const indexPackages = validateMarketIndex(indexObj, rawIndexBytes);

  const distFiles = fs
    .readdirSync(distDir)
    .filter((name) => name.endsWith(".uclip-plugin"))
    .sort();
  assert(distFiles.length > 0, "No .uclip-plugin files found in dist/");

  const distMap = new Map();
  for (const fileName of distFiles) {
    const filePath = path.join(distDir, fileName);
    const rawPkg = fs.readFileSync(filePath, "utf8");
    const pkg = JSON.parse(rawPkg);
    const info = validatePackageObject(pkg, `dist/${fileName}`);
    const expectedName = `${info.id}.uclip-plugin`;
    assert(
      fileName === expectedName,
      `dist/${fileName} filename does not match manifest.id "${info.id}" (expected ${expectedName})`,
    );
    assert(
      !distMap.has(info.id),
      `Duplicate plugin package ID in dist/: "${info.id}"`,
    );
    distMap.set(info.id, { fileName, pkg, info });
  }

  assert(
    distMap.size === indexPackages.length,
    `Package count mismatch: dist/ has ${distMap.size}, market/index.json has ${indexPackages.length}`,
  );

  for (const { info, pkg } of indexPackages) {
    const distEntry = distMap.get(info.id);
    assert(
      distEntry !== undefined,
      `Plugin "${info.id}" present in market/index.json but missing from dist/`,
    );
    assert(
      JSON.stringify(distEntry.pkg) === JSON.stringify(pkg),
      `Plugin "${info.id}" in market/index.json differs from dist/${distEntry.fileName}`,
    );
  }

  return {
    indexPath,
    indexSize: rawIndexBytes.byteLength,
    packages: indexPackages.map(({ info }) => ({
      id: info.id,
      version: info.version,
      wasmSize: info.wasmSize,
      importCount: info.importCount,
      exports: info.exports,
    })),
  };
}
