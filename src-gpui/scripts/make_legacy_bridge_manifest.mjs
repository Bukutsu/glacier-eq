#!/usr/bin/env node
// Builds the legacy updater feed (latest.json) that hands existing
// 0.20.0 desktop installs over to the GPUI build. Installed Tauri apps
// poll releases/latest/download/latest.json and look up their platform
// by the legacy keys used since v0.20.0:
//   linux-x86_64-appimage   -> the GPUI AppImage (downloaded directly)
//   windows-x86_64-nsis     -> the GPUI NSIS setup .exe
// Signature values are read from the .sig sidecars produced by the
// update signer (base64 minisign boxes, same format as v0.20.0).
// Usage: make_legacy_bridge_manifest.mjs <assets-dir> <version> <tag> <owner/repo> [notes-file]

import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

export const TARGETS = [
  ["linux-x86_64-appimage", /Glacier-EQ-.*-x86_64\.AppImage$/],
  ["windows-x86_64-nsis", /Glacier-EQ-.*-x64-setup\.exe$/],
];

export function buildManifest({ signatures, version, tag, repo, notes, pubDate }) {
  const platforms = {};
  for (const [key, pattern] of TARGETS) {
    const matches = [...signatures.keys()].filter((name) => pattern.test(name));
    if (matches.length !== 1) {
      throw new Error(
        `bridge target ${key}: expected exactly one signed asset matching ${pattern}, found ${matches.length}`,
      );
    }
    const [name] = matches;
    const signature = signatures.get(name)?.trim();
    if (!signature) throw new Error(`bridge target ${key}: signature for ${name} is empty`);
    platforms[key] = {
      signature,
      url: `https://github.com/${repo}/releases/download/${tag}/${encodeURIComponent(name)}`,
    };
  }
  return { version, notes, pub_date: pubDate, platforms };
}

function readSignatures(dir) {
  const files = readdirSync(dir);
  return new Map(
    files
      .filter((name) => name.endsWith(".sig"))
      .map((sig) => [sig.slice(0, -4), join(dir, sig)])
      .filter(([asset]) => files.includes(asset))
      .map(([asset, path]) => [asset, readFileSync(path, "utf8").trim()]),
  );
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const [dir, version, tag, repo, notesFile] = process.argv.slice(2);
  if (!dir || !version || !tag || !repo) {
    console.error(
      "usage: make_legacy_bridge_manifest.mjs <assets-dir> <version> <tag> <owner/repo> [notes-file]",
    );
    process.exit(2);
  }
  const manifest = buildManifest({
    signatures: readSignatures(dir),
    version,
    tag,
    repo,
    notes: notesFile ? readFileSync(notesFile, "utf8").trim() : "",
    pubDate: new Date().toISOString(),
  });
  writeFileSync(join(dir, "latest.json"), `${JSON.stringify(manifest, null, 2)}\n`);
  console.log(`Wrote ${join(dir, "latest.json")} for ${Object.keys(manifest.platforms).join(", ")}`);
}
