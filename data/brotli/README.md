# Static dictionary of Brotli

`dictionary.bin` holds the bytes of the DICT array of [RFC 7932](https://www.rfc-editor.org/rfc/rfc7932), Appendix A, "Static Dictionary Data". They were read from the hexadecimal text of the RFC and from no other implementation.

| | |
| --- | --- |
| Source | `https://www.rfc-editor.org/rfc/rfc7932.txt`, SHA-256 `394abd1879e016f4eac89512c2acaf92f7b2d67feb8ab58b6b118c213be07146` |
| Length | 122,784 bytes, as the RFC states |
| CRC-32 | `0x5136cb04`, as the RFC states |
| SHA-256 | `20e42eb1b511c21806d4d227d07e5dd06877d8ce7b3a817f378f313653f35c70` |

The list of word transformations in `src/brotli_words.rs` is that of Appendix B. Its 121 entries have the length of 648 bytes and the CRC-32 `0x3d965f81` that the RFC states. A native test checks both.

The notice and license are in `notices/IETF-RFC-7932-LICENSE.txt`.
