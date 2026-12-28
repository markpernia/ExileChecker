# ExileChecker v1.3.1 security review

**Recommendation — hold the next release pending investigation.** Defender repeatedly quarantined the Windows ZIP. The cause is unresolved. A false positive is possible. This review does not certify the binary as safe.

## Evidence

- Reviewed tag v1.3.1 at `93f7d47ea99282c04a23a889955faaf8f0930da1`. The app and lockfile match the working tree. Changes from v1.3.0 in the app cover capture lifetime, tray initialization and rune detection.
- Verified the Ed25519 signature over the checksum file against the app's public key. All three GitHub asset digests matched the signed ZIP digest or local checksum and signature files. The standalone EXE matched its signed checksum. The EXE lacks Windows Authenticode signing.
- Defender quarantined the original download, the local release ZIP and a fresh GitHub copy. The detection record reported no execution and no active threat afterward. A custom scan of the standalone EXE produced no new detection. This does not isolate a particular archive member or rule. Defender blocked a fresh independent read of the ZIP.
- Cargo audit 0.23.0 reported zero known vulnerabilities and no warnings across 83 locked dependencies using RustSec revision `9cf119a0fb78a6366f6b65fe71e6a8bdee3d52e8`. All five release signing tests passed.

## Scope and follow-up

- Reviewed foreground game checks, capture, clipboard reads, trade requests, startup registration, updater verification and extraction, package assembly and release permissions. No malicious behavior identified in the paths reviewed. No independent binary reproduction, full dependency source audit or runtime analysis of the flagged archive was performed.
- **Before release** — scan both the final ZIP and extracted contents on a clean Windows runner with current Defender definitions. Fail publication on detection or incomplete scanning. Preserve the digest, results and intelligence version. The current workflow checks signatures and dependencies without a dedicated malware scan.
- **Supply chain** — pin GitHub Actions to reviewed commit hashes instead of mutable v4 tags, including in the signing and publication jobs. Record the exact Rust toolchain. The LLVM-MinGW download already has a checksum check.
- **Clipboard privacy** — inspector.rs accepts recently changed ownerless text while the game is foreground. A known foreign owner is rejected. Test unrelated clipboard changes during the copy window and consider requiring confirmation before online searches for ownerless input.
- **Updates** — the updater checks signed hashes, restricts redirects and bounds archive entries and sizes. These checks protect integrity, not the safety of a signed build. Review Windows publisher signing separately.

## Microsoft submission text

Software developer requesting review of a possible incorrect detection by Microsoft Defender Antivirus on Windows 11 Pro. Detection Trojan:Script/Wacatac.H!ml, security intelligence 1.469.4.0, engine 1.1.26110.12. The official ExileChecker v1.3.1 Windows x64 ZIP is quarantined reproducibly on download or read. A separate local scan of the matching standalone executable did not reproduce the detection. Please analyze the original archive and identify the triggering component if possible.

ExileChecker is an open-source Path of Exile 2 companion overlay. It uses user-triggered game capture and item clipboard parsing, optional market and trade lookups, and an updater that verifies signed checksums before replacing application files. The executable is not Authenticode signed.

- [Original ZIP](https://github.com/markpernia/ExileChecker/releases/download/v1.3.1/ExileChecker-1.3.1-windows-x64.zip)
- [Source](https://github.com/markpernia/ExileChecker/tree/v1.3.1)
- ZIP SHA-256 `7649c2608d58d060af5e44dba7e9b1e228c58bb7f379e1b1c12c868ddcc154ea`
- EXE SHA-256 `40e1b23cfc9c8dea991cfc91377992e1f0c7141333153f9ae2cfd5b5a94f29e3`
