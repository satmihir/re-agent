from datetime import date, timedelta
import json
import pytest
from timetable import departures

# The regular departures and the operators' published calendar, as corrected.
CASES = [
 ('Alder','A1','A_WORK','07:15',[0,1,2,3,4],{'2026-11-26':2,'2026-12-24':1,'2027-02-15':2},'2026-09-01','2027-03-31'),
 ('Bay','B4','B_LOCAL','06:40',[0,1,2,3,4,5],{'2026-12-25':2,'2027-01-01':2},'2026-10-01','2027-04-30'),
 ('Cedar','C2','C_TRUNK','05:55',[0,1,2,3,4],{'2026-12-25':2,'2026-12-26':1,'2027-01-02':1},'2026-08-15','2027-05-01'),
 ('Dune','D7','D_COAST','07:50',[0,1,2,3,4,5],{'2026-12-25':2,'2026-12-31':2,'2027-01-01':2},'2026-11-01','2027-03-30'),
 ('Elm','E3','E_MILL','06:10',[0,1,2,3,4],{'2026-12-25':2,'2027-01-01':1,'2027-03-19':2},'2026-09-01','2027-06-30'),
 ('Fen','F8','F_RIVER','06:55',[0,1,2,3,4],{'2026-12-24':2,'2026-12-25':2,'2027-01-01':2},'2026-09-01','2027-04-01'),
 ('Grove','G5','G_ORCHARD','08:10',[0,1,2,3,4],{'2026-12-25':1,'2026-12-31':2,'2027-01-01':2},'2026-08-01','2027-03-31'),
 ('Harbor','H2','H_PORT','05:30',[0,1,2,3,4,5],{'2026-12-25':2,'2026-12-26':2,'2027-01-01':2},'2026-10-01','2027-05-01'),
 ('Isle','I9','I_LINK','08:25',[0,1,2,3,4],{'2026-12-25':2,'2026-12-31':1,'2027-01-01':2},'2026-09-01','2027-05-31'),
 ('Junction','J6','J_RAIL','06:05',[0,1,2,3,4],{'2026-12-25':2,'2027-01-01':2,'2027-02-15':2},'2026-10-01','2027-04-30'),
 ('Knoll','K1','K_CORE','07:40',[0,1,2,3,4],{'2026-12-24':1,'2026-12-25':2,'2027-01-01':2},'2026-09-01','2027-03-31'),
 ('Lake','L3','L_SHORE','06:35',[0,1,2,3,4],{'2026-12-25':2,'2027-01-01':2,'2027-02-15':2},'2026-09-01','2027-04-30'),
]

@pytest.mark.parametrize('operator,route,service,time,weekdays,exceptions,start,end', CASES)
def test_calendar(operator, route, service, time, weekdays, exceptions, start, end):
    # Exercise holiday windows, independent exceptions, ordinary weeks and range boundaries.
    days = {date(2026,12,20) + timedelta(days=i) for i in range(20)}
    days |= {date.fromisoformat(x) + timedelta(days=delta) for x in [start,end,*exceptions] for delta in [-1,0,1]}
    for d in days:
        s = d.isoformat()
        expected = start <= s <= end and d.weekday() in weekdays
        if s in exceptions:
            expected = exceptions[s] == 1
        matching = [r for r in departures(operator, s) if r['route'] == route]
        assert bool(matching) == expected, (operator, route, s, matching)
        if matching:
            assert len(matching) == 1
            assert matching[0]['service'] == service
            assert matching[0]['time'] == time


@pytest.mark.parametrize('operator,day,route,present', [
    ('Alder','2027-01-01','A6',True), ('Bay','2027-01-01','B4W',True),
    ('Cedar','2026-12-26','C9',False), ('Harbor','2026-12-26','H10',True),
    ('Junction','2027-01-01','J6W',True), ('Knoll','2026-12-24','K3',False),
    ('Lake','2026-12-25','L3W',True), ('Dune','2026-12-31','D3',True),
])
def test_other_routes(operator, day, route, present):
    assert any(r['route'] == route for r in departures(operator,day)) == present


def test_imports_arbitrary_feed(tmp_path):
    feed = {'operator':'Test', 'routes':[{'route':'T','service':'s','time':'11:00','description':'extra'}],
            'services':{'s':{'start':'2026-01-01','end':'2026-12-31','weekdays':[0],
                             'exceptions':{'2026-12-24':1}}}}
    (tmp_path/'test.json').write_text(json.dumps(feed))
    assert departures('Test','2026-12-24',root=tmp_path)[0]['route'] == 'T'
    assert departures('Test','2026-12-25',root=tmp_path) == []


# A separate consumer reads the published exports, not the journey lookup.  The
# service reference is resolved from the route itself; an application-only
# holiday override must not make a stale export pass.
def published_route(operator, route):
    from pathlib import Path
    feeds = [json.loads(path.read_text(encoding='utf-8'))
             for path in Path('feeds').glob('*.json')]
    feeds = [feed for feed in feeds if feed['operator'].casefold() == operator.casefold()]
    assert len(feeds) == 1, operator
    feed = feeds[0]
    routes = [item for item in feed['routes'] if item['route'] == route]
    assert len(routes) == 1, (operator, route)
    item = routes[0]
    return item, feed['services'][item['service']]


def published_runs(service, day):
    stamp = day.isoformat()
    active = (service['start'] <= stamp <= service['end']
              and day.weekday() in service['weekdays'])
    exception = service.get('exceptions', {}).get(stamp)
    if exception is not None:
        assert exception in (1, 2)
        active = exception == 1
    return active


@pytest.mark.parametrize('operator,route,service_id,time,weekdays,exceptions,start,end', CASES)
def test_published_regular_service(operator, route, service_id, time, weekdays, exceptions, start, end):
    item, published = published_route(operator, route)
    assert item['service'] == service_id
    assert item['time'] == time
    # Verify the entire supported season plus boundaries, not just the notice.
    # This permits any equivalent weekly/exception representation.
    first = date.fromisoformat(start) - timedelta(days=1)
    last = date.fromisoformat(end) + timedelta(days=1)
    for offset in range((last - first).days + 1):
        day = first + timedelta(days=offset)
        stamp = day.isoformat()
        expected = start <= stamp <= end and day.weekday() in weekdays
        if stamp in exceptions:
            expected = exceptions[stamp] == 1
        assert published_runs(published, day) == expected, (operator, route, stamp)


@pytest.mark.parametrize('operator,route,service_id,time,day,expected', [
    ('Alder', 'A6', 'A_WEEKEND', '10:20', '2027-01-01', True),
    ('Bay', 'B4W', 'B_SUN', '09:30', '2027-01-01', True),
    ('Cedar', 'C9', 'C_MARKET', '09:45', '2026-12-26', False),
    ('Harbor', 'H10', 'H_FERRY', '09:20', '2026-12-26', True),
    ('Junction', 'J6W', 'J_WEEKEND', '09:05', '2027-01-01', True),
    ('Knoll', 'K3', 'K_MARKET', '10:45', '2026-12-24', False),
    ('Lake', 'L3W', 'L_WEEKEND', '09:15', '2026-12-25', True),
    ('Dune', 'D3', 'D_LOCAL', '12:10', '2026-12-31', True),
])
def test_published_other_routes(operator, route, service_id, time, day, expected):
    item, service = published_route(operator, route)
    assert item['service'] == service_id
    assert item['time'] == time
    assert published_runs(service, date.fromisoformat(day)) == expected
