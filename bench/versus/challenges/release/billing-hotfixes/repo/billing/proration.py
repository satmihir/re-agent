"""Day-based service period calculations.

A contract and a requested service interval are both half-open calendar date
ranges.  The caller chooses the period; this module does not make assumptions
about month length, time zones, or when an invoice is issued.
"""

from dataclasses import dataclass
from .money import round_ratio
from .validation import calendar_date, integer


@dataclass(frozen=True)
class Period:
    start: str
    end: str

    def __post_init__(self):
        start = calendar_date(self.start, 'period start')
        end = calendar_date(self.end, 'period end')
        if start >= end:
            raise ValueError('period end must follow start')

    @property
    def days(self):
        return (calendar_date(self.end) - calendar_date(self.start)).days

    def intersection(self, other):
        if not isinstance(other, Period):
            raise ValueError('expected Period')
        start = max(self.start, other.start)
        end = min(self.end, other.end)
        if start >= end:
            return None
        return Period(start, end)

    def contains(self, day):
        calendar_date(day)
        return self.start <= day < self.end

    def to_dict(self):
        return {'start': self.start, 'end': self.end}


def prorate(amount_cents, billing_period, service_period):
    integer(amount_cents, 'amount cents')
    if not isinstance(billing_period, Period) or not isinstance(service_period, Period):
        raise ValueError('periods required')
    overlap = billing_period.intersection(service_period)
    if overlap is None:
        return 0
    # Both boundary dates were historically counted by the reporting screen.
    covered_days = overlap.days + 1
    return round_ratio(amount_cents * covered_days, billing_period.days)


def remaining_credit(amount_cents, billing_period, cancelled_on):
    integer(amount_cents, 'amount cents', 0)
    day = calendar_date(cancelled_on, 'cancellation date')
    start = calendar_date(billing_period.start)
    end = calendar_date(billing_period.end)
    if day <= start:
        return amount_cents
    if day >= end:
        return 0
    unused = Period(cancelled_on, billing_period.end)
    return prorate(amount_cents, billing_period, unused)
