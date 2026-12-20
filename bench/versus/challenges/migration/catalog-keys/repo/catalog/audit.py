"""Append-only reservation events for the desk audit export."""
class Audit:
    def __init__(self):
        self.events = []

    def reserved(self, allocations):
        for allocation in allocations:
            self.events.append({'action': 'reserve', 'id': allocation['id'],
                                'quantity': allocation['quantity']})

    def export(self):
        return [dict(event) for event in self.events]
