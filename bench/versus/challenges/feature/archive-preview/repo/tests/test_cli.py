import json
import subprocess
import sys
from zipfile import ZipFile


def run(*args):
    return subprocess.run([sys.executable, '-m', 'archive_tool', *map(str, args)],
                          text=True, capture_output=True)


def test_create_snapshot_and_inventory(tmp_path):
    root = tmp_path / 'source'
    (root / 'sub').mkdir(parents=True)
    (root / 'sub' / 'b.txt').write_bytes(b'bee')
    (root / 'a.txt').write_bytes(b'a')
    out = tmp_path / 'backup' / 'snapshot.zip'
    result = run(root, out)
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout) == {'files': [{'path': 'a.txt', 'size': 1},
                                                  {'path': 'sub/b.txt', 'size': 3}],
                                        'total_bytes': 4}
    with ZipFile(out) as archive:
        assert sorted(archive.namelist()) == ['a.txt', 'sub/b.txt']
        assert archive.read('sub/b.txt') == b'bee'


def test_missing_source_and_nested_destination_are_errors(tmp_path):
    assert run(tmp_path / 'missing', tmp_path / 'out.zip').returncode != 0
    root = tmp_path / 'source'
    root.mkdir()
    assert run(root, root / 'nested.zip').returncode != 0
    assert not (root / 'nested.zip').exists()
