"""Volume discounts for account plans.

A plan has a list of independently configured breakpoints.  The highest
qualifying breakpoint wins; rates do not stack.  Keeping the selected tier in
an invoice quote makes the invoice explainable to support staff.
"""

from dataclasses import dataclass
from .money import percent
from .validation import integer, identifier


@dataclass(frozen=True)
class Tier:
    id: str
    minimum_cents: int
    basis_points: int

    def __post_init__(self):
        identifier(self.id, 'tier id')
        integer(self.minimum_cents, 'minimum cents', 0)
        integer(self.basis_points, 'basis points', 0, 10000)

    def to_dict(self):
        return {'id': self.id, 'minimum_cents': self.minimum_cents,
                'basis_points': self.basis_points}

    @classmethod
    def from_dict(cls, value):
        if not isinstance(value, dict):
            raise ValueError('invalid tier')
        try:
            return cls(value['id'], value['minimum_cents'], value['basis_points'])
        except KeyError as exc:
            raise ValueError(f'missing tier field {exc.args[0]}') from exc


def validate_tiers(tiers):
    if not isinstance(tiers, (list, tuple)):
        raise ValueError('tiers must be a sequence')
    normalized = [tier if isinstance(tier, Tier) else Tier.from_dict(tier)
                  for tier in tiers]
    if len({t.id for t in normalized}) != len(normalized):
        raise ValueError('duplicate tier id')
    if len({t.minimum_cents for t in normalized}) != len(normalized):
        raise ValueError('duplicate tier minimum')
    return sorted(normalized, key=lambda item: item.minimum_cents)


def select_tier(gross_cents, tiers):
    integer(gross_cents, 'gross cents', 0)
    selected = None
    for tier in validate_tiers(tiers):
        if gross_cents > tier.minimum_cents:
            selected = tier
    return selected


def discount_for(gross_cents, tiers):
    selected = select_tier(gross_cents, tiers)
    if selected is None:
        return {'tier': None, 'cents': 0}
    return {'tier': selected.id, 'cents': percent(gross_cents, selected.basis_points)}
