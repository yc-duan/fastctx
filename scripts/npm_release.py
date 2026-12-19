"""Publish the verified npm artifact from a stable release's successful build."""

import argparse
import base64
import hashlib
import json
import os
import re
import subprocess
import tarfile
import time
from pathlib import Path
from urllib.error import HTTPError
from urllib.parse import quote
from urllib.request import urlopen

from package import LEGAL, ROOT, TARGETS, VERSION

REGISTRY = 'https://registry.npmjs.org'
ROOTS = ('codex-fastctx', 'fastctx')


def checksum(path):
    with path.open('rb') as file:
        digest = hashlib.file_digest(file, 'sha512').digest()
    return 'sha512-' + base64.b64encode(digest).decode('ascii')


def packages(directory):
    platforms = [f'@fastctx/{system}-{cpu}' for system, cpu in TARGETS.values()]
    expected = {name: VERSION for name in platforms}
    ready = {}
    for name in platforms + list(ROOTS):
        path = directory / f"{name.lstrip('@').replace('/', '-')}-{VERSION}.tgz"
        with tarfile.open(path) as archive:
            metadata = json.load(archive.extractfile('package/package.json'))
            if metadata.get('name') != name or metadata.get('version') != VERSION:
                raise ValueError(f'{path} belongs to another package or version')
            if name in ROOTS:
                if metadata.get('optionalDependencies') != expected or metadata.get('bin') != {'fastctx': 'launcher.js'}:
                    raise ValueError(f'Unexpected launcher configuration for {name}')
                executable = 'package/launcher.js'
            else:
                system, cpu = name.split('/')[1].split('-')
                if metadata.get('os') != [system] or metadata.get('cpu') != [cpu]:
                    raise ValueError(f'Incorrect native package selection for {name}')
                executable = 'package/bin/fastctx.exe' if system == 'win32' else 'package/bin/fastctx'
                if system == 'win32' and not archive.getmember(executable + '.sig').size:
                    raise ValueError(f'{name} has no service signature')
            expected_files = {'package/package.json', executable, *(f'package/licenses/{name}' for name in LEGAL)}
            if name in ROOTS:
                expected_files.add('package/README.md')
                if archive.extractfile(executable).read() != (ROOT / 'packages/launcher.js').read_bytes():
                    raise ValueError(f'{name} contains a different launcher')
            elif system == 'win32':
                expected_files.add(executable + '.sig')
            members = archive.getmembers()
            if (len(members) != len(expected_files) or set(archive.getnames()) != expected_files
                    or not all(member.isfile() and member.size for member in members)):
                raise ValueError(f'{name} has unexpected package contents')
            entry = archive.getmember(executable)
            if not entry.isfile() or not entry.size or not entry.mode & 0o111:
                raise ValueError(f'{name} has no executable {executable}')
        ready[name] = (path, checksum(path))
    if {file.name for file in directory.glob('*.tgz')} != {file.name for file, _ in ready.values()}:
        raise ValueError('Unexpected packages in the npm artifact')
    return ready


def stable(version):
    if not re.fullmatch(r'(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)', version):
        raise ValueError(f'Expected a stable release version, got {version}')
    return tuple(map(int, version.split('.')))


def already_published(name, integrity):
    route = quote(name, safe='@')
    try:
        with urlopen(f'{REGISTRY}/{route}', timeout=30) as response:
            metadata = json.load(response)
    except HTTPError as error:
        if error.code == 404:
            raise ValueError(
                f'{name} has no public registry metadata. Its first version must be published '
                'by its owner before configuring trusted publishing. See packages/README.md.'
            ) from error
        raise
    latest = metadata.get('dist-tags', {}).get('latest')
    if latest and stable(latest) > stable(VERSION):
        raise ValueError(f'{name}@{latest} is already newer than {VERSION}')
    current = metadata['versions'].get(VERSION)
    if current is None:
        return False
    if current['dist']['integrity'] != integrity:
        raise ValueError(f'{name}@{VERSION} is occupied by different bytes')
    if latest != VERSION:
        raise ValueError(f'{name}@{VERSION} is published but latest is {latest}')
    return True


def pending(ready):
    """Check every name before uploading anything, including on a rerun."""
    stable(VERSION)
    return [name for name, (_, digest) in ready.items() if not already_published(name, digest)]


def publish(ready):
    if os.environ.get('GITHUB_REF') != f'refs/tags/v{VERSION}':
        raise ValueError('npm publication requires the matching stable version tag')
    for name in pending(ready):
        path, digest = ready[name]
        subprocess.run(['npm', 'publish', str(path.resolve()), '--registry', REGISTRY,
                        '--access', 'public', '--tag', 'latest', '--ignore-scripts'], check=True)
        # Both root names depend on every native package at this exact version.
        for attempt in range(8):
            if already_published(name, digest):
                break
            time.sleep(2 + attempt)
        else:
            raise RuntimeError(f'{name}@{VERSION} has not become readable. Retry this job.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--publish', action='store_true')
    mode.add_argument('--check-registry', action='store_true', help='Check the stable release against public metadata')
    args = parser.parse_args()
    ready = packages(args.directory)
    if args.check_registry:
        print(f'{len(pending(ready))} packages still need this version')
    if args.publish:
        publish(ready)
    print(f'{"Published" if args.publish else "Verified"} {len(ready)} npm packages for {VERSION}')


if __name__ == '__main__':
    main()
