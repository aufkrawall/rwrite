# Unsafe code

`unsafe_code` is denied for the crate. Exceptions exist only in `src/platform/win/`, where each module states its reason in `#![expect(unsafe_code, reason = "...")]` and each block has a `SAFETY:` comment. `python build.py --lint` checks both.
