#!/usr/bin/env python3
"""Reproduce the two lossless layout adaptations reviewed on Steam 27056241.

Unknown field names remain column fingerprints. No gameplay meaning is assigned.
The original mapping and all unrelated structures are preserved.
"""
import argparse
import hashlib
from pathlib import Path
import struct

BASE_SHA256 = "019f06284f923aa5f12660c5debbefcb99f3a424a16b4d62b8d2fdfd4997ea44"
CONTEXT_COLUMNS = [3497950111, 2736982090, 2677296084, 3867835173, 857370367,
                   956223504, 1946991997, 804319749, 4257651618]


def adapt(data):
    if hashlib.sha256(data).hexdigest() != BASE_SHA256:
        raise ValueError("Expected the reviewed 26581260 base mapping")
    offset = 0

    def read(fmt):
        nonlocal offset
        value = struct.unpack_from("<" + fmt, data, offset)[0]
        offset += struct.calcsize("<" + fmt)
        return value

    def property_type():
        tag = read("B")
        if tag == 26:
            property_type()
            read("I")
        elif tag == 9:
            read("I")
        elif tag in (8, 25, 28):
            property_type()
        elif tag == 24:
            property_type()
            property_type()

    if read("H") != 0x30C4 or read("B") != 4 or read("i") != 0 or read("B") != 0:
        raise ValueError("Unexpected base mapping header")
    stored, unpacked = read("I"), read("I")
    if stored != unpacked or stored != len(data) - offset:
        raise ValueError("Unexpected base mapping length")
    names = []
    for _ in range(read("I")):
        length = read("H")
        names.append(data[offset:offset + length].decode("utf-8"))
        offset += length
    original_names_end = offset

    def name(value):
        if value not in names:
            names.append(value)
        return names.index(value)

    context_enum = name("EAionInputContextState")
    unknown_byte = name("Uninterpreted_1367335137")
    context_fields = [name(f"Uninterpreted_{column}") for column in CONTEXT_COLUMNS]
    for _ in range(read("I")):
        read("I")
        for _ in range(read("H")):
            read("Q")
            read("I")
    enum_end = offset
    count = read("I")
    structures = []
    changed = set()
    for _ in range(count):
        start = offset
        structure, parent, slots, fields = read("I"), read("I"), read("H"), read("H")
        properties = []
        for _ in range(fields):
            begin = offset
            slot, dimension, field = read("H"), read("B"), read("I")
            type_start = offset
            property_type()
            chunk = data[begin:offset]
            if names[structure] == "InputEventTableItem" and slot >= 6:
                if dimension != 1 or data[type_start:offset] != bytes([1]):
                    raise ValueError("Unexpected old input context property")
                chunk = struct.pack("<HBI", slot, 1, context_fields[slot - 6])
                chunk += bytes([26, 0]) + struct.pack("<I", context_enum)
            properties.append(chunk)
        if names[structure] == "BMShopGoodsTableItem":
            if slots != 35 or fields != 35:
                raise ValueError("Unexpected old shop structure")
            # Only the stored byte is established; its boolean/gameplay meaning
            # is unknown. Keep it as an uninterpreted uint8, including nonzero.
            properties.append(struct.pack("<HBIB", 35, 1, unknown_byte, 0))
            structures.append(struct.pack("<IIHH", structure, parent, 36, 36) + b"".join(properties))
            changed.add(names[structure])
        elif names[structure] == "InputEventTableItem":
            if slots != 15 or fields != 15:
                raise ValueError("Unexpected old input structure")
            structures.append(struct.pack("<IIHH", structure, parent, slots, fields) + b"".join(properties))
            changed.add(names[structure])
        else:
            structures.append(data[start:offset])
    if offset != len(data) or changed != {"BMShopGoodsTableItem", "InputEventTableItem"}:
        raise ValueError("Unexpected mapping structures or trailing bytes")
    chunks = [struct.pack("<I", len(names))]
    for value in names:
        encoded = value.encode("utf-8")
        chunks.extend([struct.pack("<H", len(encoded)), encoded])
    chunks.extend([data[original_names_end:enum_end], struct.pack("<I", count), *structures])
    payload = b"".join(chunks)
    return data[:8] + struct.pack("<II", len(payload), len(payload)) + payload


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    result = adapt(args.source.read_bytes())
    with args.output.open("xb") as output:
        output.write(result)
