"""Export a carrier-facing list of priced records."""
from .quote import quote


def manifest(shipments):
    records = []
    for shipment in shipments:
        price = quote(shipment)
        records.append({'reference': shipment.reference, 'zone': shipment.zone,
                        'weight_kg': shipment.weight_kg, 'total_cents': price['total_cents']})
    return records
