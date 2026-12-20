# Signed in-place upgrade rehearsal (owner-run)

This proves the native app can replace the previous Android app on a real phone
without losing data. It needs the production release key (GitHub secrets), so
it runs from CI artifacts, not from a developer machine.

## 1. Produce the signed APK

1. Tag a release (vX.Y.Z) from main, or rehearse the same steps on a
   release-candidate tag (vX.Y.Z-rc.N).
2. Wait for the Release workflow's "Native Android APK" job. It decodes
   KEYSTORE_BASE64 / KEYSTORE_PASSWORD (alias glacier-eq), runs
   assembleRelease, verifies the signature, package name and ABIs
   (arm64-v8a, armeabi-v7a, x86_64), and uploads the
   glacier-eq-native-apk artifact; the release job then publishes it as a release asset.
3. Download and unzip the artifact on the phone (or via KDE Connect).

## 2. Prepare the old app

1. Open the current Glacier EQ once and let it settle, so
   settings, profiles and the WebView values (draft, trace library, active
   targets) are saved. The transitional build exports those WebView values
   to legacy-webview.json in the app data directory on startup; older builds
   do not, so use a build that includes the legacy export if you want the
   draft/traces carried over.
2. Keep the old APK file somewhere as rollback.

## 3. Install over the old app

Install the signed native APK over com.bukutsu.glaciereq (same signing key,
higher versionCode). Do not uninstall first: uninstalling deletes the data
this rehearsal is checking.

- INSTALL_FAILED_UPDATE_INCOMPATIBLE means the signing key does not match the
  shipping app. Stop; the artifact was not signed with the production key.
- The debug .dev app is a separate application and is not upgraded by this.

## 4. Confirm survival

Open the native app and check:

- Settings: theme, live apply, snap-to-ISO, auto-read and verify-writes match
  the old app.
- Library: profiles from the old app are listed (case-insensitive duplicates
  collapsed, unreadable entries skipped and logged).
- Curves/traces: measurements and user targets from the WebView export are
  present; active targets are visible.
- Draft: if the old app had unfinished edits, the restore prompt/banner
  appears with the migrated draft (do not discard it during the check).
- Diagnostics: a [migration] "Imported ..." line is present exactly once;
  relaunching the app does not import or duplicate anything.

Then connect the EPZ TP35 Pro and run Read -> edit -> Save to DAC -> readback,
plus hold-to-compare, and record Android version/model/firmware in
docs/hardware-matrix.md.

## Rollback

Reinstalling the shipping APK over the native one may be refused because its
versionCode is lower; use adb install -d (downgrade) with the same release
signature if needed. The native app never modifies the legacy files it
imports, but the previous Android app will not understand the native app's storage.
