"""The public desk API coordinates separately stored stock, prices and audit."""
from .reconcile import reconcile
from .stock import Stock
from .prices import Prices
from .promotions import Promotions
from .audit import Audit
from .lookup import lookup
from .inventory import inventory
from .price_export import price_list
from .reservations import reserve
from .snapshot import dump_snapshot, merge_snapshot
from .partners import Partners
from .transfers import transfer
from .bookings import book


class Catalog:
    def __init__(self, rows):
        records = reconcile(rows)
        self.items = {row['id']: row for row in records}
        self.stock = Stock(records)
        self.prices = Prices(records)
        self.promotions = Promotions()
        self.audit = Audit()
        self.partners = Partners(self)
        self.bookings = {}

    def lookup(self, reference):
        return lookup(self, reference)

    def set_promotion(self, reference, price_cents):
        # A promotion must refer to an existing item.
        self.lookup(reference)
        self.promotions.set(reference, price_cents)

    def reserve(self, lines):
        allocations = reserve(self.stock, lines)
        self.audit.reserved(allocations)
        return allocations

    def import_partner(self, path):
        self.partners.import_file(path)

    def partner_inventory(self, partner):
        return self.partners.export(partner)

    def transfer(self, source, destination, quantity):
        return transfer(self, source, destination, quantity)

    def book(self, order_id, lines):
        return book(self, order_id, lines)

    def merge(self, path):
        merge_snapshot(self, path)

    def inventory(self):
        return inventory(self)

    def price_list(self):
        return price_list(self)

    def audit_log(self):
        return self.audit.export()

    def save(self, path):
        dump_snapshot(self, path)
