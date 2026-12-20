"""Return an asset and report its previous borrower."""


def checkin_asset(assets, sink, actor, asset_id):
    borrower = assets[asset_id]
    if borrower is None:
        raise ValueError('asset is not checked out')
    assets[asset_id] = None
    sink.record(actor, 'asset.checked_in', f'asset:{asset_id}', {'member': borrower})
    return borrower
