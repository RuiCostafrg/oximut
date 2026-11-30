#!/usr/bin/env python3
"""Bind R3 lifecycle evidence to source bytes before source-only attestation."""
import argparse
import hashlib
import json
import importlib.util
from pathlib import Path
import re

_spec = importlib.util.spec_from_file_location('release_platforms', Path(__file__).with_name('release_platforms.py'))
RELEASE = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(RELEASE)


def check(archive, evidence, revision, version='1.0.0-rc.3', platform='linux-x64'):
    if not re.fullmatch(r'[0-9a-f]{40}', revision):
        raise ValueError('full candidate revision required')
    data = json.loads(evidence.read_text())
    with archive.open('rb') as stream:
        digest = hashlib.file_digest(stream, 'sha256').hexdigest()
    if (data.get('gate') != 'R3' or data.get('status') != 'passed'
            or data.get('archiveSha256') != digest
            or data.get('source', {}).get('commit') != revision
            or data.get('version') != version
            or data.get('isolation') != RELEASE.spec(platform)['isolation']
            or data.get('buildCount') != 1
            or data.get('extractedSourceRemoved') is not True
            or not re.fullmatch(r'[0-9a-f]{64}', data.get('binarySha256', ''))):
        raise ValueError('successful R3 evidence does not match the candidate')
    tests = data.get('tests', [])
    if (len(tests) != 2 or sorted(t.get('phase', '') for t in tests) != ['installed', 'relocated']
            or any(t.get('passed') is not True for t in tests)):
        raise ValueError('both exact installation and relocation must pass')
    return digest


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--archive', required=True, type=Path)
    parser.add_argument('--evidence', required=True, type=Path)
    parser.add_argument('--revision', required=True)
    parser.add_argument('--version', default='1.0.0-rc.3')
    parser.add_argument('--platform', default='linux-x64', choices=sorted(RELEASE.PLATFORMS),
                        help='release platform the evidence claims (selects its isolation record)')
    args = parser.parse_args()
    try:
        print(check(args.archive, args.evidence, args.revision, args.version, args.platform))
    except (ValueError, TypeError, AttributeError, OSError) as error:
        parser.exit(1, f'evidence check failed: {error}\n')
