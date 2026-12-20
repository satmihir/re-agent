"""Serializable dispatch records."""
from dataclasses import dataclass


@dataclass
class Job:
    id: int
    tenant: str
    key: str
    weight: int
    priority: int
    ready_at: int
    sequence: int
    attempts: int = 0
    status: str = 'pending'
