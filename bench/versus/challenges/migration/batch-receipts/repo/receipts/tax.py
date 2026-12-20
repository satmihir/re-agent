"""Tax policy for a line item."""


def parse_rate(text):
    try:
        rate = int(text)
    except (ValueError, TypeError):
        raise ValueError('invalid_rate') from None
    if rate < 0 or rate > 10000:
        raise ValueError('invalid_rate')
    return rate


def tax_cents(subtotal, basis_points):
    return (subtotal * basis_points + 5000) // 10000
