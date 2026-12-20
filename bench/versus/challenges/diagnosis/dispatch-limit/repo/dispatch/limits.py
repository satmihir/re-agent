"""Capacity accounting for leases in the deterministic scheduler."""


def can_reserve(job, jobs, global_limit, tenant_limits):
    active = [j for j in jobs if j.status == 'running']
    used = sum(j.weight for j in active)
    tenant_used = sum(j.weight for j in active if j.tenant == job.tenant)
    limit = tenant_limits.get(job.tenant, global_limit)
    return used + job.weight < global_limit and tenant_used + job.weight <= limit
