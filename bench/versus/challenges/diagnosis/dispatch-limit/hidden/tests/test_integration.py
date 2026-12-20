from dispatch import Dispatch


def test_scoped_keys_and_fifo_with_weighted_capacity():
    d = Dispatch(5, {'one': 3, 'two': 2})
    one = d.enqueue('one', 'same', 3, 9)
    assert d.enqueue('one', 'same', 1, 0) == one
    two = d.enqueue('two', 'same', 2, 2)
    assert one != two
    assert d.dispatch(0) == one
    assert d.dispatch(0) == two
    assert d.report()['active_weight'] == 5
    assert d.report()['tenant_weight'] == {'one': 3, 'two': 2}
    assert d.ack(one) and not d.ack(one)
    assert d.cancel(two) and not d.cancel(two)
    assert d.report()['active_weight'] == 0


def test_blocked_head_does_not_stop_other_tenant():
    d = Dispatch(6, {'a': 2})
    a = d.enqueue('a', 'busy', 2, 20)
    assert d.dispatch(0) == a
    blocked = d.enqueue('a', 'blocked', 1, 10)
    b = d.enqueue('b', 'available', 4, 0)
    assert d.dispatch(0) == b
    assert d.dispatch(0) is None
    assert d.ack(a)
    assert d.dispatch(0) == blocked


def test_round_robin_priority_and_removed_cursor():
    d = Dispatch(10, {})
    ids = [d.enqueue('b','1',priority=1), d.enqueue('b','2',priority=1),
           d.enqueue('d','1',priority=1), d.enqueue('a','1',priority=2)]
    assert d.dispatch(0) == ids[3]
    assert d.dispatch(0) == ids[0]
    assert d.dispatch(0) == ids[2]
    assert d.dispatch(0) == ids[1]


def test_backoff_cancellation_and_restart():
    d = Dispatch(3, {}, retry_base=7, max_attempts=3)
    x = d.enqueue('x','a',3,ready_at=100)
    assert d.dispatch(99) is None
    assert d.dispatch(100) == x
    assert d.fail(x, 100)
    assert d.dispatch(106) is None
    assert d.dispatch(107) == x
    assert d.fail(x, 110)
    restored = Dispatch.load(d.dump())
    assert restored.dispatch(123) is None
    assert restored.dispatch(124) == x
    assert restored.fail(x, 125)
    assert restored.report()['counts']['dead'] == 1
    assert not restored.fail(x, 126)
    assert restored.enqueue('x','a') == x
    assert d.report()['counts']['pending'] == 1


def test_calendar_boundaries_and_capacity_recovery():
    d = Dispatch(2, {}, {'night':(22,4), 'day':(9,17)})
    n = d.enqueue('night','n',2)
    daytime = d.enqueue('day','d',1)
    assert d.dispatch(4*3600) is None
    assert d.dispatch(9*3600) == daytime
    assert d.ack(daytime)
    assert d.dispatch(17*3600) is None
    assert d.dispatch(23*3600) == n
    snap = Dispatch.load(d.dump())
    assert snap.report()['active_weight'] == 2
    assert snap.cancel(n)
    assert snap.report()['active_weight'] == 0
    assert d.report()['active_weight'] == 2
