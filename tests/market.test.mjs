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
  badApi.manifest.apiVersion = 3;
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

test("Base64 v2 actions are scoped to one item and cannot be declared in v1", () => {
  const { pkg } = loadPluginFromDist("app.uclip.base64");
  assert.equal(pkg.manifest.apiVersion, 2);
  assert.equal(pkg.manifest.input, "item");
  assert.deepEqual(pkg.manifest.actions.map(({ id, input, output }) => [id, input, output]), [
    ["encode", "item", "text"],
    ["decode", "text", "bytes"],
    ["decode-file", "text", "bytes"],
    ["encode-url", "item", "text"],
    ["encode-data-url", "item", "text"],
    ["decode-text", "text", "text"],
  ]);

  for (const mutate of [
    (m) => { m.apiVersion = 1; },
    (m) => { m.input = "file"; },
    (m) => { delete m.actions[0].input; },
    (m) => { m.actions[0].input = "files"; },
    (m) => { m.actions[0].output = "image"; },
    (m) => { m.actions[1].path = "/tmp"; },
  ]) {
    const invalid = structuredClone(pkg);
    mutate(invalid.manifest);
    assert.throws(() => validatePackageObject(invalid), /unsupported|missing|required|unknown/);
  }
  const v1 = loadPluginFromDist("app.uclip.clip-item-encode").pkg;
  v1.manifest.actions[0].output = "bytes";
  assert.throws(() => validatePackageObject(v1), /unsupported/);
});

test("Base64 encodes exact UTF-8 and color PNG bytes and decodes standard and URL-safe input", async () => {
  const { wasmBytes } = loadPluginFromDist("app.uclip.base64");
  const png = Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGPgUXSqBwABmwDv/6NqnAAAAABJRU5ErkJggg==",
    "base64",
  );
  for (const source of [Buffer.from("  你好 🚀\r\n"), Buffer.from("a"), Buffer.from("ab"), png]) {
    const encoded = source === png
      ? await runImageAction(wasmBytes, 0, 1, 1, png)
      : await runWasmAction(wasmBytes, { action: 0, inputBytes: source });
    assert.equal(encoded.ok, true);
    const expected = source.toString("base64");
    assert.equal(Buffer.from(encoded.output).toString(), expected);
    for (const text of [
      expected,
      source.toString("base64url"),
      " \t" + expected.match(/.{1,4}/g).join("\r\n") + " ",
      "data:" + (source === png ? "image/png" : "text/plain;charset=UTF-8") + ";base64," + expected,
    ]) {
      const result = await runTextAction(wasmBytes, 1, text);
      assert.equal(result.ok, true);
      assert.deepEqual(Buffer.from(result.output), Buffer.concat([Buffer.from([0]), source]));
    }
  }
  const binary = Buffer.from([0xff, 0xfe, 0, 1, 2, 3, 4]);
  const data = binary.toString("base64");
  for (const [action, text] of [[2, data], [1, "data:application/octet-stream;base64," + data]]) {
    const file = await runTextAction(wasmBytes, action, text);
    assert.deepEqual(Buffer.from(file.output), Buffer.concat([Buffer.from([1]), binary]));
  }
});

test("Base64 rejects bad envelopes, malformed data, wrong item types and oversized payloads", async () => {
  const { wasmBytes } = loadPluginFromDist("app.uclip.base64");
  const invalid = { ok: false, code: ERR_INVALID_INPUT };
  for (const value of ["", "  ", "A", "AA=", "AQ===", "AA=A", "AB==", "A?CC", "A+_A",
    "data:text/plain,QQ==", "data:;base64,", "data:;base64", "中文", "data:text;base64,QQ==",
    "data:;base64;base64,QQ==", "data:;base64,QQ%3", "data:;base64,QQ%ZZ", "QQ%3D%3D"]) {
    assert.deepEqual(await runTextAction(wasmBytes, 1, value), invalid, value);
  }
  assert.deepEqual(await runTextAction(wasmBytes, 6, "abc"), invalid);
  assert.deepEqual(await runTextAction(wasmBytes, 0, ""), invalid);
  assert.deepEqual(await runTextAction(wasmBytes, 0, "abc", 1, 1), invalid);
  assert.deepEqual(await runTextAction(wasmBytes, 1, "YQ==", 1, 1), invalid);
  assert.deepEqual(await runWasmAction(wasmBytes, { action: 0, inputBytes: Buffer.from([255]) }), invalid);
});

test("Base64URL and data URL encode losslessly with item-specific headers", async () => {
  const { wasmBytes } = loadPluginFromDist("app.uclip.base64");
  const png = Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGPgUXSqBwABmwDv/6NqnAAAAABJRU5ErkJggg==",
    "base64",
  );
  for (const source of [Buffer.from("a"), Buffer.from("ab"), Buffer.from(" 你好 🌍\r\n"), png]) {
    const isImage = source === png;
    const prefix = isImage ? "data:image/png;base64," : "data:text/plain;charset=utf-8;base64,";
    for (const [action, expected] of [
      [3, source.toString("base64url")],
      [4, prefix + source.toString("base64")],
    ]) {
      const result = await runWasmAction(wasmBytes, {
        action, inputBytes: source, width: +isImage, height: +isImage,
      });
      assert.equal(Buffer.from(result.output).toString(), expected);
      const decoded = await runTextAction(wasmBytes, 1, expected);
      assert.deepEqual(Buffer.from(decoded.output), Buffer.concat([Buffer.from([0]), source]));
    }
  }
  for (const action of [1, 2, 5]) {
    assert.deepEqual(await runImageAction(wasmBytes, action, 1, 1, png), {
      ok: false, code: ERR_INVALID_INPUT,
    });
  }
  const escaped = await runTextAction(wasmBytes, 1, "DATA:;BASE64,+%2f%0A8%3d");
  assert.deepEqual([...escaped.output], [0, 0xfb, 0xff]);
});

test("decode as text overrides file hints, preserves whitespace and rejects binary data", async () => {
  const { wasmBytes } = loadPluginFromDist("app.uclip.base64");
  const source = Buffer.from("%PDF-1.7\t\r\n 你好 🌍\n");
  const url = "data:APPLICATION/OCTET-STREAM;name=report.pdf;BASE64," +
    encodeURIComponent(source.toString("base64"));
  assert.equal((await runTextAction(wasmBytes, 1, url)).output[0], 1);
  for (const text of [url, source.toString("base64url"), source.toString("base64")]) {
    const result = await runTextAction(wasmBytes, 5, text);
    assert.deepEqual(Buffer.from(result.output), source);
  }
  for (const bytes of [Buffer.from([255]), Buffer.from("a\0b"), Buffer.from("\x1b[31m"), Buffer.from("\u0081")]) {
    const encoded = bytes.toString("base64");
    assert.deepEqual(await runTextAction(wasmBytes, 5, encoded), { ok: false, code: ERR_INVALID_INPUT });
    const file = await runTextAction(wasmBytes, 2, encoded);
    assert.deepEqual(Buffer.from(file.output), Buffer.concat([Buffer.from([1]), bytes]));
  }
});

test("Base64 round-trips 16 MiB and rejects oversized raw and encoded inputs", async () => {
  const { wasmBytes } = loadPluginFromDist("app.uclip.base64");
  const rawLimit = 16 * 1024 * 1024;
  const textLimit = 22 * 1024 * 1024;
  const source = Buffer.alloc(rawLimit, "x");
  const tooLarge = { ok: false, code: ERR_LIMIT_EXCEEDED };
  for (const action of [0, 3, 4]) {
    const result = await runWasmAction(wasmBytes, { action, inputBytes: source });
    const prefix = action === 4 ? "data:text/plain;charset=utf-8;base64," : "";
    const encoded = prefix + source.toString(action === 3 ? "base64url" : "base64");
    assert.ok(Buffer.from(result.output).equals(Buffer.from(encoded)));
    const decoded = await runWasmAction(wasmBytes, { action: 5, inputBytes: result.output });
    assert.ok(Buffer.from(decoded.output).equals(source));
    assert.deepEqual(await runTextAction(wasmBytes, action, "x".repeat(rawLimit + 1)), tooLarge);
  }
  const body = source.toString("base64");
  const folded = body.slice(0, 4) + " ".repeat(textLimit - body.length) + body.slice(4);
  const file = await runTextAction(wasmBytes, 2, folded);
  assert.equal(file.output[0], 1);
  assert.ok(Buffer.from(file.output.subarray(1)).equals(source));
  assert.deepEqual(await runTextAction(wasmBytes, 1, folded + " "), tooLarge);
  // The padded encoded lengths of 16 MiB and 16 MiB + 1 coincide.
  const oversized = Buffer.alloc(rawLimit + 1, "x").toString("base64");
  for (const action of [1, 2, 5]) {
    assert.deepEqual(await runTextAction(wasmBytes, action, oversized), tooLarge);
  }
});

test("copy-file uses the file flag and preserves all text and PNG bytes", async () => {
  const { pkg, wasmBytes } = loadPluginFromDist("app.uclip.copy-file");
  assert.equal(pkg.manifest.actions[0].input, "item");
  const png = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGPgUXSqBwABmwDv/6NqnAAAAABJRU5ErkJggg==", "base64");
  for (const data of [Buffer.from(" 保持原文\t✓\r\n"), png]) {
    const size = data === png ? 1 : 0;
    const actual = await runWasmAction(wasmBytes, {action: 0, inputBytes: data, width: size, height: size});
    assert.deepEqual(Buffer.from(actual.output), Buffer.concat([Buffer.of(1), data]));
  }
  assert.equal((await runTextAction(wasmBytes, 1, "hi")).code, ERR_INVALID_INPUT);
  assert.equal((await runImageAction(wasmBytes, 0, 2, 1, png)).code, ERR_INVALID_INPUT);
  assert.equal((await runTextAction(wasmBytes, 0, "a".repeat(22 * 1024 * 1024))).code, ERR_LIMIT_EXCEEDED);
});

function textTool(name) {
  const { pkg, wasmBytes } = loadPluginFromDist(`app.uclip.${name}`);
  assert.ok(pkg.manifest.actions.every(a => a.input === "text" && a.output === "text"));
  return async (action, text) => {
    const index = pkg.manifest.actions.findIndex(a => a.id === action);
    assert.ok(index >= 0);
    const result = await runTextAction(wasmBytes, index, text);
    return result.ok ? new TextDecoder("utf-8", {fatal:true}).decode(result.output) : result.code;
  };
}

test("cleanup respects paragraphs, whitespace, emoji and first-occurrence order", async () => {
  const run = textTool("text-cleanup");
  assert.equal(await run("join-lines", " 中文\n段落。\r\n\r\n\r\nA line\nwrapped\n- List\n- Item"), "中文段落。\n\nA line wrapped\n- List\n- Item");
  assert.equal(await run("trim-lines", " foo \r\n　中　\n"), "foo\r\n中\n");
  assert.equal(await run("remove-empty", "\nfoo\r\n \t\n bar"), "foo\r\n bar");
  assert.equal(await run("deduplicate", "乙\r\n甲\n乙\n丙"), "乙\r\n甲\n丙");
  assert.equal(await run("compact-spaces", "a   b\t   c　 d"), "a b\t c d");
  assert.equal(await run("remove-invisible", "\ufeffa\u200bb\u00ad👨‍👧"), "ab👨‍👧");
  assert.equal(await run("remove-empty", "   \n\t"), ERR_INVALID_INPUT);
  assert.equal(await run("trim-lines", "a\0b"), ERR_INVALID_INPUT);
  assert.equal(await run("join-lines", "a".repeat(4 * 1024 * 1024 + 1)), ERR_LIMIT_EXCEEDED);
});

test("table conversion supports quoted rows, Markdown pipes, Unicode and precision", async () => {
  const run = textTool("table");
  const tsv = '姓名\t编号\t备注\r\n李四\t001\t"a|b, ""c""\nd"';
  const csv = '姓名,编号,备注\r\n李四,001,"a|b, ""c""\nd"';
  assert.equal(await run("to-csv", tsv), csv);
  assert.equal(await run("to-tsv", csv), tsv);
  assert.equal(await run("to-tsv", '"a\tb",c\n1,2'), '"a\tb"\tc\r\n1\t2');
  assert.equal(await run("to-csv", '"multi\nline",c\n1,2'), '"multi\nline",c\r\n1,2');
  assert.equal(await run("to-tsv", '[{"k:k":"1:2"}]'), "k:k\r\n1:2");
  assert.equal(await run("to-tsv", '[{"x":1,"x":2}]'), ERR_INVALID_INPUT);
  assert.equal(await run("to-tsv", "[1,2]"), ERR_INVALID_INPUT);
  const markdown = await run("to-markdown", tsv);
  assert.equal(markdown, '| 姓名 | 编号 | 备注 |\n| --- | --- | --- |\n| 李四 | 001 | a\\|b, "c"<br>d |');
  assert.equal(await run("to-tsv", markdown), tsv);
  assert.equal(await run("to-tsv", "a | b\n:--- | ---:\n1 | 2"), "a\tb\r\n1\t2");
  assert.equal(await run("to-tsv", "[name],id\nAlice,1"), "[name]\tid\r\nAlice\t1");
  const data = await run("to-json", tsv);
  assert.deepEqual(JSON.parse(data), [{姓名:"李四",编号:"001",备注:'a|b, "c"\nd'}]);
  assert.equal(await run("to-tsv", data), tsv);
  assert.equal(await run("to-tsv", '[{"z":12345678901234567890,"a":true},{"a":null,"z":"02"}]'), "z\ta\r\n12345678901234567890\ttrue\r\n02\t");
  for (const malformed of ['a,b\n1', 'x,y\n"oops,1', 'a,a\n1,2', 'hello', '[{"z":1},{"x":2}]', '[{"x":[1]}]']) {
    assert.equal(await run("to-json", malformed), ERR_INVALID_INPUT, malformed);
  }
  assert.equal(await run("to-tsv", "x,y\n".repeat(25001)), ERR_LIMIT_EXCEEDED);
  assert.equal(await run("to-tsv", "a".repeat(1024 * 1024 + 1)), ERR_LIMIT_EXCEEDED);
});

test("text tools reject binary, images and unregistered actions", async () => {
  for (const id of ["app.uclip.text-cleanup","app.uclip.table"]) {
    const {wasmBytes} = loadPluginFromDist(id);
    assert.equal((await runWasmAction(wasmBytes, {action:0, inputBytes:Buffer.of(255)})).code, ERR_INVALID_INPUT);
    assert.equal((await runImageAction(wasmBytes, 0, 1, 1, Buffer.of(65))).code, ERR_INVALID_INPUT);
    assert.equal((await runTextAction(wasmBytes, 100, "a,b\n1,2")).code, ERR_INVALID_INPUT);
  }
});

test("JSON preserves keys, string whitespace and large numbers; validation is bounded", async () => {
  const run = textTool("json");
  const raw = '{"z":1.2300e-10,"x":" a, b ","x":[true,{},[]],"a":12345678901234567890123}';
  const pretty = await run("format", raw);
  assert.ok(pretty.includes('\n  "x": [\n    true,\n    {},\n    []\n  ]'));
  assert.equal(await run("minify", pretty), raw);
  const s = '中文\n"\\\t🙂';
  assert.equal(await run("escape", s), JSON.stringify(s));
  assert.equal(await run("unescape", JSON.stringify(s)), s);
  assert.equal(await run("unescape", "[]"), ERR_INVALID_INPUT);
  assert.equal(await run("format", "{]"), ERR_INVALID_INPUT);
  assert.equal(await run("validate", "null"), "JSON ✓");
  assert.match(await run("validate", '{"broken":}'), /^JSON ✗/);
  assert.equal(await run("format", "[".repeat(97)), ERR_LIMIT_EXCEEDED);
});

test("timestamps use explicit time zones, detect long milliseconds and reject invalid dates", async () => {
  const run = textTool("timestamp");
  assert.equal(await run("beijing", "0"), "1970-01-01 08:00:00.000 +08:00");
  assert.equal(await run("utc", "1704067200123"), "2024-01-01T00:00:00.123Z");
  assert.equal(await run("from-millis", "-1"), "1970-01-01 07:59:59.999 +08:00");
  assert.equal(await run("seconds", "1970-01-01 08:00:00\n1970-01-01T01:00:01+01:00"), "0\n1");
  assert.equal(await run("millis", "1970-01-01 07:59:59.999 +08:00"), "-1");
  assert.equal(await run("utc", "2023-02-29"), ERR_INVALID_INPUT);
  assert.equal(await run("seconds", "2000-01-01\ninvalid"), ERR_INVALID_INPUT);
  assert.equal(await run("utc", "9223372036854775807"), ERR_INVALID_INPUT);
});

test("case conversion handles acronyms, mixed separators and empty lines", async () => {
  const run = textTool("naming");
  assert.equal(await run("camel", "user_name\r\n\r\nHTTPResponseCode"), "userName\r\n\r\nhttpResponseCode");
  assert.equal(await run("pascal", "hello-world"), "HelloWorld");
  assert.equal(await run("snake", "getAPIKey"), "get_api_key");
  assert.equal(await run("kebab", " hello  World "), "hello-world");
  assert.equal(await run("constant", "userId"), "USER_ID");
  assert.equal(await run("camel", "---"), ERR_INVALID_INPUT);
});

test("URL operations preserve unknown and repeated parameters, fragments and surrounding text", async () => {
  const run = textTool("url");
  const input = "链接：https://host/a(b)?%75tm_source=1&id=1&id=2&from=app#x。 (HTTP://B/?fbclid=1)";
  assert.equal(await run("clean", input), "链接：https://host/a(b)?id=1&id=2&from=app#x。 (HTTP://B/)");
  assert.equal(await run("extract", input), "https://host/a(b)?%75tm_source=1&id=1&id=2&from=app#x\nHTTP://B/?fbclid=1");
  assert.deepEqual(JSON.parse(await run("query", "https://h/?q=a+b&q=%2B&blank#no")), [["q","a b"],["q","+"],["blank",""]]);
  assert.equal(await run("encode", "中 +/?"), "%E4%B8%AD%20%2B%2F%3F");
  assert.equal(await run("decode", "%E4%B8%AD+%2F"), "中+/");
  for (const bad of ["%", "%GG", "%ff", "%00"]) assert.equal(await run("decode", bad), ERR_INVALID_INPUT);
  assert.equal(await run("extract", "no link"), ERR_INVALID_INPUT);
});

test("extraction retains source order and checks IP syntax", async () => {
  const run = textTool("extract");
  assert.equal(await run("emails", "邮箱：a+b@test.org. c@x.cn"), "a+b@test.org\nc@x.cn");
  assert.equal(await run("phones", "手机13812345678；98765432109876 189-1234-5678"), "13812345678\n189-1234-5678");
  assert.equal(await run("ips", "127.0.0.1:8080 300.256.2.2 [::1]:443 2001:db8::1"), "127.0.0.1\n::1\n2001:db8::1");
  assert.equal(await run("numbers", "abc-0.8e-3，005 +20"), "-0.8e-3\n005\n+20");
  assert.equal(await run("links", "访问：https://a.test/x。"), "https://a.test/x");
  assert.equal(await run("emails", "none"), ERR_INVALID_INPUT);
});

test("redaction uses the preview ABI and masks common credential and contact formats", async () => {
  const { pkg, wasmBytes } = loadPluginFromDist("app.uclip.redact");
  assert.equal(pkg.manifest.apiVersion, 1);
  const source = '邮箱:a+b@example.org 手机13812345678 11010119900307123X\nAuthorization: Bearer abc.def\npassword="two words" token=x&keep=ok\nsk-sampletoken123';
  const output = await runTextAction(wasmBytes, 0, source);
  assert.equal(new TextDecoder().decode(output.output), '邮箱:[EMAIL] 手机[PHONE] [ID]\nAuthorization: [REDACTED]\npassword=[REDACTED] token=[REDACTED]&keep=ok\n[REDACTED]');
  assert.equal((await runTextAction(wasmBytes, 0, "a".repeat(65537))).code, ERR_LIMIT_EXCEEDED);
  assert.equal((await runTextAction(wasmBytes, 1, source)).code, ERR_INVALID_INPUT);
});

test("image-only tools emit pasteable PNG, JPEG and PDF with valid cross-reference offsets", async () => {
  const { pkg, wasmBytes } = loadPluginFromDist("app.uclip.image");
  const bad = structuredClone(pkg);
  bad.manifest.actions[0].output = "text";
  assert.throws(() => validatePackageObject(bad));
  assert.equal((await runTextAction(wasmBytes, 0, "no image")).code, ERR_INVALID_INPUT);
  const png = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGPgUXSqBwABmwDv/6NqnAAAAABJRU5ErkJggg==", "base64");
  for (const action of [0,1,2,3]) {
    const result = await runImageAction(wasmBytes, action, 1, 1, png);
    assert.equal(result.ok, true, String(result.code));
    assert.equal(result.output[0], 1);
    const data = Buffer.from(result.output.subarray(1));
    if (action === 1) assert.ok(data.subarray(0,8).equals(png.subarray(0,8)));
    else if (action === 3) {
      const pdf = data.toString("latin1");
      assert.ok(pdf.startsWith("%PDF-1.4"));
      const xref = Number(pdf.match(/startxref\n(\d+)\n/)[1]);
      assert.ok(pdf.slice(xref).startsWith("xref\n0 6\n"));
      const offsets = Array.from(pdf.matchAll(/^(\d{10}) 00000 n /gm));
      assert.equal(offsets.length, 5);
      offsets.forEach((m,i) => assert.ok(pdf.slice(Number(m[1])).startsWith(String(i+1)+" 0 obj")));
    } else {
      assert.equal(data.readUInt16BE(0), 0xffd8);
      assert.equal(data.readUInt16BE(data.length-2), 0xffd9);
    }
  }
});

test("dense inputs retain every match and mask overlapping values", async () => {
  const extract = textTool("extract");
  assert.equal(await extract("numbers", "1 ".repeat(65536)), "1\n".repeat(65536).trim());
  assert.equal(await extract("numbers", "负数-15.2, 3e-4, 9e+"), "-15.2\n3e-4\n9");
  assert.equal(await extract("emails", "中文user.name@sub.example.org，a+b@test.cn"), "user.name@sub.example.org\na+b@test.cn");
  const { wasmBytes } = loadPluginFromDist("app.uclip.redact");
  const source = "OPENAI_API_KEY=dummy123\n13812345678@example.net";
  const masked = await runTextAction(wasmBytes, 0, source);
  assert.equal(new TextDecoder().decode(masked.output), "OPENAI_API_KEY=[REDACTED]\n[EMAIL]");
});

test("lists round-trip quoted delimiters, apostrophes, Unicode and empty values", async () => {
  const run = textTool("list");
  const json = JSON.stringify(["001","a,b","O'Brien","你好","", " x ", "a\nb", '"', "001"]);
  for (const target of ["csv","quoted"]) {
    assert.equal(await run("json", await run(target, json)),json);
  }
  assert.equal(await run("lines", "'ab', 'it''s', \"x,y\""), "ab\nit's\nx,y");
  assert.equal(await run("csv", "001\r\nabc\n001\n"),"001,abc,001");
  assert.equal(await run("quoted", "[true,null,12345678901234567890]"),"'true', 'null', '12345678901234567890'");
  for (const s of ['"unfinished', '"a"b', "[{}]"]) assert.equal(await run("json",s),ERR_INVALID_INPUT);
  assert.equal(await run("lines",",".repeat(50000)), ERR_LIMIT_EXCEEDED);
});

test("path conversion preserves UNC roots, trailing separators and non-ASCII paths", async () => {
  const run = textTool("path");
  const win = "C:\\User A\\文档\\\r\n\nD:\\";
  assert.equal(await run("wsl",win),"/mnt/c/User A/文档/\r\n\n/mnt/d/");
  assert.equal(await run("windows",await run("wsl",win)),win);
  assert.equal(await run("linux","\\\\server\\a\\b"),"//server/a/b");
  assert.equal(await run("windows","/mnt/data/abc"),"\\mnt\\data\\abc");
  assert.equal(await run("linux","目录\\a"),"目录/a");
  assert.equal(await run("wsl","C:relative"),ERR_INVALID_INPUT);
  assert.equal(await run("windows","https://example.org"),ERR_INVALID_INPUT);
});

test("base conversion is exact for signed 128-bit magnitudes and explicit bases", async () => {
  const run = textTool("radix");
  assert.equal(await run("binary","-0xF\n08\n0o7"),"-0b1111\n0b1000\n0b111");
  assert.equal(await run("decimal","0b1111\n-0"),"15\n0");
  assert.equal(await run("octal","0xff"),"0o377");
  assert.equal(await run("hex",String(2n**128n-1n)),"0x"+"F".repeat(32));
  assert.equal(await run("hex",String(2n**128n)),ERR_LIMIT_EXCEEDED);
  assert.equal(await run("from-hex","0BEE"),"3054");
  assert.equal(await run("from-octal","010"),"8");
  assert.equal(await run("from-binary","101"),"5");
  for (const s of ["--1","0x+2","0b2","01.7","12\n0xXX"]) assert.equal(await run("decimal",s),ERR_INVALID_INPUT);
});

test("hashes include the exact UTF-8 bytes and CRC32 uses eight lowercase digits", async () => {
  const run = textTool("hash");
  for(const algo of ["sha256","sha512","sha1","md5"]){
    for(const raw of ["abc"," 你好\r\n🙂\n"]){
      assert.equal(await run(algo,raw), crypto.createHash(algo).update(raw).digest("hex"));
    }
  }
  assert.equal(await run("crc32","123456789"),"cbf43926");
  assert.equal(await run("crc32","test"),"d87f7e0c");
  assert.equal(await run("sha256","a".repeat(1024*1024+1)), ERR_LIMIT_EXCEEDED);
});

test("JWT local preview labels unverified claims and never echoes the signature", async () => {
  const {pkg,wasmBytes} = loadPluginFromDist("app.uclip.jwt");
  assert.equal(pkg.manifest.apiVersion,1);
  const encode = value => Buffer.from(JSON.stringify(value)).toString("base64url");
  const run = text=>runTextAction(wasmBytes,0,text);
  const header=encode({alg:"HS256"});
  const claims=encode({exp:1704067200,iat:0.5,name:"中文"});
  const sig=encode("private");
  const token=[header,claims,sig].join(".");
  const result=new TextDecoder().decode((await run("Bearer "+token)).output);
  assert.match(result,/签名未验证.*NOT verified\nexp: 2024-01-01T00:00:00Z\niat: 1970-01-01T00:00:00.500Z/);
  assert.match(result,/Header[\s\S]*HS256[\s\S]*Payload[\s\S]*中文/);
  assert.ok(!result.includes(sig));
  assert.match(new TextDecoder().decode((await run(encode({alg:"none"})+"."+encode({})+".")).output),/Not provided/);
  for(const text of [token+".","x.y.z",header+"."+claims+".",header+"."+encode([])+"."+sig,token+"!"])
    assert.equal((await run(text)).code,ERR_INVALID_INPUT);
});

test("color conversion preserves transparency, hue wrap and CSS numeric formats", async () => {
  const run=textTool("color");
  assert.equal(await run("rgb","#F008\n#fff"),"rgba(255, 0, 0, 0.533)\nrgb(255, 255, 255)");
  assert.equal(await run("hex","hsl(-120deg 100% 50% / 50%)"),"#0000FF80");
  assert.equal(await run("hex","rgb(100%, 0%, 50%)"),"#FF0080");
  assert.equal(await run("hsl","rgb(0,255,0)"),"hsl(120, 100%, 50%)");
  for(const c of ["#010101","#12345678","#FF00DD","#00FF0000","#000000"])
    assert.equal(await run("hex",await run("hsl",c)),c);
  for (const c of ["#12","rgb(0,1,256)","hsl(0 1 2)","rgba(0,0,0,NaN)","rgb(1 2 3 1)"])
    assert.equal(await run("hex",c),ERR_INVALID_INPUT);
});

test("Unicode tools decode exactly one layer and reject invalid Unicode and UTF-8", async () => {
  const run=textTool("unicode");
  const text="\\u00E9\\文🙂 '\"<>&\n";
  for(const [enc,dec] of [["escape","unescape"],["html-encode","html-decode"],["utf8-hex","from-hex"]]){
    assert.equal(await run(dec,await run(enc,text)),text);
  }
  assert.equal(await run("escape","🙂"),"\\uD83D\\uDE42");
  assert.equal(await run("html-decode","&copy; &#x1F642; &amp;lt;"),"© 🙂 &lt;");
  assert.equal(await run("utf8-hex","中"),"E4 B8 AD");
  assert.equal(await run("from-hex","e4b8ad"),"中");
  for(const s of ["\\uD800","\\uDFFF","\\u0000","\\u1x11"]) assert.equal(await run("unescape",s),ERR_INVALID_INPUT);
  for(const s of ["EF","0","GG","00","F 0"]) assert.equal(await run("from-hex",s),ERR_INVALID_INPUT);
});

test("SQL whitespace formatting retains literals, comments and placeholders; IN lists quote every value",async()=>{
  const run=textTool("sql");
  const formatted=await run("format","select name, 'x  y' from t where id = ? and text = 'O''Brien' -- note\norder by name;");
  assert.ok(formatted.includes("\n"));
  for(const token of ["'x  y'", "'O''Brien'", "-- note", "?"]) assert.ok(formatted.includes(token),formatted);
  assert.equal(await run("in-list"," 001 \r\n\nO'Brien\n中\n001"), "IN ('001', 'O''Brien', '中', '001')");
  assert.equal(await run("in-list","a\\'b"),ERR_INVALID_INPUT);
  assert.equal(await run("in-list"," \n "),ERR_INVALID_INPUT);
  assert.equal(await run("format","(".repeat(257)),ERR_LIMIT_EXCEEDED);
});

test("configuration formats preserve nested structure and reject lossy conversions",async()=>{
  const run=textTool("config");
  const sample={name:"中文🙂",server:{port:8080,ids:["001","002"],active:true,ratio:1.5}};
  const json=JSON.stringify(sample);
  const yaml=await run("yaml",json);
  assert.match(yaml,/server:/);
  const toml=await run("toml",yaml);
  assert.match(toml,/\[server\]/);
  assert.deepEqual(JSON.parse(await run("json",toml)),sample);
  assert.deepEqual(JSON.parse(await run("json",await run("yaml",toml))),sample);
  assert.deepEqual(JSON.parse(await run("json",await run("toml",json))),sample);
  assert.equal(JSON.parse(await run("json","when = 2025-02-03")).when,"2025-02-03");
  assert.deepEqual(JSON.parse(await run("json","[1,2]")),[1,2]);
  for (const s of ['{"a":null}',"[1,2]","x: [1, null]","a: 1\na: 2",'{"a":1,"a":2}',"1: x","broken","x: .inf"]) {
    assert.equal(await run("toml",s),ERR_INVALID_INPUT,s);
  }
  assert.equal(await run("json",'{"id":12345678901234567890123}'),ERR_INVALID_INPUT);
  assert.match(await run("json",'{"id":18446744073709551615}'),/18446744073709551615/);
  assert.match(await run("yaml",'{"name":"\\uD83D\\uDE42"}'),/🙂/u);
  assert.equal(await run("json","[".repeat(50)+"1"+"]".repeat(50)),ERR_LIMIT_EXCEEDED);
});

test("HSL remains finite for near-black and near-white fractional colors",async()=>{
  const run=textTool("color");
  for (const [rgb,hex] of [["rgb(1e-30,0,0)", "#000000"], ["rgb(255,254.99999999999997,255)", "#FFFFFF"]]){
    assert.equal(await run("hex",await run("hsl",rgb)),hex);
  }
});

test("configuration parser limits expanded YAML aliases before allocating the entire tree",async()=>{
  const run=textTool("config");
  assert.deepEqual(JSON.parse(await run("json","base: &v [on, true, null, -2]\ncopy: *v")).copy,["on",true,null,-2]);
  const large="base: &v "+"a".repeat(8192)+"\ncopy: ["+"*v,".repeat(1500)+"]";
  assert.equal(await run("json",large),ERR_LIMIT_EXCEEDED);
  for(const invalid of ["k: x\nk: y","name: !custom value","v: &recursive [*recursive]", "x: y\n---\na: b"])
    assert.equal(await run("json",invalid),ERR_INVALID_INPUT);
});

test("JWT NumericDate does not lose milliseconds to floating point rounding", async () => {
  const { wasmBytes } = loadPluginFromDist("app.uclip.jwt");
  const encode = (s) => Buffer.from(s).toString("base64url");
  const claims = '{"exp":1.001,"iat":1003e-3,"nbf":-0.0001}';
  const result = await runTextAction(
    wasmBytes,
    0,
    encode('{"alg":"none"}') + "." + encode(claims) + ".",
  );
  const preview = new TextDecoder().decode(result.output);
  assert.ok(preview.includes("exp: 1970-01-01T00:00:01.001Z"), preview);
  assert.ok(preview.includes("iat: 1970-01-01T00:00:01.003Z"), preview);
  assert.ok(preview.includes("nbf: 1969-12-31T23:59:59.999Z"), preview);
});

test("JWT refuses duplicate keys in headers, claims and nested objects", async () => {
  const { wasmBytes } = loadPluginFromDist("app.uclip.jwt");
  const enc = (s) => Buffer.from(s).toString("base64url");
  const header = '{"alg":"HS256"}';
  for (const [h, p] of [
    ['{"alg":"none","alg":"HS256"}', "{}"],
    [header, '{"sub":"admin","sub":"guest"}'],
    [header, '{"exp":99,"\\u0065xp":0}'],
    [header, '{"nested":[{"role":"admin","role":"guest"}]}'],
  ])
    assert.equal(
      (await runTextAction(wasmBytes, 0, enc(h) + "." + enc(p) + ".c2ln")).code,
      ERR_INVALID_INPUT,
    );
});

test("SQL formatting cannot change dollar-quoted literal contents", async () => {
  const run = textTool("sql");
  for (const literal of ["$$from where$$", "$note$select 'a' from a;  -- demo\n$note$"]) {
    const result = await run("format", "select " + literal + " as label from test;");
    assert.equal(result, ERR_INVALID_INPUT);
  }
  const regular = await run("format", "select $1, 'cost $$', '$tag$' from test;");
  assert.ok(regular.includes("$1") && regular.includes("'cost $$'") && regular.includes("'$tag$'"));
});

test("SQL bounds CASE indentation before formatting and caps expanded output", async () => {
  const run = textTool("sql");
  assert.equal(await run("format", "CASE ".repeat(2000) + "1,".repeat(3190)), ERR_LIMIT_EXCEEDED);
  assert.equal(await run("format", "(".repeat(250) + "cAsE ".repeat(7)), ERR_LIMIT_EXCEEDED);
  assert.equal(await run("format", "case ".repeat(220) + "1,".repeat(4000)), ERR_LIMIT_EXCEEDED);
  assert.match(await run("format", "SELECT CASE WHEN id = 1 THEN 2 END FROM t"), /CASE/);
  assert.equal(
    await run("format", "SELECT $$a'b$$, $tag$hello; select 1$tag$ FROM t"),
    ERR_INVALID_INPUT,
  );
});

test("configuration detection preserves YAML block whitespace and rejects unrepresentable JSON numbers", async () => {
  const run = textTool("config");
  const text = "  title: Test\n  body: |+\n    line one\n    line two  \n\n";
  assert.deepEqual(JSON.parse(await run("json", text)), {
    title: "Test",
    body: "line one\nline two  \n\n",
  });
  const json = '{"text":"line\\n"}';
  assert.deepEqual(JSON.parse(await run("json", await run("yaml", json))), JSON.parse(json));
  const quoted = JSON.stringify({ text: 'an escaped "1e-999"', zero: 0, value: 1e-20 });
  assert.deepEqual(JSON.parse(await run("json", quoted)), JSON.parse(quoted));
  for (const s of ['{"id":1e999}', "[1e999]", "  [1e-999]", "  \n "])
    assert.equal(await run("json", s), ERR_INVALID_INPUT, s);
});

test("config preserves exact f64 input and distinguishes a comment from an explicit empty object", async () => {
  const run = textTool("config");
  for (const target of ["json", "yaml", "toml"]) {
    assert.match(await run(target, '{"n":9007199254740991.0}'), /9007199254740991\.0/);
    assert.equal(await run(target, "  # README\n# second comment\n"), ERR_INVALID_INPUT);
  }
  assert.equal(await run("json", "{}"), "{}");
});

test("lists strip the initial BOM and handle unquoted Unicode padding consistently", async () => {
  const run = textTool("list");
  assert.equal(await run("json", "\uFEFF[1, 2]"), '["1","2"]');
  assert.equal(await run("json", "\u3000a\n\u3000b"), '["a","b"]');
  assert.equal(await run("json", '\uFEFF"a,b"\u3000,\u3000"\u3000c\u3000"'), '["a,b","　c　"]');
  assert.equal(await run("json", "a\n\nb"), '["a","","b"]');
});
