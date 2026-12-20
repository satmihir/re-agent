"""Offline operator interface. All machine-readable commands return JSON."""

import argparse
import json
import sys
from pathlib import Path
from .importer import read_invoices
from .models import Invoice
from .pricing import quote
from .service import BillingService
from .store import Archive


def _json_file(path):
    with open(path, encoding='utf-8') as stream:
        return json.load(stream)


def main(argv=None):
    parser = argparse.ArgumentParser(description='Ledgerline billing console')
    commands = parser.add_subparsers(dest='command', required=True)
    imp = commands.add_parser('import', help='parse the order-desk CSV')
    imp.add_argument('file')
    pricing = commands.add_parser('quote', help='price one invoice JSON document')
    pricing.add_argument('file')
    report = commands.add_parser('statement', help='report an archive')
    report.add_argument('archive')
    report.add_argument('customer')
    report.add_argument('start')
    report.add_argument('end')
    receipt = commands.add_parser('receipt', help='show one invoice and its payment history')
    receipt.add_argument('archive')
    receipt.add_argument('invoice_id')
    audit = commands.add_parser('reconcile', help='review balances and unmatched payments')
    audit.add_argument('archive')
    next_id = commands.add_parser('next-id', help='allocate next invoice identifier')
    next_id.add_argument('archive')
    args = parser.parse_args(argv)
    try:
        if args.command == 'import':
            content = Path(args.file).read_text(encoding='utf-8')
            result = [invoice.to_dict() for invoice in read_invoices(content)]
        elif args.command == 'quote':
            document = _json_file(args.file)
            invoice = Invoice.from_dict(document['invoice'])
            result = quote(invoice, document.get('tiers', ()), document.get('tax_basis_points', 0))
        elif args.command == 'statement':
            result = BillingService.open(args.archive).statement(args.customer, args.start, args.end)
        elif args.command == 'receipt':
            result = BillingService.open(args.archive).receipt(args.invoice_id)
        elif args.command == 'reconcile':
            result = BillingService.open(args.archive).reconcile()
        else:
            result = Archive.load(args.archive).next_id()
    except (ValueError, KeyError, OSError, json.JSONDecodeError) as exc:
        print(f'billing: {exc}', file=sys.stderr)
        return 2
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
