use std::io::{Read, Seek, SeekFrom};

const MAX_MOOV_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoTrack {
    pub kind: String,
    pub track_id: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub timescale: Option<u32>,
    pub duration_ticks: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mp4Inspection {
    pub major_brand: String,
    pub compatible_brands: Vec<String>,
    pub duration_ns: Option<u64>,
    pub tracks: Vec<VideoTrack>,
    pub moov_bytes: u64,
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?))
}

fn read_u64(bytes: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_be_bytes(bytes.get(offset..offset.checked_add(8)?)?.try_into().ok()?))
}

fn atom_children(bytes: &[u8], mut offset: usize, end: usize) -> Result<Vec<(String, usize, usize)>, String> {
    let mut atoms = Vec::new();
    while offset < end {
        if end - offset < 8 { return Err("Truncated MP4 atom header".into()); }
        let size32 = read_u32(bytes, offset).ok_or("Invalid MP4 atom size")? as u64;
        let kind = std::str::from_utf8(&bytes[offset + 4..offset + 8])
            .map_err(|_| "Invalid MP4 atom type")?.to_owned();
        let (header, size) = if size32 == 1 {
            if end - offset < 16 { return Err("Truncated extended MP4 atom header".into()); }
            (16usize, read_u64(bytes, offset + 8).ok_or("Invalid extended atom size")?)
        } else if size32 == 0 {
            (8usize, (end - offset) as u64)
        } else { (8usize, size32) };
        if size < header as u64 || size > (end - offset) as u64 {
            return Err(format!("Invalid {kind} atom bounds"));
        }
        let atom_end = offset.checked_add(size as usize).ok_or("MP4 atom offset overflow")?;
        atoms.push((kind, offset + header, atom_end));
        offset = atom_end;
    }
    Ok(atoms)
}

fn walk_atoms(bytes: &[u8], start: usize, end: usize, track: &mut VideoTrack, movie: &mut Mp4Inspection, depth: usize) -> Result<(), String> {
    if depth > 12 { return Err("MP4 atom nesting limit exceeded".into()); }
    for (kind, payload, atom_end) in atom_children(bytes, start, end)? {
        let data = &bytes[payload..atom_end];
        match kind.as_str() {
            "mvhd" => {
                if data.len() < 20 { return Err("Truncated mvhd atom".into()); }
                let version = data[0];
                let (scale, duration) = if version == 1 {
                    (read_u32(data, 20), read_u64(data, 24))
                } else {
                    (read_u32(data, 12), read_u32(data, 16).map(u64::from))
                };
                if let (Some(scale), Some(duration)) = (scale, duration) {
                    if scale > 0 {
                        movie.duration_ns = Some(((duration as u128 * 1_000_000_000u128) / scale as u128).min(u64::MAX as u128) as u64);
                    }
                }
            }
            "tkhd" => {
                let version = data.first().copied().unwrap_or(0);
                let id_offset = if version == 1 { 20 } else { 12 };
                track.track_id = read_u32(data, id_offset);
                if data.len() >= 8 {
                    let width_fixed = read_u32(data, data.len() - 8).unwrap_or(0);
                    let height_fixed = read_u32(data, data.len() - 4).unwrap_or(0);
                    let width = width_fixed >> 16;
                    let height = height_fixed >> 16;
                    if width > 0 && height > 0 { track.width = Some(width); track.height = Some(height); }
                }
            }
            "mdhd" => {
                let version = data.first().copied().unwrap_or(0);
                let (scale_offset, duration_offset, wide) = if version == 1 { (20, 24, true) } else { (12, 16, false) };
                track.timescale = read_u32(data, scale_offset);
                track.duration_ticks = if wide { read_u64(data, duration_offset) } else { read_u32(data, duration_offset).map(u64::from) };
            }
            "hdlr" => {
                if data.len() >= 12 {
                    track.kind = String::from_utf8_lossy(&data[8..12]).into_owned();
                }
            }
            "moov" | "trak" | "mdia" | "minf" | "stbl" | "edts" | "dinf" | "udta" => {
                if kind == "trak" {
                    let mut child_track = VideoTrack { kind: "unknown".into(), track_id: None, width: None, height: None, timescale: None, duration_ticks: None };
                    walk_atoms(bytes, payload, atom_end, &mut child_track, movie, depth + 1)?;
                    movie.tracks.push(child_track);
                } else {
                    walk_atoms(bytes, payload, atom_end, track, movie, depth + 1)?;
                }
            }
            "meta" => {
                if data.len() >= 4 { walk_atoms(bytes, payload + 4, atom_end, track, movie, depth + 1)?; }
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn inspect_mp4<R: Read + Seek>(reader: &mut R) -> Result<Mp4Inspection, String> {
    let file_len = reader.seek(SeekFrom::End(0)).map_err(|e| format!("Cannot inspect MP4 length: {e}"))?;
    reader.seek(SeekFrom::Start(0)).map_err(|e| format!("Cannot seek MP4: {e}"))?;
    let mut offset = 0u64;
    let mut major_brand = String::new();
    let mut compatible_brands = Vec::new();
    let mut moov = None;
    while offset + 8 <= file_len {
        reader.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
        let mut header = [0u8; 16];
        reader.read_exact(&mut header[..8]).map_err(|e| format!("Truncated MP4 atom header: {e}"))?;
        let size32 = u32::from_be_bytes(header[..4].try_into().unwrap()) as u64;
        let kind = [header[4], header[5], header[6], header[7]];
        let (header_size, size) = if size32 == 1 {
            reader.read_exact(&mut header[8..16]).map_err(|e| format!("Truncated extended atom header: {e}"))?;
            (16u64, u64::from_be_bytes(header[8..16].try_into().unwrap()))
        } else if size32 == 0 { (8, file_len - offset) } else { (8, size32) };
        if size < header_size || size > file_len - offset { return Err("MP4 atom exceeds file bounds".into()); }
        if &kind == b"ftyp" {
            if size < 16 || size > 1024 * 1024 { return Err("Invalid MP4 ftyp atom".into()); }
            let mut data = vec![0; (size - header_size) as usize];
            reader.read_exact(&mut data).map_err(|e| e.to_string())?;
            major_brand = String::from_utf8_lossy(&data[..4]).into_owned();
            compatible_brands = data[8..].chunks_exact(4).map(|v| String::from_utf8_lossy(v).into_owned()).collect();
        } else if &kind == b"moov" {
            if size > MAX_MOOV_BYTES { return Err("MP4 moov metadata exceeds the 32 MiB safety limit".into()); }
            let mut data = vec![0; (size - 8) as usize];
            reader.read_exact(&mut data).map_err(|e| e.to_string())?;
            moov = Some(data);
            break;
        }
        offset = offset.checked_add(size).ok_or("MP4 atom offset overflow")?;
    }
    if major_brand.is_empty() { return Err("File does not contain a valid MP4 ftyp atom".into()); }
    let moov_data = moov.ok_or("MP4 moov atom not found (fragmented/incomplete files are not supported by this inspector)")?;
    let mut result = Mp4Inspection { major_brand, compatible_brands, duration_ns: None, tracks: Vec::new(), moov_bytes: moov_data.len() as u64 };
    let mut root_track = VideoTrack { kind: "unknown".into(), track_id: None, width: None, height: None, timescale: None, duration_ticks: None };
    walk_atoms(&moov_data, 0, moov_data.len(), &mut root_track, &mut result, 0)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn atom(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&((data.len() + 8) as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn rejects_non_mp4_and_truncated_atom() {
        assert!(inspect_mp4(&mut Cursor::new(b"not an mp4".to_vec())).is_err());
        let mut data = Vec::new();
        data.extend_from_slice(&100u32.to_be_bytes());
        data.extend_from_slice(b"ftyp");
        data.extend_from_slice(b"isom");
        assert!(inspect_mp4(&mut Cursor::new(data)).is_err());
    }

    #[test]
    fn reads_ftyp_and_movie_duration() {
        let mut ftyp = b"isom".to_vec();
        ftyp.extend_from_slice(&0u32.to_be_bytes());
        ftyp.extend_from_slice(b"isommp42");
        let mut mvhd = vec![0u8; 20];
        mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
        mvhd[16..20].copy_from_slice(&5000u32.to_be_bytes());
        let moov = atom(b"moov", &atom(b"mvhd", &mvhd));
        let mut file = atom(b"ftyp", &ftyp);
        file.extend_from_slice(&moov);
        let parsed = inspect_mp4(&mut Cursor::new(file)).unwrap();
        assert_eq!(parsed.major_brand, "isom");
        assert_eq!(parsed.duration_ns, Some(5_000_000_000));
        assert_eq!(parsed.moov_bytes, moov.len() as u64 - 8);
    }

    struct SparseMp4 {
        position: u64,
        length: u64,
    }

    impl Read for SparseMp4 {
        fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
            if self.position >= self.length { return Ok(0); }
            let count = output.len().min((self.length - self.position) as usize);
            output[..count].fill(0);
            if self.position == 0 && count >= 8 {
                output[..4].copy_from_slice(&((MAX_MOOV_BYTES + 9) as u32).to_be_bytes());
                output[4..8].copy_from_slice(b"moov");
            }
            self.position += count as u64;
            Ok(count)
        }
    }

    impl Seek for SparseMp4 {
        fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
            let next = match from {
                SeekFrom::Start(value) => value as i128,
                SeekFrom::End(value) => self.length as i128 + value as i128,
                SeekFrom::Current(value) => self.position as i128 + value as i128,
            };
            if next < 0 { return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "negative seek")); }
            self.position = next as u64;
            Ok(self.position)
        }
    }

    #[test]
    fn rejects_moov_over_safety_limit_before_allocating_it() {
        let mut file = SparseMp4 { position: 0, length: MAX_MOOV_BYTES + 9 };
        let error = inspect_mp4(&mut file).unwrap_err();
        assert!(error.contains("32 MiB safety limit"));
    }

    #[test]
    fn supports_extended_size_ftyp_atom() {
        let mut file = Vec::new();
        file.extend_from_slice(&1u32.to_be_bytes());
        file.extend_from_slice(b"ftyp");
        file.extend_from_slice(&24u64.to_be_bytes());
        file.extend_from_slice(b"isom");
        file.extend_from_slice(&0u32.to_be_bytes());
        file.extend_from_slice(b"isom");
        let error = inspect_mp4(&mut Cursor::new(file)).unwrap_err();
        assert!(error.contains("moov atom not found"));
    }
}
