"""USD cent arithmetic and conversion at the interchange boundary.

Rates are expressed in integer basis points.  This avoids context-dependent
Decimal precision in a large customer batch.  Money strings are intentionally
limited to two fractional digits instead of silently rounding an import.
"""

import re
from .validation import integer

_MONEY = re.compile(r'^(-?)(0|[1-9][0-9]*)(?:\.([0-9]{1,2}))?$')


def parse_money(value):
    if not isinstance(value, str):
        raise ValueError('money must be a decimal string')
    match = _MONEY.fullmatch(value)
    if match is None:
        raise ValueError('invalid USD amount')
    negative, whole, fraction = match.groups()
    result = int(whole) * 100 + int((fraction or '').ljust(2, '0'))
    return -result if negative else result


def format_money(cents):
    integer(cents, 'cents')
    sign = '-' if cents < 0 else ''
    cents = abs(cents)
    return f'{sign}{cents // 100}.{cents % 100:02d}'


def round_ratio(numerator, denominator):
    """Round a rational cent amount to the nearest cent, ties away from zero."""
    integer(numerator, 'numerator')
    integer(denominator, 'denominator', 1)
    return (numerator + denominator // 2) // denominator


def percent(cents, basis_points):
    integer(cents, 'cents')
    integer(basis_points, 'basis points', 0, 10000)
    return round_ratio(cents * basis_points, 10000)


def sum_cents(values):
    total = 0
    for value in values:
        total += integer(value, 'cents')
    return total


def checked_subtract(amount, deduction):
    integer(amount, 'amount', 0)
    integer(deduction, 'deduction', 0)
    if deduction > amount:
        raise ValueError('deduction exceeds amount')
    return amount - deduction
