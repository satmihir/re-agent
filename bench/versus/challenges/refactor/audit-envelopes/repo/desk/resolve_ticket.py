"""Resolve a support ticket with a supplied resolution."""


def resolve_ticket(tickets, sink, actor, ticket_id, resolution):
    ticket = tickets[ticket_id]
    if ticket['status'] != 'open' or not resolution:
        raise ValueError('cannot resolve ticket')
    ticket['status'] = 'resolved'
    ticket['resolution'] = resolution
    sink.record(actor, 'ticket.resolved', f'ticket:{ticket_id}', {'resolution': resolution})
    return ticket['status']
