"""Allocate a whole-cent credit across invoice lines.

The accounting export needs each tax class to see the share of a global
credit applied to its lines.  We start with floor shares, then distribute the
remaining cents so that the result sums to the original credit exactly.
"""

from .validation import identifier, integer


def allocate(credit_cents, weights):
    """Return {line_id: credit_cents} for nonnegative line weights.

    Keys are unique identifiers, weights are gross line values.  A zero credit
    is allowed even when the total weight is zero; a positive credit cannot be
    larger than the total weight.  The input dictionary is not modified.
    """
    integer(credit_cents, 'credit', 0)
    if not isinstance(weights, dict):
        raise ValueError('weights must be a mapping')
    for key, weight in weights.items():
        identifier(key, 'line id')
        integer(weight, 'weight', 0)
    total = sum(weights.values())
    if credit_cents > total:
        raise ValueError('credit exceeds line total')
    allocation = {key: 0 for key in weights}
    if total == 0:
        return allocation

    remainders = []
    assigned = 0
    for key, weight in weights.items():
        share, remainder = divmod(credit_cents * weight, total)
        allocation[key] = share
        assigned += share
        remainders.append((remainder, key))
    # Stable identifier ordering is needed when two lines have equal remainders.
    remainders.sort(key=lambda item: (item[0], item[1]))
    for _, key in remainders[:credit_cents - assigned]:
        allocation[key] += 1
    return allocation


def allocate_lines(credit_cents, lines):
    weights = {}
    for line in lines:
        if line.id in weights:
            raise ValueError('duplicate line id')
        weights[line.id] = line.gross
    return allocate(credit_cents, weights)
