"""Expand weekly shifts to local civil datetimes."""
from datetime import datetime, timedelta
from .clock import clock, moment, stamp
from .normalize import normalize
from .overrides import shift_for


def expand(schedule, start, end):
    schedule = normalize(schedule)
    lo, hi = moment(start), moment(end)
    if lo >= hi:
        raise ValueError('empty range')
    result = []
    day = lo.date()
    while day <= hi.date():
        shift = shift_for(schedule, day)
        if shift:
            a = datetime.combine(day, clock(shift['open']))
            b = datetime.combine(day, clock(shift['close']))
            a, b = max(a, lo), min(b, hi)
            if a < b:
                result.append((stamp(a), stamp(b)))
        day += timedelta(days=1)
    return result
