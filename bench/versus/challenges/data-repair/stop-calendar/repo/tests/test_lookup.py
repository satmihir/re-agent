from timetable import departures


def test_regular_weekday():
    journeys = departures('Alder', '2026-12-23')
    assert any(x['route'] == 'A1' and x['time'] == '07:15' for x in journeys)


def test_closed_period_and_unknown_operator():
    assert departures('Alder', '2028-02-10') == []
    assert departures('Missing', '2026-12-23') == []


def test_weekend_is_separate_service():
    assert [x['route'] for x in departures('Bay', '2026-12-27')] == ['B4W']
