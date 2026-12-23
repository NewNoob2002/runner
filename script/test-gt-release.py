#!/usr/bin/env python3
"""Exercise the GT signer with ephemeral keys and inert files, never a real release."""
import argparse
import base64
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def test_release(scratch, test_binary):
    (scratch / 'script').mkdir()
    (scratch / 'packaging').mkdir()
    script = scratch / 'script/gt-release.py'
    shutil.copy2(ROOT / 'script/gt-release.py', script)
    upstream = scratch / 'packaging/windows-update-public-key'
    shutil.copy2(ROOT / 'packaging/windows-update-public-key', upstream)
    public = scratch / 'packaging/gt-update-public-key'
    private = scratch / 'test.key'
    password = 'temporary-test-password'
    version = subprocess.check_output(['minisign', '-v'], text=True)
    ed = ['-E'] if 'minisign 2.' in version else []
    subprocess.run(['minisign', '-G', *ed, '-p', public, '-s', private],
                   input=f'{password}\n{password}\n', text=True, capture_output=True, check=True)
    env = dict(os.environ, GT_SIGNING_PRIVATE_KEY=private.read_text(), GT_SIGNING_PASSWORD=password)

    def run(*args, error=None, **overrides):
        result = subprocess.run([sys.executable, script, *args], env={**env, **overrides},
                                text=True, capture_output=True)
        if error:
            assert result.returncode and error in result.stderr, result.stderr
        else:
            result.check_returncode()

    for secret in ['GT_SIGNING_PRIVATE_KEY', 'GT_SIGNING_PASSWORD']:
        run('--check', error=secret, **{secret: ''})
    run('--check')
    saved = public.read_bytes()
    shutil.copy2(upstream, public)
    run('--check', error='upstream signing key')
    shutil.copy2(ROOT / 'crates/runner-app/tests/fixtures/updates/public-key', public)
    run('--check', error='does not match')
    public.write_bytes(saved)
    packages = scratch / 'packages'
    packages.mkdir()
    args = [packages, '99.0.0', '20261223.0900']
    run(*args, error='Expected exactly')
    for arch in ('x64', 'arm64'):
        for extension in ('tar.gz', 'deb'):
            (packages / f'Runner-GT_99.0.0_linux-{arch}.{extension}').write_bytes(b'fixture')
    (packages / 'Runner-GT-Setup-99.0.0.20261223.0900-x64.exe').write_bytes(b'fixture')
    run(*args)
    manifest = packages / 'runner-gt.json'
    assets = json.loads(manifest.read_bytes())['assets']
    assert len(assets) == 10
    for asset in assets:
        path = packages / asset['name']
        assert asset['size'] == path.stat().st_size
        assert asset['browser_download_url'] == f'https://github.com/NewNoob2002/runner/releases/download/gt-v99.0.0/{path.name}'
    for path in packages.iterdir():
        if path.suffix == '.sig':
            continue
        sig = scratch / 'test.sig'
        sig.write_bytes(base64.b64decode((packages / (path.name + '.sig')).read_bytes(), validate=True))
        subprocess.run(['minisign', '-V', '-q', '-p', public, '-m', path, '-x', sig], check=True)
    if test_binary:
        subprocess.run([test_binary, '--exact', 'updater::gt::tests::signed_release_round_trip', '--ignored'],
                       env=dict(os.environ, RUNNER_GT_TEST_RELEASE=str(scratch)), check=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--test-binary', type=Path, help='Also run the runner-app lib test binary against the signed files')
    with tempfile.TemporaryDirectory() as tmp:
        test_release(Path(tmp), parser.parse_args().test_binary)
    print('GT signing checks passed')
