from decimal import Decimal
import pytest
from billing.normalize import normalize_invoice
from billing.reconcile import reconcile


def item(kind, price, quantity='1'):
    return {'sku': 'x', 'type': kind, 'quantity': quantity, 'unit_price': price}


@pytest.mark.parametrize('discount,items,expected', [
    (50, [item('sale', '0.25'), item('return', '0.07')], ['0.13', '-0.04']),
    (50, [item('return', '0.01'), item('return', '0.05')], ['-0.01', '-0.03']),
    (50, [item('return', '0.03'), item('return', '0.09')], ['-0.02', '-0.05']),
    (10, [item('return', '1.15'), item('sale', '1.15')], ['-1.04', '1.04']),
    (0, [item('return', '2.50', '3'), item('sale', '2.50', '3')], ['-7.50', '7.50']),
    (100, [item('return', '3.01')], ['0.00']),
    (25, [item('return', '0.99', '2')], ['-1.49']),
])
def test_signed_line_rounding(discount, items, expected):
    amounts = [Decimal(x) for x in expected]
    partner = sum(amounts, Decimal('0'))
    invoice = normalize_invoice({'number': 'T', 'discount_percent': discount,
                                 'partner_total': str(partner), 'items': items})
    result = reconcile(invoice)
    assert result['lines'] == amounts
    assert result['calculated'] == partner
    assert result['difference'] == 0


def test_difference_is_not_suppressed():
    invoice = normalize_invoice({'number': 'T', 'partner_total': '3.99',
        'items': [item('sale', '4.00')]})
    result = reconcile(invoice)
    assert result['partner'] == Decimal('3.99')
    assert result['difference'] == Decimal('0.01')


def test_reported_example():
    from billing.importer import load_invoice
    result = reconcile(load_invoice('examples/return.json'))
    assert result['calculated'] == Decimal('0.10')
    assert result['difference'] == Decimal('0.00')
