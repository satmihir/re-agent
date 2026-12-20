import json
from pathlib import Path
import subprocess
import sys

import pytest
from stock import snapshot
from stock.movements import apply_csv, write_csv
from stock.split import split
from stock.transfer import transfer

DATA = Path(__file__).parent / 'data'


def legacy():
    return snapshot.loads((DATA / 'legacy.json').read_text())


def test_legacy_snapshot_and_movements():
    stock = legacy()
    assert stock.get('north', 'flour') == 12
    assert stock.claims('north', 'flour') == 3
    assert apply_csv(stock, (DATA / 'moves.csv').read_text()) == 3
    assert stock.get('north', 'flour') == 15
    assert stock.get('south', 'flour') == 5
    restored = snapshot.loads(snapshot.dumps(stock))
    assert restored.get('north', 'flour') == 15
    assert restored.claims('north', 'flour') == 3


def test_transfer_and_batch_are_atomic():
    stock = legacy()
    before = snapshot.dumps(stock)
    with pytest.raises(ValueError):
        transfer(stock, 'north', 'south', 'flour', 10)
    assert snapshot.dumps(stock) == before
    with pytest.raises(ValueError):
        split(stock, 'north', 'flour', [('south', 3), ('west', 7)])
    assert snapshot.dumps(stock) == before
    bad = 'action,warehouse,sku,quantity,destination\nreceive,north,flour,2,\ntransfer,north,flour,50,south\n'
    with pytest.raises(ValueError):
        apply_csv(stock, bad)
    assert snapshot.dumps(stock) == before
    assert split(stock, 'north', 'flour', [('south', 3), ('west', 2)]) == 5
    assert stock.get('north', 'flour') == 7
    assert stock.get('south', 'flour') == 7
    assert stock.get('west', 'flour') == 2


def test_csv_write_and_reimport():
    stock = legacy()
    text = write_csv([{'action': 'receive', 'warehouse': 'north', 'sku': 'flour', 'quantity': 2, 'destination': ''}])
    assert apply_csv(stock, text) == 1
    assert stock.get('north', 'flour') == 14


def test_cli_legacy_snapshot():
    doc = json.loads((DATA / 'legacy.json').read_text())
    cmd = [sys.executable, '-m', 'stock']
    request = {'snapshot': doc, 'action': 'transfer', 'warehouse': 'north', 'destination': 'south', 'sku': 'flour', 'quantity': 2}
    out = subprocess.run(cmd, input=json.dumps(request), text=True, capture_output=True, check=True)
    response = json.loads(out.stdout)
    assert int(response['result']) == 2
    restored = snapshot.load(response['snapshot'])
    assert restored.get('north', 'flour') == 10
    assert restored.get('south', 'flour') == 6
    request['quantity'] = 100
    assert subprocess.run(cmd, input=json.dumps(request), text=True, capture_output=True).returncode != 0
