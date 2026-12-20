"""Service and inter-zone handling charges."""
def surcharge_cents(shipment):
    return (200 if shipment.express else 0) + (150 if shipment.zone != 'domestic' else 0)
