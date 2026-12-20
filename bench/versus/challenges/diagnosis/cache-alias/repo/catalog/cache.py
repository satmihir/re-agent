class PreviewCache:
    """Small in-process cache. Values are copied so callers cannot mutate entries."""

    def __init__(self):
        self._entries = {}

    def get(self, key):
        value = self._entries.get(key)
        return None if value is None else value.copy()

    def put(self, key, value):
        self._entries[key] = value.copy()

    def clear(self):
        self._entries.clear()
