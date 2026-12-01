# Code signing and notarization

The Release workflow signs the Windows and macOS packages as soon as the certificates
are available as repository secrets (*Settings → Secrets and variables → Actions*).
Without them it still builds and tests every package, signs macOS ad hoc, and prints a
notice that signing was skipped.

## Windows (`.exe` and `.msi`)

| Secret | Value |
|---|---|
| `WINDOWS_CERT_PFX` | The code-signing certificate (`.pfx`), base64: `base64 -w0 cert.pfx` |
| `WINDOWS_CERT_PASSWORD` | Its password |

The executable is signed before it goes into the MSI, then the MSI is signed; both with
SHA-256 and an RFC 3161 timestamp, and verified with `signtool verify /pa`. An EV or
cloud-HSM certificate (Azure Trusted Signing, SSL.com eSigner, …) needs that vendor's
signing step instead of the `.pfx`.

## macOS (`.app`, `.dmg`, `.tar.gz`)

| Secret | Value |
|---|---|
| `MACOS_CERT_P12` | *Developer ID Application* certificate with its private key (`.p12`), base64 |
| `MACOS_CERT_PASSWORD` | The `.p12` password |
| `APPLE_ID` | Apple ID of the developer account |
| `APPLE_TEAM_ID` | Team ID (10 characters) |
| `APPLE_APP_PASSWORD` | An app-specific password for that Apple ID |

The app is signed with the hardened runtime and a secure timestamp, the `.dmg` is signed
and notarized with `notarytool`, and the tickets are stapled to the `.dmg` and the `.app`
(so the portable `.tar.gz` passes Gatekeeper offline too). `spctl` checks both.

## Checking a release

```
# Windows (PowerShell)
Get-AuthenticodeSignature .\git-herder-*-windows-x86_64.msi
# macOS
spctl --assess --type execute -vv "/Applications/Git Herder.app"
```
