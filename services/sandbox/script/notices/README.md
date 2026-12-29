# What is in the component that runs scripts?

`script.wasm` holds software of others, compiled to WebAssembly by componentize-py. Each part keeps
its notice here, and `sandbox`'s image carries this folder beside the component.

| Part | Version | License | Notice |
|---|---|---|---|
| CPython, its standard library, and the software it says it incorporates, libmpdec and mimalloc included | 3.15.2 | Python Software Foundation License 2, and those of what it incorporates | [cpython.rst](cpython.rst) |
| HACL\*, in CPython | the copy in CPython 3.15.2 | MIT | [hacl.txt](hacl.txt) |
| libexpat, in CPython | the copy in CPython 3.15.2 | MIT | [libexpat.txt](libexpat.txt) |
| SQLite | 3.51.2 | public domain | [sqlite.txt](sqlite.txt) |
| zlib | the one componentize-py builds | Zlib | [zlib.txt](zlib.txt) |
| wasi-libc, with musl and dlmalloc | wasi-sdk 34 | MIT, BSD-2-Clause, BSD-3-Clause, CC0 | [wasi-libc.txt](wasi-libc.txt) |
| libc++, libc++abi, libunwind and compiler-rt | wasi-sdk 34 | Apache-2.0 with the LLVM exception | [llvm.txt](llvm.txt) |
| componentize-py's runtime, wit-bindgen and wit-dylib | 0.26.0 | Apache-2.0 with the LLVM exception | [componentize-py.txt](componentize-py.txt) |
| PyO3, num-bigint, anyhow, once_cell and Rust's standard library | those of componentize-py 0.26.0 | MIT | [rust.txt](rust.txt) |
| tzdata | 2026.6 | Apache-2.0 | [tzdata.txt](tzdata.txt) |

## What was changed in CPython

Its source is the one of its release 3.15.2. componentize-py compiles it to WebAssembly for WASI
0.2, as one library, without its test modules and with SQLite's. [`runner.py`](../runner.py) then
replaces, before any script runs, `time.sleep`, which raises an error; the event loop of `asyncio`,
which opens no socket and waits for nothing; and where `zoneinfo` reads its zones from, which is
tzdata.

A test fails when the component holds a library or a Rust crate that this list does not name.
