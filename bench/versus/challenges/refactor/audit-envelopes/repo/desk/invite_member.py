"""Invite a member to a workspace."""


def invite_member(members, sink, actor, member_id, email):
    if member_id in members or '@' not in email:
        raise ValueError('invalid invitation')
    members[member_id] = {'email': email, 'active': True}
    sink.record(actor, 'member.invited', f'member:{member_id}', {'email': email})
    return email
