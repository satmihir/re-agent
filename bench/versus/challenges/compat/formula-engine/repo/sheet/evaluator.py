"""Evaluate parsed expressions against a workbook lookup."""
from .addresses import rectangle
from .errors import is_error
from .functions import call, number


def evaluate(node, lookup):
    kind = node[0]
    if kind == 'literal':
        return node[1]
    if kind == 'ref':
        return lookup(node[1])
    if kind == 'range':
        return [lookup(node[1]), lookup(node[2])]
    if kind == 'call':
        return call(node[1], node[2], lambda child: evaluate(child, lookup))
    if kind == 'unary':
        value = evaluate(node[2], lookup)
        if is_error(value):
            return value
        if not number(value):
            return '#VALUE!'
        return value if node[1] == '+' else -value
    left = evaluate(node[2], lookup)
    if is_error(left):
        return left
    right = evaluate(node[3], lookup)
    if is_error(right):
        return right
    op = node[1]
    if isinstance(left, list) or isinstance(right, list):
        return '#VALUE!'
    if op in ('=', '<>'):
        return (left == right) if op == '=' else (left != right)
    if op in ('<', '<=', '>', '>='):
        if not ((number(left) and number(right)) or
                (isinstance(left, str) and isinstance(right, str))):
            return '#VALUE!'
        return {'<': lambda: left < right, '<=': lambda: left <= right,
                '>': lambda: left > right, '>=': lambda: left >= right}[op]()
    if not number(left) or not number(right):
        return '#VALUE!'
    if op == '+':
        return left + right
    if op == '-':
        return left - right
    if op == '*':
        return left * right
    if right == 0:
        return '#DIV/0!'
    return left / right
