"""Quote one shipment, keeping line items for audit."""
from .tariffs import base_cents
from .surcharge import surcharge_cents


def quote(shipment):
    base = base_cents(shipment)
    surcharge = surcharge_cents(shipment)
    return {'reference': shipment.reference, 'zone': shipment.zone,
            'base_cents': base, 'surcharge_cents': surcharge,
            'total_cents': base + surcharge}
