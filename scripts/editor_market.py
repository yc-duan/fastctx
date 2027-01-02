"""Publish the six platform packages already verified in the GitHub release."""

import gzip
import hashlib
import io
import os
import subprocess
import sys
import time
import zipfile
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from editor_package import ASSETS, EDITOR, NAME, PREVIEW, PUBLISHER, VSCE, binding, contents, metadata, verify_set
from package import require_release_tag


def visible(target, files):
    """A retry may find a successful upload. Verify that specific platform."""
    version = metadata()['version']
    url = (f'https://marketplace.visualstudio.com/_apis/public/gallery/publishers/{PUBLISHER}'
           f'/vsextensions/{NAME}/{version}/vspackage?targetPlatform={target}')
    cap = 256 * 1024**2
    try:
        with urlopen(Request(url, headers={'Accept-Encoding': 'identity'}), timeout=120) as reply:
            if not reply.geturl().startswith('https://'):
                raise ValueError('Unexpected redirect for the published VSIX')
            data = reply.read(cap + 1)
    except HTTPError as e:
        if e.code == 404:
            return False
        raise
    if data.startswith(b'\x1f\x8b'):
        with gzip.GzipFile(fileobj=io.BytesIO(data)) as compressed:
            data = compressed.read(cap + 1)
    if len(data) > cap:
        raise ValueError('The Marketplace package is unexpectedly large')
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        if contents(archive) != files:
            raise ValueError(f'The published {target} version contains a different package')
    print(f'Public Marketplace payload matches {PUBLISHER}.{NAME} {version} for {target}')
    return True


def publish(directory, expected):
    require_release_tag()
    selected = verify_set(directory)
    if binding(selected) != expected:
        raise ValueError('The GitHub assets differ from the set selected before publication')
    remaining = [target for target, (_, files) in selected.items() if not visible(target, files)]
    # No saved publisher token. Each VSIX already carries TargetPlatform;
    # --target would ask vsce to package a checkout rather than use the file.
    env = {k: v for k, v in os.environ.items() if k not in ('GH_TOKEN', 'GITHUB_TOKEN', 'VSCE_PAT', 'AZURE_DEVOPS_EXT_PAT')}
    for target in remaining:
        digest, files = selected[target]
        path = directory / ASSETS[target]
        with path.open('rb') as package:
            if digest != hashlib.file_digest(package, 'sha256').hexdigest():
                raise ValueError(f'The {target} package changed after verification')
        subprocess.run(['node', VSCE, 'publish', '--oidc', *(['--pre-release'] if PREVIEW else []),
                        '--packagePath', path.resolve()], cwd=EDITOR, env=env, check=True)
        # In particular, the first package creates the listing. Do not race
        # creation by publishing all its architectures at once.
        for _ in range(60):
            time.sleep(15)
            if visible(target, files):
                break
        else:
            raise RuntimeError(f'{target} validation not visible; check the publisher before retrying this job.')


if __name__ == '__main__':
    publish(Path(sys.argv[1]), os.environ['EXPECTED_VSIX'])
