def preview_key(merchant, sku, currency):
    """Build a compact, normalized key for a rendered preview."""
    return (merchant.casefold(), sku.casefold(), currency.upper())
