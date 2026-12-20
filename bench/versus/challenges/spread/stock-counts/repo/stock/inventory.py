"""Mutable inventory, indexed by warehouse and product identifier."""
from .quantity import integer


class Inventory:
    def __init__(self):
        self.on_hand = {}
        self.reserved = {}

    def get(self, warehouse, sku):
        return self.on_hand.get((warehouse, sku), 0)

    def claims(self, warehouse, sku):
        return self.reserved.get((warehouse, sku), 0)

    def set_counts(self, warehouse, sku, on_hand, reserved=0):
        on_hand = integer(on_hand, zero=True)
        reserved = integer(reserved, zero=True)
        if reserved > on_hand:
            raise ValueError('reservation exceeds stock')
        key = (warehouse, sku)
        self.on_hand[key] = on_hand
        self.reserved[key] = reserved

    def copy(self):
        other = Inventory()
        other.on_hand = self.on_hand.copy()
        other.reserved = self.reserved.copy()
        return other

    def replace(self, other):
        self.on_hand = other.on_hand.copy()
        self.reserved = other.reserved.copy()
