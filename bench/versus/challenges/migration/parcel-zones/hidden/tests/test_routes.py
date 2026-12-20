import csv
import json
import subprocess
import sys

import pytest
from parcel import Shipment, from_dict, load_json, load_csv, quote, quote_batch, manifest


def test_explicit_routes_and_legacy():
    a = from_dict({'reference': 'a', 'zone': 'not-a-zone', 'origin_zone': ' N ', 'destination_zone': 'north', 'weight_kg': 2, 'express': True})
    b = from_dict({'reference': 'b', 'origin_zone': 'south', 'destination_zone': 'HOME', 'weight_kg': 3})
    c = from_dict({'reference': 'c', 'zone': 'n', 'weight_kg': 1})
    assert (a.origin_zone, a.destination_zone, a.zone) == ('north', 'north', 'north')
    assert quote(a) == {'reference': 'a', 'zone': 'north', 'origin_zone': 'north', 'destination_zone': 'north', 'base_cents': 600, 'surcharge_cents': 200, 'total_cents': 800}
    assert quote(b)['total_cents'] == 1150
    assert quote(c) == {'reference': 'c', 'zone': 'north', 'base_cents': 800, 'surcharge_cents': 150, 'total_cents': 950}
    assert quote(Shipment('c', 'n', 1)) == quote(c)
    records = manifest([a, b, c])
    assert records == [{'reference': 'a', 'zone': 'north', 'origin_zone': 'north', 'destination_zone': 'north', 'weight_kg': 2, 'total_cents': 800}, {'reference': 'b', 'zone': 'domestic', 'origin_zone': 'south', 'destination_zone': 'domestic', 'weight_kg': 3, 'total_cents': 1150}, {'reference': 'c', 'zone': 'north', 'weight_kg': 1, 'total_cents': 950}]
    assert quote_batch([a, b, c]) == {
        'items': [
            {'reference': 'a', 'zone': 'north', 'origin_zone': 'north', 'destination_zone': 'north', 'base_cents': 600, 'surcharge_cents': 200, 'total_cents': 800},
            {'reference': 'b', 'zone': 'domestic', 'origin_zone': 'south', 'destination_zone': 'domestic', 'base_cents': 1000, 'surcharge_cents': 150, 'total_cents': 1150},
            {'reference': 'c', 'zone': 'north', 'base_cents': 800, 'surcharge_cents': 150, 'total_cents': 950},
        ],
        'total_cents': 2900,
    }
    assert quote_batch([]) == {'items': [], 'total_cents': 0}


@pytest.mark.parametrize('extra', [ {'origin_zone': 'north'}, {'destination_zone': 'south'}, {'origin_zone': '', 'destination_zone': 'south'}, {'origin_zone': 'bad', 'destination_zone': 'south'}, {'origin_zone': 'north', 'destination_zone': 'bad'} ])
def test_bad_route(extra):
    with pytest.raises(ValueError):
        from_dict({'reference': 'a', 'zone': 'home', 'weight_kg': 1, **extra})


def test_imports_cli_and_errors(tmp_path):
    rows = [{'reference': 'x', 'zone': 'bad', 'origin_zone': 'S', 'destination_zone': 'south', 'weight_kg': 1, 'express': True}, {'reference': 'y', 'zone': 'Home', 'origin_zone': '', 'destination_zone': '', 'weight_kg': 2, 'express': False}]
    j = tmp_path / 'input.json'; j.write_text(json.dumps(rows))
    c = tmp_path / 'input.csv'
    with c.open('w', newline='') as f:
        writer = csv.DictWriter(f, fieldnames=list(rows[0])); writer.writeheader(); writer.writerows(rows)
    shipments = load_json(j)
    assert shipments == load_csv(c)
    expected_quote = {
        'items': [
            {'reference': 'x', 'zone': 'south', 'origin_zone': 'south', 'destination_zone': 'south', 'base_cents': 500, 'surcharge_cents': 200, 'total_cents': 700},
            {'reference': 'y', 'zone': 'domestic', 'base_cents': 600, 'surcharge_cents': 0, 'total_cents': 600},
        ],
        'total_cents': 1300,
    }
    expected_manifest = [
        {'reference': 'x', 'zone': 'south', 'origin_zone': 'south', 'destination_zone': 'south', 'weight_kg': 1, 'total_cents': 700},
        {'reference': 'y', 'zone': 'domestic', 'weight_kg': 2, 'total_cents': 600},
    ]
    for path, fmt in [(j, 'json'), (c, 'csv')]:
        for command, expected in [('quote', expected_quote), ('manifest', expected_manifest)]:
            run = subprocess.run([sys.executable, '-m', 'parcel.cli', command, str(path), '--format', fmt], text=True, capture_output=True)
            assert run.returncode == 0, run.stderr
            assert json.loads(run.stdout) == expected
    rows[0]['destination_zone'] = None
    j.write_text(json.dumps(rows))
    run = subprocess.run([sys.executable, '-m', 'parcel.cli', 'quote', str(j)], text=True, capture_output=True)
    assert run.returncode != 0 and not run.stdout.strip()
