"""Shipment input model."""
from dataclasses import dataclass
from .zones import normalize


@dataclass
class Shipment:
    reference: str
    zone: str
    weight_kg: int
    express: bool = False

    def __post_init__(self):
        if not isinstance(self.reference, str) or not self.reference.strip():
            raise ValueError('reference required')
        self.zone = normalize(self.zone)
        if isinstance(self.weight_kg, bool) or not isinstance(self.weight_kg, int) or self.weight_kg < 1:
            raise ValueError('weight_kg must be a positive integer')
        if not isinstance(self.express, bool):
            raise ValueError('express must be boolean')
