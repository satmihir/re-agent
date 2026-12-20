"""Mutable in-memory accounting state and transaction copies."""
from copy import deepcopy
from .customers import create


class State:
    def __init__(self, credits):
        self.customers = create(credits)
        self.invoices = {}
        self.events = []

    def clone(self):
        return deepcopy(self)
