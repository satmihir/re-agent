"""Deterministic retry queue for the collection dispatcher.

The gateway itself is deliberately outside this package.  Operators supply a
local timestamp, and due work can be listed without changing the queue.  A
failed attempt is rescheduled using a bounded exponential delay.
"""

from datetime import timedelta
from .validation import identifier, integer, timestamp


class RetryQueue:
    def __init__(self, jobs=(), base_seconds=60, max_seconds=3600):
        integer(base_seconds, 'base seconds', 1)
        integer(max_seconds, 'max seconds', base_seconds)
        self.base_seconds = base_seconds
        self.max_seconds = max_seconds
        self._jobs = {}
        for job in jobs:
            self.add(job['id'], job['next_at'], job.get('attempt', 0))

    def add(self, job_id, next_at, attempt=0):
        identifier(job_id, 'job id')
        timestamp(next_at, 'next_at')
        integer(attempt, 'attempt', 0, 100)
        if job_id in self._jobs:
            raise ValueError('duplicate retry job')
        self._jobs[job_id] = {'id': job_id, 'next_at': next_at, 'attempt': attempt}

    def due(self, now):
        now = timestamp(now, 'now')
        ready = [dict(job) for job in self._jobs.values()
                 if timestamp(job['next_at']) < now]
        return sorted(ready, key=lambda job: (job['next_at'], job['id']))

    def fail(self, job_id, now):
        identifier(job_id, 'job id')
        moment = timestamp(now, 'now')
        if job_id not in self._jobs:
            raise ValueError('unknown retry job')
        job = self._jobs[job_id]
        delay = min(self.max_seconds, self.base_seconds * (2 ** job['attempt']))
        job['attempt'] += 1
        job['next_at'] = (moment + timedelta(seconds=delay)).isoformat(timespec='seconds')
        return dict(job)

    def complete(self, job_id):
        identifier(job_id, 'job id')
        if job_id not in self._jobs:
            raise ValueError('unknown retry job')
        return dict(self._jobs.pop(job_id))

    def snapshot(self):
        return sorted((dict(job) for job in self._jobs.values()), key=lambda job: job['id'])
