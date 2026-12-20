"""Portable compressed snapshots."""
import gzip
import json
from dataclasses import asdict
from .model import Job


def encode(coordinator):
    data = {'global_limit': coordinator.global_limit, 'tenant_limits': coordinator.tenant_limits,
            'windows': coordinator.windows, 'retry_base': coordinator.retry_base,
            'max_attempts': coordinator.max_attempts, 'jobs': [asdict(j) for j in coordinator.jobs],
            'next_id': coordinator.next_id, 'last_tenant': coordinator.last_tenant}
    return gzip.compress(json.dumps(data, sort_keys=True).encode(), mtime=0)


def decode(blob):
    data = json.loads(gzip.decompress(blob))
    data['jobs'] = [Job(**item) for item in data['jobs'] if item['status'] != 'running']
    return data
