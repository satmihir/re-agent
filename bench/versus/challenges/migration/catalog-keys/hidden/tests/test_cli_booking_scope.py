"""Order scope must survive the CLI's JSON input path."""
import json
import subprocess
import sys

import pytest


PRODUCTS = [
    {'id': 'pen', 'name': 'Public', 'price_cents': 100, 'stock': 9},
    {'id': 'pen', 'tenant': 'acme', 'name': 'Acme', 'price_cents': 200, 'stock': 6},
    {'id': 'pen', 'tenant': 'beta', 'name': 'Beta', 'price_cents': 300, 'stock': 8},
]


def cli(*args):
    return subprocess.run([sys.executable, '-m', 'catalog.cli', *map(str, args)],
                          text=True, capture_output=True)


@pytest.mark.parametrize('bad', [
    {'id': 'pen', 'tenant': 'public', 'quantity': 1},
    {'id': 'pen', 'tenant': 'beta', 'quantity': 1},
    {'id': 'public/pen', 'quantity': 1},
    {'id': 'beta/pen', 'tenant': 'acme', 'quantity': 1},
])
def test_book_rejects_foreign_line_without_output_or_state_change(tmp_path, bad):
    products, orders, state, dest = (tmp_path / name for name in
                                     ('products.json', 'orders.json', 'state.json', 'dest.json'))
    products.write_text(json.dumps(PRODUCTS))
    initial = cli('inventory', products, '--snapshot-out', state)
    assert initial.returncode == 0, initial.stderr
    saved = state.read_bytes()
    # A valid line before the offending line must not produce a partial booking.
    orders.write_text(json.dumps([{'id': 'pen', 'quantity': 1}, bad]))
    for output in (state, dest):
        proc = cli('book', products, '--snapshot-in', state, '--snapshot-out', output,
                   '--order-id', 'o', '--tenant', 'acme', '--orders', orders)
        assert proc.returncode != 0
        assert not proc.stdout.strip()
        assert state.read_bytes() == saved
        assert not dest.exists()


def test_book_explicit_matching_and_implicit_lines(tmp_path):
    products, orders, state = (tmp_path / name for name in ('products.json', 'orders.json', 'state.json'))
    products.write_text(json.dumps(PRODUCTS))
    orders.write_text(json.dumps([{'id': 'pen', 'tenant': 'acme', 'quantity': 2},
                                  {'id': 'pen', 'quantity': 1}]))
    proc = cli('book', products, '--snapshot-out', state, '--order-id', 'o',
               '--tenant', 'acme', '--orders', orders)
    assert proc.returncode == 0, proc.stderr
    result = json.loads(proc.stdout)
    assert result['allocations'] == [{'id': 'acme/pen', 'quantity': 3}]
    assert [(item['id'], item['stock']) for item in result['inventory']] == [
        ('pen', 9), ('acme/pen', 3), ('beta/pen', 8)]
    assert result['audit'] == [{'action': 'reserve', 'id': 'acme/pen', 'quantity': 3}]
    replay = cli('book', products, '--snapshot-in', state, '--order-id', 'o',
                 '--tenant', 'acme', '--orders', orders)
    assert replay.returncode == 0, replay.stderr
    assert json.loads(replay.stdout) == result
