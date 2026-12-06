//! Bounded extraction of JPEG previews; never develops sensor data.
use super::*;
use image::metadata::Orientation;
use std::{
    collections::HashSet,
    io::{Seek, SeekFrom},
};

pub(super) fn supported(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "cr2" | "cr3" | "nef" | "arw" | "dng" | "orf" | "rw2" | "raf" | "pef"
        )
    })
}

// Metadata reads are at most 16 bytes each: at most 256 KiB, plus one selected JPEG.
const MAX_STEPS: usize = 16_384;
const MAX_DEPTH: usize = 12;
const MAX_PREVIEWS: usize = 128;
const MAX_JPEG: u64 = 64 << 20;
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(invalid())
    }
}
fn be32(b: &[u8]) -> u64 {
    u32::from_be_bytes(b.try_into().unwrap()) as u64
}
fn number(b: &[u8], le: bool) -> u64 {
    if le {
        b.iter().rev().fold(0, |n, b| n * 256 + u64::from(*b))
    } else {
        b.iter().fold(0, |n, b| n * 256 + u64::from(*b))
    }
}
#[derive(Clone, Copy)]
struct Preview {
    offset: u64,
    length: u64,
    pixels: u64,
    short_side: u64,
    orientation: Option<Orientation>,
}
struct Parser<'a, R> {
    input: R,
    size: u64,
    job: &'a JobHandle,
    steps: usize,
    visited: HashSet<(u64, u64)>,
    previews: Vec<Preview>,
    orientation: Option<Orientation>,
}
impl<R: Read + Seek> Parser<'_, R> {
    // Malformed optional structures lose only their branch. Cancellation and the
    // shared read budget must propagate through every recovery boundary.
    fn branch(&mut self, parse: impl FnOnce(&mut Self) -> io::Result<()>) -> io::Result<()> {
        let _ = parse(self);
        check(!self.job.checkpoint() && self.steps <= MAX_STEPS)
    }
    fn range(&self, at: u64, len: u64, end: u64) -> io::Result<()> {
        check(at <= end && len <= end - at && end <= self.size)
    }
    fn read<const N: usize>(&mut self, at: u64, end: u64) -> io::Result<[u8; N]> {
        self.range(at, N as u64, end)?;
        self.steps += 1;
        check(self.steps <= MAX_STEPS && !self.job.checkpoint())?;
        self.input.seek(SeekFrom::Start(at))?;
        let mut b = [0; N];
        self.input.read_exact(&mut b)?;
        Ok(b)
    }
    fn preview(
        &mut self,
        offset: u64,
        length: u64,
        end: u64,
        orientation: Option<Orientation>,
    ) -> io::Result<()> {
        self.branch(|p| p.preview_inner(offset, length, end, orientation))
    }
    fn preview_inner(
        &mut self,
        offset: u64,
        length: u64,
        end: u64,
        orientation: Option<Orientation>,
    ) -> io::Result<()> {
        self.range(offset, length, end)?;
        check(length <= MAX_JPEG && self.previews.len() < MAX_PREVIEWS)?;
        if length < 4 || self.read::<2>(offset, end)? != [0xff, 0xd8] {
            return Ok(());
        }
        // Read only segment headers; never scan sensor bytes for JPEG signatures.
        let end = offset + length;
        let mut at = offset + 2;
        for _ in 0..512 {
            let h = self.read::<4>(at, end)?;
            check(h[0] == 0xff)?;
            if h[1] == 0xff {
                at += 1;
                continue;
            }
            let len = number(&h[2..4], false);
            check(len >= 2)?;
            self.range(at + 2, len, end)?;
            if matches!(h[1], 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
                // Lossless JPEG (SOF3 etc.) may be sensor data, never a developed preview.
                if !matches!(h[1], 0xc0..=0xc2) {
                    return Ok(());
                }
                let size = self.read::<5>(at + 4, at + 2 + len)?;
                let height = number(&size[1..3], false);
                let width = number(&size[3..5], false);
                check(width > 0 && height > 0)?;
                self.previews.push(Preview {
                    offset,
                    length,
                    pixels: width * height,
                    short_side: width.min(height),
                    orientation,
                });
                return Ok(());
            }
            check(!matches!(h[1], 0xda | 0xd9))?;
            at += 2 + len;
        }
        Err(invalid())
    }
    fn tiff(&mut self, base: u64, end: u64, depth: usize) -> io::Result<()> {
        let h = self.read::<8>(base, end)?;
        let le = &h[..2] == b"II";
        check(le || &h[..2] == b"MM")?;
        check(matches!(number(&h[2..4], le), 42 | 0x4f52 | 0x5352 | 85))?;
        self.ifd(base, number(&h[4..8], le), end, le, depth, None, 0)
    }
    #[allow(clippy::too_many_arguments)]
    fn ifd(
        &mut self,
        base: u64,
        offset: u64,
        end: u64,
        le: bool,
        depth: usize,
        inherited: Option<Orientation>,
        kind: u8,
    ) -> io::Result<()> {
        if offset == 0 {
            return Ok(());
        }
        check(depth <= MAX_DEPTH && self.visited.insert((base, offset)))?;
        let at = base.checked_add(offset).ok_or_else(invalid)?;
        let count = number(&self.read::<2>(at, end)?, le);
        check(count <= 512)?;
        self.range(at + 2, count * 12 + 4, end)?;
        let mut orientation = inherited;
        let mut photometric = 0;
        let (mut jpeg_at, mut jpeg_len, mut strip_at, mut strip_len, mut compression) =
            (0, 0, 0, 0, 0);
        let mut children = Vec::new();
        let mut makers = Vec::new();
        let mut direct = Vec::new();
        for i in 0..count {
            let pos = at + 2 + i * 12;
            let e = self.read::<12>(pos, end)?;
            let tag = number(&e[..2], le);
            let typ = number(&e[2..4], le);
            let n = number(&e[4..8], le);
            let value = number(&e[8..12], le);
            let scalar = if n == 1 {
                match typ {
                    3 => Some(number(&e[8..10], le)),
                    4 | 13 => Some(value),
                    _ => None,
                }
            } else {
                None
            };
            if matches!(kind, 0 | 4) {
                match (tag, scalar) {
                    (0x112, Some(v @ 1..=8)) => orientation = Orientation::from_exif(v as u8),
                    (0x201, Some(v)) => jpeg_at = v,
                    (0x202, Some(v)) => jpeg_len = v,
                    (0x111, Some(v)) => strip_at = v,
                    (0x117, Some(v)) => strip_len = v,
                    (0x103, Some(v)) => compression = v,
                    (0x106, Some(v)) => photometric = v,
                    _ => {}
                }
                if (matches!(tag, 0x14a | 0x8769) || (kind == 4 && tag == 0x11))
                    && matches!(typ, 4 | 13)
                {
                    if n > 64 {
                        continue;
                    }
                    self.branch(|p| {
                        for j in 0..n {
                            let child = if n == 1 {
                                value
                            } else {
                                number(&p.read::<4>(base + value + j * 4, end)?, le)
                            };
                            children.push((child, 0));
                        }
                        Ok(())
                    })?;
                }
                if tag == 0x927c && typ == 7 && n >= 12 {
                    makers.push((base + value, n));
                }
                if tag == 0x2e && matches!(typ, 1 | 7) && n > 4 {
                    direct.push((base + value, n));
                }
            } else {
                // Known Olympus/Pentax maker-note preview tags, not arbitrary pointers.
                match (kind, tag, scalar) {
                    (1, 0x2020, Some(v)) => children.push((v, 2)),
                    (1, 0x1036 | 0x88, Some(v)) | (2, 0x101, Some(v)) | (3, 4, Some(v)) => {
                        jpeg_at = v
                    }
                    (1, 0x1037 | 0x89, Some(v)) | (2, 0x102, Some(v)) | (3, 3, Some(v)) => {
                        jpeg_len = v
                    }
                    _ => {}
                }
                if kind == 1 && tag == 0x100 && typ == 7 && n > 4 {
                    direct.push((base + value, n));
                }
            }
        }
        if depth == 0 || self.orientation.is_none() {
            self.orientation = orientation;
        }
        if jpeg_at != 0 && jpeg_len != 0 {
            self.preview(base + jpeg_at, jpeg_len, end, orientation)?;
        }
        if matches!(compression, 6 | 7)
            // Canon CR2 omits PhotometricInterpretation in its JPEG preview IFD.
            && matches!(photometric, 0 | 2 | 6)
            && strip_at != 0
            && strip_len != 0
        {
            self.preview(base + strip_at, strip_len, end, orientation)?;
        }
        for (off, len) in direct {
            self.preview(off, len, end, orientation)?;
        }
        for (off, len) in makers {
            self.branch(|p| {
                p.range(off, len, end)?;
                let h = p.read::<12>(off, off + len)?;
                if h.starts_with(b"OLYMPUS\0") {
                    let mle = &h[8..10] == b"II";
                    check(mle || &h[8..10] == b"MM")?;
                    p.ifd(off, 12, end, mle, depth + 1, orientation, 1)?;
                } else if h.starts_with(b"OLYMP\0") {
                    p.ifd(base, off + 8 - base, end, le, depth + 1, orientation, 1)?;
                } else if h.starts_with(b"AOC\0") {
                    let mle = &h[4..6] == b"II";
                    check(mle || &h[4..6] == b"MM")?;
                    p.ifd(base, off + 6 - base, end, mle, depth + 1, orientation, 3)?;
                } else if h.starts_with(b"Nikon\0\x02") {
                    let h = p.read::<8>(off + 10, off + len)?;
                    let mle = &h[..2] == b"II";
                    check((mle || &h[..2] == b"MM") && number(&h[2..4], mle) == 42)?;
                    p.ifd(
                        off + 10,
                        number(&h[4..8], mle),
                        end,
                        mle,
                        depth + 1,
                        orientation,
                        4,
                    )?;
                }
                Ok(())
            })?;
        }
        for (off, child_kind) in children {
            self.branch(|p| p.ifd(base, off, end, le, depth + 1, orientation, child_kind))?;
        }
        let next = number(&self.read::<4>(at + 2 + count * 12, end)?, le);
        self.branch(|p| p.ifd(base, next, end, le, depth + 1, orientation, kind))
    }
    fn boxes(&mut self, mut at: u64, end: u64, depth: usize, track: &mut Track) -> io::Result<()> {
        check(depth <= MAX_DEPTH)?;
        while at < end {
            let h = self.read::<8>(at, end)?;
            let mut size = be32(&h[..4]);
            let mut start = at + 8;
            if size == 1 {
                size = number(&self.read::<8>(start, end)?, false);
                start += 8;
            } else if size == 0 {
                size = end - at;
            }
            check(size >= start - at)?;
            self.range(at, size, end)?;
            let stop = at + size;
            self.branch(|parser| {
                match &h[4..8] {
                    b"moov" | b"mdia" | b"minf" | b"stbl" => {
                        parser.boxes(start, stop, depth + 1, track)?
                    }
                    b"trak" => {
                        let mut t = Track::default();
                        parser.boxes(start, stop, depth + 1, &mut t)?;
                        if t.jpeg && t.length > 0 && t.offset > 0 {
                            parser.preview(t.offset, t.length, parser.size, None)?;
                        }
                    }
                    b"uuid" => {
                        let uuid = parser.read::<16>(start, stop)?;
                        if uuid
                            == [
                                0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4,
                                0xce, 0x46, 0x2b, 0x6a, 0x48,
                            ]
                        {
                            parser.boxes(start + 16, stop, depth + 1, track)?;
                        } else if uuid
                            == [
                                0xea, 0xf4, 0x2b, 0x5e, 0x1c, 0x98, 0x4b, 0x88, 0xb9, 0xfb, 0xb7,
                                0xdc, 0x40, 0x6e, 0x4d, 0x16,
                            ]
                        {
                            // Canon stores two u32 values (0, 1) between the UUID and PRVW.
                            parser.boxes(start + 24, stop, depth + 1, track)?;
                        }
                    }
                    b"PRVW" | b"THMB" => {
                        let p = parser.read::<16>(start, stop)?;
                        if &h[4..8] == b"PRVW" || p[0] == 0 {
                            let length = if &h[4..8] == b"PRVW" {
                                be32(&p[12..16])
                            } else {
                                be32(&p[8..12])
                            };
                            parser.preview(start + 16, length, stop, None)?;
                        }
                    }
                    b"CMT1" => parser.tiff(start, stop, 0)?,
                    b"stsd" => {
                        let p = parser.read::<16>(start, stop)?;
                        if be32(&p[4..8]) == 1 {
                            let entry = start + 8;
                            let len = be32(&p[8..12]);
                            parser.range(entry, len, stop)?;
                            if &p[12..16] == b"jpeg" {
                                track.jpeg = true;
                            } else if &p[12..16] == b"CRAW" && len >= 90 {
                                track.jpeg =
                                    parser.read::<4>(entry + 86, entry + len)? == [0, 3, 0, 0];
                            }
                        }
                    }
                    b"stsz" => {
                        let p = parser.read::<12>(start, stop)?;
                        if be32(&p[8..12]) == 1 {
                            track.length = be32(&p[4..8]);
                            if track.length == 0 {
                                track.length = be32(&parser.read::<4>(start + 12, stop)?);
                            }
                        }
                    }
                    b"stco" | b"co64" => {
                        let p = parser.read::<8>(start, stop)?;
                        if be32(&p[4..8]) == 1 {
                            track.offset = if &h[4..8] == b"stco" {
                                be32(&parser.read::<4>(start + 8, stop)?)
                            } else {
                                number(&parser.read::<8>(start + 8, stop)?, false)
                            };
                        }
                    }
                    _ => {}
                }
                Ok(())
            })?;
            at = stop;
        }
        Ok(())
    }
}
#[derive(Default)]
struct Track {
    jpeg: bool,
    offset: u64,
    length: u64,
}

pub(super) fn decode<R: Read + Seek>(
    input: R,
    size: u64,
    job: &JobHandle,
) -> Result<DynamicImage, Fail> {
    extract(input, size, job).map_err(|_| Fail::Unreadable)
}
fn extract<R: Read + Seek>(input: R, size: u64, job: &JobHandle) -> io::Result<DynamicImage> {
    let mut p = Parser {
        input,
        size,
        job,
        steps: 0,
        visited: HashSet::new(),
        previews: Vec::new(),
        orientation: None,
    };
    let h = p.read::<16>(0, size)?;
    if h.starts_with(b"FUJIFILMCCD-RAW ") {
        let loc = p.read::<8>(84, size)?;
        p.preview(be32(&loc[..4]), be32(&loc[4..]), size, None)?;
    } else if &h[4..8] == b"ftyp" && &h[8..12] == b"crx " {
        p.branch(|p| p.boxes(0, size, 0, &mut Track::default()))?;
    } else {
        p.branch(|p| p.tiff(0, size, 0))?;
    }
    let best = p
        .previews
        .iter()
        .filter(|v| v.short_side >= 320)
        .min_by_key(|v| (v.pixels, v.length))
        .or_else(|| p.previews.iter().max_by_key(|v| (v.pixels, v.length)))
        .copied()
        .ok_or_else(invalid)?;
    // Only the chosen compressed preview is buffered; sensor data stays on disk.
    let mut jpeg = vec![0; best.length as usize];
    p.input.seek(SeekFrom::Start(best.offset))?;
    Cancellable {
        inner: &mut p.input,
        job,
    }
    .read_exact(&mut jpeg)?;
    crate::similar::decode_stream_oriented(
        Cursor::new(jpeg),
        best.length,
        ImageFormat::Jpeg,
        job,
        &AtomicU64::new(0),
        best.orientation.or(p.orientation),
    )
    .map_err(|_| invalid())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_recovery_preserves_global_limits_and_cancellation() {
        let job = JobHandle::silent();
        let mut p = Parser {
            input: Cursor::new([0; 16]),
            size: MAX_JPEG + 17,
            job: &job,
            steps: 0,
            visited: HashSet::new(),
            previews: vec![Preview {
                offset: 0,
                length: 16,
                pixels: 800,
                short_side: 20,
                orientation: None,
            }],
            orientation: None,
        };
        // Oversized candidates are rejected before any read, without losing the
        // previous preview. The range is valid so this tests the size cap itself.
        p.preview(0, MAX_JPEG + 1, p.size, None).unwrap();
        assert_eq!(p.steps, 0);
        assert_eq!(p.previews.len(), 1);
        p.previews.resize(MAX_PREVIEWS, p.previews[0]);
        p.preview(0, 16, p.size, None).unwrap();
        assert_eq!(p.previews.len(), MAX_PREVIEWS);
        assert_eq!(p.steps, 0);
        p.branch(|p| p.ifd(0, 8, 16, true, MAX_DEPTH + 1, None, 0))
            .unwrap();
        assert_eq!(p.steps, 0);
        p.steps = MAX_STEPS;
        assert!(p
            .branch(|p| {
                p.read::<1>(0, 16)?;
                Ok(())
            })
            .is_err());
        assert_eq!(p.steps, MAX_STEPS + 1);
        p.steps = 0;
        // Cancellation after a valid candidate was found must still propagate.
        assert!(p
            .branch(|p| {
                p.job.cancel();
                Err(invalid())
            })
            .is_err());
        assert_eq!(p.previews.len(), MAX_PREVIEWS);
    }
}
