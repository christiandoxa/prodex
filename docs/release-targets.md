# Release target matrix

The release workflow consumes `scripts/release/release-target-matrix.tsv`. The installer-facing
manifest is rendered from that file and published beside `SHA256SUMS`. Manifest schema 2 records
the Rust implementation and Linux GLIBC floor; installers retain schema 1 parsing for integrity-
checked manifests from historical releases.

| Rust target | Runner | Implementation | Link and execution evidence | Recommendation |
| --- | --- | --- | --- | --- |
| `x86_64-unknown-linux-gnu` | `ubuntu-latest` + cross | Rust | Cross-container final link, GLIBC_2.23 maximum, clean `doctor --runtime --json` smoke | `RUST_RELEASE_SUPPORTED` |
| `aarch64-unknown-linux-gnu` | `ubuntu-latest` + cross | Rust | Cross-container final link, GLIBC_2.23 maximum, QEMU runtime smoke | `RUST_RELEASE_SUPPORTED` |
| `x86_64-apple-darwin` | `macos-26` | Rust | Native release link, x86_64 architecture check, Rosetta smoke | `RUST_RELEASE_SUPPORTED` |
| `aarch64-apple-darwin` | `macos-26` | Rust | Native release link and smoke | `RUST_RELEASE_SUPPORTED` |
| `x86_64-pc-windows-msvc` | `windows-11-arm` | Rust | Reproducible PE metadata, Windows-on-ARM execution smoke, reviewed historical source/artifact checks where applicable | `RUST_RELEASE_SUPPORTED` |
| `aarch64-pc-windows-msvc` | `windows-11-arm` | Rust | Native ARM64 PE architecture and execution smoke | `RUST_RELEASE_SUPPORTED` |

Every target builds from the locked Rust graph. The workflow checks Linux GLIBC symbol versions
and rejects Linux RPATH/RUNPATH entries,
downloads the uploaded Linux executable for a clean-machine smoke, and runs `doctor --runtime
--json` with normal and clean environments. Each architecture also retains its native or emulated
`--version` smoke where the hosted runner supports execution.

The Windows x64 checks for versions 0.171.3 through 0.172.1 and their original source/artifact
identities remain historical release evidence. The release workflow no longer reuses those
workflow-only binaries; newer releases build from their exact source commit.
