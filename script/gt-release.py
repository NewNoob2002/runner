#!/usr/bin/env python3
"""Sign the five production packages and the Runner GT update manifest."""
import argparse
import base64
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
PUBLIC_KEY = ROOT / 'packaging/gt-update-public-key'


def check_public_key():
    def payload(path):
        lines = path.read_text().splitlines()
        if len(lines) != 2:
            raise SystemExit(f'Missing or invalid public key in {path}')
        raw = base64.b64decode(lines[1], validate=True)
        if len(raw) != 42 or raw[:2] != b'Ed':
            raise SystemExit(f'Expected a Minisign Ed25519 public key in {path}')
        return raw[10:]

    if payload(PUBLIC_KEY) == payload(ROOT / 'packaging/windows-update-public-key'):
        raise SystemExit('Runner GT must not use the upstream signing key')


def packages(version, stamp):
    if not re.fullmatch(r'(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}', version):
        raise SystemExit('Expected a stable major.minor.patch version')
    if not re.fullmatch(r'[0-9]{8}\.[0-9]{4}', stamp):
        raise SystemExit('Invalid build stamp')
    return [f'Runner-GT_{version}_linux-{arch}.{ext}'
            for arch in ('x64', 'arm64') for ext in ('tar.gz', 'deb')] + [
                f'Runner-GT-Setup-{version}.{stamp}-x64.exe']


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    parser.add_argument('folder', type=Path, nargs='?')
    parser.add_argument('version', nargs='?')
    parser.add_argument('stamp', nargs='?')
    args = parser.parse_args()
    for name in ('GT_SIGNING_PRIVATE_KEY', 'GT_SIGNING_PASSWORD'):
        if not os.environ.get(name):
            raise SystemExit(f'Missing signing secret: {name}')
    check_public_key()
    with tempfile.TemporaryDirectory() as tmp:
        secret = Path(tmp) / 'signing.key'
        secret.write_text(os.environ.pop('GT_SIGNING_PRIVATE_KEY').strip() + '\n')
        password = os.environ.pop('GT_SIGNING_PASSWORD') + '\n'

        def sign(path):
            signature = Path(tmp) / 'signature'
            subprocess.run(['minisign', '-S', '-s', secret, '-m', path, '-x', signature,
                            '-t', f'file:{path.name}'], input=password, text=True, check=True)
            if subprocess.run(['minisign', '-V', '-q', '-p', PUBLIC_KEY, '-m', path, '-x', signature]).returncode:
                raise SystemExit('GT signing key does not match packaging/gt-update-public-key')
            return base64.b64encode(signature.read_bytes())

        if args.check:
            sign(PUBLIC_KEY)
            return
        if not all((args.folder, args.version, args.stamp)):
            parser.error('Expected PACKAGE_DIR VERSION STAMP')
        names = packages(args.version, args.stamp)
        if {p.name for p in args.folder.iterdir()} != set(names):
            raise SystemExit(f'Expected exactly these GT packages: {names}')
        assets = []
        prefix = f'https://github.com/NewNoob2002/runner/releases/download/gt-v{args.version}/'
        for name in names:
            package = args.folder / name
            if not package.is_file() or package.is_symlink() or not package.stat().st_size:
                raise SystemExit(f'Invalid package: {name}')
            signature = args.folder / f'{name}.sig'
            signature.write_bytes(sign(package))
            for asset in (package, signature):
                assets.append(dict(name=asset.name, size=asset.stat().st_size, state='uploaded',
                                   browser_download_url=prefix + asset.name))
        manifest = args.folder / 'runner-gt.json'
        manifest.write_text(json.dumps(dict(version=args.version, assets=assets), indent=2) + '\n')
        (args.folder / 'runner-gt.json.sig').write_bytes(sign(manifest))


if __name__ == '__main__':
    main()
