"""Invoice value objects used by the importer, pricing engine and reports."""

from dataclasses import dataclass, field
from .validation import identifier, text, integer, boolean, calendar_date, string_map


@dataclass(frozen=True)
class Line:
    id: str
    description: str
    quantity: int
    unit_cents: int
    taxable: bool = True

    def __post_init__(self):
        identifier(self.id, 'line id')
        text(self.description, 'description')
        integer(self.quantity, 'quantity', 1, 1000000)
        integer(self.unit_cents, 'unit cents', 0, 10**12)
        boolean(self.taxable, 'taxable')

    @property
    def gross(self):
        return self.quantity * self.unit_cents

    def to_dict(self):
        return {'id': self.id, 'description': self.description,
                'quantity': self.quantity, 'unit_cents': self.unit_cents,
                'taxable': self.taxable}

    @classmethod
    def from_dict(cls, record):
        if not isinstance(record, dict):
            raise ValueError('line must be an object')
        try:
            return cls(record['id'], record['description'], record['quantity'],
                       record['unit_cents'], record.get('taxable', True))
        except KeyError as exc:
            raise ValueError(f'missing line field {exc.args[0]}') from exc


@dataclass(frozen=True)
class Invoice:
    id: str
    customer: str
    issued: str
    lines: tuple
    adjustment_cents: int = 0
    metadata: dict = field(default_factory=dict)

    def __post_init__(self):
        identifier(self.id, 'invoice id')
        identifier(self.customer, 'customer')
        calendar_date(self.issued, 'issued')
        integer(self.adjustment_cents, 'adjustment cents')
        if not isinstance(self.lines, tuple) or not self.lines:
            raise ValueError('invoice must contain at least one line')
        if any(not isinstance(line, Line) for line in self.lines):
            raise ValueError('invalid invoice line')
        ids = [line.id for line in self.lines]
        if len(ids) != len(set(ids)):
            raise ValueError('duplicate invoice line id')
        # Defensive copy: callers may keep and mutate the incoming dictionary.
        object.__setattr__(self, 'metadata', string_map(self.metadata))

    def to_dict(self):
        return {'id': self.id, 'customer': self.customer, 'issued': self.issued,
                'lines': [line.to_dict() for line in self.lines],
                'adjustment_cents': self.adjustment_cents,
                'metadata': dict(self.metadata)}

    @classmethod
    def from_dict(cls, record):
        if not isinstance(record, dict):
            raise ValueError('invoice must be an object')
        try:
            raw_lines = record['lines']
            if not isinstance(raw_lines, list):
                raise ValueError('lines must be a list')
            return cls(record['id'], record['customer'], record['issued'],
                       tuple(Line.from_dict(line) for line in raw_lines),
                       record.get('adjustment_cents', 0), record.get('metadata', {}))
        except KeyError as exc:
            raise ValueError(f'missing invoice field {exc.args[0]}') from exc
