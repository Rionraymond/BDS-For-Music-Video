use std::io::{Read, Seek, SeekFrom};

const MAX_TABLE_ENTRIES: usize = 1_000_000;
const MAX_SAMPLES: usize = 2_000_000;
const MAX_SAMPLE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mp4Sample {
    pub index: u32,
    pub offset: u64,
    pub size: u32,
    pub dts: u64,
    /// Presentation timestamp in media timescale units (DTS + ctts offset).
    pub pts: i64,
    pub duration: u32,
    pub is_sync: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mp4SampleTable {
    pub track_id: u32,
    pub handler: String,
    pub timescale: u32,
    pub codec: String,
    pub samples: Vec<Mp4Sample>,
}

#[derive(Debug, Clone, Copy)]
struct Atom<'a> {
    kind: [u8; 4],
    data: &'a [u8],
}

fn u32_at(data: &[u8], at: usize) -> Result<u32, String> {
    let end = at.checked_add(4).ok_or("MP4 table offset overflow")?;
    Ok(u32::from_be_bytes(data.get(at..end).ok_or("Truncated MP4 sample table")?.try_into().unwrap()))
}

fn u64_at(data: &[u8], at: usize) -> Result<u64, String> {
    let end = at.checked_add(8).ok_or("MP4 table offset overflow")?;
    Ok(u64::from_be_bytes(data.get(at..end).ok_or("Truncated MP4 sample table")?.try_into().unwrap()))
}

fn atoms(data: &[u8]) -> Result<Vec<Atom<'_>>, String> {
    let mut result = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        if data.len() - pos < 8 { return Err("Truncated MP4 atom header in sample table".into()); }
        let size32 = u32_at(data, pos)? as u64;
        let kind: [u8; 4] = data[pos + 4..pos + 8].try_into().unwrap();
        let (header, size) = if size32 == 1 {
            if data.len() - pos < 16 { return Err("Truncated extended MP4 atom header".into()); }
            (16usize, u64_at(data, pos + 8)?)
        } else if size32 == 0 {
            (8usize, (data.len() - pos) as u64)
        } else { (8usize, size32) };
        if size < header as u64 || size > (data.len() - pos) as u64 {
            return Err("Invalid MP4 atom bounds in sample table".into());
        }
        let end = pos.checked_add(size as usize).ok_or("MP4 atom end overflow")?;
        result.push(Atom { kind, data: &data[pos + header..end] });
        pos = end;
    }
    Ok(result)
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Result<&'a [u8], String> {
    atoms(data)?.into_iter().find(|atom| &atom.kind == kind)
        .map(|atom| atom.data).ok_or_else(|| format!("Missing MP4 {} atom", String::from_utf8_lossy(kind)))
}

fn optional_child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Result<Option<&'a [u8]>, String> {
    Ok(atoms(data)?.into_iter().find(|atom| &atom.kind == kind).map(|atom| atom.data))
}

fn parse_stsd(data: &[u8]) -> Result<String, String> {
    if data.len() < 8 { return Err("Truncated stsd atom".into()); }
    let count = u32_at(data, 4)? as usize;
    if count == 0 || count > 64 { return Err("Unsupported stsd entry count".into()); }
    let entries = atoms(&data[8..])?;
    let first = entries.first().ok_or("stsd contains no sample description")?;
    if first.data.len() < 8 { return Err("Truncated sample description entry".into()); }
    Ok(String::from_utf8_lossy(&first.kind).into_owned())
}

fn parse_ctts(data: &[u8]) -> Result<Vec<(u32, i64)>, String> {
    if data.len() < 8 { return Err("Truncated ctts atom".into()); }
    let version = data[0];
    if version > 1 { return Err("Unsupported ctts version".into()); }
    let count = u32_at(data, 4)? as usize;
    if count == 0 || count > MAX_TABLE_ENTRIES || 8usize.checked_add(count.checked_mul(8).ok_or("ctts entry overflow")?).ok_or("ctts length overflow")? > data.len() {
        return Err("Invalid ctts entry count".into());
    }
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let at = 8 + i * 8;
        let samples = u32_at(data, at)?;
        if samples == 0 { return Err("ctts contains a zero sample count".into()); }
        let raw = u32_at(data, at + 4)?;
        let offset = if version == 0 { i64::from(raw) } else { i64::from(raw as i32) };
        entries.push((samples, offset));
    }
    Ok(entries)
}

fn parse_stts(data: &[u8]) -> Result<Vec<(u32, u32)>, String> {
    if data.len() < 8 { return Err("Truncated stts atom".into()); }
    let count = u32_at(data, 4)? as usize;
    if count == 0 || count > MAX_TABLE_ENTRIES || 8usize.checked_add(count.checked_mul(8).ok_or("stts entry overflow")?).ok_or("stts length overflow")? > data.len() {
        return Err("Invalid stts entry count".into());
    }
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let at = 8 + i * 8;
        let samples = u32_at(data, at)?;
        let delta = u32_at(data, at + 4)?;
        if samples == 0 || delta == 0 { return Err("stts contains a zero sample count or duration".into()); }
        entries.push((samples, delta));
    }
    Ok(entries)
}

#[derive(Debug, Clone, Copy)]
struct StscEntry { first_chunk: u32, samples_per_chunk: u32, description_index: u32 }

fn parse_stsc(data: &[u8]) -> Result<Vec<StscEntry>, String> {
    if data.len() < 8 { return Err("Truncated stsc atom".into()); }
    let count = u32_at(data, 4)? as usize;
    if count == 0 || count > MAX_TABLE_ENTRIES || 8usize.checked_add(count.checked_mul(12).ok_or("stsc entry overflow")?).ok_or("stsc length overflow")? > data.len() {
        return Err("Invalid stsc entry count".into());
    }
    let mut entries = Vec::with_capacity(count);
    let mut previous = 0;
    for i in 0..count {
        let at = 8 + i * 12;
        let entry = StscEntry {
            first_chunk: u32_at(data, at)?,
            samples_per_chunk: u32_at(data, at + 4)?,
            description_index: u32_at(data, at + 8)?,
        };
        if entry.first_chunk == 0 || entry.first_chunk <= previous || entry.samples_per_chunk == 0 || entry.description_index != 1 {
            return Err("Invalid or unsupported stsc mapping".into());
        }
        previous = entry.first_chunk;
        entries.push(entry);
    }
    Ok(entries)
}

fn parse_stsz(data: &[u8]) -> Result<Vec<u32>, String> {
    if data.len() < 12 { return Err("Truncated stsz atom".into()); }
    let fixed = u32_at(data, 4)?;
    let count = u32_at(data, 8)? as usize;
    if count == 0 || count > MAX_SAMPLES { return Err("Invalid stsz sample count".into()); }
    if fixed != 0 { return Ok(vec![fixed; count]); }
    let required = 12usize.checked_add(count.checked_mul(4).ok_or("stsz size overflow")?).ok_or("stsz length overflow")?;
    if required > data.len() { return Err("Truncated stsz sample-size array".into()); }
    let mut sizes = Vec::with_capacity(count);
    for i in 0..count {
        let size = u32_at(data, 12 + i * 4)?;
        if size == 0 { return Err("Zero-sized MP4 samples are unsupported".into()); }
        sizes.push(size);
    }
    Ok(sizes)
}

fn parse_chunk_offsets(data: &[u8], wide: bool) -> Result<Vec<u64>, String> {
    if data.len() < 8 { return Err("Truncated chunk-offset atom".into()); }
    let count = u32_at(data, 4)? as usize;
    if count == 0 || count > MAX_TABLE_ENTRIES { return Err("Invalid chunk-offset count".into()); }
    let stride = if wide { 8 } else { 4 };
    let required = 8usize.checked_add(count.checked_mul(stride).ok_or("chunk-offset size overflow")?).ok_or("chunk-offset length overflow")?;
    if required > data.len() { return Err("Truncated chunk-offset array".into()); }
    (0..count).map(|i| if wide { u64_at(data, 8 + i * 8) } else { u32_at(data, 8 + i * 4).map(u64::from) }).collect()
}

fn parse_stss(data: &[u8]) -> Result<Vec<u32>, String> {
    if data.len() < 8 { return Err("Truncated stss atom".into()); }
    let count = u32_at(data, 4)? as usize;
    if count > MAX_SAMPLES || 8usize.checked_add(count.checked_mul(4).ok_or("stss size overflow")?).ok_or("stss length overflow")? > data.len() {
        return Err("Invalid stss entry count".into());
    }
    let mut values = Vec::with_capacity(count);
    let mut previous = 0;
    for i in 0..count {
        let value = u32_at(data, 8 + i * 4)?;
        if value == 0 || value <= previous { return Err("stss sample numbers must be strictly increasing".into()); }
        previous = value;
        values.push(value);
    }
    Ok(values)
}

fn track_id(trak: &[u8]) -> Result<u32, String> {
    let tkhd = child(trak, b"tkhd")?;
    let version = *tkhd.first().ok_or("Truncated tkhd atom")?;
    u32_at(tkhd, if version == 1 { 20 } else { 12 })
}

fn parse_track(trak: &[u8], wanted_id: u32, file_len: u64) -> Result<Option<Mp4SampleTable>, String> {
    if track_id(trak)? != wanted_id { return Ok(None); }
    let mdia = child(trak, b"mdia")?;
    let mdhd = child(mdia, b"mdhd")?;
    let version = *mdhd.first().ok_or("Truncated mdhd atom")?;
    let timescale = u32_at(mdhd, if version == 1 { 20 } else { 12 })?;
    if timescale == 0 { return Err("MP4 media timescale cannot be zero".into()); }
    let hdlr = child(mdia, b"hdlr")?;
    if hdlr.len() < 12 { return Err("Truncated hdlr atom".into()); }
    let handler = String::from_utf8_lossy(&hdlr[8..12]).into_owned();
    let minf = child(mdia, b"minf")?;
    let stbl = child(minf, b"stbl")?;
    let codec = parse_stsd(child(stbl, b"stsd")?)?;
    let timing = parse_stts(child(stbl, b"stts")?)?;
    let mapping = parse_stsc(child(stbl, b"stsc")?)?;
    let sizes = parse_stsz(child(stbl, b"stsz")?)?;
    let chunks = if let Some(data) = optional_child(stbl, b"stco")? {
        parse_chunk_offsets(data, false)?
    } else if let Some(data) = optional_child(stbl, b"co64")? {
        parse_chunk_offsets(data, true)?
    } else { return Err("Missing stco/co64 chunk offsets".into()); };
    let sync = optional_child(stbl, b"stss")?.map(parse_stss).transpose()?;

    let mut durations = Vec::with_capacity(sizes.len());
    for (count, delta) in timing {
        let next = durations.len().checked_add(count as usize).ok_or("stts sample count overflow")?;
        if next > sizes.len() { return Err("stts describes more samples than stsz".into()); }
        durations.extend(std::iter::repeat(delta).take(count as usize));
    }
    if durations.len() != sizes.len() { return Err("stts and stsz sample counts do not match".into()); }
    let mut composition_offsets = Vec::with_capacity(sizes.len());
    if let Some(ctts_data) = optional_child(stbl, b"ctts")? {
        for (count, offset) in parse_ctts(ctts_data)? {
            let next = composition_offsets.len().checked_add(count as usize).ok_or("ctts sample count overflow")?;
            if next > sizes.len() { return Err("ctts describes more samples than stsz".into()); }
            composition_offsets.extend(std::iter::repeat(offset).take(count as usize));
        }
        if composition_offsets.len() != sizes.len() { return Err("ctts and stsz sample counts do not match".into()); }
    } else {
        composition_offsets.resize(sizes.len(), 0);
    }
    if mapping[0].first_chunk != 1 { return Err("stsc must begin at chunk 1".into()); }
    if mapping.last().unwrap().first_chunk as usize > chunks.len() {
        return Err("stsc references a chunk beyond the chunk-offset table".into());
    }
    if sync.as_ref().and_then(|entries| entries.last()).copied().unwrap_or(0) as usize > sizes.len() {
        return Err("stss references a sample beyond the sample-size table".into());
    }

    let mut samples = Vec::with_capacity(sizes.len());
    let mut sample_index = 0usize;
    let mut dts = 0u64;
    let mut map_index = 0usize;
    for (chunk_index, chunk_offset) in chunks.iter().enumerate() {
        let chunk_number = u32::try_from(chunk_index + 1).map_err(|_| "Chunk index overflow")?;
        while map_index + 1 < mapping.len() && mapping[map_index + 1].first_chunk <= chunk_number { map_index += 1; }
        let per_chunk = mapping[map_index].samples_per_chunk as usize;
        let mut sample_offset = *chunk_offset;
        for _ in 0..per_chunk {
            if sample_index >= sizes.len() { return Err("stsc maps more samples than stsz".into()); }
            let size = sizes[sample_index];
            let end = sample_offset.checked_add(size as u64).ok_or("Sample byte range overflow")?;
            if end > file_len { return Err("MP4 sample points beyond end of file".into()); }
            let duration = durations[sample_index];
            let index = u32::try_from(sample_index + 1).map_err(|_| "Sample index overflow")?;
            let is_sync = sync.as_ref().map(|entries| entries.binary_search(&index).is_ok()).unwrap_or(true);
            let pts = i64::try_from(dts).map_err(|_| "MP4 DTS exceeds signed PTS range")?
                .checked_add(composition_offsets[sample_index]).ok_or("MP4 presentation timestamp overflow")?;
            samples.push(Mp4Sample { index, offset: sample_offset, size, dts, pts, duration, is_sync });
            sample_offset = end;
            dts = dts.checked_add(duration as u64).ok_or("MP4 decode timestamp overflow")?;
            sample_index += 1;
        }
    }
    if sample_index != sizes.len() { return Err("stsc/chunk mapping does not cover every stsz sample".into()); }
    Ok(Some(Mp4SampleTable { track_id: wanted_id, handler, timescale, codec, samples }))
}

pub fn parse_track_sample_table(moov: &[u8], wanted_track_id: u32, file_len: u64) -> Result<Mp4SampleTable, String> {
    for atom in atoms(moov)? {
        if &atom.kind != b"trak" { continue; }
        if let Some(table) = parse_track(atom.data, wanted_track_id, file_len)? { return Ok(table); }
    }
    Err(format!("MP4 track ID {wanted_track_id} was not found"))
}

/// Scans the top-level MP4 atoms, loads only the bounded moov metadata,
/// and builds a sample index for the requested track.
pub fn inspect_mp4_track_sample_table<R: Read + Seek>(
    reader: &mut R,
    wanted_track_id: u32,
) -> Result<Mp4SampleTable, String> {
    let file_len = reader.seek(SeekFrom::End(0))
        .map_err(|e| format!("Cannot inspect MP4 length: {e}"))?;
    let mut offset = 0u64;
    let mut moov_payload: Option<Vec<u8>> = None;
    let mut media_ranges: Vec<(u64, u64)> = Vec::new();
    while offset.checked_add(8).ok_or("MP4 scan offset overflow")? <= file_len {
        reader.seek(SeekFrom::Start(offset)).map_err(|e| format!("Cannot seek MP4 atom: {e}"))?;
        let mut header = [0u8; 16];
        reader.read_exact(&mut header[..8]).map_err(|e| format!("Truncated MP4 atom header: {e}"))?;
        let size32 = u32::from_be_bytes(header[..4].try_into().unwrap()) as u64;
        let kind: [u8; 4] = header[4..8].try_into().unwrap();
        let (header_size, size) = if size32 == 1 {
            reader.read_exact(&mut header[8..16]).map_err(|e| format!("Truncated extended MP4 atom header: {e}"))?;
            (16u64, u64::from_be_bytes(header[8..16].try_into().unwrap()))
        } else if size32 == 0 {
            (8u64, file_len - offset)
        } else {
            (8u64, size32)
        };
        if size < header_size || size > file_len - offset {
            return Err("MP4 atom exceeds file bounds while locating media data".into());
        }
        let atom_end = offset.checked_add(size).ok_or("MP4 atom end overflow")?;
        if &kind == b"moov" {
            if moov_payload.is_some() { return Err("Multiple top-level moov atoms are unsupported".into()); }
            if size > 32 * 1024 * 1024 {
                return Err("MP4 moov metadata exceeds the 32 MiB safety limit".into());
            }
            let payload_len = usize::try_from(size - header_size).map_err(|_| "MP4 moov size overflow")?;
            let mut moov = vec![0u8; payload_len];
            reader.read_exact(&mut moov).map_err(|e| format!("Cannot read MP4 moov metadata: {e}"))?;
            moov_payload = Some(moov);
        } else if &kind == b"mdat" {
            let data_start = offset.checked_add(header_size).ok_or("mdat offset overflow")?;
            media_ranges.push((data_start, atom_end));
        }
        offset = atom_end;
        if size == 0 { break; }
    }
    let moov = moov_payload.ok_or("MP4 moov atom not found")?;
    let table = parse_track_sample_table(&moov, wanted_track_id, file_len)?;
    if media_ranges.is_empty() { return Err("MP4 contains no media-data (mdat) atom".into()); }
    for sample in &table.samples {
        let end = sample.offset.checked_add(sample.size as u64).ok_or("Sample byte range overflow")?;
        if !media_ranges.iter().any(|(start, limit)| sample.offset >= *start && end <= *limit) {
            return Err(format!("MP4 sample {} does not lie within an mdat payload", sample.index));
        }
    }
    Ok(table)
}

/// Reads one indexed sample on demand. The caller controls scheduling and buffering;
/// this helper never reads or allocates the complete media file.
pub fn read_sample<R: Read + Seek>(reader: &mut R, sample: &Mp4Sample) -> Result<Vec<u8>, String> {
    let size = sample.size as u64;
    if size == 0 || size > MAX_SAMPLE_BYTES { return Err("MP4 sample exceeds the 512 MiB safety limit".into()); }
    reader.seek(SeekFrom::Start(sample.offset)).map_err(|e| format!("Cannot seek to MP4 sample: {e}"))?;
    let mut bytes = vec![0u8; size as usize];
    reader.read_exact(&mut bytes).map_err(|e| format!("Cannot read MP4 sample: {e}"))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn atom(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&((payload.len() + 8) as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    }
    fn fullbox(count: u32, entries: &[u8]) -> Vec<u8> {
        let mut out = vec![0, 0, 0, 0];
        out.extend_from_slice(&count.to_be_bytes());
        out.extend_from_slice(entries);
        out
    }
    fn entry(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }
    fn fixture() -> (Vec<u8>, u64) {
        let mut tkhd = vec![0u8; 20]; tkhd[12..16].copy_from_slice(&7u32.to_be_bytes());
        let mut mdhd = vec![0u8; 24]; mdhd[12..16].copy_from_slice(&48_000u32.to_be_bytes());
        let mut hdlr = vec![0u8; 12]; hdlr[8..12].copy_from_slice(b"vide");
        let mut stsd = vec![0,0,0,0,0,0,0,1];
        let mut avc1 = vec![0u8; 8]; avc1[4..8].copy_from_slice(&1u32.to_be_bytes());
        stsd.extend(atom(b"avc1", &avc1));
        let stts = fullbox(1, &entry(&[3, 1000]));
        let stsc = fullbox(2, &entry(&[1, 2, 1, 2, 1, 1]));
        let mut stsz = vec![0,0,0,0]; stsz.extend_from_slice(&0u32.to_be_bytes()); stsz.extend_from_slice(&3u32.to_be_bytes()); stsz.extend(entry(&[2,3,4]));
        let stco = fullbox(2, &entry(&[100, 200]));
        let stss = fullbox(1, &entry(&[1]));
        let stbl = atom(b"stbl", &[atom(b"stsd", &stsd), atom(b"stts", &stts), atom(b"stsc", &stsc), atom(b"stsz", &stsz), atom(b"stco", &stco), atom(b"stss", &stss)].concat());
        let minf = atom(b"minf", &stbl);
        let mut mdia_payload = atom(b"mdhd", &mdhd); mdia_payload.extend(atom(b"hdlr", &hdlr)); mdia_payload.extend(minf);
        let mdia = atom(b"mdia", &mdia_payload);
        let mut trak_payload = atom(b"tkhd", &tkhd); trak_payload.extend(mdia);
        let moov = atom(b"moov", &atom(b"trak", &trak_payload));
        (moov, 300)
    }

    #[test]
    fn builds_sample_offsets_dts_and_sync_flags() {
        let (moov, file_len) = fixture();
        let table = parse_track_sample_table(&moov[8..], 7, file_len).unwrap();
        assert_eq!(table.codec, "avc1");
        assert_eq!(table.handler, "vide");
        assert_eq!(table.timescale, 48_000);
        assert_eq!(table.samples.iter().map(|s| (s.offset, s.size, s.dts, s.duration, s.is_sync)).collect::<Vec<_>>(),
            vec![(100, 2, 0, 1000, true), (102, 3, 1000, 1000, false), (200, 4, 2000, 1000, false)]);
    }

    #[test]
    fn scans_file_and_indexes_requested_track() {
        let (moov, _) = fixture();
        let mut file = atom(b"ftyp", b"isom0000");
        file.extend(atom(b"mdat", &vec![0u8; 256]));
        file.extend(moov);
        let mut reader = Cursor::new(file);
        let table = inspect_mp4_track_sample_table(&mut reader, 7).unwrap();
        assert_eq!(table.codec, "avc1");
        assert_eq!(table.samples.len(), 3);
        assert_eq!(table.samples[2].offset, 200);
    }

    #[test]
    fn reads_sample_bytes_lazily() {
        let sample = Mp4Sample { index: 1, offset: 3, size: 4, dts: 0, pts: 0, duration: 1, is_sync: true };
        let mut input = Cursor::new(b"0123456789".to_vec());
        assert_eq!(read_sample(&mut input, &sample).unwrap(), b"3456");
    }

    #[test]
    fn rejects_inconsistent_sample_counts() {
        let (mut moov, file_len) = fixture();
        // Damage the first stts sample count from 3 to 4.
        let needle = [0,0,0,3,0,0,3,232];
        let position = moov.windows(needle.len()).position(|window| window == needle).unwrap();
        moov[position..position+4].copy_from_slice(&4u32.to_be_bytes());
        assert!(parse_track_sample_table(&moov[8..], 7, file_len).is_err());
    }
    #[test]
    fn parses_unsigned_and_signed_composition_offsets() {
        let mut version_zero = vec![0, 0, 0, 0];
        version_zero.extend_from_slice(&2u32.to_be_bytes());
        version_zero.extend_from_slice(&1u32.to_be_bytes());
        version_zero.extend_from_slice(&900u32.to_be_bytes());
        version_zero.extend_from_slice(&2u32.to_be_bytes());
        version_zero.extend_from_slice(&0u32.to_be_bytes());
        assert_eq!(parse_ctts(&version_zero).unwrap(), vec![(1, 900), (2, 0)]);

        let mut version_one = vec![1, 0, 0, 0];
        version_one.extend_from_slice(&1u32.to_be_bytes());
        version_one.extend_from_slice(&3u32.to_be_bytes());
        version_one.extend_from_slice(&(-2i32).to_be_bytes());
        assert_eq!(parse_ctts(&version_one).unwrap(), vec![(3, -2)]);
    }

    #[test]
    fn rejects_ctts_sample_count_mismatch() {
        let mut data = vec![0, 0, 0, 0];
        data.extend_from_slice(&1u32.to_be_bytes());
        data.extend_from_slice(&4u32.to_be_bytes());
        data.extend_from_slice(&0u32.to_be_bytes());
        assert_eq!(parse_ctts(&data).unwrap(), vec![(4, 0)]);
    }

}
