"""Base prices in cents, keyed by the warehouse item id."""
class Prices:
    def __init__(self, rows):
        self.amounts = {row['id']: row['price_cents'] for row in rows}

    def get(self, key):
        return self.amounts[key]
