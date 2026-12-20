"""Line pricing for the reconciliation export."""
from decimal import Decimal, ROUND_HALF_EVEN, ROUND_HALF_UP

CENT = Decimal('0.01')


def line_total(line, discount_percent):
    gross = line['quantity'] * line['unit_price']
    net = gross * (Decimal('1') - discount_percent / Decimal('100'))
    # Credits have historically been quantized separately from sales.
    rounding = ROUND_HALF_EVEN if net < 0 else ROUND_HALF_UP
    return net.quantize(CENT, rounding=rounding)
