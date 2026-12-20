"""Legacy amounts arrive as decimals and are rounded to cents."""
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP


def parse_cents(text):
    try:
        value = Decimal(text)
        if not value.is_finite() or value < 0:
            raise ValueError('invalid_subtotal')
        return int((value * 100).quantize(Decimal('1'), rounding=ROUND_HALF_UP))
    except (InvalidOperation, TypeError):
        raise ValueError('invalid_subtotal') from None
