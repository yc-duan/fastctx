# Distribution packages

Both `fastctx` and `codex-fastctx` install the same `fastctx` command. Install one root package. Its `launcher.js` resolves the platform package from that installation, checks the version, and starts the executable next to the resolved manifest. Standard streams, signals, exit status and the old updater’s handoff pass through the launcher. Node.js 18 or newer is required to run it. Keep optional dependencies enabled. There is no postinstall script.

The six native packages are `@fastctx/win32-x64`, `@fastctx/win32-arm64`, `@fastctx/darwin-x64`, `@fastctx/darwin-arm64`, `@fastctx/linux-x64` and `@fastctx/linux-arm64`. The roots pin all six to the exact workspace version. npm installs the one matching the operating system and CPU of Node.js.

## Building and verifying

A push to a `ci/` branch builds the platform binaries once and tests those binaries. The workflow assembles GitHub assets and the updater manifest on both channels. **Only a stable version** produces the `npm-packages` artifact. A version tag uses the artifacts from a successful run for the same commit. Publishing a beta never writes to npm.

- `python scripts/package.py --help` covers individual platform archives, root tarballs and the local four-file archive check. `scripts/notices.py` generates the shared license text. The executable must embed the same notices and pinned ripgrep image.
- The stable manifest job runs `scripts/npm_bundle.py` on the signed kernel archives and the Windows ARM64 executable and signature from the installer build. It uses the same executable bytes, includes both Windows service signatures and checks the eight npm tarballs.
- `python scripts/npm_release.py <directory>` checks the assembled tarballs offline. `--check-registry` additionally checks public metadata for all eight names without writing. It rejects a conflicting checksum, a newer latest version or a package that cannot be found.
- `node scripts/check-launcher.cjs <scratch-directory>` exercises the launcher with a local child process.

### Windows archives

The 0.2.4–0.2.6 GitHub updaters accept exactly four flat files. Each stable Windows `.zip` under the original architecture name contains `fastctx.exe`, `LICENSE-APACHE`, `NOTICE` and `THIRD_PARTY_LICENSES.md`. Earlier releases require a manual install because they expect `LICENSE-MIT`. The modern updater reads `latest.json`. For Windows it selects the x64 zip that also contains `fastctx.exe.sig`. Its stable filename ends in `.signed.zip`. Beta releases retain the single signed x64 `.zip`. Keep `SHA256SUMS` beside hand-placed archives on a hub.

## First stable release

Set up [npm trusted publishing](https://docs.npmjs.com/trusted-publishers/) on **each** package for the `yc-duan/fastctx` repository and `release.yml`, with direct publish permission. The registry requires an [existing package](https://docs.npmjs.com/cli/v11/commands/npm-trust/) for that configuration. Check the first-publish deadline in npm’s settings when creating the relationship.

For a name that has never been published, the owner must authorize its first public release separately. Use the exact platform tarball from the successful stable build. Preserve its integrity and version so the subsequent job can recognize it. Do not publish a beta or a placeholder to reserve a version. The stable tag job checks all names before publishing the GitHub release. This check can read public versions and digests, but cannot establish that a private publishing permission is configured.

## Resuming an interrupted release

The GitHub step compares every existing asset against the selected run’s SHA-256 digests. It fills missing assets in a matching draft. A published release with the same assets needs no changes. A mismatch stops the job. Investigate the release and the source run before retrying.

Once GitHub publication succeeds, the npm job verifies the same build’s tarballs and public metadata again. It publishes native packages first, waits for each matching SHA-512 integrity value to appear, then publishes the roots. Registry operations on separate package names are sequential. If a job stops partway through, rerun it with the original artifact. Matching versions already at `latest` are skipped. Replacing a published version or moving a tag backwards is never part of recovery.
