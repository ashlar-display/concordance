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

## `made_two_forum_blocks.bin`

Made by hand, no display's. It has both HDMI Forum blocks, which say different things, so that
the choice of which count (`ForumBlocks`) shows. Two blocks, with valid checksums. The base
block is `made_unstated_tmds.bin`'s with the monitor name `Two Forum`.

CTA extension, from byte `80`, revision 3 with no flags set:

| Bytes      | Value                                                                        |
|------------|------------------------------------------------------------------------------|
| `84`–`87`  | Video Data Block: VICs 16, 95 and 97                                         |
| `88`–`8F`  | HDMI VSDB: address 1.0.0.0, no deep colour, maximum TMDS clock 300 MHz       |
| `90`–`97`  | HF-VSDB: version 1, 600 MHz, SCDC; no FRL, no 4:2:0 deep colour              |
| `98`–`9A`  | YCbCr 4:2:0 Capability Map: the third descriptor (VIC 97) also takes 4:2:0   |
| `9B`–`A2`  | HF-SCDB: version 1, no TMDS rate, no SCDC, FRL to 6 Gbps on four lanes, 4:2:0 at 10 bits |
