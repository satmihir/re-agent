import json
import subprocess
import sys
from zipfile import ZipFile


def run(*args):
    return subprocess.run([sys.executable, '-m', 'archive_tool', *map(str, args)],
                          capture_output=True, text=True)


def test_preview_matches_real_archive_and_does_not_make_parent(tmp_path):
    root = tmp_path / 'source'
    (root / 'nested' / 'empty').mkdir(parents=True)
    (root / '.private').write_bytes(b'\x00\x01')
    (root / 'nested' / 'spaces in name.txt').write_bytes(b'hello')
    (root / 'zero').touch()
    (root / 'link-file').symlink_to(root / 'zero')
    (root / 'link-dir').symlink_to(root / 'nested', target_is_directory=True)
    out = tmp_path / 'absent' / 'deep' / 'snapshot.zip'
    before = run('--preview', root, out)
    assert before.returncode == 0, before.stderr
    assert not (tmp_path / 'absent').exists()
    expected = {'files': [{'path': '.private', 'size': 2},
                          {'path': 'nested/spaces in name.txt', 'size': 5},
                          {'path': 'zero', 'size': 0}], 'total_bytes': 7}
    assert json.loads(before.stdout) == expected
    actual = run(root, out)
    assert actual.returncode == 0, actual.stderr
    assert json.loads(actual.stdout) == expected
    with ZipFile(out) as archive:
        assert sorted(archive.namelist()) == [x['path'] for x in expected['files']]
        assert archive.read('nested/spaces in name.txt') == b'hello'


def test_existing_destination_untouched(tmp_path):
    root = tmp_path / 'source'
    root.mkdir()
    (root / 'a').write_bytes(b'data')
    out = tmp_path / 'old.zip'
    out.write_bytes(b'original content')
    stat_before = out.stat()
    result = run(root, out, '--preview')
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout)['total_bytes'] == 4
    assert out.read_bytes() == b'original content'
    assert out.stat().st_mtime_ns == stat_before.st_mtime_ns


def test_empty_source_and_validation(tmp_path):
    root = tmp_path / 'empty'
    root.mkdir()
    out = tmp_path / 'out.zip'
    result = run(root, out, '--preview')
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout) == {'files': [], 'total_bytes': 0}
    assert not out.exists()
    missing = run(tmp_path / 'missing', out, '--preview')
    assert missing.returncode != 0
    assert not out.exists()
    nested = run(root, root / 'nested.zip', '--preview')
    assert nested.returncode != 0
    assert not (root / 'nested.zip').exists()
