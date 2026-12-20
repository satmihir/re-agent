# Parcel desk

The parcel package prices a booking and exports a carrier manifest. Prices are integer cents.
Imports accept JSON arrays or CSV with a header. `python -m parcel.cli quote fixtures/bookings.json`
prints a batch with line items; replace `quote` with `manifest` for the carrier export.
Use `--format csv` for the desk's CSV files. Run the test suite with `python -m pytest -q`.
