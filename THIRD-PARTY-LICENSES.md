# Third-party licenses

Generated offline by `python3 scripts/gen-third-party.py` (Python 3.11+).
Scope: both Cargo lockfiles and all npm lockfile packages, including development and
platform-specific dependencies. This is an inventory, not a list of files shipped in a binary.
Rust metadata: `vendor/*/Cargo.toml`; npm: lockfile, falling back to matching installed package metadata.
Use `--vendor DIR` for an offline metadata mirror. No downloads or dependency resolution are performed.
Packages: **954**. Unknown: **0**.

UNKNOWN is a release-review blocker: provide matching source metadata and regenerate before distribution.
License expressions are upstream declarations; alternatives (OR) and exceptions need individual review.
System libraries, AppImage tooling/runtime and external archive helpers are outside these lockfiles.
Keep required upstream notices and license texts when distributing binaries; this table does not replace them.

## GPL / AGPL / LGPL review

- Cargo `r-efi` 5.3.0: `MIT OR Apache-2.0 OR LGPL-2.1-or-later`
- Cargo `r-efi` 7.2.0: `MIT OR Apache-2.0 OR LGPL-2.1-or-later`

## Shipped helper programs (not in the lockfiles)

- **7-Zip 26.06** (`7zzs`, installed as `usr/bin/7zz`) in the AppImage and tarball, one static build per architecture (x86_64, aarch64) from https://github.com/ip7z/7zip/releases/tag/26.06 (see https://www.7-zip.org/). Dualfile starts it as a separate program to read RAR archives; it is not linked into Dualfile.
  Licenses: GNU LGPL (most code), GNU LGPL with the unRAR license restriction (RAR decoder), and further notices for some files; the full text is shipped as `usr/share/doc/7zip/License.txt`.
  The unRAR restriction: the unRAR sources cannot be used to re-create the RAR compression algorithm, which is proprietary; the RAR code may not be used to develop a RAR (WinRAR) compatible archiver.
  Source code (LGPL offer): https://github.com/ip7z/7zip/releases/download/26.06/7z2606-src.tar.xz (SHA-256 `a4e374c8f864f51df48c2cfd0e1413ec3b2ea030deae852d6a655402ebb61ac4`). Details: `docs/third-party-7zip.md`.

## Inventory

| Ecosystem | Package | Version | License |
|---|---|---|---|
| Cargo | adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 |
| Cargo | adler32furious | 0.1.2 | MIT OR Apache-2.0 |
| Cargo | aead | 0.6.1 | MIT OR Apache-2.0 |
| Cargo | aes | 0.8.4 | MIT OR Apache-2.0 |
| Cargo | aes | 0.9.4 | MIT OR Apache-2.0 |
| Cargo | aes-gcm | 0.11.1 | Apache-2.0 OR MIT |
| Cargo | aho-corasick | 1.1.5 | Unlicense OR MIT |
| Cargo | alloc-no-stdlib | 3.0.0 | BSD-3-Clause |
| Cargo | alloc-stdlib | 0.3.0 | BSD-3-Clause |
| Cargo | android_log-sys | 0.3.2 | MIT OR Apache-2.0 |
| Cargo | android_logger | 0.15.1 | MIT OR Apache-2.0 |
| Cargo | android_system_properties | 0.1.7 | MIT OR Apache-2.0 |
| Cargo | anyhow | 1.0.105 | MIT OR Apache-2.0 |
| Cargo | argon2 | 0.6.0 | MIT OR Apache-2.0 |
| Cargo | arrayref | 0.3.9 | BSD-2-Clause |
| Cargo | arrayvec | 0.7.9 | MIT OR Apache-2.0 |
| Cargo | asn1-rs | 0.7.2 | MIT OR Apache-2.0 |
| Cargo | asn1-rs-derive | 0.6.0 | MIT OR Apache-2.0 |
| Cargo | asn1-rs-impl | 0.2.0 | MIT/Apache-2.0 |
| Cargo | async-broadcast | 0.7.2 | MIT OR Apache-2.0 |
| Cargo | async-channel | 2.5.0 | Apache-2.0 OR MIT |
| Cargo | async-executor | 1.14.1 | Apache-2.0 OR MIT |
| Cargo | async-io | 2.7.0 | Apache-2.0 OR MIT |
| Cargo | async-lock | 3.5.0 | Apache-2.0 OR MIT |
| Cargo | async-process | 2.6.0 | Apache-2.0 OR MIT |
| Cargo | async-recursion | 1.2.0 | MIT OR Apache-2.0 |
| Cargo | async-signal | 0.2.15 | Apache-2.0 OR MIT |
| Cargo | async-task | 4.8.0 | Apache-2.0 OR MIT |
| Cargo | async-trait | 0.1.95 | MIT OR Apache-2.0 |
| Cargo | atk | 0.18.2 | MIT |
| Cargo | atk-sys | 0.18.2 | MIT |
| Cargo | atomic-waker | 1.1.2 | Apache-2.0 OR MIT |
| Cargo | autocfg | 1.5.2 | Apache-2.0 OR MIT |
| Cargo | base16ct | 1.0.0 | Apache-2.0 OR MIT |
| Cargo | base64 | 0.21.7 | MIT OR Apache-2.0 |
| Cargo | base64 | 0.22.1 | MIT OR Apache-2.0 |
| Cargo | base64 | 0.23.1 | MIT OR Apache-2.0 |
| Cargo | base64ct | 1.8.3 | Apache-2.0 OR MIT |
| Cargo | bcrypt-pbkdf | 0.11.0 | MIT OR Apache-2.0 |
| Cargo | bit-set | 0.11.1 | Apache-2.0 OR MIT |
| Cargo | bit-set | 0.8.0 | Apache-2.0 OR MIT |
| Cargo | bit-vec | 0.10.2 | Apache-2.0 OR MIT |
| Cargo | bit-vec | 0.8.0 | Apache-2.0 OR MIT |
| Cargo | bit-vec | 0.9.1 | Apache-2.0 OR MIT |
| Cargo | bitflags | 1.3.2 | MIT/Apache-2.0 |
| Cargo | bitflags | 2.13.3 | MIT OR Apache-2.0 |
| Cargo | blake2 | 0.11.0 | MIT OR Apache-2.0 |
| Cargo | block-buffer | 0.10.4 | MIT OR Apache-2.0 |
| Cargo | block-buffer | 0.12.3 | MIT OR Apache-2.0 |
| Cargo | block-padding | 0.3.3 | MIT OR Apache-2.0 |
| Cargo | block-padding | 0.4.2 | MIT OR Apache-2.0 |
| Cargo | block2 | 0.6.2 | MIT |
| Cargo | blocking | 1.7.0 | Apache-2.0 OR MIT |
| Cargo | blowfish | 0.10.0 | MIT OR Apache-2.0 |
| Cargo | brotli | 9.1.6 | BSD-3-Clause AND MIT |
| Cargo | brotli-decompressor | 6.4.2 | BSD-3-Clause/MIT |
| Cargo | bs58 | 0.5.1 | MIT/Apache-2.0 |
| Cargo | bumpalo | 3.20.4 | MIT OR Apache-2.0 |
| Cargo | bytemuck | 1.25.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | byteorder | 1.5.1 | Unlicense OR MIT |
| Cargo | byteorder-lite | 0.1.0 | Unlicense OR MIT |
| Cargo | bytes | 1.12.2 | MIT |
| Cargo | bzip2 | 0.6.1 | MIT OR Apache-2.0 |
| Cargo | cairo-rs | 0.18.5 | MIT |
| Cargo | cairo-sys-rs | 0.18.2 | MIT |
| Cargo | camino | 1.2.6 | MIT OR Apache-2.0 |
| Cargo | cargo-platform | 0.1.9 | MIT OR Apache-2.0 |
| Cargo | cargo_metadata | 0.19.2 | MIT |
| Cargo | cargo_toml | 1.0.1 | Apache-2.0 OR MIT |
| Cargo | cbc | 0.1.2 | MIT OR Apache-2.0 |
| Cargo | cbc | 0.2.1 | MIT OR Apache-2.0 |
| Cargo | cc | 1.16.0 | MIT OR Apache-2.0 |
| Cargo | ccm | 0.6.1 | Apache-2.0 OR MIT |
| Cargo | cesu8 | 1.1.0 | Apache-2.0/MIT |
| Cargo | cfb | 0.14.0 | MIT |
| Cargo | cfg-expr | 0.15.8 | MIT OR Apache-2.0 |
| Cargo | cfg-if | 1.0.5 | MIT OR Apache-2.0 |
| Cargo | cfg_aliases | 0.1.1 | MIT |
| Cargo | cfg_aliases | 0.2.2 | MIT |
| Cargo | chacha20 | 0.10.2 | MIT OR Apache-2.0 |
| Cargo | chrono | 0.4.46 | MIT OR Apache-2.0 |
| Cargo | cipher | 0.4.4 | MIT OR Apache-2.0 |
| Cargo | cipher | 0.5.3 | MIT OR Apache-2.0 |
| Cargo | cmac | 0.8.0 | MIT OR Apache-2.0 |
| Cargo | cmov | 0.5.4 | Apache-2.0 OR MIT |
| Cargo | color_quant | 1.1.0 | MIT |
| Cargo | combine | 4.6.10 | MIT |
| Cargo | concurrent-queue | 2.5.0 | Apache-2.0 OR MIT |
| Cargo | const-oid | 0.10.3 | Apache-2.0 OR MIT |
| Cargo | constant_time_eq | 0.6.2 | CC0-1.0 OR MIT-0 OR Apache-2.0 |
| Cargo | cookie | 0.18.4 | MIT OR Apache-2.0 |
| Cargo | core-foundation | 0.10.1 | MIT OR Apache-2.0 |
| Cargo | core-foundation-sys | 0.8.7 | MIT OR Apache-2.0 |
| Cargo | core-graphics | 0.25.0 | MIT OR Apache-2.0 |
| Cargo | core-graphics-types | 0.2.0 | MIT OR Apache-2.0 |
| Cargo | cpubits | 0.1.1 | MIT OR Apache-2.0 |
| Cargo | cpufeatures | 0.2.17 | MIT OR Apache-2.0 |
| Cargo | cpufeatures | 0.3.2 | MIT OR Apache-2.0 |
| Cargo | crc32fast | 1.5.6 | MIT OR Apache-2.0 |
| Cargo | crossbeam-channel | 0.5.17 | MIT OR Apache-2.0 |
| Cargo | crossbeam-utils | 0.8.23 | MIT OR Apache-2.0 |
| Cargo | crunchy | 0.2.4 | MIT |
| Cargo | crypto-bigint | 0.7.12 | Apache-2.0 OR MIT |
| Cargo | crypto-common | 0.1.7 | MIT OR Apache-2.0 |
| Cargo | crypto-common | 0.2.2 | MIT OR Apache-2.0 |
| Cargo | crypto-primes | 0.7.2 | Apache-2.0 OR MIT |
| Cargo | cssparser | 0.37.0 | MPL-2.0 |
| Cargo | cssparser | 0.38.0 | MPL-2.0 |
| Cargo | cssparser-macros | 0.7.1 | MPL-2.0 |
| Cargo | ctor | 1.0.15 | Apache-2.0 OR MIT |
| Cargo | ctr | 0.10.1 | MIT OR Apache-2.0 |
| Cargo | ctutils | 0.4.9 | Apache-2.0 OR MIT |
| Cargo | curve25519-dalek | 5.1.1 | BSD-3-Clause |
| Cargo | curve25519-dalek-derive | 0.1.1 | MIT/Apache-2.0 |
| Cargo | darling | 0.24.1 | MIT |
| Cargo | darling_core | 0.24.1 | MIT |
| Cargo | darling_macro | 0.24.1 | MIT |
| Cargo | dashmap | 6.2.1 | MIT |
| Cargo | data-encoding | 2.12.0 | MIT |
| Cargo | data-url | 0.3.2 | MIT OR Apache-2.0 |
| Cargo | dbl | 0.5.0 | MIT OR Apache-2.0 |
| Cargo | dbus | 0.9.12 | Apache-2.0/MIT |
| Cargo | dbus-secret-service | 4.2.1 | MIT OR Apache-2.0 |
| Cargo | delegate | 0.13.5 | MIT OR Apache-2.0 |
| Cargo | der | 0.8.3 | Apache-2.0 OR MIT |
| Cargo | der-parser | 10.0.0 | MIT OR Apache-2.0 |
| Cargo | deranged | 0.5.9 | MIT OR Apache-2.0 |
| Cargo | derive-where | 1.7.0 | MIT OR Apache-2.0 |
| Cargo | derive_more | 2.1.1 | MIT |
| Cargo | derive_more-impl | 2.1.1 | MIT |
| Cargo | des | 0.9.0 | MIT OR Apache-2.0 |
| Cargo | digest | 0.10.7 | MIT OR Apache-2.0 |
| Cargo | digest | 0.11.3 | MIT OR Apache-2.0 |
| Cargo | dirs | 7.0.0 | MIT OR Apache-2.0 |
| Cargo | dirs-sys | 0.5.0 | MIT OR Apache-2.0 |
| Cargo | dispatch2 | 0.3.1 | Zlib OR Apache-2.0 OR MIT |
| Cargo | displaydoc | 0.2.7 | MIT OR Apache-2.0 |
| Cargo | dlopen2 | 0.8.2 | MIT |
| Cargo | dlopen2_derive | 0.4.3 | MIT |
| Cargo | dom_query | 0.28.0 | MIT |
| Cargo | dom_query | 0.30.1 | MIT |
| Cargo | downcast-rs | 1.2.1 | MIT/Apache-2.0 |
| Cargo | dpi | 0.1.2 | Apache-2.0 AND MIT |
| Cargo | dtoa | 1.0.11 | MIT OR Apache-2.0 |
| Cargo | dtoa-short | 0.3.5 | MPL-2.0 |
| Cargo | dunce | 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 |
| Cargo | dyn-clone | 1.0.20 | MIT OR Apache-2.0 |
| Cargo | ecdsa | 0.17.1 | Apache-2.0 OR MIT |
| Cargo | ed25519 | 3.0.0 | Apache-2.0 OR MIT |
| Cargo | ed25519-dalek | 3.0.0 | BSD-3-Clause |
| Cargo | elliptic-curve | 0.14.3 | Apache-2.0 OR MIT |
| Cargo | embed-resource | 3.0.12 | MIT |
| Cargo | embed_plist | 1.2.2 | MIT OR Apache-2.0 |
| Cargo | endi | 1.1.1 | MIT |
| Cargo | enum_dispatch | 0.3.13 | MIT OR Apache-2.0 |
| Cargo | enumflags2 | 0.7.12 | MIT OR Apache-2.0 |
| Cargo | enumflags2_derive | 0.7.12 | MIT OR Apache-2.0 |
| Cargo | env_filter | 0.1.4 | MIT OR Apache-2.0 |
| Cargo | equivalent | 1.0.3 | Apache-2.0 OR MIT |
| Cargo | erased-serde | 0.4.12 | MIT OR Apache-2.0 |
| Cargo | errno | 0.3.15 | MIT OR Apache-2.0 |
| Cargo | euclid | 0.22.14 | MIT OR Apache-2.0 |
| Cargo | event-listener | 5.4.2 | Apache-2.0 OR MIT |
| Cargo | event-listener-strategy | 0.5.4 | Apache-2.0 OR MIT |
| Cargo | fastrand | 2.5.0 | Apache-2.0 OR MIT |
| Cargo | fax | 0.2.7 | MIT |
| Cargo | fdeflate | 0.3.7 | MIT OR Apache-2.0 |
| Cargo | fearless_simd | 1.4.0 | Apache-2.0 OR MIT |
| Cargo | fern | 0.7.1 | MIT |
| Cargo | ff | 0.14.0 | MIT/Apache-2.0 |
| Cargo | fiat-crypto | 0.3.0 | MIT OR Apache-2.0 OR BSD-1-Clause |
| Cargo | field-offset | 0.3.8 | MIT OR Apache-2.0 |
| Cargo | filedescriptor | 0.8.3 | MIT |
| Cargo | filetime | 0.2.30 | MIT/Apache-2.0 |
| Cargo | filtra | 0.1.1 | Apache-2.0 OR MIT |
| Cargo | filtra_core | 0.1.1 | Apache-2.0 OR MIT |
| Cargo | filtra_kernels | 0.1.1 | Apache-2.0 OR MIT |
| Cargo | filtra_types | 0.1.1 | Apache-2.0 OR MIT |
| Cargo | find-msvc-tools | 0.1.18 | MIT OR Apache-2.0 |
| Cargo | flate2 | 1.2.0 | MIT OR Apache-2.0 |
| Cargo | float-cmp | 0.9.0 | MIT |
| Cargo | flume | 0.12.0 | Apache-2.0/MIT |
| Cargo | fnv | 1.0.7 | Apache-2.0 / MIT |
| Cargo | foldhash | 0.2.0 | Zlib |
| Cargo | foreign-types | 0.5.0 | MIT/Apache-2.0 |
| Cargo | foreign-types-macros | 0.2.4 | MIT/Apache-2.0 |
| Cargo | foreign-types-shared | 0.3.1 | MIT/Apache-2.0 |
| Cargo | form_urlencoded | 1.2.3 | MIT OR Apache-2.0 |
| Cargo | futures | 0.3.34 | MIT OR Apache-2.0 |
| Cargo | futures-channel | 0.3.34 | MIT OR Apache-2.0 |
| Cargo | futures-core | 0.3.34 | MIT OR Apache-2.0 |
| Cargo | futures-executor | 0.3.34 | MIT OR Apache-2.0 |
| Cargo | futures-io | 0.3.34 | MIT OR Apache-2.0 |
| Cargo | futures-lite | 2.7.0 | Apache-2.0 OR MIT |
| Cargo | futures-macro | 0.3.34 | MIT OR Apache-2.0 |
| Cargo | futures-sink | 0.3.34 | MIT OR Apache-2.0 |
| Cargo | futures-task | 0.3.34 | MIT OR Apache-2.0 |
| Cargo | futures-util | 0.3.34 | MIT OR Apache-2.0 |
| Cargo | gdk | 0.18.2 | MIT |
| Cargo | gdk-pixbuf | 0.18.5 | MIT |
| Cargo | gdk-pixbuf-sys | 0.18.0 | MIT |
| Cargo | gdk-sys | 0.18.2 | MIT |
| Cargo | gdkwayland-sys | 0.18.2 | MIT |
| Cargo | gdkx11 | 0.18.2 | MIT |
| Cargo | gdkx11-sys | 0.18.2 | MIT |
| Cargo | generic-array | 0.14.7 | MIT |
| Cargo | getrandom | 0.2.17 | MIT OR Apache-2.0 |
| Cargo | getrandom | 0.3.4 | MIT OR Apache-2.0 |
| Cargo | getrandom | 0.4.4 | MIT OR Apache-2.0 |
| Cargo | ghash | 0.6.0 | Apache-2.0 OR MIT |
| Cargo | gif | 0.14.2 | MIT OR Apache-2.0 |
| Cargo | gio | 0.18.4 | MIT |
| Cargo | gio-sys | 0.18.1 | MIT |
| Cargo | glib | 0.18.5 | MIT |
| Cargo | glib-macros | 0.18.5 | MIT |
| Cargo | glib-sys | 0.18.1 | MIT |
| Cargo | glob | 0.3.4 | MIT OR Apache-2.0 |
| Cargo | gloo-timers | 0.4.1 | MIT OR Apache-2.0 |
| Cargo | gobject-sys | 0.18.0 | MIT |
| Cargo | group | 0.14.0 | MIT/Apache-2.0 |
| Cargo | gtk | 0.18.2 | MIT |
| Cargo | gtk-sys | 0.18.2 | MIT |
| Cargo | gtk3-macros | 0.18.2 | MIT |
| Cargo | half | 2.7.1 | MIT OR Apache-2.0 |
| Cargo | hashbrown | 0.12.3 | MIT OR Apache-2.0 |
| Cargo | hashbrown | 0.14.5 | MIT OR Apache-2.0 |
| Cargo | hashbrown | 0.17.2 | MIT OR Apache-2.0 |
| Cargo | heck | 0.4.1 | MIT OR Apache-2.0 |
| Cargo | heck | 0.5.0 | MIT OR Apache-2.0 |
| Cargo | hermit-abi | 0.5.3 | MIT OR Apache-2.0 |
| Cargo | hex | 0.4.3 | MIT OR Apache-2.0 |
| Cargo | hex-literal | 1.1.0 | MIT OR Apache-2.0 |
| Cargo | hkdf | 0.12.4 | MIT OR Apache-2.0 |
| Cargo | hkdf | 0.13.0 | MIT OR Apache-2.0 |
| Cargo | hmac | 0.12.1 | MIT OR Apache-2.0 |
| Cargo | hmac | 0.13.0 | MIT OR Apache-2.0 |
| Cargo | html5ever | 0.39.0 | MIT OR Apache-2.0 |
| Cargo | html5ever | 0.40.1 | MIT OR Apache-2.0 |
| Cargo | http | 1.6.0 | MIT OR Apache-2.0 |
| Cargo | http-body | 1.1.0 | MIT |
| Cargo | http-body-util | 0.1.5 | MIT |
| Cargo | httparse | 1.10.1 | MIT OR Apache-2.0 |
| Cargo | hybrid-array | 0.4.16 | MIT OR Apache-2.0 |
| Cargo | hyper | 1.13.1 | MIT |
| Cargo | hyper-rustls | 0.27.11 | Apache-2.0 OR ISC OR MIT |
| Cargo | hyper-util | 0.1.23 | MIT |
| Cargo | iana-time-zone | 0.1.65 | MIT OR Apache-2.0 |
| Cargo | iana-time-zone-haiku | 0.1.2 | MIT OR Apache-2.0 |
| Cargo | ico | 0.6.0 | MIT |
| Cargo | icu_collections | 2.4.0 | Unicode-3.0 |
| Cargo | icu_locale_core | 2.4.0 | Unicode-3.0 |
| Cargo | icu_normalizer | 2.4.0 | Unicode-3.0 |
| Cargo | icu_normalizer_data | 2.4.0 | Unicode-3.0 |
| Cargo | icu_properties | 2.4.0 | Unicode-3.0 |
| Cargo | icu_properties_data | 2.4.0 | Unicode-3.0 |
| Cargo | icu_provider | 2.4.0 | Unicode-3.0 |
| Cargo | id3 | 1.17.6 | MIT |
| Cargo | ident_case | 1.0.1 | MIT/Apache-2.0 |
| Cargo | idna | 1.1.0 | MIT OR Apache-2.0 |
| Cargo | idna_adapter | 1.2.2 | Apache-2.0 OR MIT |
| Cargo | if-addrs | 0.15.0 | MIT OR BSD-3-Clause |
| Cargo | image | 0.25.10 | MIT OR Apache-2.0 |
| Cargo | image-webp | 0.2.5 | MIT OR Apache-2.0 |
| Cargo | imagesize | 0.15.0 | MIT |
| Cargo | indexmap | 1.9.3 | Apache-2.0 OR MIT |
| Cargo | indexmap | 2.15.0 | Apache-2.0 OR MIT |
| Cargo | infer | 0.22.0 | MIT |
| Cargo | inotify | 0.11.5 | ISC |
| Cargo | inotify-sys | 0.1.8 | ISC |
| Cargo | inout | 0.1.4 | MIT OR Apache-2.0 |
| Cargo | inout | 0.2.6 | MIT OR Apache-2.0 |
| Cargo | ipnet | 2.12.3 | MIT OR Apache-2.0 |
| Cargo | itoa | 1.0.19 | MIT OR Apache-2.0 |
| Cargo | javascriptcore-rs | 1.1.2 | MIT |
| Cargo | javascriptcore-rs-sys | 1.1.1 | MIT |
| Cargo | jiff | 0.2.46 | Unlicense OR MIT |
| Cargo | jiff | 1.1.1 | Unlicense OR MIT |
| Cargo | jiff-core | 0.1.8 | Unlicense OR MIT |
| Cargo | jiff-core | 1.1.1 | Unlicense OR MIT |
| Cargo | jiff-static | 0.2.46 | Unlicense OR MIT |
| Cargo | jiff-static | 1.1.1 | Unlicense OR MIT |
| Cargo | jiff-tzdb | 0.1.10 | Unlicense OR MIT |
| Cargo | jiff-tzdb | 1.0.0 | Unlicense OR MIT |
| Cargo | jiff-tzdb-platform | 0.1.3 | Unlicense OR MIT |
| Cargo | jiff-tzdb-platform | 1.0.0 | Unlicense OR MIT |
| Cargo | jni | 0.21.1 | MIT/Apache-2.0 |
| Cargo | jni | 0.22.5 | MIT OR Apache-2.0 |
| Cargo | jni-macros | 0.22.5 | MIT OR Apache-2.0 |
| Cargo | jni-sys | 0.3.1 | MIT OR Apache-2.0 |
| Cargo | jni-sys | 0.4.1 | MIT OR Apache-2.0 |
| Cargo | jni-sys-macros | 0.4.1 | MIT OR Apache-2.0 |
| Cargo | js-sys | 0.3.108 | MIT OR Apache-2.0 |
| Cargo | json-patch | 4.2.0 | MIT/Apache-2.0 |
| Cargo | jsonptr | 0.7.1 | MIT OR Apache-2.0 |
| Cargo | kamadak-exif | 0.6.2 | BSD-2-Clause |
| Cargo | keccak | 0.2.4 | Apache-2.0 OR MIT |
| Cargo | kem | 0.3.0 | Apache-2.0 OR MIT |
| Cargo | keyboard-types | 0.8.3 | MIT OR Apache-2.0 |
| Cargo | keyring | 3.6.3 | MIT OR Apache-2.0 |
| Cargo | kqueue | 1.2.1 | MIT |
| Cargo | kqueue-sys | 1.1.2 | MIT |
| Cargo | kurbo | 0.13.2 | Apache-2.0 OR MIT |
| Cargo | lazy-regex | 3.6.2 | MIT |
| Cargo | lazy-regex-proc_macros | 3.6.2 | MIT |
| Cargo | lazy_static | 1.5.1 | MIT OR Apache-2.0 |
| Cargo | libappindicator | 0.9.0 | Apache-2.0 OR MIT |
| Cargo | libappindicator-sys | 0.9.0 | Apache-2.0 OR MIT |
| Cargo | libbz2-rs-sys | 0.2.8 | bzip2-1.0.6 |
| Cargo | libc | 0.2.192 | MIT OR Apache-2.0 |
| Cargo | libdbus-sys | 0.2.7 | Apache-2.0/MIT |
| Cargo | libloading | 0.7.4 | ISC |
| Cargo | libredox | 0.1.25 | MIT |
| Cargo | link-section | 0.19.5 | Apache-2.0 OR MIT |
| Cargo | linux-raw-sys | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| Cargo | litemap | 0.8.3 | Unicode-3.0 |
| Cargo | lock_api | 0.4.14 | MIT OR Apache-2.0 |
| Cargo | log | 0.4.35 | MIT OR Apache-2.0 |
| Cargo | lz4rip | 0.12.23 | MIT |
| Cargo | lz4rip-core | 0.7.2 | MIT |
| Cargo | lz4rip-decode | 0.11.8 | MIT |
| Cargo | lz4rip-encode | 0.10.28 | MIT |
| Cargo | lzma-rust2 | 0.27.0 | Apache-2.0 |
| Cargo | markup5ever | 0.39.0 | MIT OR Apache-2.0 |
| Cargo | markup5ever | 0.40.0 | MIT OR Apache-2.0 |
| Cargo | md-5 | 0.11.0 | MIT OR Apache-2.0 |
| Cargo | md4 | 0.11.0 | MIT OR Apache-2.0 |
| Cargo | md5 | 0.8.1 | Apache-2.0 OR MIT |
| Cargo | mdns-sd | 0.23.1 | Apache-2.0 OR MIT |
| Cargo | memchr | 2.8.4 | Unlicense OR MIT |
| Cargo | memoffset | 0.9.1 | MIT |
| Cargo | mime | 0.3.18 | MIT OR Apache-2.0 |
| Cargo | minimal-lexical | 0.2.1 | MIT/Apache-2.0 |
| Cargo | minisign-verify | 0.3.2 | MIT |
| Cargo | miniz_oxide | 0.8.9 | MIT OR Zlib OR Apache-2.0 |
| Cargo | miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 |
| Cargo | mio | 1.2.6 | MIT |
| Cargo | ml-dsa | 0.1.3 | Apache-2.0 OR MIT |
| Cargo | ml-kem | 0.3.8 | Apache-2.0 OR MIT |
| Cargo | module-lattice | 0.2.7 | Apache-2.0 OR MIT |
| Cargo | moxcms | 0.8.2 | BSD-3-Clause OR Apache-2.0 |
| Cargo | muda | 0.20.0 | Apache-2.0 OR MIT |
| Cargo | mutate_once | 0.1.2 | BSD-2-Clause |
| Cargo | ndk | 0.9.0 | MIT OR Apache-2.0 |
| Cargo | ndk-context | 0.1.1 | MIT OR Apache-2.0 |
| Cargo | ndk-sys | 0.6.0+11769913 | MIT OR Apache-2.0 |
| Cargo | new_debug_unreachable | 1.0.6 | MIT |
| Cargo | nfs3_client | 0.10.0 | Unlicense |
| Cargo | nfs3_macros | 0.6.0 | Unlicense |
| Cargo | nfs3_types | 0.6.0 | Unlicense |
| Cargo | nix | 0.28.0 | MIT |
| Cargo | nix | 0.29.0 | MIT |
| Cargo | nix | 0.31.4 | MIT |
| Cargo | nix | 0.32.0 | MIT |
| Cargo | nom | 7.1.3 | MIT |
| Cargo | notify | 9.0.1 | CC0-1.0 |
| Cargo | notify-debouncer-mini | 0.8.0 | MIT OR Apache-2.0 |
| Cargo | notify-types | 2.3.1 | MIT OR Apache-2.0 |
| Cargo | num | 0.4.3 | MIT OR Apache-2.0 |
| Cargo | num-bigint | 0.4.8 | MIT OR Apache-2.0 |
| Cargo | num-bigint | 0.5.1 | MIT OR Apache-2.0 |
| Cargo | num-complex | 0.4.6 | MIT OR Apache-2.0 |
| Cargo | num-conv | 0.2.2 | MIT OR Apache-2.0 |
| Cargo | num-integer | 0.1.47 | MIT OR Apache-2.0 |
| Cargo | num-iter | 0.1.46 | MIT OR Apache-2.0 |
| Cargo | num-rational | 0.4.2 | MIT OR Apache-2.0 |
| Cargo | num-traits | 0.2.19 | MIT OR Apache-2.0 |
| Cargo | num_enum | 0.7.7 | BSD-3-Clause OR MIT OR Apache-2.0 |
| Cargo | num_enum_derive | 0.7.7 | BSD-3-Clause OR MIT OR Apache-2.0 |
| Cargo | num_threads | 0.1.8 | MIT OR Apache-2.0 |
| Cargo | objc2 | 0.6.5 | MIT |
| Cargo | objc2-app-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-cloud-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-core-data | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-core-foundation | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-core-graphics | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-core-image | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-core-location | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-core-services | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-core-text | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-encode | 4.1.0 | MIT |
| Cargo | objc2-exception-helper | 0.1.1 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-foundation | 0.3.2 | MIT |
| Cargo | objc2-io-surface | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-osa-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-quartz-core | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-ui-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-user-notifications | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | objc2-web-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT |
| Cargo | oid-registry | 0.8.1 | MIT OR Apache-2.0 |
| Cargo | once_cell | 1.21.4 | MIT OR Apache-2.0 |
| Cargo | openssl-probe | 0.2.2 | MIT OR Apache-2.0 |
| Cargo | option-ext | 0.2.0 | MPL-2.0 |
| Cargo | ordered-stream | 0.2.1 | MIT OR Apache-2.0 |
| Cargo | osakit | 0.3.1 | MIT OR Apache-2.0 |
| Cargo | p256 | 0.14.0 | Apache-2.0 OR MIT |
| Cargo | p384 | 0.14.0 | Apache-2.0 OR MIT |
| Cargo | p521 | 0.14.1 | Apache-2.0 OR MIT |
| Cargo | pageant | 0.2.5 | Apache-2.0 |
| Cargo | pango | 0.18.3 | MIT |
| Cargo | pango-sys | 0.18.0 | MIT |
| Cargo | parking | 2.2.1 | Apache-2.0 OR MIT |
| Cargo | parking_lot | 0.12.5 | MIT OR Apache-2.0 |
| Cargo | parking_lot_core | 0.9.12 | MIT OR Apache-2.0 |
| Cargo | password-hash | 0.6.1 | MIT OR Apache-2.0 |
| Cargo | pbkdf2 | 0.13.0 | MIT OR Apache-2.0 |
| Cargo | pem | 4.0.1 | MIT |
| Cargo | pem-rfc7468 | 1.0.0 | Apache-2.0 OR MIT |
| Cargo | percent-encoding | 2.3.2 | MIT OR Apache-2.0 |
| Cargo | phc | 0.6.1 | Apache-2.0 OR MIT |
| Cargo | phf | 0.13.1 | MIT |
| Cargo | phf | 0.14.0 | MIT |
| Cargo | phf_codegen | 0.13.1 | MIT |
| Cargo | phf_codegen | 0.14.0 | MIT |
| Cargo | phf_generator | 0.13.1 | MIT |
| Cargo | phf_generator | 0.14.0 | MIT |
| Cargo | phf_macros | 0.13.1 | MIT |
| Cargo | phf_macros | 0.14.0 | MIT |
| Cargo | phf_shared | 0.13.1 | MIT |
| Cargo | phf_shared | 0.14.0 | MIT |
| Cargo | pico-args | 0.5.0 | MIT |
| Cargo | pin-project-lite | 0.2.19 | Apache-2.0 OR MIT |
| Cargo | piper | 0.2.5 | MIT OR Apache-2.0 |
| Cargo | pkcs1 | 0.8.0 | Apache-2.0 OR MIT |
| Cargo | pkcs5 | 0.8.1 | Apache-2.0 OR MIT |
| Cargo | pkcs8 | 0.11.0 | Apache-2.0 OR MIT |
| Cargo | pkg-config | 0.3.34 | MIT OR Apache-2.0 |
| Cargo | plist | 1.11.1 | MIT |
| Cargo | png | 0.18.1 | MIT OR Apache-2.0 |
| Cargo | polling | 3.12.0 | Apache-2.0 OR MIT |
| Cargo | poly1305 | 0.9.1 | Apache-2.0 OR MIT |
| Cargo | polycool | 0.4.0 | MIT OR Apache-2.0 |
| Cargo | polyval | 0.7.3 | Apache-2.0 OR MIT |
| Cargo | portable-atomic | 1.15.0 | Apache-2.0 OR MIT |
| Cargo | portable-atomic-util | 0.2.8 | Apache-2.0 OR MIT |
| Cargo | portable-pty | 0.9.0 | MIT |
| Cargo | potential_utf | 0.1.6 | Unicode-3.0 |
| Cargo | powerfmt | 0.2.1 | MIT OR Apache-2.0 |
| Cargo | ppmd-rust | 1.6.0 | CC0-1.0 OR MIT-0 |
| Cargo | ppv-lite86 | 0.2.21 | MIT OR Apache-2.0 |
| Cargo | precomputed-hash | 0.1.1 | MIT |
| Cargo | primefield | 0.14.0 | Apache-2.0 OR MIT |
| Cargo | primeorder | 0.14.0 | Apache-2.0 OR MIT |
| Cargo | proc-macro-crate | 1.3.1 | MIT OR Apache-2.0 |
| Cargo | proc-macro-crate | 2.0.2 | MIT OR Apache-2.0 |
| Cargo | proc-macro-crate | 3.5.0 | MIT OR Apache-2.0 |
| Cargo | proc-macro-error | 1.0.4 | MIT OR Apache-2.0 |
| Cargo | proc-macro-error-attr | 1.0.4 | MIT OR Apache-2.0 |
| Cargo | proc-macro2 | 1.0.113 | MIT OR Apache-2.0 |
| Cargo | pxfm | 0.2.5 | BSD-3-Clause OR Apache-2.0 |
| Cargo | quick-error | 2.0.1 | MIT/Apache-2.0 |
| Cargo | quick-xml | 0.43.0 | MIT |
| Cargo | quote | 1.0.47 | MIT OR Apache-2.0 |
| Cargo | r-efi | 5.3.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later |
| Cargo | r-efi | 7.2.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later |
| Cargo | rand | 0.10.5 | MIT OR Apache-2.0 |
| Cargo | rand | 0.8.8 | MIT OR Apache-2.0 |
| Cargo | rand_chacha | 0.3.1 | MIT OR Apache-2.0 |
| Cargo | rand_core | 0.10.1 | MIT OR Apache-2.0 |
| Cargo | rand_core | 0.6.4 | MIT OR Apache-2.0 |
| Cargo | raw-window-handle | 0.6.2 | MIT OR Apache-2.0 OR Zlib |
| Cargo | rcgen | 0.14.12 | MIT OR Apache-2.0 |
| Cargo | redox_syscall | 0.5.18 | MIT |
| Cargo | redox_users | 0.5.3 | MIT |
| Cargo | ref-cast | 1.0.27 | MIT OR Apache-2.0 |
| Cargo | ref-cast-impl | 1.0.27 | MIT OR Apache-2.0 |
| Cargo | regex | 1.13.2 | MIT OR Apache-2.0 |
| Cargo | regex-automata | 0.4.19 | MIT OR Apache-2.0 |
| Cargo | regex-syntax | 0.8.12 | MIT OR Apache-2.0 |
| Cargo | reqwest | 0.13.6 | MIT OR Apache-2.0 |
| Cargo | resvg | 0.51.0 | Apache-2.0 OR MIT |
| Cargo | rfc6979 | 0.6.0 | Apache-2.0 OR MIT |
| Cargo | rgb | 0.8.53 | MIT |
| Cargo | ring | 0.17.14 | Apache-2.0 AND ISC |
| Cargo | roxmltree | 0.21.3 | MIT OR Apache-2.0 |
| Cargo | rsa | 0.10.0 | MIT OR Apache-2.0 |
| Cargo | russh | 0.67.1 | Apache-2.0 |
| Cargo | russh-cryptovec | 0.66.2 | Apache-2.0 |
| Cargo | russh-sftp | 4.0.0 | Apache-2.0 |
| Cargo | russh-util | 0.66.0 | Apache-2.0 |
| Cargo | rustc-hash | 2.1.5 | Apache-2.0 OR MIT |
| Cargo | rustc_version | 0.4.1 | MIT OR Apache-2.0 |
| Cargo | rusticata-macros | 4.1.0 | MIT/Apache-2.0 |
| Cargo | rustix | 1.1.7 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| Cargo | rustls | 0.23.47 | Apache-2.0 OR ISC OR MIT |
| Cargo | rustls-native-certs | 0.8.5 | Apache-2.0 OR ISC OR MIT |
| Cargo | rustls-pki-types | 1.16.0 | MIT OR Apache-2.0 |
| Cargo | rustls-platform-verifier | 0.7.1 | MIT OR Apache-2.0 |
| Cargo | rustls-platform-verifier-android | 0.2.0 | MIT OR Apache-2.0 |
| Cargo | rustls-webpki | 0.103.17 | ISC |
| Cargo | rustversion | 1.0.23 | MIT OR Apache-2.0 |
| Cargo | salsa20 | 0.11.0 | MIT OR Apache-2.0 |
| Cargo | same-file | 1.0.6 | Unlicense/MIT |
| Cargo | schannel | 0.1.31 | MIT |
| Cargo | schemars | 0.8.22 | MIT |
| Cargo | schemars | 0.9.0 | MIT |
| Cargo | schemars | 1.2.3 | MIT |
| Cargo | schemars_derive | 0.8.22 | MIT |
| Cargo | scopeguard | 1.2.0 | MIT OR Apache-2.0 |
| Cargo | scrypt | 0.12.0 | MIT OR Apache-2.0 |
| Cargo | sec1 | 0.8.1 | Apache-2.0 OR MIT |
| Cargo | secret-service | 4.0.0 | MIT OR Apache-2.0 |
| Cargo | security-framework | 3.7.0 | MIT OR Apache-2.0 |
| Cargo | security-framework-sys | 2.17.0 | MIT OR Apache-2.0 |
| Cargo | selectors | 0.38.0 | MPL-2.0 |
| Cargo | selectors | 0.41.0 | MPL-2.0 |
| Cargo | semver | 1.0.28 | MIT OR Apache-2.0 |
| Cargo | serde | 1.0.230 | MIT OR Apache-2.0 |
| Cargo | serde-untagged | 0.1.9 | MIT OR Apache-2.0 |
| Cargo | serde_bytes | 0.11.19 | MIT OR Apache-2.0 |
| Cargo | serde_core | 1.0.230 | MIT OR Apache-2.0 |
| Cargo | serde_derive | 1.0.230 | MIT OR Apache-2.0 |
| Cargo | serde_derive_internals | 0.29.1 | MIT OR Apache-2.0 |
| Cargo | serde_json | 1.0.158 | MIT OR Apache-2.0 |
| Cargo | serde_repr | 0.1.21 | MIT OR Apache-2.0 |
| Cargo | serde_spanned | 0.6.9 | MIT OR Apache-2.0 |
| Cargo | serde_spanned | 1.1.3 | MIT OR Apache-2.0 |
| Cargo | serde_with | 3.25.0 | MIT OR Apache-2.0 |
| Cargo | serde_with_macros | 3.25.0 | MIT OR Apache-2.0 |
| Cargo | serdect | 0.4.3 | Apache-2.0 OR MIT |
| Cargo | serial2 | 0.2.41 | BSD-2-Clause OR Apache-2.0 |
| Cargo | serialize-to-javascript | 0.1.2 | MIT OR Apache-2.0 |
| Cargo | serialize-to-javascript-impl | 0.1.2 | MIT OR Apache-2.0 |
| Cargo | servo_arc | 0.4.3 | MIT OR Apache-2.0 |
| Cargo | servo_arc | 0.5.0 | MIT OR Apache-2.0 |
| Cargo | sevenz-rust2 | 0.30.0 | Apache-2.0 |
| Cargo | sha1 | 0.10.7 | MIT OR Apache-2.0 |
| Cargo | sha1 | 0.11.0 | MIT OR Apache-2.0 |
| Cargo | sha2 | 0.10.9 | MIT OR Apache-2.0 |
| Cargo | sha2 | 0.11.3 | MIT OR Apache-2.0 |
| Cargo | sha3 | 0.12.0 | MIT OR Apache-2.0 |
| Cargo | shake | 0.1.0 | MIT OR Apache-2.0 |
| Cargo | shared_library | 0.1.9 | Apache-2.0/MIT |
| Cargo | shell-words | 1.1.1 | MIT/Apache-2.0 |
| Cargo | shlex | 2.0.1 | MIT OR Apache-2.0 |
| Cargo | signal-hook-registry | 1.4.9 | MIT OR Apache-2.0 |
| Cargo | signature | 3.0.0 | Apache-2.0 OR MIT |
| Cargo | simd-adler32 | 0.3.10 | MIT |
| Cargo | simd_cesu8 | 1.2.1 | Apache-2.0 OR MIT |
| Cargo | simdutf8 | 0.1.5 | MIT OR Apache-2.0 |
| Cargo | simplecss | 0.2.2 | Apache-2.0 OR MIT |
| Cargo | siphasher | 1.0.6 | MIT OR Apache-2.0 |
| Cargo | sirocco | 0.4.3 | MIT OR Apache-2.0 |
| Cargo | slab | 0.4.12 | MIT |
| Cargo | smallvec | 1.16.7 | MIT OR Apache-2.0 |
| Cargo | smb2 | 0.46.1 | MIT OR Apache-2.0 |
| Cargo | socket-pktinfo | 0.4.3 | MIT |
| Cargo | socket2 | 0.6.7 | MIT OR Apache-2.0 |
| Cargo | softbuffer | 0.4.8 | MIT OR Apache-2.0 |
| Cargo | soup3 | 0.5.0 | MIT |
| Cargo | soup3-sys | 0.5.0 | MIT |
| Cargo | spin | 0.9.9 | MIT |
| Cargo | spki | 0.8.1 | Apache-2.0 OR MIT |
| Cargo | sponge-cursor | 0.1.0 | MIT OR Apache-2.0 |
| Cargo | ssh-cipher | 0.4.0 | Apache-2.0 OR MIT |
| Cargo | ssh-derive | 0.4.3 | Apache-2.0 OR MIT |
| Cargo | ssh-encoding | 0.4.4 | Apache-2.0 OR MIT |
| Cargo | ssh-key | 0.7.1 | Apache-2.0 OR MIT |
| Cargo | stable_deref_trait | 1.2.1 | MIT OR Apache-2.0 |
| Cargo | static_assertions | 1.1.0 | MIT OR Apache-2.0 |
| Cargo | static_vcruntime | 3.0.0 | MIT OR Apache-2.0 OR Zlib |
| Cargo | strict-num | 0.1.1 | MIT |
| Cargo | string_cache | 0.11.0 | MIT OR Apache-2.0 |
| Cargo | string_cache | 0.9.0 | MIT OR Apache-2.0 |
| Cargo | string_cache_codegen | 0.11.2 | MIT OR Apache-2.0 |
| Cargo | string_cache_codegen | 0.6.1 | MIT OR Apache-2.0 |
| Cargo | strsim | 0.11.1 | MIT |
| Cargo | subtle | 2.6.1 | BSD-3-Clause |
| Cargo | suppaftp | 13.1.0 | MIT OR Apache-2.0 |
| Cargo | svgtypes | 0.16.2 | Apache-2.0 OR MIT |
| Cargo | swift-rs | 1.0.9 | MIT OR Apache-2.0 |
| Cargo | syn | 1.0.109 | MIT OR Apache-2.0 |
| Cargo | syn | 2.0.119 | MIT OR Apache-2.0 |
| Cargo | syn | 3.0.12 | MIT OR Apache-2.0 |
| Cargo | sync_wrapper | 1.0.3 | Apache-2.0 |
| Cargo | synstructure | 0.13.2 | MIT |
| Cargo | synstructure | 0.14.0 | MIT |
| Cargo | system-configuration | 0.8.0 | MIT OR Apache-2.0 |
| Cargo | system-configuration-sys | 0.6.0 | MIT OR Apache-2.0 |
| Cargo | system-deps | 6.2.2 | MIT OR Apache-2.0 |
| Cargo | tao | 0.37.3 | Apache-2.0 |
| Cargo | tao-macros | 0.1.4 | MIT OR Apache-2.0 |
| Cargo | tar | 0.4.47 | MIT OR Apache-2.0 |
| Cargo | target-lexicon | 0.12.16 | Apache-2.0 WITH LLVM-exception |
| Cargo | tauri | 2.12.7 | Apache-2.0 OR MIT |
| Cargo | tauri-build | 2.7.6 | Apache-2.0 OR MIT |
| Cargo | tauri-codegen | 2.7.6 | Apache-2.0 OR MIT |
| Cargo | tauri-macros | 2.7.6 | Apache-2.0 OR MIT |
| Cargo | tauri-plugin | 2.7.4 | Apache-2.0 OR MIT |
| Cargo | tauri-plugin-log | 2.10.2 | Apache-2.0 OR MIT |
| Cargo | tauri-plugin-process | 2.4.0 | Apache-2.0 OR MIT |
| Cargo | tauri-plugin-single-instance | 2.5.5 | Apache-2.0 OR MIT |
| Cargo | tauri-plugin-updater | 2.14.1 | Apache-2.0 OR MIT |
| Cargo | tauri-plugin-window-state | 2.5.0 | Apache-2.0 OR MIT |
| Cargo | tauri-runtime | 2.12.4 | Apache-2.0 OR MIT |
| Cargo | tauri-runtime-wry | 2.12.5 | Apache-2.0 OR MIT |
| Cargo | tauri-utils | 2.10.4 | Apache-2.0 OR MIT |
| Cargo | tauri-winres | 0.3.7 | MIT |
| Cargo | tempfile | 3.27.0 | MIT OR Apache-2.0 |
| Cargo | tendril | 0.5.1 | MIT OR Apache-2.0 |
| Cargo | thiserror | 1.0.69 | MIT OR Apache-2.0 |
| Cargo | thiserror | 2.0.27 | MIT OR Apache-2.0 |
| Cargo | thiserror-impl | 1.0.69 | MIT OR Apache-2.0 |
| Cargo | thiserror-impl | 2.0.27 | MIT OR Apache-2.0 |
| Cargo | tiff | 0.11.3 | MIT |
| Cargo | time | 0.3.55 | MIT OR Apache-2.0 |
| Cargo | time-core | 0.1.9 | MIT OR Apache-2.0 |
| Cargo | time-macros | 0.2.32 | MIT OR Apache-2.0 |
| Cargo | tiny-skia | 0.12.0 | BSD-3-Clause |
| Cargo | tiny-skia-path | 0.12.0 | BSD-3-Clause |
| Cargo | tinystr | 0.8.5 | Unicode-3.0 |
| Cargo | tinyvec | 1.13.3 | Zlib OR Apache-2.0 OR MIT |
| Cargo | tokio | 1.55.1 | MIT |
| Cargo | tokio-macros | 2.7.2 | MIT |
| Cargo | tokio-rustls | 0.26.6 | MIT OR Apache-2.0 |
| Cargo | tokio-util | 0.7.20 | MIT |
| Cargo | toml | 0.8.2 | MIT OR Apache-2.0 |
| Cargo | toml | 1.2.3+spec-1.1.0 | MIT OR Apache-2.0 |
| Cargo | toml_datetime | 0.6.3 | MIT OR Apache-2.0 |
| Cargo | toml_datetime | 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 |
| Cargo | toml_edit | 0.19.15 | MIT OR Apache-2.0 |
| Cargo | toml_edit | 0.20.2 | MIT OR Apache-2.0 |
| Cargo | toml_edit | 0.25.22+spec-1.1.0 | MIT OR Apache-2.0 |
| Cargo | toml_parser | 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 |
| Cargo | toml_writer | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 |
| Cargo | tower | 0.5.3 | MIT |
| Cargo | tower-http | 0.7.1 | MIT |
| Cargo | tower-layer | 0.3.3 | MIT |
| Cargo | tower-service | 0.3.3 | MIT |
| Cargo | tracing | 0.1.45 | MIT |
| Cargo | tracing-attributes | 0.1.32 | MIT |
| Cargo | tracing-core | 0.1.37 | MIT |
| Cargo | tray-icon | 0.25.1 | MIT OR Apache-2.0 |
| Cargo | try-lock | 0.2.5 | MIT |
| Cargo | typed-path | 0.13.0 | MIT OR Apache-2.0 |
| Cargo | typeid | 1.0.3 | MIT OR Apache-2.0 |
| Cargo | typenum | 1.20.1 | MIT OR Apache-2.0 |
| Cargo | uds_windows | 1.2.1 | MIT |
| Cargo | unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| Cargo | unicode-segmentation | 1.14.0 | MIT OR Apache-2.0 |
| Cargo | universal-hash | 0.6.1 | MIT OR Apache-2.0 |
| Cargo | untrusted | 0.9.0 | ISC |
| Cargo | ureq | 2.12.1 | MIT OR Apache-2.0 |
| Cargo | url | 2.5.9 | MIT OR Apache-2.0 |
| Cargo | urlencoding | 2.1.3 | MIT |
| Cargo | urlpattern | 0.6.0 | MIT |
| Cargo | usvg | 0.51.0 | Apache-2.0 OR MIT |
| Cargo | utf8_iter | 1.1.0 | Apache-2.0 OR MIT |
| Cargo | utf_types | 1.0.0 | Apache-2.0 OR MIT |
| Cargo | uuid | 1.30.0 | Apache-2.0 OR MIT |
| Cargo | version-compare | 0.2.2 | MIT |
| Cargo | version_check | 0.9.5 | MIT/Apache-2.0 |
| Cargo | vswhom | 0.1.0 | MIT |
| Cargo | vswhom-sys | 0.1.3 | MIT |
| Cargo | walkdir | 2.5.1 | Unlicense/MIT |
| Cargo | want | 0.3.2 | MIT |
| Cargo | wasi | 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| Cargo | wasip2 | 1.0.4+wasi-0.2.12 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| Cargo | wasm-bindgen | 0.2.131 | MIT OR Apache-2.0 |
| Cargo | wasm-bindgen-futures | 0.4.81 | MIT OR Apache-2.0 |
| Cargo | wasm-bindgen-macro | 0.2.131 | MIT OR Apache-2.0 |
| Cargo | wasm-bindgen-macro-support | 0.2.131 | MIT OR Apache-2.0 |
| Cargo | wasm-bindgen-shared | 0.2.131 | MIT OR Apache-2.0 |
| Cargo | wasm-streams | 0.5.0 | MIT OR Apache-2.0 |
| Cargo | web-sys | 0.3.108 | MIT OR Apache-2.0 |
| Cargo | web-time | 1.1.0 | MIT OR Apache-2.0 |
| Cargo | web_atoms | 0.2.6 | MIT OR Apache-2.0 |
| Cargo | web_atoms | 0.3.0 | MIT OR Apache-2.0 |
| Cargo | webkit2gtk | 2.0.2 | MIT |
| Cargo | webkit2gtk-sys | 2.0.2 | MIT |
| Cargo | webpki-root-certs | 1.0.12 | CDLA-Permissive-2.0 |
| Cargo | webpki-roots | 0.26.11 | CDLA-Permissive-2.0 |
| Cargo | webpki-roots | 1.0.12 | CDLA-Permissive-2.0 |
| Cargo | webview2-com | 0.39.1 | MIT |
| Cargo | webview2-com-macros | 0.8.1 | MIT |
| Cargo | webview2-com-sys | 0.39.1 | MIT |
| Cargo | weezl | 0.1.12 | MIT OR Apache-2.0 |
| Cargo | winapi | 0.3.9 | MIT/Apache-2.0 |
| Cargo | winapi-i686-pc-windows-gnu | 0.4.0 | MIT/Apache-2.0 |
| Cargo | winapi-util | 0.1.11 | Unlicense OR MIT |
| Cargo | winapi-x86_64-pc-windows-gnu | 0.4.0 | MIT/Apache-2.0 |
| Cargo | window-vibrancy | 0.8.1 | Apache-2.0 OR MIT |
| Cargo | windows | 0.62.2 | MIT OR Apache-2.0 |
| Cargo | windows-collections | 0.3.2 | MIT OR Apache-2.0 |
| Cargo | windows-core | 0.62.2 | MIT OR Apache-2.0 |
| Cargo | windows-future | 0.3.2 | MIT OR Apache-2.0 |
| Cargo | windows-implement | 0.60.2 | MIT OR Apache-2.0 |
| Cargo | windows-interface | 0.59.3 | MIT OR Apache-2.0 |
| Cargo | windows-link | 0.100.0 | MIT OR Apache-2.0 |
| Cargo | windows-link | 0.101.0 | MIT OR Apache-2.0 |
| Cargo | windows-link | 0.2.1 | MIT OR Apache-2.0 |
| Cargo | windows-numerics | 0.3.1 | MIT OR Apache-2.0 |
| Cargo | windows-registry | 0.101.0 | MIT OR Apache-2.0 |
| Cargo | windows-result | 0.101.0 | MIT OR Apache-2.0 |
| Cargo | windows-result | 0.4.1 | MIT OR Apache-2.0 |
| Cargo | windows-strings | 0.101.0 | MIT OR Apache-2.0 |
| Cargo | windows-strings | 0.5.1 | MIT OR Apache-2.0 |
| Cargo | windows-sys | 0.101.0 | MIT OR Apache-2.0 |
| Cargo | windows-sys | 0.45.0 | MIT OR Apache-2.0 |
| Cargo | windows-sys | 0.52.0 | MIT OR Apache-2.0 |
| Cargo | windows-sys | 0.59.0 | MIT OR Apache-2.0 |
| Cargo | windows-sys | 0.61.2 | MIT OR Apache-2.0 |
| Cargo | windows-targets | 0.42.2 | MIT OR Apache-2.0 |
| Cargo | windows-targets | 0.52.6 | MIT OR Apache-2.0 |
| Cargo | windows-threading | 0.2.1 | MIT OR Apache-2.0 |
| Cargo | windows-version | 0.1.7 | MIT OR Apache-2.0 |
| Cargo | windows_aarch64_gnullvm | 0.42.2 | MIT OR Apache-2.0 |
| Cargo | windows_aarch64_gnullvm | 0.52.6 | MIT OR Apache-2.0 |
| Cargo | windows_aarch64_msvc | 0.42.2 | MIT OR Apache-2.0 |
| Cargo | windows_aarch64_msvc | 0.52.6 | MIT OR Apache-2.0 |
| Cargo | windows_i686_gnu | 0.42.2 | MIT OR Apache-2.0 |
| Cargo | windows_i686_gnu | 0.52.6 | MIT OR Apache-2.0 |
| Cargo | windows_i686_gnullvm | 0.52.6 | MIT OR Apache-2.0 |
| Cargo | windows_i686_msvc | 0.42.2 | MIT OR Apache-2.0 |
| Cargo | windows_i686_msvc | 0.52.6 | MIT OR Apache-2.0 |
| Cargo | windows_x86_64_gnu | 0.42.2 | MIT OR Apache-2.0 |
| Cargo | windows_x86_64_gnu | 0.52.6 | MIT OR Apache-2.0 |
| Cargo | windows_x86_64_gnullvm | 0.42.2 | MIT OR Apache-2.0 |
| Cargo | windows_x86_64_gnullvm | 0.52.6 | MIT OR Apache-2.0 |
| Cargo | windows_x86_64_msvc | 0.42.2 | MIT OR Apache-2.0 |
| Cargo | windows_x86_64_msvc | 0.52.6 | MIT OR Apache-2.0 |
| Cargo | winnow | 0.5.40 | MIT |
| Cargo | winnow | 1.0.5 | MIT |
| Cargo | winreg | 0.10.1 | MIT |
| Cargo | winreg | 0.56.0 | MIT |
| Cargo | wit-bindgen | 0.57.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| Cargo | wnaf | 0.14.1 | Apache-2.0 OR MIT |
| Cargo | writeable | 0.6.4 | Unicode-3.0 |
| Cargo | wry | 0.57.4 | Apache-2.0 OR MIT |
| Cargo | x11 | 2.21.0 | MIT |
| Cargo | x11-dl | 2.21.0 | MIT |
| Cargo | x509-parser | 0.18.1 | MIT OR Apache-2.0 |
| Cargo | xattr | 1.7.0 | MIT OR Apache-2.0 |
| Cargo | xdg-home | 1.3.0 | MIT |
| Cargo | xxhash-rust | 0.8.21 | BSL-1.0 |
| Cargo | yasna | 0.6.0 | MIT OR Apache-2.0 |
| Cargo | yoke | 0.8.4 | Unicode-3.0 |
| Cargo | yoke-derive | 0.8.4 | Unicode-3.0 |
| Cargo | zbus | 4.4.0 | MIT |
| Cargo | zbus | 5.19.2 | MIT |
| Cargo | zbus_macros | 4.4.0 | MIT |
| Cargo | zbus_macros | 5.19.2 | MIT |
| Cargo | zbus_names | 3.0.0 | MIT |
| Cargo | zbus_names | 4.3.5 | MIT |
| Cargo | zcheapstr | 1.4.0 | MIT |
| Cargo | zerocopy | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |
| Cargo | zerocopy-derive | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |
| Cargo | zerofrom | 0.1.8 | Unicode-3.0 |
| Cargo | zerofrom-derive | 0.1.8 | Unicode-3.0 |
| Cargo | zeroize | 1.9.2 | Apache-2.0 OR MIT |
| Cargo | zeroize_derive | 1.5.0 | Apache-2.0 OR MIT |
| Cargo | zerotrie | 0.2.5 | Unicode-3.0 |
| Cargo | zerovec | 0.11.9 | Unicode-3.0 |
| Cargo | zerovec-derive | 0.11.7 | Unicode-3.0 |
| Cargo | zip | 9.10.1 | MIT |
| Cargo | zlib-rs | 0.6.10 | Zlib |
| Cargo | zmij | 1.0.23 | MIT |
| Cargo | zune-core | 0.5.6 | MIT OR Apache-2.0 OR Zlib |
| Cargo | zune-jpeg | 0.5.19 | MIT OR Apache-2.0 OR Zlib |
| Cargo | zvariant | 4.2.0 | MIT |
| Cargo | zvariant | 5.15.2 | MIT |
| Cargo | zvariant_derive | 4.2.0 | MIT |
| Cargo | zvariant_derive | 5.15.1 | MIT |
| Cargo | zvariant_utils | 2.1.0 | MIT |
| Cargo | zvariant_utils | 4.2.1 | MIT |
| npm | @adobe/css-tools | 4.5.0 | MIT |
| npm | @babel/code-frame | 7.29.20 | MIT |
| npm | @babel/helper-validator-identifier | 7.29.20 | MIT |
| npm | @babel/runtime | 7.29.20 | MIT |
| npm | @emnapi/core | 1.11.3 | MIT |
| npm | @emnapi/runtime | 1.11.3 | MIT |
| npm | @emnapi/wasi-threads | 1.2.3 | MIT |
| npm | @exodus/bytes | 1.16.0 | MIT |
| npm | @fontsource/antonio | 6.0.1 | OFL-1.1 |
| npm | @fontsource/ibm-plex-mono | 6.0.2 | OFL-1.1 |
| npm | @fontsource/inter | 6.0.2 | OFL-1.1 |
| npm | @jridgewell/gen-mapping | 0.3.13 | MIT |
| npm | @jridgewell/remapping | 2.3.5 | MIT |
| npm | @jridgewell/resolve-uri | 3.1.3 | MIT |
| npm | @jridgewell/sourcemap-codec | 1.6.0 | MIT |
| npm | @jridgewell/trace-mapping | 0.3.31 | MIT |
| npm | @napi-rs/wasm-runtime | 1.2.2 | MIT |
| npm | @oxc-project/types | 0.164.0 | MIT |
| npm | @rolldown/binding-android-arm-eabi | 1.6.0 | MIT |
| npm | @rolldown/binding-android-arm64 | 1.6.0 | MIT |
| npm | @rolldown/binding-darwin-arm64 | 1.6.0 | MIT |
| npm | @rolldown/binding-darwin-x64 | 1.6.0 | MIT |
| npm | @rolldown/binding-freebsd-x64 | 1.6.0 | MIT |
| npm | @rolldown/binding-linux-arm-gnueabihf | 1.6.0 | MIT |
| npm | @rolldown/binding-linux-arm64-gnu | 1.6.0 | MIT |
| npm | @rolldown/binding-linux-arm64-musl | 1.6.0 | MIT |
| npm | @rolldown/binding-linux-ppc64-gnu | 1.6.0 | MIT |
| npm | @rolldown/binding-linux-s390x-gnu | 1.6.0 | MIT |
| npm | @rolldown/binding-linux-x64-gnu | 1.6.0 | MIT |
| npm | @rolldown/binding-linux-x64-musl | 1.6.0 | MIT |
| npm | @rolldown/binding-openharmony-arm64 | 1.6.0 | MIT |
| npm | @rolldown/binding-wasm32-wasi | 1.6.0 | MIT |
| npm | @rolldown/binding-win32-arm64-msvc | 1.6.0 | MIT |
| npm | @rolldown/binding-win32-x64-msvc | 1.6.0 | MIT |
| npm | @rolldown/pluginutils | 1.1.2 | MIT |
| npm | @tailwindcss/node | 4.3.5 | MIT |
| npm | @tailwindcss/oxide | 4.3.5 | MIT |
| npm | @tailwindcss/oxide-android-arm64 | 4.3.5 | MIT |
| npm | @tailwindcss/oxide-darwin-arm64 | 4.3.5 | MIT |
| npm | @tailwindcss/oxide-darwin-x64 | 4.3.5 | MIT |
| npm | @tailwindcss/oxide-freebsd-x64 | 4.3.5 | MIT |
| npm | @tailwindcss/oxide-linux-arm-gnueabihf | 4.3.5 | MIT |
| npm | @tailwindcss/oxide-linux-arm64-gnu | 4.3.5 | MIT |
| npm | @tailwindcss/oxide-linux-arm64-musl | 4.3.5 | MIT |
| npm | @tailwindcss/oxide-linux-x64-gnu | 4.3.5 | MIT |
| npm | @tailwindcss/oxide-linux-x64-musl | 4.3.5 | MIT |
| npm | @tailwindcss/oxide-wasm32-wasi | 4.3.5 | MIT |
| npm | @tailwindcss/oxide-win32-arm64-msvc | 4.3.5 | MIT |
| npm | @tailwindcss/oxide-win32-x64-msvc | 4.3.5 | MIT |
| npm | @tailwindcss/vite | 4.3.5 | MIT |
| npm | @tauri-apps/api | 2.12.5 | Apache-2.0 OR MIT |
| npm | @tauri-apps/cli | 2.12.6 | Apache-2.0 OR MIT |
| npm | @tauri-apps/cli-darwin-arm64 | 2.12.6 | Apache-2.0 OR MIT |
| npm | @tauri-apps/cli-darwin-x64 | 2.12.6 | Apache-2.0 OR MIT |
| npm | @tauri-apps/cli-linux-arm-gnueabihf | 2.12.6 | Apache-2.0 OR MIT |
| npm | @tauri-apps/cli-linux-arm64-gnu | 2.12.6 | Apache-2.0 OR MIT |
| npm | @tauri-apps/cli-linux-arm64-musl | 2.12.6 | Apache-2.0 OR MIT |
| npm | @tauri-apps/cli-linux-riscv64-gnu | 2.12.6 | Apache-2.0 OR MIT |
| npm | @tauri-apps/cli-linux-x64-gnu | 2.12.6 | Apache-2.0 OR MIT |
| npm | @tauri-apps/cli-linux-x64-musl | 2.12.6 | Apache-2.0 OR MIT |
| npm | @tauri-apps/cli-win32-arm64-msvc | 2.12.6 | Apache-2.0 OR MIT |
| npm | @tauri-apps/cli-win32-ia32-msvc | 2.12.6 | Apache-2.0 OR MIT |
| npm | @tauri-apps/cli-win32-x64-msvc | 2.12.6 | Apache-2.0 OR MIT |
| npm | @testing-library/dom | 10.4.2 | MIT |
| npm | @testing-library/jest-dom | 8.0.0 | MIT |
| npm | @testing-library/react | 16.3.3 | MIT |
| npm | @testing-library/user-event | 14.6.15 | MIT |
| npm | @tybys/wasm-util | 0.10.3 | MIT |
| npm | @types/aria-query | 5.0.4 | MIT |
| npm | @types/chai | 5.2.3 | MIT |
| npm | @types/deep-eql | 4.0.2 | MIT |
| npm | @types/estree | 1.0.11 | MIT |
| npm | @types/react | 19.3.4 | MIT |
| npm | @types/react-dom | 19.3.0 | MIT |
| npm | @typescript/typescript-aix-ppc64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-android-arm64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-darwin-arm64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-darwin-x64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-freebsd-arm64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-freebsd-x64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-linux-arm | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-linux-arm64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-linux-loong64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-linux-mips64el | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-linux-ppc64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-linux-riscv64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-linux-s390x | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-linux-x64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-netbsd-arm64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-netbsd-x64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-openbsd-arm64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-openbsd-x64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-sunos-x64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-win32-arm64 | 7.1.2 | Apache-2.0 |
| npm | @typescript/typescript-win32-x64 | 7.1.2 | Apache-2.0 |
| npm | @vitejs/plugin-react | 6.4.0 | MIT |
| npm | @vitest/mocker | 5.1.2 | MIT |
| npm | @vitest/spy | 5.1.2 | MIT |
| npm | @xterm/addon-fit | 0.11.0 | MIT |
| npm | @xterm/xterm | 6.0.0 | MIT |
| npm | ansi-regex | 5.0.1 | MIT |
| npm | ansi-styles | 5.2.0 | MIT |
| npm | aria-query | 5.3.0 | Apache-2.0 |
| npm | assertion-error | 2.0.1 | MIT |
| npm | bcp-47 | 3.0.1 | MIT |
| npm | bcp-47-match | 3.0.0 | MIT |
| npm | chai | 6.3.0 | MIT |
| npm | css.escape | 1.5.1 | MIT |
| npm | csstype | 3.2.4 | MIT |
| npm | data-urls | 8.0.0 | MIT |
| npm | decimal.js | 10.6.0 | MIT |
| npm | dequal | 2.0.3 | MIT |
| npm | detect-libc | 2.1.2 | Apache-2.0 |
| npm | dom-accessibility-api | 0.5.16 | MIT |
| npm | dom-accessibility-api | 0.6.3 | MIT |
| npm | enhanced-resolve | 5.27.3 | MIT |
| npm | entities | 9.0.0 | BSD-2-Clause |
| npm | es-module-lexer | 2.3.2 | MIT |
| npm | estree-walker | 3.0.3 | MIT |
| npm | expect-type | 1.4.0 | Apache-2.0 |
| npm | fdir | 6.5.0 | MIT |
| npm | fsevents | 2.3.3 | MIT |
| npm | graceful-fs | 4.2.12 | BlueOak-1.0.0 |
| npm | html-encoding-sniffer | 7.0.0 | MIT |
| npm | indent-string | 4.0.0 | MIT |
| npm | is-alphabetical | 2.0.1 | MIT |
| npm | is-alphanumerical | 2.0.1 | MIT |
| npm | is-decimal | 2.0.1 | MIT |
| npm | is-potential-custom-element-name | 1.0.1 | MIT |
| npm | jiti | 2.7.0 | MIT |
| npm | js-tokens | 4.0.0 | MIT |
| npm | jsdom | 31.2.0 | MIT |
| npm | lightningcss | 1.33.0 | MPL-2.0 |
| npm | lightningcss-android-arm64 | 1.33.0 | MPL-2.0 |
| npm | lightningcss-darwin-arm64 | 1.33.0 | MPL-2.0 |
| npm | lightningcss-darwin-x64 | 1.33.0 | MPL-2.0 |
| npm | lightningcss-freebsd-x64 | 1.33.0 | MPL-2.0 |
| npm | lightningcss-linux-arm-gnueabihf | 1.33.0 | MPL-2.0 |
| npm | lightningcss-linux-arm64-gnu | 1.33.0 | MPL-2.0 |
| npm | lightningcss-linux-arm64-musl | 1.33.0 | MPL-2.0 |
| npm | lightningcss-linux-x64-gnu | 1.33.0 | MPL-2.0 |
| npm | lightningcss-linux-x64-musl | 1.33.0 | MPL-2.0 |
| npm | lightningcss-win32-arm64-msvc | 1.33.0 | MPL-2.0 |
| npm | lightningcss-win32-x64-msvc | 1.33.0 | MPL-2.0 |
| npm | lru-cache | 11.6.8 | BlueOak-1.0.0 |
| npm | lucide-react | 1.97.0 | ISC |
| npm | lz-string | 1.5.0 | MIT |
| npm | magic-string | 1.5.4 | MIT |
| npm | min-indent | 1.0.1 | MIT |
| npm | nanoid | 3.3.20 | MIT |
| npm | napi-windows-process-start-time | 0.1.0 | MIT |
| npm | obug | 3.0.0 | MIT |
| npm | parse5 | 8.1.1 | MIT |
| npm | parse5-parser-stream | 8.1.1 | MIT |
| npm | picocolors | 1.1.1 | ISC |
| npm | picomatch | 4.0.7 | MIT |
| npm | postcss | 8.5.35 | MIT |
| npm | pretty-format | 27.5.1 | MIT |
| npm | punycode | 2.3.1 | MIT |
| npm | react | 19.3.1 | MIT |
| npm | react-dom | 19.3.1 | MIT |
| npm | react-is | 17.0.2 | MIT |
| npm | redent | 3.0.0 | MIT |
| npm | rolldown | 1.6.0 | MIT |
| npm | saxes | 6.0.0 | ISC |
| npm | scheduler | 0.28.0 | MIT |
| npm | source-map-js | 1.3.0 | BSD-3-Clause |
| npm | std-env | 4.3.0 | MIT |
| npm | strip-indent | 3.0.0 | MIT |
| npm | tailwindcss | 4.3.5 | MIT |
| npm | tapable | 2.3.6 | MIT |
| npm | tinybench | 6.2.6 | MIT |
| npm | tinyexec | 1.6.0 | MIT |
| npm | tinyglobby | 0.2.17 | MIT |
| npm | tldts | 7.6.10 | MIT |
| npm | tldts-core | 7.6.10 | MIT |
| npm | tough-cookie | 6.1.1 | BSD-3-Clause |
| npm | tr46 | 7.0.0 | MIT |
| npm | tslib | 2.8.1 | 0BSD |
| npm | typescript | 7.1.2 | Apache-2.0 |
| npm | undici | 8.14.1 | MIT |
| npm | vite | 8.4.6 | MIT |
| npm | vitest | 5.1.2 | MIT |
| npm | w3c-xmlserializer | 6.0.0 | MIT |
| npm | webidl-conversions | 8.0.1 | BSD-2-Clause |
| npm | whatwg-mimetype | 5.0.0 | MIT |
| npm | whatwg-url | 17.3.2 | MIT |
| npm | why-is-node-running | 3.2.1 | MIT |
| npm | xml-name-validator | 5.0.0 | Apache-2.0 |
| npm | xmlchars | 2.2.0 | MIT |
