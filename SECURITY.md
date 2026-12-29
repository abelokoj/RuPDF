# Security Policy

## Supported Versions

RuPDF is currently in public beta (`0.1.x`). Security fixes are applied to `main` and shipped in the next beta or stable release.

| Version | Supported |
| --- | --- |
| `main` / latest `0.1.x` beta | Yes |
| Older preview/beta tags | No (upgrade to the latest release) |

## Reporting a Vulnerability

**Please do not report security vulnerabilities in public GitHub issues, discussions, or pull requests.**

Instead, report vulnerabilities privately through GitHub Security Advisories:

- **Private advisory URL:** <https://github.com/abelokoj/RuPDF/security/advisories/new>

When submitting a report, please include:

1. A clear description of the vulnerability and its security impact.
2. Steps to reproduce, including a minimal trigger document, command, or API snippet if applicable.
3. The RuPDF version (`rupdf --version`), platform, and binding (CLI, Rust crate, Python, WASM, C/C++, Java, .NET, or desktop viewer).
4. Any suggested mitigation or patch (optional).

## Response Timeline

- **Acknowledgement:** Within 48 hours of receipt.
- **Initial triage & severity assessment:** Within 7 calendar days.
- **Remediation & coordinated disclosure:** Critical and high-severity issues are prioritized for an immediate patch release, with reporter credit in the advisory and release notes unless anonymity is requested.

## Scope

Security issues in scope include:

- **Redaction bypasses:** Confidential text, images, metadata, streams, or attachments surviving redaction when RuPDF reports success.
- **Digital signature verification bypasses:** Forged, tampered, shadowed, or untrusted signatures reported as valid or intact.
- **Parser and renderer denial of service:** Crashes, panics, unbounded memory allocation, or quadratic/exponential CPU exhaustion on untrusted PDF, Office, e-book, EPS, SVG, or image inputs within configured resource limits.
- **MCP server sandbox escapes:** Reading or writing outside allowed directories, including via symlinks or path traversal.
- **FFI and binding memory safety:** Undefined behavior, null-pointer dereferences, or use-after-free across C/C++, C#, Java/JNI, Python, Swift, or WebAssembly boundaries.
- **Release supply-chain integrity:** Issues affecting CI workflows, artifact provenance, or installer packages.
