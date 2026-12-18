import assert from "node:assert/strict";
import { generateKeyPairSync, verify } from "node:crypto";
import { readFileSync } from "node:fs";
import test from "node:test";
import { publicKey, signedIndex } from "../scripts/release.mjs";

test("signed release binds a stable tag and every package without embedding Wasm", () => {
  const pair = generateKeyPairSync("ed25519");
  const raw = signedIndex("v1.2.3", pair.privateKey);
  const { payload, signature } = JSON.parse(raw);
  const sig = Buffer.from(signature, "base64");
  assert.equal(Buffer.from(publicKey(pair.privateKey), "base64").length, 32);
  assert(verify(null, Buffer.from(payload), pair.publicKey, sig));
  assert(!verify(null, Buffer.from(payload.replace("v1.2.3", "v1.2.4")), pair.publicKey, sig));
  const offline = JSON.parse(readFileSync(new URL("../market/index.json", import.meta.url)));
  assert.deepEqual(JSON.parse(payload), {
    tag: "v1.2.3",
    schema: 1,
    packages: offline.packages.map(({ manifest, sha256 }) => ({ manifest, sha256 })),
  });
});

test("release tags and key types are constrained", () => {
  const { privateKey } = generateKeyPairSync("ed25519");
  for (const tag of ["1.0.0", "v01.0.0", "v1.0.0-rc", "../latest", "v1.0.0?"]) {
    assert.throws(() => signedIndex(tag, privateKey), /stable/);
  }
  assert.throws(() => publicKey(generateKeyPairSync("ed448").privateKey), /Ed25519/);
});
