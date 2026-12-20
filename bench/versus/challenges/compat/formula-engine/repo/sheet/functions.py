"""Function dispatch; IF is lazy to avoid errors in its unused branch."""
from .errors import is_error


def number(value):
    return isinstance(value, (int, float))


def call(name, args, evaluate):
    if name == 'IF':
        if len(args) != 3:
            return '#VALUE!'
        condition = evaluate(args[0])
        if is_error(condition):
            return condition
        if isinstance(condition, list):
            return '#VALUE!'
        yes = evaluate(args[1])
        no = evaluate(args[2])
        for result in (yes, no):
            if is_error(result):
                return result
        return yes if condition else no
    if name != 'SUM':
        return '#NAME?'
    if not args:
        return '#VALUE!'
    values = []
    for arg in args:
        result = evaluate(arg)
        for value in result if isinstance(result, list) else [result]:
            if is_error(value):
                return value
            if not number(value):
                return '#VALUE!'
            values.append(value)
    if name == 'SUM':
        return sum(values)
    return min(values) if name == 'MIN' else max(values)
