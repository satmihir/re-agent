# Snapshot archive

Run `python -m archive_tool SOURCE DESTINATION.zip` to create a ZIP snapshot.
The command emits a JSON inventory to stdout; each entry has a relative `path`
and byte `size`, and `total_bytes` is their sum. Destination parents are created
as needed, and an existing archive is replaced. The destination must be outside
the source. Regular files, including dotfiles, are included; symbolic links and
empty directories are omitted. Paths in the inventory use forward slashes and
are sorted. Run the integration suite with `python -m pytest -q`.
