#!/usr/bin/env python3
"""Catch mismatched release inputs before starting the platform builders."""
import argparse
import json
import re
import tomllib

from editor_package import metadata as editor_metadata
from npm_release import release_key
from package import ROOT, VERSION, legal_files


def check_version(source, version):
    if version != VERSION:
        raise ValueError(f'{source}: expected {VERSION}, found {version}')


def check(earlier):
    if release_key(earlier) >= release_key(VERSION):
        raise ValueError(f'Expected a release before {VERSION}, found {earlier}')
    drill = ROOT / 'crates/fastctx-hub/tests/network_drill/main.rs'
    pins = re.findall(r'^pub const EXPECTED_EARLIER: &str = "([^"]+)";', drill.read_text(encoding='utf-8'), re.M)
    if pins != [earlier]:
        raise ValueError(f'Network drill expects {pins}, but EARLIER_RELEASE is {earlier}')

    for source in ('gui/package.json', 'gui/src-tauri/tauri.conf.json', 'gui/src/whats-new/release.json'):
        check_version(source, json.loads((ROOT / source).read_bytes())['version'])
    lock = json.loads((ROOT / 'gui/package-lock.json').read_bytes())
    check_version('gui/package-lock.json', lock['version'])
    check_version('gui/package-lock.json root package', lock['packages']['']['version'])
    for source in ('gui/src-tauri/Cargo.toml', 'gui/src-tauri/command/Cargo.toml', 'gui/src-tauri/workbench/Cargo.toml'):
        check_version(source, tomllib.loads((ROOT / source).read_text(encoding='utf-8'))['package']['version'])
    for source in ('Cargo.lock', 'gui/src-tauri/Cargo.lock'):
        for package in tomllib.loads((ROOT / source).read_text(encoding='utf-8'))['package']:
            name = package['name']
            if 'source' not in package and (name == 'fastctx' or name.startswith('fastctx-')):
                check_version(f'{source} ({name})', package['version'])

    editor_metadata()
    legal_files(ROOT / 'dist/THIRD_PARTY_LICENSES.md')
    print(f'Release inputs match {VERSION}; network drill expects {earlier}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('earlier', help='Version downloaded for the mixed-version drill')
    check(parser.parse_args().earlier)
