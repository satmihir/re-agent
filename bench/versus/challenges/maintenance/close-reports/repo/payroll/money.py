from decimal import Decimal, ROUND_HALF_EVEN


def decimal(value):
    return Decimal(str(value))


def cents(value):
    return decimal(value).quantize(Decimal('0.01'), rounding=ROUND_HALF_EVEN)


def text(value):
    return format(cents(value), '.2f')
