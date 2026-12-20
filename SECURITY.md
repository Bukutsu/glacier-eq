# Security policy

Glacier EQ communicates with USB DACs over HID. It makes external network
requests only for the optional online measurement database and, in released
desktop builds that support it, checking for and downloading app updates.

## Reporting a vulnerability

Please report security issues, especially problems involving:

- HID command injection or malformed device responses
- Unsafe parsing of measurement CSV or TXT files
- Clipboard data leaks

Open a draft security advisory on GitHub or email the maintainer directly. Do
not use a public issue for a critical vulnerability.
