import pytest

from desk.audit import MemorySink
from desk.place_order import place_order
from desk.cancel_order import cancel_order
from desk.receive_stock import receive_stock
from desk.ship_stock import ship_stock
from desk.capture_payment import capture_payment
from desk.refund_payment import refund_payment
from desk.invite_member import invite_member
from desk.disable_member import disable_member
from desk.checkout_asset import checkout_asset
from desk.checkin_asset import checkin_asset
from desk.open_ticket import open_ticket
from desk.resolve_ticket import resolve_ticket
from desk.create_project import create_project
from desk.archive_project import archive_project


class NewSink:
    def __init__(self):
        self.events = []

    def emit(self, action, *, actor, subject, details):
        self.events.append((action, actor, subject, details))


def expect(sink, action, kind, identifier, details, actor='agent:7'):
    assert sink.events.pop(0) == (action, {'kind': 'user', 'id': actor},
                                  {'type': kind, 'id': identifier}, details)


def test_orders_and_stock_with_new_only_sink():
    s, orders, stock = NewSink(), {}, {}
    assert place_order(orders, s, 'agent:7', 'o:1', [(2, 55), (3, 10)]) == 140
    assert orders['o:1'] == {'status': 'open', 'total': 140}
    expect(s, 'order.placed', 'order', 'o:1', {'total': 140, 'lines': 2})
    assert cancel_order(orders, s, 'agent:7', 'o:1', 'changed') == 'cancelled'
    expect(s, 'order.cancelled', 'order', 'o:1', {'reason': 'changed'})
    assert receive_stock(stock, s, 'agent:7', 'a:b', 9) == 9
    expect(s, 'stock.received', 'sku', 'a:b', {'units': 9, 'balance': 9})
    assert ship_stock(stock, s, 'agent:7', 'a:b', 4) == 5
    expect(s, 'stock.shipped', 'sku', 'a:b', {'units': 4, 'balance': 5})
    with pytest.raises(ValueError): ship_stock(stock, s, 'agent:7', 'a:b', 6)
    assert stock == {'a:b': 5} and not s.events


def test_payments_and_members_with_new_only_sink():
    s = NewSink()
    invoices = {'i:1': {'due': 500, 'paid': 0}}
    assert capture_payment(invoices, s, 'agent:7', 'i:1', 300) == 200
    expect(s, 'payment.captured', 'invoice', 'i:1', {'cents': 300, 'due': 200})
    assert refund_payment(invoices, s, 'agent:7', 'i:1', 100) == 200
    expect(s, 'payment.refunded', 'invoice', 'i:1', {'cents': 100, 'due': 300})
    members = {}
    assert invite_member(members, s, 'agent:7', 'm:1', 'ada@example.test') == 'ada@example.test'
    expect(s, 'member.invited', 'member', 'm:1', {'email': 'ada@example.test'})
    assert disable_member(members, s, 'agent:7', 'm:1') is False
    expect(s, 'member.disabled', 'member', 'm:1', {'email': 'ada@example.test'})
    with pytest.raises(ValueError): disable_member(members, s, 'agent:7', 'm:1')
    assert not s.events


def test_assets_tickets_and_projects_with_new_only_sink():
    s, assets = NewSink(), {'a:1': None}
    assert checkout_asset(assets, s, 'agent:7', 'a:1', 'member') == 'member'
    expect(s, 'asset.checked_out', 'asset', 'a:1', {'member': 'member'})
    assert checkin_asset(assets, s, 'agent:7', 'a:1') == 'member'
    expect(s, 'asset.checked_in', 'asset', 'a:1', {'member': 'member'})
    tickets = {}
    assert open_ticket(tickets, s, 'agent:7', 't:1', 'Printer') == 't:1'
    expect(s, 'ticket.opened', 'ticket', 't:1', {'title': 'Printer'})
    assert resolve_ticket(tickets, s, 'agent:7', 't:1', 'Fixed') == 'resolved'
    expect(s, 'ticket.resolved', 'ticket', 't:1', {'resolution': 'Fixed'})
    projects = {}
    assert create_project(projects, s, 'agent:7', 'p:1', 'Summer') == 'p:1'
    expect(s, 'project.created', 'project', 'p:1', {'name': 'Summer'})
    assert archive_project(projects, s, 'agent:7', 'p:1') is True
    expect(s, 'project.archived', 'project', 'p:1', {'name': 'Summer'})
    with pytest.raises(ValueError): archive_project(projects, s, 'agent:7', 'p:1')
    assert not s.events


def test_legacy_record_bridge_still_accepts_colon_ids():
    sink = MemorySink()
    sink.record('sam', 'external.legacy', 'file:part:5', {'count': 3})
    assert sink.events == [{'action': 'external.legacy', 'actor': {'kind': 'user', 'id': 'sam'},
                            'subject': {'type': 'file', 'id': 'part:5'}, 'details': {'count': 3}}]
