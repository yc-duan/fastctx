"""Build the editor's windowless frontend, independently of the application."""
import argparse
import hashlib
import os
import shutil
import subprocess
import tempfile
import tomllib
from pathlib import Path

from license_text import share_html_notices
from package import ROOT, TARGETS, VERSION, legal_files, verify_machine

SHELL = ROOT / 'gui/src-tauri'
FRONTEND = SHELL / 'workbench/Cargo.toml'
NOTICES = 'THIRD_PARTY_NATIVE.md'
TOOLCHAIN = '+1.92.0'


def build_triple(target):
    return target.replace('-unknown-linux-gnu', '-unknown-linux-musl')


def marker():
    digest = hashlib.sha256()
    for src in (SHELL / 'Cargo.lock', FRONTEND, ROOT / 'dist/THIRD_PARTY_LICENSES.md'):
        digest.update(src.read_text(encoding='utf-8').encode('utf-8') + b'\0')
    return f'<!-- fastctx-editor-notices: {digest.hexdigest()} -->'


def notices(output):
    """One inventory for all editor targets, including the embedded kernel."""
    kernel = ROOT / 'dist/THIRD_PARTY_LICENSES.md'
    legal_files(kernel)
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as directory:
        report = Path(directory) / 'workbench.md'
        subprocess.run(['cargo', TOOLCHAIN, 'about', 'generate', '--locked', '--offline', '--fail',
                        '--manifest-path', FRONTEND, '--config', ROOT / 'about.toml',
                        *[flag for t in TARGETS for flag in ('--target', build_triple(t))],
                        ROOT / 'about.hbs', '--output-file', report], check=True, cwd=ROOT)
        text = kernel.read_text(encoding='utf-8')
        text += '\n# Fastctx editor frontend · native dependencies\n\n' + report.read_text(encoding='utf-8')
    text += '\n## Editor dependency source archives\n\n'
    for package in tomllib.loads((SHELL / 'Cargo.lock').read_text(encoding='utf-8'))['package']:
        if package.get('source') == 'registry+https://github.com/rust-lang/crates.io-index':
            name, version = package['name'], package['version']
            text += f'- {name} {version}: https://static.crates.io/crates/{name}/{name}-{version}.crate\n'
    (output / NOTICES).write_text(share_html_notices(text) + '\n' + marker() + '\n', encoding='utf-8', newline='\n')


def native_name(target):
    return 'fastctx-workbench.exe' if TARGETS[target][0] == 'win32' else 'fastctx-workbench'


def verify_bridge(data, target):
    verify_machine(data, target)
    if f'fastctx-workbench {VERSION} (release)'.encode() not in data:
        raise ValueError(f'The {target} editor bridge was not built for this release')


def build(target, output):
    triple = build_triple(target)
    system = TARGETS[target][0]
    env = {k: v for k, v in os.environ.items() if not k.startswith(('CLAUDE', 'TAURI_SIGNING_'))}
    env['FASTCTX_RELEASE'] = '1'
    notices = ROOT / 'dist/THIRD_PARTY_LICENSES.md'
    legal_files(notices)
    env['FASTCTX_THIRD_PARTY_LICENSES'] = str(notices)
    if system == 'win32' and 'target-feature=+crt-static' not in env.get('RUSTFLAGS', ''):
        env['RUSTFLAGS'] = (env.get('RUSTFLAGS', '') + ' -C target-feature=+crt-static').strip()
    linux = system == 'linux'
    host = next(line[6:] for line in subprocess.check_output(
        ['rustc', TOOLCHAIN, '-vV'], text=True, env=env).splitlines() if line.startswith('host: '))
    options = ['--target', triple] if host != triple or linux else []
    # Keep this workspace's dependency graph out of the kernel's target.
    # Both build an unqualified libpdf_oxide.rlib, but it can refer to
    # different office_oxide builds even for the same target triple.
    target_dir = SHELL / 'target'
    env['CARGO_TARGET_DIR'] = str(target_dir)
    subprocess.run(['cargo', TOOLCHAIN, 'zigbuild' if linux else 'build',
                    '--manifest-path', FRONTEND, '--release', '--locked', '-p', 'fastctx-workbench',
                    *options], cwd=ROOT, check=True, env=env)
    source = target_dir / (triple if options else '') / 'release' / native_name(target)
    verify_bridge(source.read_bytes(), target)
    # All builders run natively or with the target architecture's OS support.
    if subprocess.check_output([source, '--version'], text=True).strip() != f'fastctx-workbench {VERSION} (release)':
        raise ValueError('Unexpected editor build version')
    output.mkdir(exist_ok=True, parents=True)
    shutil.copy2(source, output / source.name)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['notices', 'build'])
    parser.add_argument('--target', choices=sorted(TARGETS))
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    if args.action == 'notices':
        notices(args.output)
    elif args.target:
        build(args.target, args.output)
    else:
        parser.error('--target is required for build')
