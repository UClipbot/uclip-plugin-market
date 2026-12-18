# UClip Plugin Market

Standalone plugin marketplace repository and launch WebAssembly plugins for [UClip](PROTOCOL.md), strictly implementing UClip Plugin Protocol v1 and v2 (`PROTOCOL.md`).

## Launch Plugins

| Plugin ID | Input | Actions | Description |
| --- | --- | --- | --- |
| `app.uclip.base64` (API v2) | `item` | `encode`, `decode`, `decode-file`, `encode-url`, `encode-data-url`, `decode-text` | Encodes UTF-8 text or a full-color PNG as Base64, unpadded Base64URL or a data URL. Decodes to text, an image or a pasteable file. |
| `app.uclip.clip-item-encode` | `text` | `qr` (`image`) | Encodes selected UTF-8 text (including Chinese, without truncation) into a grayscale QR image with a 4-module quiet zone and 5 px per module. |
| `app.uclip.qr-scanner` | `image` | `scan` (`text`) | Scans a single UTF-8 QR code from an 8-bit grayscale image, returning protocol errors when no QR code (`-3`) or multiple QR codes (`-4`) are detected. |
| `app.uclip.copy-file` (API v2) | `item` | `copy-file` | Copies unmodified text or a full-color PNG as a pasteable file. |
| `app.uclip.text-cleanup` (API v2) | `text` actions | `join-lines`, `trim-lines`, `remove-empty`, `deduplicate`, `compact-spaces`, `remove-invisible` | Cleans wrapped paragraphs or individual lines, up to 4 MiB. |
| `app.uclip.table` (API v2) | `text` actions | `to-tsv`, `to-markdown`, `to-csv`, `to-json` | Converts spreadsheet text, CSV, Markdown and flat JSON object arrays, up to 1 MiB and 50,000 cells. |
| `app.uclip.json` (API v2) | `text` | `format`, `minify`, `escape`, `unescape`, `validate` | Format, minify, validate, quote or unquote JSON without changing numeric literals or key order. Up to 1 MiB. |
| `app.uclip.timestamp` (API v2) | `text` | `beijing`, `utc`, `seconds`, `millis`, `from-millis` | Convert Unix seconds, milliseconds, UTC and Beijing time, one value per line. Dates without offsets use UTC+08:00. |
| `app.uclip.naming` (API v2) | `text` | `camel`, `pascal`, `snake`, `kebab`, `constant` | Convert identifiers line by line to camelCase, PascalCase, snake_case, kebab-case or CONSTANT_CASE. |
| `app.uclip.url` (API v2) | `text` | `clean`, `extract`, `encode`, `decode`, `query` | Strip known tracking keys, extract HTTP(S) links, encode or decode components, and parse ordered query pairs. |
| `app.uclip.extract` (API v2) | `text` | `emails`, `phones`, `ips`, `links`, `numbers` | Extract emails, mainland China mobile numbers, IP addresses, HTTP(S) links or numbers in source order. |
| `app.uclip.redact` (API v1) | `text` | `mask` | Mask common phone numbers, ID numbers, emails and credentials locally. Review the preview for missed details before copying. |
| `app.uclip.image` (API v2) | `image` | `compress`, `half`, `jpeg`, `pdf` | Compress, halve to transparent PNG, convert to JPEG or create a single-page PDF. Copies a file. Up to 4 megapixels. |
| `app.uclip.list` (API v2) | `text` | `lines`, `csv`, `json`, `quoted` | Convert lines, CSV, flat JSON arrays and single-quoted lists. Keep order, duplicates and leading zeros. JSON output uses strings. |
| `app.uclip.path` (API v2) | `text` | `windows`, `linux`, `wsl` | Convert Windows, slash-separated Linux and WSL paths line by line without opening files. Map drive roots to /mnt/c in WSL. |
| `app.uclip.radix` (API v2) | `text` | `binary`, `octal`, `decimal`, `hex`, `from-binary`, `from-octal`, `from-hex` | Convert signed integers in bases 2, 8, 10 and 16 up to a 128-bit magnitude. Use decimal by default or prefix with 0b, 0o or 0x. |
| `app.uclip.hash` (API v2) | `text` | `sha256`, `sha512`, `sha1`, `md5`, `crc32` | Hash exact UTF-8 text locally, including spaces and line endings. Default SHA-256. MD5, SHA-1 and CRC32 are for legacy checksums. |
| `app.uclip.jwt` (API v1) | `text` | `inspect` | Preview JWT header, payload and UTC dates locally. Signatures are not verified. Never use this display to authenticate. |
| `app.uclip.color` (API v2) | `text` | `hex`, `rgb`, `hsl` | Convert HEX, RGB(A) and HSL(A) line by line. Support shorthand hex, percentages, alpha and CSS space-separated forms. |
| `app.uclip.unicode` (API v2) | `text` | `escape`, `unescape`, `html-encode`, `html-decode`, `utf8-hex`, `from-hex` | Escape or decode Unicode, HTML entities and UTF-8 hex bytes, including UTF-16 surrogate pairs for emoji. |
| `app.uclip.sql` (API v2) | `text` | `format`, `in-list` | Format generic SQL up to 16 KiB or turn nonblank lines into a single-quoted IN clause. No database access or execution. |
| `app.uclip.config` (API v2) | `text` | `json`, `yaml`, `toml` | Convert JSON, YAML and TOML configurations up to 64 KiB. Use string keys. Comments are omitted and TOML dates become strings. |

All plugins run offline. UClip provides optional AI processing in the same dialog for supported bundled tools. For JWTs and hashes, AI can explain standard fields or algorithms. These explanations never include the selected text. The redactor sends only a reviewed local preview. For images, AI suggests a preset using dimensions, the presence of transparency and the user's goal. Pixels stay on the device. Plugins have no access to network, models, credentials or selections in other apps. See [host integration](PROTOCOL.md#本地工具与宿主-ai).

## Using the developer tools

Install the desired tools from **Settings → Plugins**. Open the menu on a text record and select a tool. Use the action selector to choose the output format. The local button works offline. For example, the path converter maps `C:\work\file.txt` to `/mnt/c/work/file.txt` in WSL mode. With AI configured, the AI button previews an alternative before copying.

The seven general conversion tools send the full selected text to the configured provider only when you choose AI. Check credentials in configuration files and SQL before sending them. JWT inspection opens a local preview and labels claims as unverified. Hashing uses the exact UTF-8 bytes.

## Project Structure

- `PROTOCOL.md`: UClip plugin protocol v1 and v2 specification.
- `crates/uclip-plugin-sdk/`: Shared Rust SDK implementing the zero-import Wasm ABI (`uclip_alloc`, input/output encoding, error codes).
- `crates/uclip-patterns/` contains reusable HTTP(S), email and mobile number matching for local tools.
- `plugins/base64/`: Base64 codec. The raw limit is 16 MiB for UTF-8, PNG or decoded bytes. Encoded input can occupy up to 22 MiB including whitespace and data URL headers. UClip copies immediately. Use the [copy notification](plugins/base64/DESIGN.md) to preview text or images, copy the original bytes as a file or use **Save As**. The preview alone may be shortened.
- `plugins/clip-item-encode/`: `app.uclip.clip-item-encode` cdylib crate and bilingual `manifest.json`.
- `plugins/qr-scanner/`: `app.uclip.qr-scanner` cdylib crate and bilingual `manifest.json`.
- `scripts/`: Zero-dependency Node.js build and validation scripts.
- `tests/`: End-to-end tests that validate artifacts and instantiate real Wasm modules.
- `dist/*.uclip-plugin`: Packaged plugin artifacts (`{ manifest, sha256, wasm }`).
- `market/index.json`: Offline marketplace index (`{ schema: 1, packages: [...] }`).

## Prerequisites

- Rust toolchain with the `wasm32-unknown-unknown` target installed (`rustup target add wasm32-unknown-unknown`).
- Node.js 22+ (no external npm packages required).

## Commands

Build release Wasm plugins, generate `dist/*.uclip-plugin` and `market/index.json`, and run validation:

```bash
npm run build
```

Validate existing `dist/*.uclip-plugin` packages and `market/index.json` (schema, bilingual manifests, SHA-256 integrity, zero Wasm imports, required exports, `<= 1 MiB` per Wasm module, `<= 4 MiB` index):

```bash
npm run validate
```

Run tests (artifact validation, negative schema/import checks, and real Wasm round-trip + error-path execution):

```bash
npm test
```

Format Rust sources:

```bash
cargo fmt
```

## Adding a plugin

Create a Rust cdylib in `plugins/<name>/` with a `manifest.json` next to its Cargo.toml. Follow [the ABI and limits](PROTOCOL.md) and use the SDK in `crates/uclip-plugin-sdk`. Update Cargo.lock with `cargo check --workspace --target wasm32-unknown-unknown`. The build discovers the cdylibs through Cargo metadata. Run `npm run build && npm test` to check the packages.

The combined catalog requires a desktop build that supports v2 image-only actions. For local testing, import a package with a new ID in UClip under **Settings → Plugin Market**. The bundled catalog reserves its IDs. To refresh the offline catalog of a sibling UClip checkout, copy `market/index.json` to `../uclip/src-tauri/plugin-market/index.json` and rebuild UClip. Increment the plugin version for a bundled update. Installed packages remain pinned until the user accepts the update.

## Publish a signed GitHub release

UClip checks the latest stable release for `market-v1.json`. This small signed index contains the release tag, plugin manifests and Wasm hashes. UClip downloads an individual `.uclip-plugin` asset from that tag when the user chooses to install or update it. The offline `market/index.json` keeps its original format.

### One-time publisher setup

1. Generate a dedicated Ed25519 key pair on a trusted machine with `npm run market:key -- /secure/path/market.pem`. Use a new file outside the checkout. Keep the private PEM backed up and private. The command prints only the public value.
2. Store the PEM contents as the Actions secret `UCLIP_MARKET_SIGNING_KEY` in **UClipbot/uclip-plugin-market** only. Set the Actions variable `UCLIP_MARKET_PUBLIC_KEY` to the printed Base64 value in **both** repositories. Restrict who can push release tags.
3. Build and distribute UClip with that public key. A key rotation requires distributing an updated client. Clients built without the key retain the offline catalog.

### Publish an update

1. Increment each changed plugin's manifest version. Run `npm run build && npm test` and commit the reviewed source, `dist/` and `market/index.json` together on main.
2. When ready to publish, push a fresh stable `vMAJOR.MINOR.PATCH` tag pointing at that commit. The market tag is independent of application and individual plugin versions.
3. The market workflow verifies ancestry, validates and tests the tagged artifacts, checks the signing key against the configured public key, and publishes the index and those exact packages together. Inspect the resulting release and open Plugin Market on a configured client. A normal branch push does not publish anything.
