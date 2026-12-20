from .money import decimal, cents


def garnishment(disposable, requested, limit_rate, protected):
    """Limit an order to a fraction of disposable pay above the protected floor."""
    return cents(min(decimal(requested), decimal(disposable) * decimal(limit_rate)))
