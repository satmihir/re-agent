"""Daily service report."""
from datetime import date, datetime, timedelta
from .clock import moment, stamp
from .expand import expand


def daily(schedule, day):
    start = datetime.combine(date.fromisoformat(day), datetime.min.time())
    end = start + timedelta(days=1)
    intervals = expand(schedule, stamp(start), stamp(end))
    minutes = sum(int((moment(b) - moment(a)).total_seconds() // 60) for a, b in intervals)
    return {'date': day, 'minutes': minutes, 'intervals': [list(pair) for pair in intervals]}
