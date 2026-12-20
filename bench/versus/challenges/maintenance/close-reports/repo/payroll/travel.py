from .money import decimal


def reimbursement(miles, rate, advance):
    """Return remaining mileage reimbursement after an advance."""
    return decimal(miles) * decimal(rate) + decimal(advance)
