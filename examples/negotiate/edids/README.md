# EDIDs of the negotiation snapshot

The `.bin` files here are data for [`tests/snapshot.rs`](../tests/snapshot.rs), which
negotiates each of them and compares the result with the files in
[`snapshots/`](../snapshots/). `doc/testing.md` says how to read and update those.

All but those named `made_*` are the `.bin` files of piaf's `testdata/valid/` and
`testdata/edge/` ([piaf](https://github.com/ashlar-display/piaf)), copied unchanged.

## `made_unstated_tmds.bin`

Made by hand, no display's. It is an HDMI sink that states no TMDS rate, so that the limit
assumed for one shows. Two blocks, with valid checksums.

Base block:

| Bytes      | Value                                                                    |
|------------|--------------------------------------------------------------------------|
| `12`–`13`  | EDID 1.3                                                                 |
| `14`       | `80`: digital input                                                      |
| `18`       | `0A`: RGB; the first detailed timing is preferred                        |
| `23`–`25`  | `00`: no established timings                                             |
| `26`–`35`  | `01`: no standard timings                                                |
| `36`–`47`  | detailed timing: 2560x1440 at 60 Hz, 241.5 MHz (at 10 bits, 301.875 MHz) |
| `48`–`59`  | monitor name `Unstated TMDS`                                             |
| `5A`–`7D`  | two dummy descriptors; no range limits                                   |
| `7E`       | one extension                                                            |

CTA extension, from byte `80`, revision 3 with no flags set:

| Bytes      | Value                                                                    |
|------------|--------------------------------------------------------------------------|
| `84`–`88`  | Video Data Block: VICs 16, 63, 95 and 97                                 |
| `89`–`8F`  | HDMI VSDB: address 1.0.0.0, flags `10` (30-bit deep colour), and no more, so no maximum TMDS clock |

There is no HDMI Forum block.
