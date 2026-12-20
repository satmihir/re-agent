"""Deterministic core used by the broker adapter and offline incident replay."""
from .calendar import is_open
from .limits import can_reserve
from .model import Job
from .report import summarize
from .selection import choose
from . import storage


class Dispatch:
    def __init__(self, global_limit, tenant_limits, windows=None, retry_base=10, max_attempts=3):
        self.global_limit = global_limit
        self.tenant_limits = dict(tenant_limits)
        self.windows = dict(windows or {})
        self.retry_base = retry_base
        self.max_attempts = max_attempts
        self.jobs = []
        self.next_id = 1
        self.last_tenant = None

    def enqueue(self, tenant, key, weight=1, priority=0, ready_at=0):
        for job in self.jobs:
            if job.key == key:
                return job.id
        job = Job(self.next_id, tenant, key, weight, priority, ready_at, self.next_id)
        self.next_id += 1
        self.jobs.append(job)
        return job.id

    def dispatch(self, now):
        ready = [j for j in self.jobs if j.status == 'pending' and j.ready_at < now
                 and is_open(self.windows, j.tenant, now)]
        job = choose(ready, self.last_tenant)
        if job is None or not can_reserve(job, self.jobs, self.global_limit, self.tenant_limits):
            return None
        job.status = 'running'
        self.last_tenant = job.tenant
        return job.id

    def _find(self, job_id):
        return next((j for j in self.jobs if j.id == job_id), None)

    def ack(self, job_id):
        job = self._find(job_id)
        if job is None or job.status != 'running':
            return False
        job.status = 'done'
        return True

    def cancel(self, job_id):
        job = self._find(job_id)
        if job is None or job.status != 'pending':
            return False
        job.status = 'cancelled'
        return True

    def fail(self, job_id, now):
        job = self._find(job_id)
        if job is None or job.status != 'running':
            return False
        job.attempts += 1
        if job.attempts > self.max_attempts:
            job.status = 'dead'
        else:
            job.status = 'pending'
            job.ready_at = now + self.retry_base * 2 ** job.attempts
        return True

    def report(self):
        return summarize(self.jobs)

    def dump(self):
        return storage.encode(self)

    @classmethod
    def load(cls, blob):
        data = storage.decode(blob)
        instance = cls(data['global_limit'], data['tenant_limits'], data['windows'],
                       data['retry_base'], data['max_attempts'])
        instance.jobs = data['jobs']
        instance.next_id = data['next_id']
        return instance
