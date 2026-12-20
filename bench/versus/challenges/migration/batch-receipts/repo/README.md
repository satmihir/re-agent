# Batch invoice import

The batch importer creates invoices and applies customer credits. Use `Service` for in-process integrations; checkpoints can be saved and restored. It accepts CSV or JSON files using the command line. The legacy engine treats a batch as one transaction: any error aborts the batch. The planned migration is described in [v2 policy](docs/v2.md).

Run `python -m unittest discover -s tests -v` to run the local suite. CSV data uses the header `key,customer,invoice,subtotal,rate_bps`. Amounts are decimal major units and tax rates are basis points. All accounting uses integer cents.
