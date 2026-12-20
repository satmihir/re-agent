"""Customer account credit balances, in cents."""
from .identity import valid_id


def create(credits):
    if not isinstance(credits, dict):
        raise ValueError('invalid customers')
    result = {}
    for customer, credit in credits.items():
        if not valid_id(customer) or type(credit) is not int or credit < 0:
            raise ValueError('invalid customers')
        result[customer] = credit
    return result


def balance(customers, customer):
    if customer not in customers:
        raise ValueError('unknown_customer')
    return customers[customer]
