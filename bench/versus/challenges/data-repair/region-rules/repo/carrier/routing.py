"""Determine eligibility against a directory of effective-dated policies."""
from datetime import date
from decimal import Decimal, InvalidOperation
import json
from pathlib import Path


def _quantity(value, unit, factors):
    try:
        n = Decimal(str(value))
        factor = factors[unit]
    except (InvalidOperation, KeyError):
        raise ValueError('invalid quantity or unit') from None
    if not n.is_finite() or n < 0:
        raise ValueError('quantity must be finite and nonnegative')
    return n * factor


def route(policy_dir, region, dispatch, postcode, goods, weight, weight_unit, length, length_unit):
    day = date.fromisoformat(dispatch)
    grams = _quantity(weight, weight_unit, {'kg': Decimal('1000'), 'lb': Decimal('453.59237')})
    millimetres = _quantity(length, length_unit, {'cm': Decimal('10'), 'in': Decimal('25.4')})
    policy = None
    for path in Path(policy_dir).glob('*.json'):
        with path.open(encoding='utf-8') as source:
            candidate = json.load(source)
        if candidate['region'] == region:
            policy = candidate
            break
    if policy is None:
        raise ValueError('unknown region')
    versions = [v for v in policy['versions'] if date.fromisoformat(v['from']) <= day]
    if not versions:
        raise ValueError('no policy for date')
    rules = max(versions, key=lambda v: v['from'])
    blocked = any(postcode.startswith(p) for p in rules['blocked_prefixes'])
    allowed = any(postcode.startswith(p) for p in rules['allowed_prefixes'])
    if (grams > rules['max_weight_g'] or millimetres > rules['max_length_mm']
            or goods in rules['excluded_goods'] or (blocked and not allowed)):
        return None
    return policy['service']
