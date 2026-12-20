import pytest
from fees.quote import fee


@pytest.mark.parametrize('region,account,old,new', [
    ('Alder', 'business', [38,34,29,25], [31,27,22,18]),
    ('Flint', 'community', [19,16,13,10], [14,12,10,8]),
    ('Port Vale', 'standard', [31,28,24,20], [26,23,19,15]),
])
def test_notice_dates_and_boundaries(region, account, old, new):
    for day, rates in [('2026-03-31', old), ('2026-04-01', new), ('2027-01-01', new)]:
        for volume, i in [(0, 0), (999999, 0), (1000000, 1), (4999999, 1), (5000000, 2), (19999999, 2), (20000000, 3), (10**10, 3)]:
            assert fee(region, account, day, volume, 100000) == rates[i] * 10
    assert fee(region, account, '2026-04-01', 0, 5000) == (new[0] + 1) // 2


@pytest.mark.parametrize('region,account,rates', [
    ('Alder','standard',[29,26,22,18]), ('Alder','community',[17,14,11,9]),
    ('Flint','business',[37,33,28,24]), ('Port Vale','community',[18,15,12,9]),
    ('Kestrel','business',[41,36,31,27]), ('Marsh','standard',[33,29,25,21]),
])
def test_unaffected_rates(region, account, rates):
    for date in ['2025-01-01', '2026-03-31', '2026-04-01', '2028-01-01']:
        for volume, rate in zip([0, 1000000, 5000000, 20000000], rates):
            assert fee(region, account, date, volume, 100000) == rate * 10
