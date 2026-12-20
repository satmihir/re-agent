"""Deactivate an active member without removing their history."""


def disable_member(members, sink, actor, member_id):
    member = members[member_id]
    if not member['active']:
        raise ValueError('already disabled')
    member['active'] = False
    sink.record(actor, 'member.disabled', f'member:{member_id}', {'email': member['email']})
    return False
