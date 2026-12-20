"""Daily UTC service windows, in hours."""


def is_open(windows, tenant, now):
    if tenant not in windows:
        return True
    start, end = windows[tenant]
    hour = (now // 3600) % 24
    if start == end:
        return True
    if start < end:
        return start <= hour < end
    return hour >= start and hour < end
