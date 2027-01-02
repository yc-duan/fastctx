"""Publish the verified npm artifact from the matching successful build."""

import argparse
import base64
import hashlib
import json
import re
import subprocess
import tarfile
import time
from pathlib import Path
from urllib.error import HTTPError
from urllib.parse import quote
from urllib.request import urlopen

from package import LEGAL, NPM_BETA, ROOT, TARGETS, VERSION, npm_readme, require_release_tag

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
            expected_tag = 'beta' if '-' in VERSION else 'latest'
            if metadata.get('publishConfig') != {'access': 'public', 'tag': expected_tag} or 'scripts' in metadata:
                raise ValueError(f'{path} has unexpected publication settings')
            if name in ROOTS:
                if archive.extractfile('package/README.md').read() != npm_readme():
                    raise ValueError(f'{name} contains a different README')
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


def release_key(version):
    """Order exactly the release forms we ship, including beta.9 before beta.10."""
    number = r'(0|[1-9][0-9]*)'
    match = re.fullmatch(r'\.'.join([number] * 3) + r'(?:-beta\.' + number + r')?', version)
    if not match:
        raise ValueError(f'Invalid release version: {version}')
    major, minor, patch, beta = match.groups()
    return int(major), int(minor), int(patch), beta is None, int(beta or 0)


def channel():
    release_key(VERSION)
    if '-' not in VERSION:
        return 'latest'
    return 'beta' if VERSION == NPM_BETA else ''


def publication_tag():
    tag = channel()
    if not tag:
        raise ValueError(f'{VERSION} is not selected for npm publication')
    return tag


def public_metadata(name):
    route = quote(name, safe='@')
    try:
        with urlopen(f'{REGISTRY}/{route}', timeout=30) as response:
            return json.load(response)
    except HTTPError as error:
        if error.code == 404:
            raise ValueError(
                f'{name} has no public registry metadata. Its owner must first publish the verified '
                f'{VERSION} tarball with --tag {publication_tag()} and configure trusted publishing. '
                'See packages/README.md.'
            ) from error
        raise


def check(name, integrity, tag):
    """Return whether this artifact is live and the default tag observed with it."""
    metadata = public_metadata(name)
    versions = metadata['versions']
    tags = metadata['dist-tags']
    latest = tags.get('latest')
    established = name in ROOTS or any('-' not in v for v in versions)
    if latest and latest not in versions:
        raise ValueError(f'{name} points to a missing default version: {latest}')
    if latest and '-' in latest:
        # npm also assigns latest to a new native package's first beta.
        # Exclude its staging placeholder and never let a later beta take that tag.
        releases = set(versions) - {'0.0.0-stage'}
        if established or not releases or latest != min(releases, key=release_key):
            raise ValueError(f'{name} has a prerelease at latest: {latest}')
    if tag == 'beta' and not latest and established:
        raise ValueError(f'{name} has no latest tag for stable installs')
    for current_tag in {'latest', tag}:
        value = tags.get(current_tag)
        if value and release_key(value) > release_key(VERSION):
            raise ValueError(f'{name} has a newer {current_tag} version: {value}')
    current = versions.get(VERSION)
    if current is None:
        if tags.get(tag) == VERSION:
            raise ValueError(f'{name} points to a missing {VERSION}')
        return False, latest
    if current['dist']['integrity'] != integrity:
        raise ValueError(f'{name}@{VERSION} is occupied by different bytes')
    if tags.get(tag) != VERSION:
        raise ValueError(f'{name}@{VERSION} is published but {tag} is {tags.get(tag)}')
    return True, latest


def pending(ready):
    """Check every name before uploading anything, including on a rerun."""
    tag = publication_tag()
    todo = {}
    for name, (_, digest) in ready.items():
        present, latest = check(name, digest, tag)
        if not present:
            todo[name] = latest
    return todo


def publish(ready):
    require_release_tag()
    tag = publication_tag()
    # Check the newest platform grant on the first upload. No launcher
    # should reference a package that has not become visible.
    todo = pending(ready)
    for name in sorted(todo, key=lambda name: (name in ROOTS, name != '@fastctx/linux-arm64')):
        latest = todo[name]
        path, digest = ready[name]
        subprocess.run(['npm', 'publish', str(path.resolve()), '--registry', REGISTRY,
                        '--access', 'public', '--tag', tag, '--ignore-scripts'], check=True)
        # npm can accept an upload minutes before the public registry serves it.
        # Retry only the read before either launcher can depend on this version.
        for attempt in range(48):
            if attempt:
                time.sleep(min(2 * attempt, 15))
            visible, after = check(name, digest, tag)
            if tag == 'beta' and latest != after:
                raise RuntimeError(f'{name}: latest changed from {latest} to {after} during beta publication')
            if visible:
                break
        else:
            raise RuntimeError(f'{name}@{VERSION} has not become readable. Retry this job.')
    if pending(ready):
        raise RuntimeError('The published npm set is incomplete. Check the registry before retrying.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path, nargs='?')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--channel', action='store_true', help='Print the selected npm tag, or an empty line to skip npm')
    mode.add_argument('--publish', action='store_true')
    mode.add_argument('--check-registry', action='store_true', help='Check the release against public metadata')
    args = parser.parse_args()
    if args.channel:
        print(channel())
        return
    if not args.directory:
        parser.error('a directory of tarballs is required')
    ready = packages(args.directory)
    if args.check_registry:
        print(f'{len(pending(ready))} packages still need this version at {publication_tag()}')
    if args.publish:
        publish(ready)
    print(f'{"Published" if args.publish else "Verified"} {len(ready)} npm packages for {VERSION}')


if __name__ == '__main__':
    main()
