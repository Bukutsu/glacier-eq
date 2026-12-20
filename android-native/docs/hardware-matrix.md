# Hardware matrix (native Android app)

What has actually been verified on real hardware. Anything not listed as
verified is untested - the app is expected to work there, but nobody has
proven it.

Legend: **V** verified, **-** not verified, **n/a** not applicable.

## Verified

| Android | Device | DAC | Operation | Evidence |
|---|---|---|---|---|
| S23 Ultra (One UI) | Galaxy S23 Ultra | EPZ TP35 Pro (3302:43E6) | USB permission prompt, connect | Reported by the owner ("connected!") |

Everything else below is unverified. The app also runs on the
Medium_Phone_API_37.0 emulator (x86_64 with ARM translation) with the
simulated DAC, which exercises the UI but not USB.

## Matrix

DAC families are the ones with controls in the app: Walkplay (TRN Black
Pearl 3302:43E8, EPZ TP35 Pro 3302:43E6), Dawn Pro, JA11, Cayin and Melody.

| Operation | Walkplay | Dawn Pro | JA11 | Cayin | Melody |
|---|---|---|---|---|---|
| Enumeration / identify | - | - | - | - | - |
| Permission grant | - | - | - | - | - |
| Permission deny, then retry | - | - | - | - | - |
| Attach while running | - | - | - | - | - |
| Detach / unplug mid-operation | - | - | - | - | - |
| Read EQ | - | - | - | - | - |
| Write to DAC (verified readback) | - | - | - | - | - |
| Write with verification off | - | - | - | - | - |
| Restart-on-save reconnect | - | - | - | - | - |
| RAM apply / hold to compare | - | - | - | - | - |
| Controls (volume, filters, gain) | - | - | - | - | - |
| Controls-only device (no hardware EQ) | n/a | - | n/a | n/a | n/a |

## Android versions

| Version | API | Status |
|---|---|---|
| Android 17 (emulator) | 37 | UI and simulated DAC verified; no USB hardware |
| Android 15/16 (phone) | 35/36 | Only connect was reported on the S23 Ultra |
| Android 14 | 34 | Not tested |
| Android 13 | 33 | Not tested |
| Android 12 / 12L | 31/32 | Not tested (permission intent uses FLAG_MUTABLE here) |
| Android 8-11 | 26-30 | Not tested (no dynamic color; falls back to Tokyo Night) |

## Reproducing a cell

1. Install the debug APK (assembleDebug), connect the DAC with a data USB cable.
2. Grant the permission prompt, then run the operation from the Device page.
3. Record Android version, phone model, DAC name and firmware, and the
   result. With verification on, a write is only verified when the readback
   matches.
