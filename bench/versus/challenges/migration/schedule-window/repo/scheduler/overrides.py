"""Lookup for the shift beginning on a given day."""
from .schema import DAYS


def shift_for(schedule, day):
    return schedule['weekly'].get(DAYS[day.weekday()])
