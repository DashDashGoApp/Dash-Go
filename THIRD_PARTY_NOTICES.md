# Third-Party Notices

Dash-Go includes, links, or reviews third-party software and font assets as part of its release source and binaries. This file identifies those components, their pinned versions where applicable, and the licenses or notices that apply.

This notice file covers software and assets distributed with Dash-Go or installed by Dash-Go. Optional online services, APIs, and user-configured providers are described separately in `INTEGRATIONS.md`.

The complete license texts named below are provided in `third_party_licenses/`.

## Included and reviewed Go software

| Component | Version | License | Purpose |
|---|---:|---|---|
| `github.com/unraid/apprise-go` | `v0.4.1` | BSD 2-Clause | Optional household notification delivery |
| `github.com/Azure/go-amqp` | `v1.7.0` | MIT | AMQP 1.0 transport used by Apprise-Go |
| `github.com/ProtonMail/go-crypto` | `v1.5.2` | BSD 3-Clause | OpenPGP support used by Apprise-Go |
| `github.com/cloudflare/circl` | `v1.6.5` | BSD 3-Clause | Cryptographic primitives used by Apprise-Go's OpenPGP support |
| `github.com/gomarkdown/markdown` | `v0.0.0-20261124143954-1814b856890d` | BSD 2-Clause | Markdown conversion used by Apprise-Go |
| `github.com/rabbitmq/amqp091-go` | `v1.17.0` | BSD 2-Clause | AMQP 0-9-1 transport used by Apprise-Go |
| `github.com/tdewolff/minify/v2` | `v2.24.13` | MIT | Deterministic generated JavaScript minification with identifiers retained |
| `github.com/tdewolff/parse/v2` | `v2.8.12` | MIT | ECMAScript parsing used by the generated-bundle minifier |
| `golang.org/x/crypto` | `v0.60.0` | BSD 3-Clause | Cryptographic support used by Apprise-Go |
| `golang.org/x/mod` | `v0.42.0` | BSD 3-Clause | Go module metadata support in the resolved Go module graph |
| `golang.org/x/net` | `v0.64.0` | BSD 3-Clause | HTML-processing support used by Apprise-Go |
| `golang.org/x/sync` | `v0.25.0` | BSD 3-Clause | Concurrency support in the resolved Go module graph |
| `golang.org/x/sys` | `v0.50.0` | BSD 3-Clause | Low-level operating-system support in the resolved Go module graph |
| `golang.org/x/text` | `v0.44.0` | BSD 3-Clause | International text processing support in the resolved Go module graph |
| `golang.org/x/tools` | `v0.52.0` | BSD 3-Clause | Go tooling support in the resolved Go module graph |
| `gopkg.in/yaml.v3` | `v3.0.1` | MIT AND Apache-2.0 | YAML configuration parsing used by Apprise-Go |
| `mellium.im/reader` | `v0.1.0` | BSD 2-Clause | XML reader support used by Apprise-Go's XMPP delivery |
| `mellium.im/sasl` | `v0.3.2` | BSD 2-Clause | SASL authentication used by Apprise-Go's XMPP delivery |
| `mellium.im/xmlstream` | `v0.15.4` | BSD 2-Clause | XML stream support used by Apprise-Go's XMPP delivery |
| `mellium.im/xmpp` | `v0.23.0` | BSD 2-Clause | XMPP delivery used by Apprise-Go |

### Apprise-Go

Copyright (c) 2025-2026, Chris Caron `<lead2gold@gmail.com>`

Apprise-Go is used as an optional Go notification-routing library. It is licensed under the BSD 2-Clause License.

Apprise-Go is a Go port of Apprise by Chris Caron. Its upstream notice identifies certain default notification icon assets as based on Heroicons under the MIT License. Dash-Go does not package those Apprise-Go icon assets; this attribution is retained to preserve the upstream notice context.

### Gomarkdown

Copyright © 2011 Russ Ross
Copyright © 2018 Krzysztof Kowalczyk
Copyright © 2018 Authors

Gomarkdown is licensed under the BSD 2-Clause License.

### Tdewolff minify and parse

Copyright (c) 2015 Taco de Wolff

`github.com/tdewolff/minify/v2` and `github.com/tdewolff/parse/v2` are licensed under the MIT License. Dash-Go uses the JavaScript minifier only while generating and verifying browser bundles, with variable and function names retained.

### Go supplementary libraries

Copyright 2009 The Go Authors.

`golang.org/x/crypto`, `golang.org/x/mod`, `golang.org/x/net`, `golang.org/x/sync`, `golang.org/x/sys`, `golang.org/x/text`, and `golang.org/x/tools` are licensed under the BSD 3-Clause License.

### Apprise-Go transport and crypto dependencies (from Apprise-Go v0.4.x)

- `github.com/Azure/go-amqp`: Copyright (C) 2017 Kale Blankenship, portions Copyright (C) Microsoft Corporation; MIT License.
- `github.com/ProtonMail/go-crypto`: Copyright (c) 2009 The Go Authors; BSD 3-Clause License.
- `github.com/cloudflare/circl`: Copyright (c) 2019 Cloudflare; BSD 3-Clause License.
- `github.com/rabbitmq/amqp091-go`: Copyright (c) 2021 VMware, Inc. or its affiliates, Copyright (c) 2012-2021 Sean Treadway, SoundCloud Ltd.; BSD 2-Clause License.
- `mellium.im/reader`, `mellium.im/sasl`, `mellium.im/xmlstream`, `mellium.im/xmpp`: Copyright © The Mellium Contributors; BSD 2-Clause License.

### YAML v3

`gopkg.in/yaml.v3` `v3.0.1` includes Go ports of libyaml files under the MIT License (Copyright 2006–2011 Kirill Simonov) and remaining project files under Apache License 2.0 (Copyright 2011–2019 Canonical Ltd). Its source tree is therefore recorded as `MIT AND Apache-2.0`; complete texts are provided in `third_party_licenses/MIT.txt` and `third_party_licenses/Apache-2.0.txt`.

## Included Rust software (native kiosk)

Since 2.0.0 the display is the native `dashgo-kiosk` binary, a Rust program built from
`app/kiosk` with the pinned toolchain (`rust-toolchain.toml`, Rust 1.100.0) for five static
musl targets. Its direct dependencies are `libc`, `resvg`, `serde_json`, `swash`, `tiny-skia`
and `x11rb`. The table below is every crate linked into the released kiosk binaries — 75
crates, resolved from the pinned `app/kiosk/Cargo.lock` for the five Linux release targets by
the release builder's crate inventory (the same inventory the release SBOM records). Build-time
procedural-macro crates and dev-only test crates are not linked into the binary and are not
listed.

Many of these crates are offered under a choice of licenses (most often `MIT OR Apache-2.0`).
The table names the license Dash-Go uses each crate under; the upstream crate metadata keeps
the full choice.

| Component | Version | License | Purpose |
|---|---:|---|---|
| `adler2` | `2.0.1` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `arrayref` | `0.3.9` | BSD-2-Clause | Linked into the native kiosk (`app/kiosk`) |
| `arrayvec` | `0.7.8` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `base64` | `0.23.1` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `bitflags` | `2.13.2` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `bytemuck` | `1.25.2` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `byteorder-lite` | `0.1.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `cfg-if` | `1.0.5` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `color_quant` | `1.1.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `crc32fast` | `1.5.5` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `data-url` | `0.3.2` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `fdeflate` | `0.3.7` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `flate2` | `1.1.11` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `float-cmp` | `0.9.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `foldhash` | `0.2.0` | Zlib | Linked into the native kiosk (`app/kiosk`) |
| `font-types` | `0.12.7` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `fontconfig-parser` | `0.5.8` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `fontdb` | `0.24.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `gethostname` | `1.1.0` | Apache-2.0 | Linked into the native kiosk (`app/kiosk`) |
| `gif` | `0.14.2` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `harfrust` | `0.15.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `image-webp` | `0.2.4` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `imagesize` | `0.15.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `itoa` | `1.0.19` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `kurbo` | `0.13.1` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `libc` | `0.2.191` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `linux-raw-sys` | `0.12.1` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `log` | `0.4.35` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `memchr` | `2.8.3` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `memmap2` | `0.9.12` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `miniz_oxide` | `0.8.9` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `miniz_oxide` | `0.9.1` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `once_cell` | `1.21.4` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `pico-args` | `0.5.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `png` | `0.18.1` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `polycool` | `0.4.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `quick-error` | `2.0.1` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `read-fonts` | `0.41.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `read-fonts` | `0.46.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `resvg` | `0.50.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `rgb` | `0.8.53` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `roxmltree` | `0.20.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `roxmltree` | `0.21.2` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `rustix` | `1.1.6` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `serde_core` | `1.0.230` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `serde_json` | `1.0.157` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `simd-adler32` | `0.3.10` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `simplecss` | `0.2.2` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `siphasher` | `1.0.4` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `skrifa` | `0.44.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `skrifa` | `0.49.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `slotmap` | `1.1.1` | Zlib | Linked into the native kiosk (`app/kiosk`) |
| `smallvec` | `1.16.6` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `stable_deref_trait` | `1.2.1` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `strict-num` | `0.1.1` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `svgtypes` | `0.16.2` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `swash` | `0.2.10` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `tiny-skia` | `0.12.0` | BSD-3-Clause | Linked into the native kiosk (`app/kiosk`) |
| `tiny-skia-path` | `0.12.0` | BSD-3-Clause | Linked into the native kiosk (`app/kiosk`) |
| `tinyvec` | `1.13.3` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `unicode-bidi` | `0.3.18` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `unicode-script` | `0.5.9` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `unicode-vo` | `0.1.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `usvg` | `0.50.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `weezl` | `0.1.12` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `x11rb` | `0.13.2` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `x11rb-protocol` | `0.13.2` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `xmlwriter` | `0.1.0` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `yazi` | `0.2.2` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `yoke` | `0.8.4` | Unicode-3.0 | Linked into the native kiosk (`app/kiosk`) |
| `zeno` | `0.3.3` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `zerofrom` | `0.1.8` | Unicode-3.0 | Linked into the native kiosk (`app/kiosk`) |
| `zmij` | `1.0.23` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `zune-core` | `0.5.3` | MIT | Linked into the native kiosk (`app/kiosk`) |
| `zune-jpeg` | `0.5.15` | MIT | Linked into the native kiosk (`app/kiosk`) |

Every license named above is distributed in `third_party_licenses/`.

## Font software

Dash-Go installs these application fonts during normal setup or downloads them only when a user explicitly enables the corresponding optional font choice.

| Font | Use | License | Copyright / attribution |
|---|---|---|---|
| Libre Franklin | Standard Dash-Go interface font | SIL Open Font License 1.1 | Copyright (c) 2015, Impallari Type |
| DM Mono | Standard Dash-Go monospace font | SIL Open Font License 1.1 | Copyright 2020 The DM Mono Project Authors |
| Nunito | Optional Rounded typography choice | SIL Open Font License 1.1 | Copyright 2014 The Nunito Project Authors |
| Atkinson Hyperlegible | Optional Readable typography choice | SIL Open Font License 1.1 | Copyright 2020 Braille Institute of America, Inc. |

## Included license texts

The following complete license texts must be distributed with Dash-Go:

```text
third_party_licenses/
  0BSD.txt
  Apache-2.0-LLVM-exception.txt
  Apache-2.0.txt
  BSD-2-Clause.txt
  BSD-3-Clause.txt
  MIT.txt
  OFL-1.1.txt
  Unicode-3.0.txt
  Unlicense.txt
  Zlib.txt
```

## Scope and maintenance

- This file records Dash-Go linked runtime software, reviewed Go module-graph components, the shipped Rust kiosk closure, and font assets. The release SPDX document narrows its `DEPENDS_ON` relationships to modules whose authenticated build metadata is identical across all five released Linux binaries.
- It does not list Raspberry Pi OS packages, browser packages, or other components installed and maintained by the operating-system distribution.
- It does not grant rights in the names, logos, trademarks, hosted services, or brands of third parties.
- When a Dash-Go release changes the linked runtime dependency graph, reviewed source module graph, or distributed font inventory, update this file and the corresponding license-text directory in the same change.
- The local release builder must verify that every linked release-binary module is covered here, that all five binary inventories match, and that the installed asset set carries every required license text. Extra reviewed graph entries do not become runtime SBOM packages.
