# Combat reference messages

`zikel-messages.json` contains original framed S2C logical messages from the
user-provided Zikel capture described in ADR 9. Each entry is a pair of relative
nanosecond timestamp and hexadecimal bytes. It includes damage messages targeting
38153, the local player identity, and spawn/removal messages for the target and
damage sources, including later reuse of summon identifiers.

The bytes were extracted through Aetheris's TCP reconstruction and LZ4 decoder.
Expected totals come independently from the user's Questlog reconciliation:
4,807,725 damage, 482 direct hits, 347 periodic ticks, 13 skill groups.
The full private PCAPNG remains outside Git; `combat_history_reference` provides
an explicitly ignored end-to-end test that can be run when it is available.

# Synthetic AION 2.0.14 protected containers

`game-data-2.0.14.json` contains hex-encoded synthetic containers: a versioned
manifest, a compressed table and localisation with a 48-byte payload prefix,
and a type-4 stream containing two indexed ATBK blocks. The first block holds
one 70,000-byte row of ASCII `A`; the second holds `row-two!`. The table has
version 13 and an empty column-hash FString. All key material is zero, with
AppVersion `2.0.14`; no game data or client keys are included.

These fixed bytes were generated outside the Rust reader using OpenSSL AES,
hand-encoded LZ4 literals/matches and the independent Python BLAKE3/header
implementation in [Aion-DPS-Meter at f2722a02](https://github.com/SkeeveAN/Aion-DPS-Meter/blob/f2722a020cde87089fc0238739703cdca2bebbb0/Tools/aion2-dat/aion2dat.py).
Its unmodified `read_table` verified the compressed table, and `atbk_flatten`
verified the entire ATBK row stream, including the oversized row. Its encrypted
stream reader was not executed: the local Python lacks `cryptography`.
ATBK index fields follow [CUE4Parse PR 492 at 581646ab](https://github.com/archFallin/CUE4Parse/blob/581646ab615005d75c490d20f297fd4f394d60f6/CUE4Parse/GameTypes/Aion2/Objects/FAion2AtbkContainer.cs).
These fixtures establish format regressions, not compatibility with a real
2.0.14 client or its USMAP schemas.
