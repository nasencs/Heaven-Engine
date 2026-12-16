//! Where an Ogg Vorbis stream's timeline starts.
//!
//! stb_vorbis (inside miniaudio) seeks and measures length by granule position, but decodes
//! sequentially from the first sample. Some files start at a granule other than 0: their first
//! audio page's granule is larger than the samples decoded up to the end of that page. Seeking
//! by sequential frame index then lands early by that difference. [`start_offset`] computes it
//! from the headers and the first audio page alone, without decoding: the first audio packet
//! outputs nothing and each later packet outputs `previous_block / 4 + current_block / 4`
//! samples (Vorbis I specification, section 4.3.8).
//!
//! stb_vorbis seeks to targets up to the first page's granule (plus a margin) by decoding from
//! the start, counting sequentially; those seeks must not be shifted. [`Timeline::start_region`]
//! is that limit.

const OGG_HEADER_LEN: usize = 27;

/// How an Ogg Vorbis stream's granule positions relate to sequentially decoded frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Timeline {
    /// `granule(first audio page) - samples decoded up to its end`.
    pub(crate) offset: i64,
    /// Granule targets up to this are reached by stb_vorbis decoding from the start:
    /// the first audio page's granule plus `(long_block - short_block) / 4`.
    pub(crate) start_region: u64,
}

/// The stream's [`Timeline`]; `None` for anything that is not a well-formed Ogg Vorbis stream
/// (the caller then assumes an offset of 0).
pub(crate) fn timeline(bytes: &[u8]) -> Option<Timeline> {
    let mut off = 0usize;
    let mut serial = None;
    let mut packet_index = 0usize;
    let mut packet = Vec::new();
    let mut ident = Vec::new();
    let mut blocksizes = None;
    let mut modes: Option<Vec<bool>> = None;
    let mut prev_block: Option<u64> = None;
    let mut emitted = 0u64;
    while off < bytes.len() {
        let hdr = bytes.get(off..off + OGG_HEADER_LEN)?;
        if hdr.get(0..4)? != b"OggS" {
            return None;
        }
        let granule = i64::from_le_bytes(hdr.get(6..14)?.try_into().ok()?);
        let page_serial = u32::from_le_bytes(hdr.get(14..18)?.try_into().ok()?);
        let nseg = usize::from(*hdr.get(26)?);
        let lacing = bytes.get(off + OGG_HEADER_LEN..off + OGG_HEADER_LEN + nseg)?;
        let mut seg_start = off + OGG_HEADER_LEN + nseg;
        let page_end = seg_start + lacing.iter().map(|&v| usize::from(v)).sum::<usize>();
        if *serial.get_or_insert(page_serial) != page_serial {
            // Another logical stream: skip its page.
            off = page_end;
            continue;
        }
        let mut audio_completed = false;
        for &v in lacing {
            let seg_end = seg_start + usize::from(v);
            packet.extend_from_slice(bytes.get(seg_start..seg_end)?);
            seg_start = seg_end;
            if v == 255 {
                continue;
            }
            // A packet ends here.
            match packet_index {
                0 => ident = std::mem::take(&mut packet),
                1 => packet.clear(),
                2 => {
                    let b = *ident.get(28)?;
                    blocksizes = Some((1u64 << (b & 0x0f), 1u64 << (b >> 4)));
                    modes = Some(parse_modes(&packet)?);
                    packet.clear();
                }
                _ => {
                    let (short, long) = blocksizes?;
                    let modes = modes.as_ref()?;
                    let first = *packet.first()?;
                    packet.clear();
                    if first & 1 != 0 {
                        return None; // not an audio packet
                    }
                    let mode_bits = usize::BITS - (modes.len().saturating_sub(1)).leading_zeros();
                    let mode = usize::from(first >> 1) & ((1usize << mode_bits) - 1);
                    let block = if *modes.get(mode)? { long } else { short };
                    if let Some(prev) = prev_block {
                        emitted += prev / 4 + block / 4;
                    }
                    prev_block = Some(block);
                    audio_completed = true;
                }
            }
            packet_index += 1;
        }
        if audio_completed && granule >= 0 {
            let (short, long) = blocksizes?;
            return Some(Timeline {
                offset: granule - i64::try_from(emitted).ok()?,
                start_region: u64::try_from(granule).ok()? + (long - short) / 4,
            });
        }
        off = page_end;
    }
    None
}

/// Block flag (long?) of each mode in a Vorbis setup header. The modes are the last field of
/// the header before its framing bit (41 bits each: 1-bit block flag, 16-bit window type and
/// 16-bit transform type, both 0, and an 8-bit mapping), preceded by a 6-bit count. The earlier
/// fields need the whole codebook parse to skip, so the modes are found by walking back from
/// the end.
fn parse_modes(setup: &[u8]) -> Option<Vec<bool>> {
    const MODE_BITS: usize = 41;
    let bit = |pos: usize| -> u32 {
        setup
            .get(pos / 8)
            .map_or(0, |b| u32::from((b >> (pos % 8)) & 1))
    };
    let field = |pos: usize, width: usize| -> u32 {
        (0..width).fold(0, |acc, i| acc | (bit(pos + i) << i))
    };
    let last = *setup.last()?;
    if last == 0 {
        return None;
    }
    let framing = (setup.len() - 1) * 8 + (7 - last.leading_zeros() as usize);
    // Walk backwards over entries that look like modes; keep the largest count whose 6-bit count
    // field matches.
    let mut best = None;
    for count in 1..=64usize {
        let Some(modes_start) = framing.checked_sub(count * MODE_BITS) else {
            break;
        };
        if field(modes_start + 1, 16) != 0 || field(modes_start + 17, 16) != 0 {
            break;
        }
        if let Some(count_pos) = modes_start.checked_sub(6)
            && field(count_pos, 6) as usize + 1 == count
        {
            best = Some((modes_start, count));
        }
    }
    let (modes_start, count) = best?;
    Some(
        (0..count)
            .map(|i| bit(modes_start + i * MODE_BITS) == 1)
            .collect(),
    )
}
