#!/usr/bin/env node
// Builds the GPUI updater feed (latest-gpui.json) from signed release assets.
// Mirrors the previous desktop manifest script but uses GPUI platform keys.
// Usage: make_gpui_update_manifest.mjs <assets-dir> <version> <tag> <owner/repo> [notes-file]

import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

export const TARGETS = [
  ["linux-x86_64-gpui-appimage", /Glacier-EQ-.*\.AppImage$/],
  ["windows-x86_64-gpui-nsis", /Glacier-EQ-.*-x64-setup\.exe$/],
];

export function buildManifest({ signatures, version, tag, repo, notes, pubDate }) {
  const platforms = {};
  for (const [key, pattern] of TARGETS) {
    const matches = [...signatures.keys()].filter((name) => pattern.test(name));
    if (matches.length !== 1) {
      throw new Error(
        `updater target ${key}: expected exactly one signed asset matching ${pattern}, found ${matches.length}`,
      );
    }
    const [name] = matches;
    const signature = signatures.get(name)?.trim();
    if (!signature) throw new Error(`updater target ${key}: signature for ${name} is empty`);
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
      "usage: make_gpui_update_manifest.mjs <assets-dir> <version> <tag> <owner/repo> [notes-file]",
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
  writeFileSync(join(dir, "latest-gpui.json"), `${JSON.stringify(manifest, null, 2)}\n`);
  console.log(`Wrote ${join(dir, "latest-gpui.json")} for ${Object.keys(manifest.platforms).join(", ")}`);
}
