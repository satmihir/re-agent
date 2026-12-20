"""In-memory interchange model. Values of structured fields are tuples."""
from dataclasses import dataclass, field

STRUCTURED = {'N', 'ADR'}


@dataclass(eq=True)
class Property:
    name: str
    value: str | tuple[str, ...]
    group: str = ''
    params: dict[str, tuple[str, ...]] = field(default_factory=dict)

    def as_dict(self):
        return {'name': self.name, 'value': list(self.value) if isinstance(self.value, tuple) else self.value,
                'group': self.group, 'params': {k: list(v) for k, v in self.params.items()}}

    @classmethod
    def from_dict(cls, data):
        value = data['value']
        if isinstance(value, list):
            value = tuple(value)
        return cls(data['name'], value, data.get('group', ''),
                   {k: tuple(v) for k, v in data.get('params', {}).items()})


@dataclass(eq=True)
class Card:
    properties: list[Property]

    def one(self, name):
        found = [p.value for p in self.properties if p.name == name and not p.group]
        if len(found) != 1 or not isinstance(found[0], str):
            raise ValueError(f'exactly one {name} required')
        return found[0]

    @property
    def uid(self):
        value = self.one('UID')
        if not value:
            raise ValueError('empty UID')
        return value

    @property
    def rev(self):
        value = self.one('REV')
        if not value.isascii() or not value.isdecimal():
            raise ValueError('REV must be a nonnegative integer')
        return int(value)

    @property
    def deleted(self):
        statuses = [p.value for p in self.properties if p.name == 'STATUS' and not p.group]
        if len(statuses) > 1 or any(s not in ('ACTIVE', 'DELETED') for s in statuses):
            raise ValueError('invalid STATUS')
        return statuses == ['DELETED']

    def validate(self):
        self.uid, self.rev, self.deleted

    def as_dict(self):
        return {'properties': [p.as_dict() for p in self.properties]}

    @classmethod
    def from_dict(cls, data):
        card = cls([Property.from_dict(p) for p in data['properties']])
        card.validate()
        return card


@dataclass
class ParseResult:
    cards: list[Card] = field(default_factory=list)
    errors: list[str] = field(default_factory=list)
