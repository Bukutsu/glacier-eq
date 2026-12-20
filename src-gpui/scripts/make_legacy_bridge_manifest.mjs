#!/usr/bin/env node
// Builds the legacy updater feed (latest.json) that hands existing
// desktop installs over to the GPUI build. The legacy updater only understands its own
// platform keys and artifact shapes:
//   linux-x86_64   -> <AppImage>.tar.gz containing the GPUI AppImage
//   windows-x86_64 -> the GPUI NSIS setup .exe
// Signatures must be produced with the shared minisign key after the final
// artifact exists (the update signer or minisign).
// Usage: make_legacy_bridge_manifest.mjs <assets-dir> <version> <tag> <owner/repo> [notes-file] [--make-tarball]

import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

export const TARGETS = [
  ["linux-x86_64", /Glacier-EQ-.*\.AppImage\.tar\.gz$/],
  ["windows-x86_64", /Glacier-EQ-.*-x64-setup\.exe$/],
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

export function createAppImageTarball(dir) {
  const appImages = readdirSync(dir).filter((name) => /Glacier-EQ-.*\.AppImage$/.test(name));
  if (appImages.length !== 1) {
    throw new Error(`expected exactly one AppImage to package, found ${appImages.length}`);
  }
  const [appImage] = appImages;
  const tarball = `${appImage}.tar.gz`;
  execFileSync("tar", ["-czf", join(dir, tarball), "-C", dir, appImage]);
  return tarball;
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
  const args = process.argv.slice(2);
  const makeTarball = args.includes("--make-tarball");
  const [dir, version, tag, repo, notesFile] = args.filter(
    (arg) => arg !== "--make-tarball",
  );
  if (!dir || !version || !tag || !repo) {
    console.error(
      "usage: make_legacy_bridge_manifest.mjs <assets-dir> <version> <tag> <owner/repo> [notes-file] [--make-tarball]",
    );
    process.exit(2);
  }
  if (makeTarball) {
    const tarball = createAppImageTarball(dir);
    console.log(`Created ${tarball}; sign it before rerunning without --make-tarball`);
    process.exit(0);
  }
  const tarballName = readdirSync(dir).find((name) =>
    /Glacier-EQ-.*\.AppImage\.tar\.gz$/.test(name),
  );
  if (!tarballName || !existsSync(join(dir, `${tarballName}.sig`))) {
    console.error(
      "missing signed AppImage tarball: run with --make-tarball, sign the tarball, then retry",
    );
    process.exit(1);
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
