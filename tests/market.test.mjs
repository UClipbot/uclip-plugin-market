import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  MAX_INDEX_BYTES,
  MAX_WASM_BYTES,
  validateMarketIndex,
  validatePackageObject,
  validateWorkspaceArtifacts,
} from "../scripts/lib/validate-core.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, "..");

const ERR_INVALID_INPUT = -1;
const ERR_LIMIT_EXCEEDED = -2;
const ERR_QR_NOT_FOUND = -3;
const ERR_MULTIPLE_QR_CODES = -4;

function loadPluginFromDist(pluginId) {
  const filePath = path.join(rootDir, "dist", `${pluginId}.uclip-plugin`);
  const pkg = JSON.parse(fs.readFileSync(filePath, "utf8"));
  const wasmBytes = Buffer.from(pkg.wasm, "base64");
  return { pkg, wasmBytes };
}

/**
 * Instantiate a fresh Wasm module with zero imports per PROTOCOL.md and run one action.
 */
async function runWasmAction(wasmBytes, { action, inputBytes, width = 0, height = 0 }) {
  const { instance } = await WebAssembly.instantiate(wasmBytes, {});
  const { memory, uclip_alloc, uclip_run } = instance.exports;

  const bytes =
    inputBytes instanceof Uint8Array
      ? inputBytes
      : new Uint8Array(inputBytes ?? 0);

  const ptr = uclip_alloc(bytes.length);
  if (bytes.length > 0) {
    assert.ok(ptr > 0, `uclip_alloc(${bytes.length}) returned invalid ptr=${ptr}`);
    new Uint8Array(memory.buffer, ptr, bytes.length).set(bytes);
  }

  const rawResult = uclip_run(action, ptr, bytes.length, width, height);
  assert.equal(typeof rawResult, "bigint");

  if (rawResult < 0n) {
    return { ok: false, code: Number(rawResult) };
  }

  const outPtr = Number(rawResult >> 32n);
  const outLen = Number(rawResult & 0xffffffffn);
  const output = new Uint8Array(memory.buffer.slice(outPtr, outPtr + outLen));
  return { ok: true, output };
}

async function runTextAction(wasmBytes, action, text, width = 0, height = 0) {
  const inputBytes = new TextEncoder().encode(text);
  return runWasmAction(wasmBytes, { action, inputBytes, width, height });
}

async function runImageAction(wasmBytes, action, width, height, pixels) {
  return runWasmAction(wasmBytes, {
    action,
    inputBytes: pixels,
    width,
    height,
  });
}

function decodeGrayImageOutput(output) {
  assert.ok(output.length >= 8, "image output must contain 8-byte header");
  const view = new DataView(output.buffer, output.byteOffset, output.byteLength);
  const width = view.getUint32(0, true);
  const height = view.getUint32(4, true);
  assert.ok(width > 0 && height > 0, "image dimensions must be positive");
  assert.equal(output.length, 8 + width * height, "pixel buffer length mismatch");
  return {
    width,
    height,
    pixels: output.subarray(8),
  };
}

function assertQrImageLayout(img) {
  const QUIET_MODULES = 4;
  const MODULE_PX = 5;
  const QUIET_PX = QUIET_MODULES * MODULE_PX;

  assert.equal(img.width, img.height, "QR image must be square");
  assert.equal(img.width % MODULE_PX, 0, "QR image width must be a multiple of 5px");
  const totalModules = img.width / MODULE_PX;
  const qrModules = totalModules - QUIET_MODULES * 2;
  assert.ok(qrModules >= 21, `QR modules (${qrModules}) must be at least 21 (v1)`);

  // Every pixel must be binary grayscale (0 or 255).
  for (let i = 0; i < img.pixels.length; i++) {
    const px = img.pixels[i];
    assert.ok(px === 0 || px === 255, `unexpected grayscale value ${px} at index ${i}`);
  }

  // Verify 4-module (20px) white quiet zone on all four sides.
  for (let y = 0; y < img.height; y++) {
    for (let x = 0; x < img.width; x++) {
      const inQuietZone =
        x < QUIET_PX ||
        x >= img.width - QUIET_PX ||
        y < QUIET_PX ||
        y >= img.height - QUIET_PX;
      if (inQuietZone) {
        assert.equal(
          img.pixels[y * img.width + x],
          255,
          `quiet zone pixel (${x}, ${y}) must be white (255)`,
        );
      }
    }
  }

  // Verify every 5x5 module block is uniform.
  for (let my = 0; my < totalModules; my++) {
    for (let mx = 0; mx < totalModules; mx++) {
      const expected = img.pixels[my * MODULE_PX * img.width + mx * MODULE_PX];
      for (let dy = 0; dy < MODULE_PX; dy++) {
        for (let dx = 0; dx < MODULE_PX; dx++) {
          const actual =
            img.pixels[(my * MODULE_PX + dy) * img.width + (mx * MODULE_PX + dx)];
          assert.equal(
            actual,
            expected,
            `module (${mx}, ${my}) pixel offset (${dx}, ${dy}) mismatch`,
          );
        }
      }
    }
  }
}

function combineSideBySide(imgA, imgB, gapPx = 20) {
  const width = imgA.width + gapPx + imgB.width;
  const height = Math.max(imgA.height, imgB.height);
  const pixels = new Uint8Array(width * height);
  pixels.fill(255);

  for (let y = 0; y < imgA.height; y++) {
    pixels.set(
      imgA.pixels.subarray(y * imgA.width, (y + 1) * imgA.width),
      y * width,
    );
  }
  const offsetX = imgA.width + gapPx;
  for (let y = 0; y < imgB.height; y++) {
    pixels.set(
      imgB.pixels.subarray(y * imgB.width, (y + 1) * imgB.width),
      y * width + offsetX,
    );
  }

  return { width, height, pixels };
}

test("workspace artifacts pass strict protocol validation and size bounds", () => {
  const report = validateWorkspaceArtifacts(rootDir);
  assert.ok(report.indexSize <= MAX_INDEX_BYTES);
  assert.ok(report.packages.length >= 2);

  for (const pkg of report.packages) {
    assert.equal(pkg.importCount, 0);
    assert.ok(pkg.wasmSize > 0 && pkg.wasmSize <= MAX_WASM_BYTES);
  }

  const encoder = loadPluginFromDist("app.uclip.clip-item-encode").pkg.manifest;
  assert.equal(encoder.apiVersion, 1);
  assert.equal(encoder.input, "text");
  assert.equal(encoder.actions.length, 1);
  assert.equal(encoder.actions[0].id, "qr");
  assert.equal(encoder.actions[0].output, "image");
  assert.ok(encoder.name.zh && encoder.name.en);
  assert.ok(encoder.description.zh && encoder.description.en);

  const scanner = loadPluginFromDist("app.uclip.qr-scanner").pkg.manifest;
  assert.equal(scanner.apiVersion, 1);
  assert.equal(scanner.input, "image");
  assert.equal(scanner.actions.length, 1);
  assert.equal(scanner.actions[0].id, "scan");
  assert.equal(scanner.actions[0].output, "text");
  assert.ok(scanner.name.zh && scanner.name.en);
  assert.ok(scanner.description.zh && scanner.description.en);
});

test("validator rejects duplicate IDs, unknown versions, unknown capabilities, bad hashes, and wasm imports", () => {
  const { pkg: encoderPkg } = loadPluginFromDist("app.uclip.clip-item-encode");

  // Duplicate ID
  assert.throws(
    () =>
      validateMarketIndex({
        schema: 1,
        packages: [encoderPkg, structuredClone(encoderPkg)],
      }),
    /duplicate plugin ID/i,
  );

  // Unknown schema
  assert.throws(
    () =>
      validateMarketIndex({
        schema: 2,
        packages: [encoderPkg],
      }),
    /schema must be 1/i,
  );

  // Unknown apiVersion
  const badApi = structuredClone(encoderPkg);
  badApi.manifest.apiVersion = 2;
  assert.throws(() => validatePackageObject(badApi), /apiVersion must be 1/i);

  // Unknown input capability
  const badInput = structuredClone(encoderPkg);
  badInput.manifest.input = "file";
  assert.throws(() => validatePackageObject(badInput), /unsupported/i);

  // Unknown output capability
  const badOutput = structuredClone(encoderPkg);
  badOutput.manifest.actions[0].output = "binary";
  assert.throws(() => validatePackageObject(badOutput), /unsupported/i);

  // Tampered sha256
  const badHash = structuredClone(encoderPkg);
  badHash.sha256 = "0".repeat(64);
  assert.throws(() => validatePackageObject(badHash), /sha256 mismatch/i);

  // Wasm module with an import must be rejected:
  // Minimal valid wasm binary importing env.f : () -> ()
  const wasmWithImport = Buffer.from([
    0x00, 0x61, 0x73, 0x6d, // magic
    0x01, 0x00, 0x00, 0x00, // version
    0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type section: () -> ()
    0x02, 0x09, 0x01, 0x03, 0x65, 0x6e, 0x76, 0x01, 0x66, 0x00, 0x00, // import env.f
  ]);
  const badWasmPkg = structuredClone(encoderPkg);
  badWasmPkg.wasm = wasmWithImport.toString("base64");
  badWasmPkg.sha256 = crypto
    .createHash("sha256")
    .update(wasmWithImport)
    .digest("hex");
  assert.throws(() => validatePackageObject(badWasmPkg), /must have 0 imports/i);
});

test("round-trip encode -> scan for ASCII, Chinese UTF-8, multiline, and long text without truncation", async () => {
  const { wasmBytes: encoderWasm } = loadPluginFromDist("app.uclip.clip-item-encode");
  const { wasmBytes: scannerWasm } = loadPluginFromDist("app.uclip.qr-scanner");

  const samples = [
    "https://uclip.app/plugins?v=1&lang=zh-CN",
    "你好，UClip 插件商城！\n支持中文、标点与符号：©2026 🚀",
    "纯中文长文本测试：".repeat(80), // 720 chars = 2160 UTF-8 bytes (EcLevel::M)
    "超长中文不截断测试：".repeat(85), // 850 chars = 2550 UTF-8 bytes (EcLevel::L fallback)
  ];

  for (const text of samples) {
    const encoded = await runTextAction(encoderWasm, 0, text);
    assert.equal(encoded.ok, true, `encoding failed for sample length=${text.length}`);

    const img = decodeGrayImageOutput(encoded.output);
    assertQrImageLayout(img);

    const scanned = await runImageAction(
      scannerWasm,
      0,
      img.width,
      img.height,
      img.pixels,
    );
    assert.equal(scanned.ok, true, `scanning failed for sample length=${text.length}`);

    const decodedText = new TextDecoder("utf-8", { fatal: true }).decode(
      scanned.output,
    );
    assert.equal(decodedText, text);
  }
});

test("clip-item-encode error cases: invalid input and capacity limit without truncation", async () => {
  const { wasmBytes: encoderWasm } = loadPluginFromDist("app.uclip.clip-item-encode");

  // Unknown action index
  assert.deepEqual(await runTextAction(encoderWasm, 1, "hello"), {
    ok: false,
    code: ERR_INVALID_INPUT,
  });
  assert.deepEqual(await runTextAction(encoderWasm, -1, "hello"), {
    ok: false,
    code: ERR_INVALID_INPUT,
  });

  // Non-zero width or height for text input
  assert.deepEqual(await runTextAction(encoderWasm, 0, "hello", 10, 0), {
    ok: false,
    code: ERR_INVALID_INPUT,
  });
  assert.deepEqual(await runTextAction(encoderWasm, 0, "hello", 0, 10), {
    ok: false,
    code: ERR_INVALID_INPUT,
  });

  // Empty text input
  assert.deepEqual(await runTextAction(encoderWasm, 0, ""), {
    ok: false,
    code: ERR_INVALID_INPUT,
  });

  // Invalid UTF-8 bytes
  assert.deepEqual(
    await runWasmAction(encoderWasm, {
      action: 0,
      inputBytes: new Uint8Array([0xff, 0xfe, 0x80]),
    }),
    { ok: false, code: ERR_INVALID_INPUT },
  );

  // Invalid direct pointer / negative length
  const { instance } = await WebAssembly.instantiate(encoderWasm, {});
  assert.equal(instance.exports.uclip_run(0, 0, 5, 0, 0), BigInt(ERR_INVALID_INPUT));
  assert.equal(instance.exports.uclip_run(0, 1, -1, 0, 0), BigInt(ERR_INVALID_INPUT));

  // Exceeds QR maximum capacity (~2953 bytes): must return -2, never truncate
  const tooLongChinese = "超限测试".repeat(300); // 3600 UTF-8 bytes
  assert.deepEqual(await runTextAction(encoderWasm, 0, tooLongChinese), {
    ok: false,
    code: ERR_LIMIT_EXCEEDED,
  });
});

test("qr-scanner error cases: invalid input, not found (-3), and multiple QR codes (-4)", async () => {
  const { wasmBytes: encoderWasm } = loadPluginFromDist("app.uclip.clip-item-encode");
  const { wasmBytes: scannerWasm } = loadPluginFromDist("app.uclip.qr-scanner");

  // Unknown action index
  const blank = new Uint8Array(100 * 100).fill(255);
  assert.deepEqual(await runImageAction(scannerWasm, 1, 100, 100, blank), {
    ok: false,
    code: ERR_INVALID_INPUT,
  });
  assert.deepEqual(await runImageAction(scannerWasm, -1, 100, 100, blank), {
    ok: false,
    code: ERR_INVALID_INPUT,
  });

  // Invalid dimensions / mismatched byte length
  assert.deepEqual(await runImageAction(scannerWasm, 0, 0, 100, blank), {
    ok: false,
    code: ERR_INVALID_INPUT,
  });
  assert.deepEqual(await runImageAction(scannerWasm, 0, 100, 0, blank), {
    ok: false,
    code: ERR_INVALID_INPUT,
  });
  assert.deepEqual(await runImageAction(scannerWasm, 0, 100, 99, blank), {
    ok: false,
    code: ERR_INVALID_INPUT,
  });

  // Blank white image -> QR not found (-3)
  assert.deepEqual(await runImageAction(scannerWasm, 0, 100, 100, blank), {
    ok: false,
    code: ERR_QR_NOT_FOUND,
  });

  // Patterned noise image -> QR not found (-3)
  const noise = new Uint8Array(160 * 160);
  for (let i = 0; i < noise.length; i++) {
    noise[i] = (i * 37 + (i >> 3)) & 1 ? 255 : 0;
  }
  assert.deepEqual(await runImageAction(scannerWasm, 0, 160, 160, noise), {
    ok: false,
    code: ERR_QR_NOT_FOUND,
  });

  // Two different QR codes side-by-side -> multiple QR codes (-4)
  const qr1 = decodeGrayImageOutput((await runTextAction(encoderWasm, 0, "first-qr-第一个")).output);
  const qr2 = decodeGrayImageOutput((await runTextAction(encoderWasm, 0, "second-qr-第二个")).output);
  const twoDifferent = combineSideBySide(qr1, qr2);
  assert.deepEqual(
    await runImageAction(
      scannerWasm,
      0,
      twoDifferent.width,
      twoDifferent.height,
      twoDifferent.pixels,
    ),
    { ok: false, code: ERR_MULTIPLE_QR_CODES },
  );

  // Two identical QR codes side-by-side -> multiple QR codes (-4)
  const twoIdentical = combineSideBySide(qr1, qr1);
  assert.deepEqual(
    await runImageAction(
      scannerWasm,
      0,
      twoIdentical.width,
      twoIdentical.height,
      twoIdentical.pixels,
    ),
    { ok: false, code: ERR_MULTIPLE_QR_CODES },
  );
});
