"""Content fingerprints for record identity and interchange manifests."""
import hashlib
import json


def digest(value):
    """SHA256 over compact UTF-8 JSON."""
    encoded = json.dumps(value, ensure_ascii=False, separators=(',', ':'),
                         allow_nan=False).encode('utf-8')
    return hashlib.sha256(encoded).hexdigest()
