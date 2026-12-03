//! Indexed ATBK v1 tables (client 2.0.14). Normalize to the existing row stream.
//! Layout reference: CUE4Parse PR #492, commit 581646a. Block sizes come from
//! the index; a single row may exceed the nominal 64 KiB block size.
use super::{MAX_PAYLOAD, invalid};
use crate::game_data::binary::Reader;
use std::io;

const MAX_ROWS: usize = 1_000_000;

fn length(reader: &mut Reader<'_>) -> io::Result<usize> {
    usize::try_from(reader.u64()?)
        .ok()
        .filter(|n| *n <= MAX_PAYLOAD)
        .ok_or_else(|| invalid("ATBK size exceeds limit"))
}

fn varint(reader: &mut Reader<'_>) -> io::Result<usize> {
    let mut value = 0u32;
    for shift in (0..35).step_by(7) {
        let byte = reader.u8()?;
        if shift == 28 && byte > 0x0f {
            return Err(invalid("ATBK index varint overflow"));
        }
        value |= u32::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(value as usize);
        }
    }
    Err(invalid("unterminated ATBK index varint"))
}

pub(super) fn flatten(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut reader = Reader::new(data);
    if data.len() > MAX_PAYLOAD || reader.u32()? != 13 {
        return Err(invalid("invalid ATBK table payload"));
    }
    // Locate the container after the FString of column hashes. Do not scan for
    // magic in arbitrary row bytes; UTF-16 hashes may be obfuscated.
    let count = reader.i32()?;
    let string_bytes = (count.unsigned_abs() as usize)
        .checked_mul(if count < 0 { 2 } else { 1 })
        .filter(|n| *n <= MAX_ROWS * 2)
        .ok_or_else(|| invalid("ATBK column header exceeds limit"))?;
    reader.take(string_bytes)?;
    let position = reader.pos;
    let header = reader.take(48)?;
    let mut hdr = Reader::new(header);
    if hdr.take(4)? != b"ATBK" || hdr.u32()? != 1 {
        return Err(invalid("unsupported ATBK container"));
    }
    let rows = hdr.count(MAX_ROWS)?;
    let blocks = hdr.count(MAX_ROWS)?;
    hdr.u32()?; // nominal block size/flags, not an upper bound on a row
    let index_offset = length(&mut hdr)?; // absolute within the decrypted table
    let index_raw = length(&mut hdr)?;
    let index_packed = length(&mut hdr)?;
    hdr.u32()?; // reserved, not interpreted
    if blocks > rows
        || (rows > 0 && blocks == 0)
        || index_offset < reader.pos
        || index_offset.checked_add(index_packed) != Some(data.len())
        || blocks * 6 + rows > index_raw
    {
        return Err(invalid("invalid ATBK index bounds or counts"));
    }
    let index = lz4_flex::block::decompress(&data[index_offset..], index_raw)
        .map_err(|e| invalid(format!("invalid ATBK index LZ4: {e}")))?;
    if index.len() != index_raw {
        return Err(invalid("ATBK index length mismatch"));
    }
    let mut idx = Reader::new(&index);
    let mut descriptors = Vec::with_capacity(blocks);
    let mut described_rows = 0usize;
    let mut described_packed = 0usize;
    for _ in 0..blocks {
        let count = varint(&mut idx)?;
        idx.take(4)?; // opaque block hash; not an authenticated signature
        let packed = varint(&mut idx)?;
        described_rows = described_rows.saturating_add(count);
        described_packed = described_packed.saturating_add(packed);
        if count == 0
            || described_rows > rows
            || packed == 0
            || described_packed > index_offset - reader.pos
        {
            return Err(invalid("invalid ATBK block descriptor"));
        }
        descriptors.push((count, packed));
    }
    if described_rows != rows || described_packed != index_offset - reader.pos {
        return Err(invalid("ATBK blocks do not cover rows or data"));
    }
    let mut total = position + 4;
    let mut sizes = Vec::with_capacity(rows);
    for _ in 0..rows {
        let size = varint(&mut idx)?;
        total = total
            .checked_add(size)
            .filter(|n| *n <= MAX_PAYLOAD)
            .ok_or_else(|| invalid("ATBK output exceeds limit"))?;
        sizes.push(size);
    }
    // The remaining index contains the client's lookup structure. It is not
    // needed for sequential decoding; preserve the source hash for provenance.
    let mut output = Vec::with_capacity(total);
    output.extend_from_slice(&data[..position]);
    output.extend_from_slice(&(rows as u32).to_le_bytes());
    let mut row = 0;
    for (count, packed) in descriptors {
        let raw: usize = sizes[row..row + count].iter().sum();
        row += count;
        let start = output.len();
        output.resize(start + raw, 0);
        let written = lz4_flex::block::decompress_into(reader.take(packed)?, &mut output[start..])
            .map_err(|e| invalid(format!("invalid ATBK block LZ4: {e}")))?;
        if written != raw {
            return Err(invalid("ATBK block length mismatch"));
        }
    }
    Ok(output)
}
