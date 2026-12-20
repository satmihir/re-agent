from dispatch import Dispatch


def test_deduplication_is_per_tenant_and_survives_completion():
    d = Dispatch(5, {})
    a = d.enqueue('alpha', 'x', weight=2)
    assert d.enqueue('alpha', 'x', weight=1) == a
    b = d.enqueue('beta', 'x')
    assert b != a
    assert d.dispatch(1) == a
    assert d.ack(a)
    assert d.enqueue('alpha', 'x') == a


def test_capacity_and_skip_blocked_tenant():
    d = Dispatch(4, {'a': 2})
    a = d.enqueue('a', '1', weight=2)
    blocked = d.enqueue('a', '2', weight=1, priority=10)
    b = d.enqueue('b', '1', weight=2)
    assert d.dispatch(1) == blocked
    assert d.dispatch(1) == b
    assert d.dispatch(1) is None
    assert d.ack(blocked)
    assert d.ack(b)
    assert d.dispatch(1) == a


def test_same_priority_round_robin_and_fifo():
    d = Dispatch(10, {})
    a1 = d.enqueue('a', '1')
    a2 = d.enqueue('a', '2')
    b1 = d.enqueue('b', '1')
    assert [d.dispatch(1), d.dispatch(1), d.dispatch(1)] == [a1, b1, a2]


def test_cancel_running_releases_capacity_once():
    d = Dispatch(2, {})
    a = d.enqueue('a', '1', weight=2)
    b = d.enqueue('a', '2', weight=1)
    assert d.dispatch(1) == a
    assert d.cancel(a)
    assert not d.cancel(a)
    assert not d.ack(a)
    assert d.dispatch(1) == b


def test_retry_timing_and_attempt_limit():
    d = Dispatch(2, {}, retry_base=5, max_attempts=2)
    job = d.enqueue('a', 'key')
    assert d.dispatch(0) == job
    assert d.fail(job, 10)
    assert d.dispatch(14) is None
    assert d.dispatch(15) == job
    assert d.fail(job, 16)
    assert d.dispatch(100) is None
    assert d.report()['counts']['dead'] == 1


def test_night_service_window():
    d = Dispatch(2, {}, {'night': (22, 4)})
    job = d.enqueue('night', 'x')
    assert d.dispatch(21 * 3600) is None
    assert d.dispatch(22 * 3600) == job


def test_snapshot_retains_running_job_and_fairness():
    d = Dispatch(4, {})
    a = d.enqueue('a', '1')
    a2 = d.enqueue('a', '2')
    b = d.enqueue('b', '1')
    assert d.dispatch(1) == a
    restored = Dispatch.load(d.dump())
    assert restored.report()['counts']['running'] == 1
    assert restored.dispatch(1) == b
    assert restored.ack(a)
    assert restored.dispatch(1) == a2


def test_report_uses_capacity_units():
    d = Dispatch(10, {})
    a = d.enqueue('a', '1', weight=3)
    assert d.dispatch(1) == a
    assert d.report()['active_weight'] == 3
    assert d.report()['tenant_weight'] == {'a': 3}
