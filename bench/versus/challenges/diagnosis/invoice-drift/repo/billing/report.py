"""Print a compact reconciliation report for a partner invoice."""
import sys
from .importer import load_invoice
from .reconcile import reconcile


def main(path):
    result = reconcile(load_invoice(path))
    print(f"{result['number']}: lines={result['lines']} calculated={result['calculated']} "
          f"partner={result['partner']} difference={result['difference']}")


if __name__ == '__main__':
    main(sys.argv[1])
