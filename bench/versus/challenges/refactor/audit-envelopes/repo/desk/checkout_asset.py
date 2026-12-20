"""Loan an available asset to a member."""


def checkout_asset(assets, sink, actor, asset_id, member_id):
    if assets[asset_id] is not None or not member_id:
        raise ValueError('asset unavailable')
    assets[asset_id] = member_id
    sink.record(actor, 'asset.checked_out', f'asset:{asset_id}', {'member': member_id})
    return member_id
