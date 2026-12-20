"""Measure SELECT and directory calls for representative screen requests."""
import argparse
from .app import Casebook
from .seed import office


class Counter:
    def __init__(self):
        self.selects = 0

    def __call__(self, statement):
        sql = statement.lstrip().upper()
        if sql.startswith('SELECT') or sql.startswith('WITH'):
            self.selects += 1


def measure(db, directory, operation):
    counter = Counter()
    directory.reset_counts()
    db.set_trace_callback(counter)
    try:
        value = operation()
    finally:
        db.set_trace_callback(None)
    return value, counter.selects, directory.calls


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cases', type=int, default=1200)
    args = parser.parse_args()
    db, directory = office(args.cases)
    app = Casebook(db, directory)
    ids = list(range(1, 101))
    operations = [
        ('list', lambda: app.list(1, 'open', 30, 5)),
        ('contacts', lambda: app.contacts(1, ids)),
        ('attachments', lambda: app.attachments(1, ids)),
        ('feed', lambda: app.feed(1, ids)),
        ('facets', lambda: app.facets(1)),
        ('queue', lambda: app.queue(1, 30, 5)),
        ('metadata', lambda: app.metadata(1, ids)),
    ]
    for label, operation in operations:
        value, selects, calls = measure(db, directory, operation)
        print(f'{label:12} SELECTs={selects:5} directory={calls:3} rows={len(value)}')


if __name__ == '__main__':
    main()
