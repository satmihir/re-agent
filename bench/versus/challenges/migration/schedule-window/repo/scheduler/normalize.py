"""Produce an independent normalized schedule."""
from copy import deepcopy
from .schema import validate


def normalize(schedule):
    return deepcopy(validate(schedule))
