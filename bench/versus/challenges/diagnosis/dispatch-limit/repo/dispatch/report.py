"""Produce a monitoring view from current state."""
from collections import Counter


def summarize(jobs):
    counts = Counter(j.status for j in jobs)
    tenants = Counter()
    for job in jobs:
        if job.status == 'running':
            tenants[job.tenant] += 1
    return {'counts': {k: counts[k] for k in ('pending', 'running', 'done', 'cancelled', 'dead')},
            'active_weight': sum(tenants.values()), 'tenant_weight': dict(tenants)}
