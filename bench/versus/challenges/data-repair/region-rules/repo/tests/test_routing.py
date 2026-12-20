from pathlib import Path
import pytest
from carrier.routing import route

P = Path(__file__).resolve().parents[1] / 'policies'


def quote(region, day, postcode, goods, weight, weight_unit='kg', length=80, length_unit='cm'):
    return route(P, region, day, postcode, goods, weight, weight_unit, length, length_unit)


def test_existing_agreement_and_units():
    assert quote('Alder', '2026-05-31', 'A100', 'books', 20) == 'alder-parcel'
    assert quote('Alder', '2026-05-31', 'A100', 'books', '20.001') is None
    assert quote('Delta', '2026-07-31', 'D100', 'books', 1, length=120) == 'delta-line'
    assert quote('Delta', '2026-07-31', 'D100', 'books', 1, length='47.2440945', length_unit='in') is None
    assert quote('Cobalt', '2026-05-14', 'C1410', 'books', 1) is None


def test_invalid_input():
    with pytest.raises(ValueError): quote('Alder', '2026-01-01', 'A1', 'books', 1, 'stone')
    with pytest.raises(ValueError): quote('Unknown', '2026-01-01', 'A1', 'books', 1)
    with pytest.raises(ValueError): quote('Alder', '2020-01-01', 'A1', 'books', 1)
