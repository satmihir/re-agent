"""Versioned import store; tombstones prevent stale resurrection."""
import json
from pathlib import Path

from .model import Card


class ContactStore:
    def __init__(self, cards=()):
        self.records = {}
        self.merge(cards)

    def merge(self, cards):
        changed = 0
        for card in cards:
            card.validate()
            old = self.records.get(card.uid)
            if old is None or card.rev >= old.rev:
                if card.deleted:
                    self.records.pop(card.uid, None)
                else:
                    self.records[card.uid] = card
                changed += 1
        return changed

    def active(self):
        return [self.records[uid] for uid in sorted(self.records) if not self.records[uid].deleted]

    def save(self, path):
        data = [self.records[uid].as_dict() for uid in sorted(self.records)]
        Path(path).write_text(json.dumps(data, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')

    @classmethod
    def load(cls, path):
        path = Path(path)
        if not path.exists():
            return cls()
        data = json.loads(path.read_text(encoding='utf-8'))
        return cls(Card.from_dict(item) for item in data)
