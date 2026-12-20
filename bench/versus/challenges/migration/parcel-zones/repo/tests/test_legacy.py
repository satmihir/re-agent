import json
import subprocess
import sys

from parcel import Shipment, load_csv, load_json, manifest, quote, quote_batch


def test_legacy_quotes():
    shipments = load_json('fixtures/bookings.json')
    assert shipments == load_csv('fixtures/bookings.csv')
    assert quote(shipments[0]) == {'reference': 'A-17', 'zone': 'domestic', 'base_cents': 600, 'surcharge_cents': 0, 'total_cents': 600}
    assert quote(shipments[1]) == {'reference': 'B-28', 'zone': 'north', 'base_cents': 1000, 'surcharge_cents': 350, 'total_cents': 1350}
    assert quote_batch(shipments)['total_cents'] == 1950
    assert manifest(shipments)[1] == {'reference': 'B-28', 'zone': 'north', 'weight_kg': 3, 'total_cents': 1350}


def test_command_line():
    result = subprocess.run([sys.executable, '-m', 'parcel.cli', 'manifest', 'fixtures/bookings.csv', '--format', 'csv'], capture_output=True, text=True, check=True)
    assert json.loads(result.stdout) == manifest(load_csv('fixtures/bookings.csv'))


def test_invalid_zone():
    import pytest
    with pytest.raises(ValueError):
        Shipment('A', 'moon', 1)
