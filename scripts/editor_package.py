"""Build and verify the editor package before any publication job sees it."""

import argparse
import base64
import shutil
import tempfile
import tarfile
import hashlib
import json
import re
import subprocess
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

import ripgrep
from editor_native import NOTICES, marker, native_name, verify_bridge
from npm_bundle import platform
from package import ROOT, TARGETS, VERSION, json_bytes, legal_files, verify_embedded_legal, verify_machine

EDITOR = ROOT / 'editors' / 'vscode'
PREVIEW = '-' in VERSION
VSCE = EDITOR / 'node_modules' / '@vscode' / 'vsce' / 'vsce'
NAME = 'fastctx'
PUBLISHER = 'Fastctx'
TRIPLES = {f'{system}-{cpu}': target for target, (system, cpu) in TARGETS.items()}
ASSETS = {key: f'fastctx-vscode-{VERSION}-{key}.vsix' for key in TRIPLES}
HOST = ('boards', 'commands', 'context', 'documents', 'explorer', 'extension', 'first-words', 'history', 'maintenance', 'native', 'notices', 'platform', 'studio', 'surface', 'virtual')


def metadata():
    manifest = json.loads((EDITOR / 'package.json').read_bytes())
    if (manifest['publisher'], manifest['name'], manifest['fastctxRelease']) != (PUBLISHER, NAME, VERSION):
        raise ValueError('The editor extension belongs to a different publisher, product or release')
    # Marketplace uses three numeric components and a separate prerelease flag.
    version = manifest['version']
    if not re.fullmatch(r'(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}', version):
        raise ValueError('Expected a three-part Marketplace version')
    lock = json.loads((EDITOR / 'package-lock.json').read_bytes())
    root = lock['packages']['']
    if any(row['version'] != version or row['name'] != NAME for row in (lock, root)):
        raise ValueError('The extension and its lock disagree')
    tool = manifest['devDependencies']['@vscode/vsce']
    if (root['devDependencies'] != manifest['devDependencies']
            or lock['packages']['node_modules/@vscode/vsce']['version'] != tool or int(tool.split('.')[0]) < 4):
        raise ValueError('Expected a pinned vsce supporting GitHub Trusted Publishing')
    return manifest


def contents(archive):
    """Compare actual payloads, not ZIP timestamps or Marketplace signatures."""
    entries = archive.infolist()
    if len(entries) > 512 or sum(row.file_size for row in entries) > 512 * 1024**2:
        raise ValueError('Unexpected VSIX size')
    files = {}
    seen = set()
    for entry in entries:
        path = entry.filename
        if ('\\' in path or path.startswith('/') or '..' in path.split('/') or ':' in path
                or path.lower() in seen or entry.flag_bits & 1 or (entry.external_attr >> 16) & 0o170000 == 0o120000):
            raise ValueError(f'Unexpected VSIX entry: {path}')
        seen.add(path.lower())
        if not entry.is_dir() and (path.startswith('extension/') or path == 'extension.vsixmanifest'):
            with archive.open(entry) as member:
                files[path] = hashlib.file_digest(member, 'sha256').hexdigest()
    return files


def binaries(target):
    windows = target.startswith('win32-')
    return (['fastctx.exe', 'fastctx.exe.sig'] if windows else ['fastctx']) + [native_name(TRIPLES[target])]


def check_binaries(target, read):
    triple = TRIPLES[target]
    kernel, *_, bridge = binaries(target)
    if target.startswith('win32-'):
        signature = base64.b64decode(read('fastctx.exe.sig')).decode('utf-8').splitlines()
        if len(signature) != 4 or f'version:{VERSION}' not in signature[2].split('\t'):
            raise ValueError('Missing or mismatched Windows service signature')
    legal = legal_files(ROOT / 'dist/THIRD_PARTY_LICENSES.md')
    data = read(kernel)
    verify_machine(data, triple)
    verify_embedded_legal(data, legal)
    ripgrep.verify_embedded(data, triple)
    verify_bridge(read(bridge), triple)


def verify(path, target):
    manifest = metadata()
    if path.name != ASSETS[target] or not path.is_file() or path.is_symlink():
        raise ValueError(f'Expected {ASSETS[target]}')
    with zipfile.ZipFile(path) as archive:
        files = contents(archive)
        if json.loads(archive.read('extension/package.json')) != manifest:
            raise ValueError('VSIX metadata is not this checkout')
        xml = ET.fromstring(archive.read('extension.vsixmanifest'))
        who = xml.find('./{*}Metadata/{*}Identity')
        if who is None or (who.get('Id'), who.get('Version'), who.get('Publisher'), who.get('TargetPlatform')) != (
                NAME, manifest['version'], PUBLISHER, target):
            raise ValueError('Unexpected VSIX identity, version or target')
        props = {p.get('Id'): p.get('Value') for p in xml.findall('./{*}Metadata/{*}Properties/{*}Property')}
        if (props.get('Microsoft.VisualStudio.Code.PreRelease') == 'true') != PREVIEW:
            raise ValueError('Wrong Marketplace channel')
        fixed = {'extension.vsixmanifest', '[Content_Types].xml'}
        fixed.update('extension/' + name for name in (
            'package.json', 'package.nls.json', 'package.nls.zh-cn.json', 'readme.md', 'changelog.md',
            'LICENSE.txt', 'NOTICE', 'THIRD_PARTY_FRONTEND.md', NOTICES, 'media/icon.png', 'media/orbit.svg', 'media/orbit-light.svg',
            'out/web/studio.js', 'out/web/studio.css', 'out/web/licenses/frontend-packages.json'))
        fixed.update(f'extension/out/{module}.js' for module in HOST)
        fixed.update('extension/native/' + name for name in ['bundle.json', *binaries(target)])
        names = set(archive.namelist())
        if fixed - names:
            raise ValueError(f'Missing editor assets: {sorted(fixed - names)}')
        for name in names - fixed:
            if not re.fullmatch(r'extension/out/web/(?:chunks/[\w.-]+\.js|assets/[\w.-]+\.(?:woff2?|ttf)|'
                                r'fonts/(?:[\w-]+/)?[\w.-]+\.(?:woff2|txt))', name):
                raise ValueError(f'Unexpected editor file: {name}')
        for name, source in (('media/icon.png', 'gui/src-tauri/icons/128x128.png'),
                             ('LICENSE.txt', 'LICENSE-APACHE'), ('NOTICE', 'NOTICE')):
            if archive.read('extension/' + name) != (ROOT / source).read_bytes():
                raise ValueError(f'Unexpected {name} in the extension')
        if marker().encode() not in archive.read('extension/' + NOTICES):
            raise ValueError('Stale native editor notices')
        identity = json.loads(archive.read('extension/native/bundle.json'))
        expected = {name: files['extension/native/' + name] for name in binaries(target)}
        if identity != dict(version=VERSION, target=target, files=expected):
            raise ValueError('The native files do not match their runtime manifest')
        check_binaries(target, lambda name: archive.read('extension/native/' + name))
        for name in binaries(target):
            if not name.endswith('.sig') and not (archive.getinfo('extension/native/' + name).external_attr >> 16) & 0o100:
                raise ValueError(f'The VSIX does not mark {name} as executable')
    with path.open('rb') as file:
        digest = hashlib.file_digest(file, 'sha256').hexdigest()
    print(f'Verified {path.name}: {PUBLISHER}.{NAME} {manifest["version"]}, preview={PREVIEW}, sha256={digest}')
    return digest, files


def verify_set(directory):
    names = {path.name for path in directory.iterdir() if path.suffix.lower() == '.vsix'}
    if names != set(ASSETS.values()):
        raise ValueError('The release must contain one extension for each supported platform')
    results = {}
    common = None
    for target, name in ASSETS.items():
        digest, files = verify(directory / name, target)
        shared = {p: d for p, d in files.items() if p.startswith('extension/') and not p.startswith('extension/native/')}
        if common is not None and common != shared:
            raise ValueError('The platform packages contain different user interfaces')
        common = shared
        results[target] = digest, files
    return results


def verify_kernels(results, assets, windows_arm):
    """Compare with the separately built kernels, including service signatures."""
    for target, triple in TRIPLES.items():
        system, cpu = TARGETS[triple]
        if system == 'win32' and cpu == 'x64' and not PREVIEW:
            # npm_bundle has given the signed archive its stable channel name.
            with zipfile.ZipFile(assets / f'fastctx-{triple}.signed.zip') as archive:
                program = archive.read('fastctx.exe')
                signature = archive.read('fastctx.exe.sig')
        else:
            program, signature = platform(assets, triple, system, windows_arm)
        kernel = binaries(target)[0]
        files = results[target][1]
        for name, body in ((kernel, program), (kernel + '.sig', signature)):
            if body is not None and hashlib.sha256(body).hexdigest() != files['extension/native/' + name]:
                raise ValueError(f'{target} contains a different kernel or service signature')


def verify_npm(results, directory):
    """Bind the independently assembled npm native packages to the same code."""
    for target in TRIPLES:
        with tarfile.open(directory / f'fastctx-{target}-{VERSION}.tgz') as archive:
            for name in binaries(target)[:-1]:
                path = 'package/bin/' + name
                entry = archive.getmember(path)
                if not entry.isfile() or entry.size > 512 * 1024**2:
                    raise ValueError(f'Expected a regular native file: {target} {name}')
                with archive.extractfile(entry) as stream:
                    if hashlib.file_digest(stream, 'sha256').hexdigest() != results[target][1]['extension/native/' + name]:
                        raise ValueError(f'{target} npm and VSIX payloads differ: {name}')


def binding(results):
    """A single, position-independent GitHub Actions output for all targets."""
    return hashlib.sha256(''.join(f'{target} {results[target][0]}\n' for target in sorted(ASSETS)).encode()).hexdigest()


def package(directory, assets, windows_arm, bridges, notices):
    metadata()
    if not __debug__:
        raise ValueError('Machine checks require Python assertions')
    if marker().encode() not in notices.read_bytes():
        raise ValueError('Regenerate the editor notices first')
    directory.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory() as temp:
        stage = Path(temp)
        for name in ('.vscodeignore', 'package.json', 'package.nls.json', 'package.nls.zh-cn.json',
                     'README.md', 'CHANGELOG.md', 'NOTICE', 'LICENSE.txt', 'THIRD_PARTY_FRONTEND.md'):
            shutil.copyfile(EDITOR / name, stage / name)
        for name in ('media', 'out'):
            shutil.copytree(EDITOR / name, stage / name)
        shutil.copyfile(notices, stage / NOTICES)
        for target, triple in TRIPLES.items():
            path = directory / ASSETS[target]
            if path.exists():
                raise ValueError(f'Refusing to replace {path}')
            native = stage / 'native'
            native.mkdir()
            program, signature = platform(assets, triple, TARGETS[triple][0], windows_arm)
            kernel, *_, frontend = binaries(target)
            payload = {kernel: program, frontend: (bridges / f'editor-bridge-{triple}' / frontend).read_bytes()}
            if signature is not None:
                payload['fastctx.exe.sig'] = signature
            check_binaries(target, payload.__getitem__)
            hashes = {}
            for name, data in payload.items():
                (native / name).write_bytes(data)
                if not name.endswith('.sig'):
                    (native / name).chmod(0o755)
                hashes[name] = hashlib.sha256(data).hexdigest()
            (native / 'bundle.json').write_bytes(json_bytes(dict(version=VERSION, target=target, files=hashes)))
            subprocess.run(['node', VSCE, 'package', '--no-dependencies', '--target', target,
                            *(['--pre-release'] if PREVIEW else []), '--out', path.resolve()], cwd=stage, check=True)
            _, included = verify(path, target)
            if not all(included['extension/native/' + name] == value for name, value in hashes.items()):
                raise ValueError('VSIX packaging changed a native program')
            shutil.rmtree(native)
    verify_set(directory)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['package', 'verify'])
    parser.add_argument('directory', type=Path)
    parser.add_argument('--assets', type=Path, default=Path('kernels'))
    parser.add_argument('--windows-arm', type=Path, default=Path('windows-arm'))
    parser.add_argument('--bridges', type=Path, default=Path('bridges'))
    parser.add_argument('--notices', type=Path, default=Path('notices') / NOTICES)
    parser.add_argument('--against-kernels', action='store_true')
    parser.add_argument('--npm', type=Path)
    options = parser.parse_args()
    if options.action == 'package':
        package(options.directory, options.assets, options.windows_arm, options.bridges, options.notices)
    else:
        results = verify_set(options.directory)
        if options.against_kernels:
            verify_kernels(results, options.directory, options.windows_arm)
        if options.npm:
            verify_npm(results, options.npm)
        print('vsix=' + binding(results))
