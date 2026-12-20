from .money import decimal


def hourly_pay(rate, minutes):
    """A workweek's minutes are converted to regular and premium hours."""
    hours = decimal(minutes) / 60
    regular = min(hours, decimal(40))
    overtime = max(hours - decimal(40), decimal(0))
    return decimal(rate) * (regular + overtime)
