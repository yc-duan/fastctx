"""Publish only the assets built and tested by the selected CI run."""

import hashlib
import json
import os
import subprocess
from pathlib import Path

from package import VERSION

TITLE = f'Fastctx {VERSION}'
TAG = f'v{VERSION}'
BETA = '-' in VERSION


def gh(*args):
    return subprocess.check_output(['gh', *args], text=True)


def find_release():
    # The list includes drafts for a repository writer. Looking up just a
    # published tag would lose the draft after an interrupted upload.
    pages = json.loads(gh('api', 'repos/{owner}/{repo}/releases?per_page=100', '--paginate', '--slurp'))
    found = [release for page in pages for release in page if release['tag_name'] == TAG]
    if len(found) > 1:
        raise ValueError(f'Multiple releases use {TAG}. Review the drafts before retrying.')
    return found[0] if found else None


def digest(path):
    with path.open('rb') as file:
        return 'sha256:' + hashlib.file_digest(file, 'sha256').hexdigest()


def check(release, files, *, complete):
    if release is None or release['tag_name'] != TAG or release['prerelease'] != BETA:
        raise ValueError(f'Release for {TAG} is missing or on the wrong channel')
    if release['draft'] and release['name'] != TITLE:
        raise ValueError(f'Unexpected draft title for {TAG}')
    missing = set(files)
    for asset in release['assets']:
        name = asset['name']
        if name not in missing or asset['state'] != 'uploaded' or asset.get('digest') != files[name]:
            raise ValueError(f'Unexpected or mismatched release asset: {name}. No existing files will be replaced.')
        missing.remove(name)
    if missing and (complete or not release['draft']):
        raise ValueError(f'Incomplete release: {sorted(missing)}')
    return sorted(missing)


def publish(directory):
    if os.environ.get('GITHUB_REF') != f'refs/tags/{TAG}':
        raise ValueError('The tag must match the workspace version')
    manifest = json.loads((directory / 'latest.json').read_bytes())
    if manifest['version'] != VERSION:
        raise ValueError('The manifest belongs to another version')
    files = {path.name: digest(path) for path in directory.iterdir() if path.is_file()}
    required = {'latest.json', 'SHA256SUMS'}
    for section in ('fastctx', 'platforms'):
        required.update(item['url'].rsplit('/', 1)[-1] for item in manifest[section].values())
    sums = (directory / 'SHA256SUMS').read_text(encoding='utf-8').splitlines()
    for line in sums:
        checksum, name = line.split('  ', 1)
        if files.get(name) != 'sha256:' + checksum:
            raise ValueError(f'The release checksum for {name} does not match the selected build')
    if not required <= files.keys():
        raise ValueError(f'Missing release assets: {sorted(required - files.keys())}')

    release = find_release()
    if release is None:
        gh('release', 'create', TAG, '--verify-tag', '--draft', '--title', TITLE,
           '--notes', manifest['notes'], *(['--prerelease'] if BETA else []))
        release = find_release()
    missing = check(release, files, complete=False)
    if not release['draft']:
        print(f'{TAG} is already published with the same {len(files)} assets')
        return
    if missing:
        gh('release', 'upload', TAG, *(str(directory / name) for name in missing))
    uploaded = find_release()
    check(uploaded, files, complete=True)
    if uploaded['id'] != release['id'] or not uploaded['draft']:
        raise ValueError('The release changed while its assets were uploading')
    gh('release', 'edit', TAG, '--draft=false', '--prerelease' if BETA else '--latest')
    print(f'Published {TAG} with {len(files)} verified assets')


if __name__ == '__main__':
    publish(Path('release'))
