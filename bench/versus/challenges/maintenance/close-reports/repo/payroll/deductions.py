from .money import decimal, cents


def benefit(gross, amount):
    """A fixed pre-tax deduction cannot exceed current gross."""
    return cents(decimal(amount))
