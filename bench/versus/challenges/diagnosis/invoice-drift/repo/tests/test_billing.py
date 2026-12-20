from decimal import Decimal
from billing.normalize import normalize_invoice
from billing.reconcile import reconcile


def test_sales_are_rounded_per_line():
    invoice = normalize_invoice({'number': 's1', 'discount_percent': 50,
        'partner_total': '0.26', 'items': [
            {'type': 'sale', 'sku': 'a', 'quantity': 1, 'unit_price': '0.25'},
            {'type': 'sale', 'sku': 'b', 'quantity': 1, 'unit_price': '0.25'}]})
    result = reconcile(invoice)
    assert result['lines'] == [Decimal('0.13'), Decimal('0.13')]
    assert result['difference'] == 0


def test_undiscounted_return():
    invoice = normalize_invoice({'number': 'r1', 'partner_total': '-2.50',
        'items': [{'type': 'return', 'sku': 'a', 'quantity': 2, 'unit_price': '1.25'}]})
    assert reconcile(invoice)['difference'] == 0
