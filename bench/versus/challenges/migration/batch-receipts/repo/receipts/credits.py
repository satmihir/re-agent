"""Credit can reduce a charge but cannot create a negative due."""
from .customers import balance


def apply(customers, customer, gross):
    amount = min(balance(customers, customer), gross)
    customers[customer] -= amount
    return amount
