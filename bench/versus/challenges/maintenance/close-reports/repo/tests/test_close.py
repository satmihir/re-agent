from payroll.close import close_batch


def test_regular_close_and_quarter():
    report = close_batch({'quarter': '2026-Q1', 'employees': [{
        'employee': 'A', 'kind': 'hourly', 'rate': '20', 'weeks': [2400, 1800],
        'tax': {'cap': '100000', 'previous': '0', 'rate': '0.1'},
        'benefit': '100', 'travel': {'miles': 0, 'rate': 0, 'advance': 0}
    }], 'ledger': [{'employee': 'A', 'quarter': '2026-Q1', 'amount': '1200', 'kind': 'posting'},
                  {'employee': 'A', 'quarter': '2025-Q4', 'amount': '10', 'kind': 'posting'}]})
    assert report['payments'][0]['gross'] == '1400.00'
    assert report['payments'][0]['tax'] == '130.00'
    assert report['payments'][0]['net'] == '1170.00'
    assert report['quarter'] == {'A': '1200.00'}
