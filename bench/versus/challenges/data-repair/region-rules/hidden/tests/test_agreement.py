import json
from pathlib import Path
import pytest
from carrier.routing import route

P = Path(__file__).resolve().parents[1] / 'policies'


def q(region, day, postcode, goods='books', weight='1', wu='kg', length='80', lu='cm'):
    return route(P, region, day, postcode, goods, weight, wu, length, lu)


def test_alder_weight_and_other_restrictions():
    assert q('Alder', '2026-05-31', 'A100', weight='20.001') is None
    for day in ['2026-06-01', '2028-01-01']:
        assert q('Alder', day, 'A100', weight='30') == 'alder-parcel'
        assert q('Alder', day, 'A100', weight='30.001') is None
        assert q('Alder', day, 'A100', weight='66.2', wu='lb') is None
        assert q('Alder', day, 'A100', goods='batteries') is None
        assert q('Alder', day, 'A900') is None


def test_briar_goods_and_limits():
    assert q('Briar', '2026-06-30', 'B100', goods='perfume') is None
    assert q('Briar', '2026-07-01', 'B100', goods='perfume') == 'briar-road'
    assert q('Briar', '2027-01-01', 'B100', goods='frozen') is None
    assert q('Briar', '2027-01-01', 'B701', goods='perfume') is None
    assert q('Briar', '2027-01-01', 'B100', goods='perfume', weight='25.001') is None


def test_cobalt_postcode_exception_does_not_bypass_other_rules():
    assert q('Cobalt', '2026-05-14', 'C1410') is None
    assert q('Cobalt', '2026-05-15', 'C1410') == 'cobalt-depot'
    assert q('Cobalt', '2026-05-15', 'C1310') is None
    assert q('Cobalt', '2026-05-15', 'C900') is None
    assert q('Cobalt', '2026-05-15', 'C1410', goods='aerosols') is None
    assert q('Cobalt', '2026-05-15', 'C1410', weight='15.001') is None


def test_delta_dimensions():
    assert q('Delta', '2026-07-31', 'D1', length='120') == 'delta-line'
    assert q('Delta', '2026-08-01', 'D1', length='100') == 'delta-line'
    assert q('Delta', '2026-08-01', 'D1', length='100.001') is None
    assert q('Delta', '2026-08-01', 'D1', length='40', lu='in') is None
    assert q('Delta', '2026-08-01', 'D8', length='50') is None


def test_unaffected_and_customer_policy(tmp_path):
    assert q('Estuary', '2026-08-01', 'E701') == 'estuary-ferry'
    assert q('Estuary', '2026-08-01', 'E711') is None
    assert q('Isle', '2026-08-01', 'I100', goods='perfume') is None
    custom = {'region':'Alder', 'service':'custom', 'versions':[
        {'from':'2020-01-01', 'max_weight_g':1000, 'max_length_mm':100,
         'excluded_goods':['books'], 'blocked_prefixes':['X'], 'allowed_prefixes':['X2']}]}
    (tmp_path / 'customer.json').write_text(json.dumps(custom))
    assert route(tmp_path, 'Alder', '2026-12-01', 'X22', 'clothes', '1', 'kg', '10', 'cm') == 'custom'
    assert route(tmp_path, 'Alder', '2026-12-01', 'X22', 'books', '1', 'kg', '10', 'cm') is None
    assert route(tmp_path, 'Alder', '2026-12-01', 'X1', 'clothes', '1', 'kg', '10', 'cm') is None
    assert route(tmp_path, 'Alder', '2026-12-01', 'X22', 'clothes', '1.001', 'kg', '10', 'cm') is None
