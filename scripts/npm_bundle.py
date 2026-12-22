"""Produce npm packages from the same executable bytes as the release."""

import argparse
import base64
import tarfile
import zipfile
from pathlib import Path

import package
import ripgrep
from npm_release import packages, publication_tag


def platform(assets, target, system, windows_arm):
    if system == 'win32':
        if target.startswith('aarch64-'):
            return (windows_arm / 'fastctx.exe').read_bytes(), (windows_arm / 'fastctx.exe.sig').read_bytes()
        with zipfile.ZipFile(assets / f'fastctx-{target}.zip') as archive:
            return archive.read('fastctx.exe'), archive.read('fastctx.exe.sig')
    with tarfile.open(assets / f'fastctx-{target}.tar.gz') as archive:
        return archive.extractfile('fastctx').read(), None


def bundle(args):
    stable = publication_tag() == 'latest'
    package.roots(args)
    legal = package.legal_files(args.notices)
    for target, (system, cpu) in package.TARGETS.items():
        binary, signature = platform(args.assets, target, system, args.windows_arm)
        package.verify_machine(binary, target)
        package.verify_embedded_legal(binary, legal)
        ripgrep.verify_embedded(binary, target)
        if system == 'win32':
            trusted = base64.b64decode(signature).decode('utf-8').splitlines()[2]
            if f'version:{package.VERSION}' not in trusted.split('\t'):
                raise ValueError(f'{target} has a service signature for another release')
            if stable:
                # Only stable releases need the old four-file Windows archives.
                legacy = args.assets / f'fastctx-{target}.zip'
                if cpu == 'x64':
                    legacy.rename(legacy.with_suffix('.signed.zip'))
                    legacy.with_suffix('.zip.sig').rename(legacy.with_suffix('.signed.zip.sig'))
                package.archive(legacy, {**legal, 'fastctx.exe': (binary, 0o755)})
        package.native(args.output, system, cpu, legal, binary, signature)
    packages(args.output / 'npm')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--assets', type=Path, required=True)
    parser.add_argument('--windows-arm', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--notices', type=Path, required=True)
    bundle(parser.parse_args())
