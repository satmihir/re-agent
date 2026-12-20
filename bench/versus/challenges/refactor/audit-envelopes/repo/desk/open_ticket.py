"""Open a support ticket with a nonempty subject."""


def open_ticket(tickets, sink, actor, ticket_id, title):
    if ticket_id in tickets or not title.strip():
        raise ValueError('invalid ticket')
    tickets[ticket_id] = {'title': title, 'status': 'open'}
    sink.record(actor, 'ticket.opened', f'ticket:{ticket_id}', {'title': title})
    return ticket_id
