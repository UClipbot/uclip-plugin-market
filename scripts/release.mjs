import { createPrivateKey, createPublicKey, generateKeyPairSync, sign, verify } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { validateWorkspaceArtifacts } from "./lib/validate-core.mjs";

const here = fileURLToPath(import.meta.url);
const root = dirname(dirname(here));

export function publicKey(privateKey) {
  const key = createPublicKey(privateKey);
  if (key.asymmetricKeyType !== "ed25519") throw new Error("Expected Ed25519");
  const { x } = key.export({ format: "jwk" });
  return Buffer.from(x, "base64url").toString("base64");
}

export function signedIndex(tag, privateKey) {
  if (!/^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(tag) ||
      tag.slice(1).split(".").some(n => !Number.isSafeInteger(Number(n)))) {
    throw new Error("Expected a stable vMAJOR.MINOR.PATCH tag");
  }
  const { indexPath } = validateWorkspaceArtifacts(root);
  const { packages } = JSON.parse(readFileSync(indexPath, "utf8"));
  const payload = JSON.stringify({
    schema: 1,
    tag,
    packages: packages.map(({ manifest, sha256 }) => ({ manifest, sha256 })),
  });
  const bytes = Buffer.from(payload);
  const signature = sign(null, bytes, privateKey);
  if (!verify(null, bytes, createPublicKey(privateKey), signature)) {
    throw new Error("Market signature verification failed");
  }
  const index = JSON.stringify({ payload, signature: signature.toString("base64") }) + "\n";
  if (Buffer.byteLength(index) > 512 * 1024) throw new Error("Release index exceeds 512 KiB");
  return index;
}

if (process.argv[1] && resolve(process.argv[1]) === here) {
  const [action, value] = process.argv.slice(2);
  if (action === "keygen" && value) {
    const { privateKey } = generateKeyPairSync("ed25519");
    writeFileSync(value, privateKey.export({ format: "pem", type: "pkcs8" }), {
      flag: "wx", mode: 0o600,
    });
    console.log("UCLIP_MARKET_PUBLIC_KEY=" + publicKey(privateKey));
  } else if (action === "sign" && value) {
    const pem = process.env.UCLIP_MARKET_SIGNING_KEY;
    if (!pem) throw new Error("Missing UCLIP_MARKET_SIGNING_KEY");
    const key = createPrivateKey(pem);
    if (publicKey(key) !== process.env.UCLIP_MARKET_PUBLIC_KEY) {
      throw new Error("Signing key does not match UCLIP_MARKET_PUBLIC_KEY");
    }
    const index = signedIndex(value, key);
    mkdirSync(join(root, "target"), { recursive: true });
    writeFileSync(join(root, "target", "market-v1.json"), index);
  } else {
    throw new Error("Expected keygen <new-private-key-path> or sign <tag>");
  }
}
