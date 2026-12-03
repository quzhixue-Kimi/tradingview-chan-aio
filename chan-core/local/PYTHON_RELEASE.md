# chan-core-py 0.2.3

The maintained asset is `chan-core@appleman-integrated-v3-python.3`. This release includes the canonical BSP facade, the cumulative Rust parity fixes, and P0020. Segment confirmation retains the evidence observed when a stroke becomes virtual and when a reverse fractal confirms a gap. Full persistence saves confirmed BSP prefixes and their T1 anchors.

Persistent layout 9 requires a fresh replay when migrating from earlier layout versions. The Python wheel is built from this source for CPython 3.14 on macOS arm64. Install and backend selection instructions are in `crates/chan-core-py/README.md`.

Run the registered lab checks for the current release. The original-core snapshot comparison in `local/check.py` reproduces the historical equality contract for the older release. The bounded Python differential replay for this release is documented in `labs/chan-core/notes/segment-confirmation-20261119.md`.
