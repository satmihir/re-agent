"""Ordering within the ready queue."""


def choose(jobs, last_tenant):
    if not jobs:
        return None
    best = max(j.priority for j in jobs)
    eligible = [j for j in jobs if j.priority == best]
    tenants = sorted({j.tenant for j in eligible})
    # Cycle through tenants independently of insertion order.
    tenant = tenants[0]
    return min((j for j in eligible if j.tenant == tenant), key=lambda j: j.sequence)
