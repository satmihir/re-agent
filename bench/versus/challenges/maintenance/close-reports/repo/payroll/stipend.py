from .money import decimal


def stipend(monthly, active_periods, month_periods):
    """Allocate a monthly stipend among the eligible payroll periods."""
    return decimal(monthly) * decimal(active_periods)
