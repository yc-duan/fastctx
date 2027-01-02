"""Prepare npm distribution from an existing verified release build."""

import ast
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

from editor_package import verify_npm, verify_set as verify_editor
from npm_release import publication_tag
from package import VERSION

PREFIX = 'ci/distribution/'
WORKFLOW = '.github/workflows/release.yml'
NPM = 'scripts/npm_release.py'


def git(*args):
    return subprocess.check_output(['git', *args])


def build_jobs(revision):
    # The opt-in job and the branch selector precede the normal sync checks.
    # Compare every build, test, signing and publication step after that selector.
    workflow = git('show', f'{revision}:{WORKFLOW}')
    header, jobs = workflow.split(b'\njobs:\n', 1)
    route, sync = (b'\n' + jobs).split(b'\n  sync-architecture:\n', 1)
    if re.findall(rb'^  ([\w-]+):', route, re.MULTILINE) not in ([], [b'verify-distribution']):
        raise ValueError('Unexpected job before the build checks')
    selector, checks = sync.split(b'\n', 1)
    if not selector.startswith(b'    if: '):
        raise ValueError('Unrecognized build selector')
    return header, checks


def npm_build_inputs(revision):
    # The full build imports the packager and channel selection from this module.
    tree = ast.parse(git('show', f'{revision}:{NPM}'))
    tree.body = [node for node in tree.body
                 if not (isinstance(node, ast.FunctionDef) and node.name in ('check', 'publish'))]
    return ast.dump(tree)


def selecting_beta(source, head):
    """Allow only the opt-in for the exact version already built."""
    before = git('show', f'{source}:Cargo.toml')
    after = git('show', f'{head}:Cargo.toml')
    if before == after:
        return False
    proposed, count = re.subn(rb'^npm-beta = "[^"\r\n]*"$', f'npm-beta = "{VERSION}"'.encode(),
                              before, flags=re.MULTILINE)
    if count != 1 or proposed != after or publication_tag() != 'beta':
        raise ValueError('Only the npm opt-in for this beta may change in Cargo.toml')
    return True


def verify_inputs(source, head):
    if git('rev-parse', 'HEAD').decode().strip() != head:
        raise ValueError('Checkout does not match the requested commit')
    subprocess.run(['git', 'merge-base', '--is-ancestor', source, head], check=True)
    changed = git('diff', '--name-only', '--no-renames', '-z', source, head).decode().split('\0')
    extra = set(filter(None, changed)) - {NPM, WORKFLOW, 'Cargo.toml', 'packages/README.md',
                                         'scripts/reuse_distribution.py'}
    if extra or build_jobs(source) != build_jobs(head) or npm_build_inputs(source) != npm_build_inputs(head):
        raise ValueError(f'The signed artifacts do not cover these build changes: {sorted(extra)}')
    return selecting_beta(source, head)


def api(path):
    return json.loads(subprocess.check_output(['gh', 'api', path]))


def download(repo, artifact, destination):
    directory = destination / artifact['name']
    directory.mkdir()
    with tempfile.TemporaryFile() as file:
        route = f"repos/{repo}/actions/artifacts/{artifact['id']}/zip"
        subprocess.run(['gh', 'api', route], stdout=file, check=True)
        if file.tell() != artifact['size_in_bytes']:
            raise ValueError('Unexpected artifact length')
        file.seek(0)
        digest = 'sha256:' + hashlib.file_digest(file, 'sha256').hexdigest()
        if digest != artifact['digest']:
            raise ValueError('Unexpected artifact digest')
        print('Verified artifact', artifact['name'], artifact['id'], digest, flush=True)
        with zipfile.ZipFile(file) as archive:
            for member in archive.infolist():
                if not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9._+-]*', member.filename) or not member.file_size:
                    raise ValueError('Unexpected artifact entry')
                path = directory / member.filename
                with archive.open(member) as src, path.open('xb') as out:
                    shutil.copyfileobj(src, out, length=1024 * 1024)
                with path.open('rb') as src:
                    print(hashlib.file_digest(src, 'sha256').hexdigest(), member.filename, flush=True)


def prepare_npm(destination):
    # This is the same packager as the manifest job. It reads the release
    # archives and the signed Windows ARM64 command, without rebuilding them.
    subprocess.run([sys.executable, 'scripts/npm_bundle.py', '--assets', destination / 'release',
                    '--windows-arm', destination / 'windows-arm-command',
                    '--notices', 'dist/THIRD_PARTY_LICENSES.md', '--output', destination], check=True)
    packages = destination / 'npm-packages'
    (destination / 'npm').rename(packages)
    for path in sorted(packages.glob('*.tgz')):
        with path.open('rb') as file:
            print(hashlib.file_digest(file, 'sha256').hexdigest(), path.name, flush=True)


def main(destination):
    branch = os.environ['GITHUB_REF_NAME']
    repo = os.environ['GITHUB_REPOSITORY']
    requested = branch.removeprefix(PREFIX)
    if not branch.startswith(PREFIX) or not re.fullmatch('[1-9][0-9]*', requested):
        raise ValueError(f'Expected {PREFIX}<full CI run ID>')
    route = f'repos/{repo}/actions/runs/{requested}'
    run = api(route)
    source = run['head_sha']
    if (str(run['id']) != requested or run['event'] != 'push' or run['path'] != WORKFLOW
            or run['head_repository']['full_name'] != repo or not run['head_branch'].startswith('ci/')
            or run['head_branch'].startswith(PREFIX) or run['conclusion'] != 'success'
            or run['status'] != 'completed'):
        raise ValueError('Expected a successful full release build in this repository')
    jobs = api(route + '/jobs?filter=latest&per_page=100')
    success = {job['name'] for job in jobs['jobs'] if job['conclusion'] == 'success'}
    if not {'sync-architecture', 'notices', 'sign-kernels', 'manifest', 'vscode'} <= success:
        raise ValueError('The source run did not complete the full build')
    opt_in = verify_inputs(source, os.environ['GITHUB_SHA'])
    print('Verified build inputs against', run['html_url'], source, flush=True)
    artifacts = api(route + '/artifacts?per_page=100')['artifacts']
    if opt_in and any(entry['name'] == 'npm-packages' for entry in artifacts):
        raise ValueError('Do not replace existing npm packages')
    destination.mkdir()
    for name in ('release', 'windows-arm-command' if opt_in else 'npm-packages'):
        found = [entry for entry in artifacts if entry['name'] == name and not entry['expired']]
        if len(found) != 1:
            raise ValueError(f'Expected one unexpired {name} artifact from run {requested}')
        artifact = found[0]
        if artifact['workflow_run']['id'] != run['id'] or artifact['workflow_run']['head_sha'] != source:
            raise ValueError('Artifact is from a different build')
        download(repo, artifact, destination)
    release = destination / 'release'
    manifest = json.loads((release / 'latest.json').read_bytes())
    if manifest['version'] != VERSION or not (release / 'SHA256SUMS').is_file():
        raise ValueError('Release files do not match the selected version')
    results = verify_editor(release)
    if opt_in:
        prepare_npm(destination)
    verify_npm(results, destination / 'npm-packages')


if __name__ == '__main__':
    main(Path(sys.argv[1]))
