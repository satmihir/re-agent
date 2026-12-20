"""Stage order-desk exports as one settlement batch.

A batch can include several CSV documents received on the same day.  It is
validated on an isolated archive before the caller chooses to save the result;
one of the original invoices, payments or journal entries are modified.
"""

from dataclasses import dataclass
from .importer import read_invoices
from .pricing import quote
from .store import Archive
from .validation import identifier, integer


@dataclass(frozen=True)
class BatchItem:
    source: str
    text: str

    def __post_init__(self):
        identifier(self.source, 'batch source')
        if not isinstance(self.text, str):
            raise ValueError('batch CSV must be text')


def stage(archive, items, tiers=(), tax_basis_points=0):
    """Return a staged archive and a reconciliation summary.

    Source names identify incoming files, not invoices, and cannot repeat.
    Invoice ids are unique across all sources and existing archive entries.
    Validating the full input before applying it ensures a failure in the last
    source never leaves earlier sources in the original archive.
    """
    if not isinstance(archive, Archive):
        raise ValueError('expected archive')
    integer(tax_basis_points, 'tax basis points', 0, 10000)
    items = list(items)
    if any(not isinstance(item, BatchItem) for item in items):
        raise ValueError('invalid batch item')
    sources = [item.source for item in items]
    if len(sources) != len(set(sources)):
        raise ValueError('duplicate batch source')
    existing = {invoice.id for invoice in archive.invoices()}
    staged = []
    summaries = []
    for item in items:
        invoices = read_invoices(item.text)
        for invoice in invoices:
            if invoice.id in existing:
                raise ValueError(f'duplicate invoice {invoice.id}')
            existing.add(invoice.id)
        quotes = [quote(invoice, tiers, tax_basis_points) for invoice in invoices]
        summaries.append({'source': item.source, 'invoice_count': len(invoices),
                          'gross_cents': sum(row['gross_cents'] for row in quotes),
                          'discount_cents': sum(row['discount_cents'] for row in quotes),
                          'tax_cents': sum(row['tax_cents'] for row in quotes),
                          'total_cents': sum(row['total_cents'] for row in quotes)})
        staged.extend(invoices)
    result = Archive.from_dict(archive.to_dict())
    for invoice in staged:
        result.add(invoice)
    return result, {'sources': summaries, 'invoice_count': len(staged),
                    'total_cents': sum(row['total_cents'] for row in summaries)}


def invoices_by_customer(archive):
    """Return deterministic invoice identifiers grouped for delivery."""
    if not isinstance(archive, Archive):
        raise ValueError('expected archive')
    result = {}
    for invoice in archive.invoices():
        result.setdefault(invoice.customer, []).append(invoice.id)
    return {customer: result[customer] for customer in sorted(result)}
