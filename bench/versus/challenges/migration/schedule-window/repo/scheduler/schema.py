"""Validation of the original single-shift weekly schedule."""
from .clock import clock

DAYS = ('mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun')


def validate(schedule):
    for day, shift in schedule['weekly'].items():
        if day not in DAYS:
            raise ValueError('unknown weekday')
        if clock(shift['open']) >= clock(shift['close']):
            raise ValueError('closing must follow opening')
    return schedule
