"""Stock is mutable independently of the product description."""
class Stock:
    def __init__(self, rows):
        self.quantities = {row['id']: row['stock'] for row in rows}

    def available(self, key):
        return self.quantities[key]

    def take(self, key, quantity):
        if self.available(key) < quantity:
            raise ValueError('insufficient stock')
        self.quantities[key] -= quantity

    def add(self, key, quantity):
        self.quantities[key] += quantity
