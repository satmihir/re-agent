"""Read the partner's JSON invoice format."""
import json
from pathlib import Path
from .normalize import normalize_invoice


def load_invoice(path):
    return normalize_invoice(json.loads(Path(path).read_text()))
