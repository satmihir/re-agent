"""Summaries returned for legacy whole-batch imports."""


def summary(posted):
    return {'accepted': len(posted), 'gross_cents': sum(item['gross_cents'] for item in posted)}
