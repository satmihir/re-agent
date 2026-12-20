"""Facade shared by batch imports, reports and the command-line console."""

from .batch import stage
from .discounts import validate_tiers
from .importer import read_invoices
from .models import Invoice
from .pricing import quote
from .reconcile import reconcile
from .receipts import receipt
from .statements import statement
from .store import Archive
from .validation import integer, identifier


class BillingService:
    def __init__(self, archive=None, tiers=(), tax_basis_points=0):
        self.archive = archive if archive is not None else Archive()
        if not isinstance(self.archive, Archive):
            raise ValueError('expected archive')
        self.tiers = validate_tiers(tiers)
        self.tax_basis_points = integer(tax_basis_points, 'tax basis points', 0, 10000)

    def quote(self, invoice):
        if isinstance(invoice, dict):
            invoice = Invoice.from_dict(invoice)
        return quote(invoice, self.tiers, self.tax_basis_points)

    def import_csv(self, text):
        """Validate the entire input and check collisions before adding any row."""
        invoices = read_invoices(text)
        existing = {invoice.id for invoice in self.archive.invoices()}
        if any(invoice.id in existing for invoice in invoices):
            raise ValueError('invoice already in archive')
        for invoice in invoices:
            self.archive.add(invoice)
        return [invoice.to_dict() for invoice in invoices]

    def stage_batch(self, items):
        """Validate incoming sources without changing this service's archive."""
        return stage(self.archive, items, self.tiers, self.tax_basis_points)

    def reconcile(self):
        return reconcile(self.archive, self.tiers, self.tax_basis_points)

    def receipt(self, invoice_id):
        invoice = self.archive.get(invoice_id)
        return receipt(invoice, self.archive.ledger, self.tiers, self.tax_basis_points)

    def capture(self, key, payment):
        invoice = self.archive.get(payment['invoice_id'])
        identifier(invoice.customer, 'customer')
        return self.archive.ledger.capture(key, payment)

    def refund(self, key, refund):
        return self.archive.ledger.refund(key, refund)

    def statement(self, customer, start, end):
        invoices = self.archive.invoices()
        by_id = {invoice.id: invoice for invoice in invoices}
        invoice_rows = []
        for invoice in invoices:
            result = self.quote(invoice)
            invoice_rows.append({'id': invoice.id, 'customer': invoice.customer,
                                 'date': invoice.issued,
                                 'amount_cents': result['total_cents']})
        ledger = self.archive.ledger.snapshot()
        payment_rows = []
        payment_invoice = {}
        for payment in ledger['payments']:
            invoice = by_id.get(payment['invoice_id'])
            if invoice is None:
                raise ValueError('payment refers to unknown invoice')
            payment_invoice[payment['id']] = invoice
            payment_rows.append({'id': payment['id'], 'customer': invoice.customer,
                                 'date': payment['date'],
                                 'amount_cents': payment['amount_cents']})
        refund_rows = []
        for refund in ledger['refunds']:
            invoice = payment_invoice.get(refund['payment_id'])
            if invoice is None:
                raise ValueError('refund refers to unknown payment')
            refund_rows.append({'id': refund['id'], 'customer': invoice.customer,
                                'date': refund['date'],
                                'amount_cents': refund['amount_cents']})
        return statement(customer, start, end, invoice_rows, payment_rows, refund_rows)

    @classmethod
    def open(cls, filename, tiers=(), tax_basis_points=0):
        return cls(Archive.load(filename), tiers, tax_basis_points)

    def save(self, filename):
        self.archive.save(filename)
