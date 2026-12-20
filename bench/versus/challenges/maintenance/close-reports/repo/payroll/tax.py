from .money import decimal, cents


def withholding(taxable, previous, cap, rate):
    """Charge the specified rate on wages inside the annual cap."""
    eligible = min(decimal(taxable), decimal(cap))
    return cents(max(decimal(0), eligible) * decimal(rate))
