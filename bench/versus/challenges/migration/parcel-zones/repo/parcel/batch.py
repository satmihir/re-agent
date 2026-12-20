"""Aggregate quotes without losing the booking order."""
from .quote import quote


def quote_batch(shipments):
    items = [quote(shipment) for shipment in shipments]
    return {'items': items, 'total_cents': sum(item['total_cents'] for item in items)}
