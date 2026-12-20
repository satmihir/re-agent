import pytest
from fees.quote import fee


def test_prior_schedule_and_rounding():
    assert fee('Alder', 'business', '2026-03-31', 1_000_000, 100_000) == 340
    assert fee('Alder', 'business', '2025-04-01', 0, 1250) == 5
    assert fee('Flint', 'community', '2026-03-31', 0, 100_000) == 190


def test_boundary_and_errors():
    assert fee('Port Vale', 'standard', '2025-06-01', 999_999, 100_000) == 310
    assert fee('Port Vale', 'standard', '2025-06-01', 1_000_000, 100_000) == 280
    with pytest.raises(ValueError): fee('Alder', 'business', '2020-01-01', 0, 1)
    with pytest.raises(ValueError): fee('Alder', 'other', '2026-01-01', 0, 1)
    with pytest.raises(ValueError): fee('Alder', 'business', '2026-01-01', -1, 1)
