"""Prices in integer cents, per booking plus per whole kilogram."""
def base_cents(shipment):
    booking = 400 if shipment.zone == 'domestic' else 700
    return booking + 100 * shipment.weight_kg
