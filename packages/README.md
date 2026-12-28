# Fastctx distribution

`fastctx` and the compatibility name `codex-fastctx` provide the same command. Install one. Node.js 18 or newer runs `launcher.js`, which locates the matching native package, checks its exact version and starts its binary with the terminal and standard streams attached. The launcher preserves exit status, signals and the earlier updater’s handoff. There is no install script.

Each root pins all six optional dependencies. npm picks the one matching the OS and CPU of Node.js. Keep optional dependencies enabled.

| Platform | x64 | ARM64 |
| --- | --- | --- |
| Linux | `@fastctx/linux-x64` | `@fastctx/linux-arm64` |
| macOS | `@fastctx/darwin-x64` | `@fastctx/darwin-arm64` |
| Windows | `@fastctx/win32-x64` | `@fastctx/win32-arm64` |

## Choose a channel before tagging

The workspace version determines the channel. `python scripts/npm_release.py --channel` prints the decision used by both build and release jobs.

| Workspace version | npm tag | GitHub |
| --- | --- | --- |
| `X.Y.Z` | `latest` | Release |
| `X.Y.Z-beta.N` equal to `workspace.metadata.distribution.npm-beta` in `Cargo.toml` | `beta` | Pre-release |
| Any other numbered beta | No npm upload | Pre-release |

Opt in a specific beta by setting its full version. Bumping the package version again leaves later betas out of npm until selected. The tag is also embedded in each package’s `publishConfig`. Check `npm view fastctx dist-tags` and `npm view codex-fastctx dist-tags` before and after a beta. The previous `latest` must stay put. A newly introduced platform may have just a `beta` tag.

## What users see after updating

Edit `gui/src/whats-new/release.json` alongside the version bump. Set `version` to the exact app and workspace version. Set `pages` to `[]` for a quiet release, add a single page for one change or list several in reading order. Each page has an `art` name and both `zh` and `en` copies with `title` and `body`. Backticks mark short commands. Draw the corresponding still with the Film primitives in `gui/src/whats-new/pictures.ts`. Preview it in the browser specimen with `?show=1&conversations&s=home&whats-new`.

Both the GUI and `fastctx ui` bundle the same text at build time. A mismatched edition is ignored. The settings link and automatic presentation both disappear when the list is empty. There is no network fetch. The first launch with no verified previous version establishes a baseline.

## Verify the build

1. A `ci/` branch builds and tests native binaries. The manifest job uses `scripts/npm_bundle.py` to extract the signed release kernels and Windows ARM64 command from the installer build. It checks architectures, embedded notices and ripgrep, Windows signatures, both launchers and their dependencies. It uploads the eight tarballs as `npm-packages` for the selected channel.
2. Download that artifact to an empty directory. Run `python scripts/npm_release.py packages-built` on the same source revision for offline checks. To exercise argument, terminal and exit handling, run `node scripts/check-launcher.cjs SCRATCH_DIR`.
3. Run `python scripts/npm_release.py packages-built --check-registry` to check public versions, tags and SHA-512 integrity before releasing. This read cannot establish private publishing permissions. Confirm the proposed version and channel, and verify that every name exists before creating the Git tag.

### First publication of a platform

[Trusted publishing](https://docs.npmjs.com/trusted-publishers/) needs an [existing package](https://docs.npmjs.com/cli/v11/commands/npm-trust/). For a new name, such as `@fastctx/linux-arm64`, a maintainer with publish rights must separately authorize the first public upload. Use the matching platform tarball from the verified build. Do not rebuild, upload a placeholder or move `latest` for a beta.

For an approved beta, replace `VERSION` with the full version printed by the build. Verify the tarball’s SHA-512 against the selected artifact before publishing.

```sh
npm publish ./packages-built/fastctx-linux-arm64-VERSION.tgz --registry https://registry.npmjs.org --access public --tag beta --ignore-scripts
npm view @fastctx/linux-arm64@VERSION dist.integrity
npm view @fastctx/linux-arm64 dist-tags
```

A successful upload can take several minutes to appear in the public registry. Wait for the version and integrity to match before proceeding. For a new platform, npm may assign both `beta` and `latest` to its first beta and add a temporary `0.0.0-stage` record. Leave that first default in place until the first stable release. Neither launcher nor any platform with a stable release may have a beta at `latest`.

Configure GitHub Actions as a trusted publisher on that package for `yc-duan/fastctx`, workflow `release.yml`, with direct `npm publish` permission. Repeat the registry check. The tag job skips a matching manual upload, so that upload cannot validate the new publisher. Check the [first-use deadline](https://docs.npmjs.com/trusted-publishers/#trusted-publisher-configuration-expiry) and permissions again before the next npm release.

### Reuse a build for npm

Before tagging, push the distribution change to `ci/distribution/RUN_ID`, where `RUN_ID` identifies the original successful build, not another distribution check. This runs one verification job. It does not compile, sign or publish anything.

- To add npm to an already built beta, set only `npm-beta` in `Cargo.toml` to that exact version. The job assembles the eight npm packages from the original `release` and `windows-arm-command` artifacts.
- To recheck a registry or upload fix for an existing npm build, leave the channel unchanged. The job reuses `release` and `npm-packages` byte for byte.

The check rejects changes to the product, version, signing or package contents. Missing or expired inputs stop the check; it never starts a replacement build. Review the verified digests, then tag the successful distribution commit.

## Publish and resume

The `vVERSION` tag reuses the successful `ci/` build of that commit. The GitHub job checks npm names before publishing the GitHub release. It compares existing assets with the selected build, fills missing files in a matching draft and accepts an identical published release. Investigate any mismatch.

The npm job runs only after the GitHub release succeeds. It rechecks the full set, publishes each native package, waits for the expected tag and integrity, then publishes the two roots. If interrupted, rerun the failed job against the original artifact. A different digest, a tag pointing elsewhere for an already published version or a newer release on the target channel stops the operation.

After publication, use a clean npm prefix to install `fastctx@beta` or `fastctx@latest` as appropriate. Verify `fastctx --version` and start `fastctx ui` in a terminal. Repeat separately for the compatibility name. Check the default install still resolves the stable tag after a beta.

## Windows archives

Stable builds include four-file archives for the 0.2.4–0.2.6 GitHub updaters. Each contains `fastctx.exe`, `LICENSE-APACHE`, `NOTICE` and `THIRD_PARTY_LICENSES.md`. Earlier releases expect `LICENSE-MIT` and need a manual upgrade. The modern manifest selects the Windows x64 archive with `fastctx.exe.sig`, named `.signed.zip` on stable releases and `.zip` on beta releases. The ARM64 Windows installer and npm package carry the native ARM64 executable. Keep `SHA256SUMS` with any command archives placed on a hub.
