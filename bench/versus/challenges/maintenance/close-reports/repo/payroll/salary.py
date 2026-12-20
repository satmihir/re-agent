from .money import decimal


def salary_pay(annual, paid_days, period_days):
    """Annual salary is divided over 26 biweekly periods."""
    return decimal(annual) / 26 * (int(paid_days) // int(period_days))
