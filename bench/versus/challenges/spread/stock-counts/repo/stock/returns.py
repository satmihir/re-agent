"""Receive a sellable customer return."""
from .receiving import receive


def accept_return(inventory, warehouse, sku, quantity):
    return receive(inventory, warehouse, sku, quantity)
