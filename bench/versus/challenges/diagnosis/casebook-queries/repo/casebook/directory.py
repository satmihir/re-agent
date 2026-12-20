"""An offline replacement for the external case-reference directory."""

class MetadataDirectory:
    def __init__(self, values=None):
        self.values = dict(values or {})
        self.calls = 0

    def get(self, case_id):
        self.calls += 1
        return self.values.get(case_id)

    def get_many(self, case_ids):
        self.calls += 1
        return {case_id: self.values.get(case_id) for case_id in case_ids}

    def update(self, case_id, reference):
        self.values[case_id] = reference

    def reset_counts(self):
        self.calls = 0
