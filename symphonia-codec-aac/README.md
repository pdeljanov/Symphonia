# Symphonia AAC Codec

[<img alt="Docs.rs" src="https://img.shields.io/badge/docs.rs-symphonia_codec_aac-brightgreen?style=for-the-badge" height="22"/>](https://docs.rs/symphonia-codec-aac)

Advanced Audio Coding (AAC) decoder for Project Symphonia.

> [!NOTE]
> This crate is part of Symphonia. Please use the [`symphonia`](https://crates.io/crates/symphonia) crate instead of this one directly.

## Support

This decoder implements the low-complexity (LC) profile as defined in ISO/IEC 14496-3.

Predefined channel configurations 1-7 are supported, including 5.1 and 7.1 with wide
front channels. Layouts defined by a program configuration element (PCE), coupling
channel elements, and HE-AAC (SBR/PS) decoding are not yet supported.

## Attribution

Symphonia's AAC decoder was ported and relicensed from the [NihAV](https://nihav.org/) project with permission from the original author, Kostya Shishkov. The first commit with the original decoder is `3aeeb22`.

## License

Symphonia is provided under the MPL v2.0 license. Please refer to the LICENSE file for more details.

## Contributing

Symphonia is a free and open-source project that welcomes contributions! To get started, please read our [Contribution Guidelines](https://github.com/pdeljanov/Symphonia/blob/main/CONTRIBUTING.md).
