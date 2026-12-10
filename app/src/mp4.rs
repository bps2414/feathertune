//! A minimal MP4 writer for share lyrics' videos: one H.264 video track, no audio (the app never records
//! or re-encodes the page's audio). The samples come as the share window's WebCodecs encoder made them
//! (length-prefixed NAL units, in decode order, with the `avcC` record it gave), all in one chunk; `moov`
//! goes before `mdat`, so the file plays while it loads.

/// One encoded frame: its size in the data and whether it is a key frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub size: u32,
    pub key: bool,
}

pub struct Video<'a> {
    pub width: u16,
    pub height: u16,
    /// Frames per second; every sample lasts one frame.
    pub fps: u32,
    /// The `AVCDecoderConfigurationRecord` (the encoder's `decoderConfig.description`).
    pub avcc: &'a [u8],
    pub samples: &'a [Sample],
    /// The samples, back to back.
    pub data: &'a [u8],
}

/// Ticks per frame in the media timescale (`fps * TICKS`).
const TICKS: u32 = 1000;
/// The movie timescale (ms).
const MOVIE_SCALE: u32 = 1000;
const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 8);
    out.extend_from_slice(&(body.len() as u32 + 8).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out
}

/// A full box: version and flags before the body.
fn full(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(body.len() + 4);
    b.extend_from_slice(&((u32::from(version) << 24) | (flags & 0x00ff_ffff)).to_be_bytes());
    b.extend_from_slice(body);
    boxed(kind, &b)
}

struct Buf(Vec<u8>);

impl Buf {
    fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    fn bytes(&mut self, v: &[u8]) -> &mut Self {
        self.0.extend_from_slice(v);
        self
    }
    fn matrix(&mut self) -> &mut Self {
        for m in MATRIX {
            self.u32(m);
        }
        self
    }
}

fn moov(v: &Video, mdat_data_offset: u32) -> Vec<u8> {
    let n = v.samples.len() as u32;
    let media_duration = n * TICKS;
    let movie_duration = (u64::from(n) * u64::from(MOVIE_SCALE) / u64::from(v.fps.max(1))) as u32;

    let mut mvhd = Buf(Vec::new());
    mvhd.u32(0).u32(0).u32(MOVIE_SCALE).u32(movie_duration).u32(0x0001_0000).u16(0x0100).bytes(&[0; 10]).matrix();
    mvhd.bytes(&[0; 24]).u32(2);

    let mut tkhd = Buf(Vec::new());
    tkhd.u32(0).u32(0).u32(1).u32(0).u32(movie_duration).bytes(&[0; 8]).u16(0).u16(0).u16(0).u16(0).matrix();
    tkhd.u32(u32::from(v.width) << 16).u32(u32::from(v.height) << 16);

    let mut mdhd = Buf(Vec::new());
    // Language "und", packed as three 5-bit letters.
    mdhd.u32(0).u32(0).u32(v.fps.max(1) * TICKS).u32(media_duration).u16(0x55c4).u16(0);

    let mut hdlr = Buf(Vec::new());
    hdlr.u32(0).bytes(b"vide").bytes(&[0; 12]).bytes(b"VideoHandler\0");

    let mut vmhd = Buf(Vec::new());
    vmhd.u16(0).u16(0).u16(0).u16(0);

    let mut dref = Buf(Vec::new());
    dref.u32(1).bytes(&full(b"url ", 0, 1, &[]));
    let dinf = boxed(b"dinf", &full(b"dref", 0, 0, &dref.0));

    let mut avc1 = Buf(Vec::new());
    avc1.bytes(&[0; 6]).u16(1).u16(0).u16(0).bytes(&[0; 12]).u16(v.width).u16(v.height);
    avc1.u32(0x0048_0000).u32(0x0048_0000).u32(0).u16(1).bytes(&[0; 32]).u16(0x0018).u16(0xffff);
    avc1.bytes(&boxed(b"avcC", v.avcc));
    let mut stsd = Buf(Vec::new());
    stsd.u32(1).bytes(&boxed(b"avc1", &avc1.0));

    let mut stts = Buf(Vec::new());
    stts.u32(1).u32(n).u32(TICKS);

    let keys: Vec<u32> = v.samples.iter().enumerate().filter(|(_, s)| s.key).map(|(i, _)| i as u32 + 1).collect();
    let mut stss = Buf(Vec::new());
    stss.u32(keys.len() as u32);
    for k in &keys {
        stss.u32(*k);
    }

    let mut stsc = Buf(Vec::new());
    stsc.u32(1).u32(1).u32(n).u32(1);

    let mut stsz = Buf(Vec::new());
    stsz.u32(0).u32(n);
    for s in v.samples {
        stsz.u32(s.size);
    }

    let mut stco = Buf(Vec::new());
    stco.u32(1).u32(mdat_data_offset);

    let mut stbl = full(b"stsd", 0, 0, &stsd.0);
    stbl.extend(full(b"stts", 0, 0, &stts.0));
    // Every sample a key frame: no stss (its absence says so).
    if keys.len() != v.samples.len() {
        stbl.extend(full(b"stss", 0, 0, &stss.0));
    }
    stbl.extend(full(b"stsc", 0, 0, &stsc.0));
    stbl.extend(full(b"stsz", 0, 0, &stsz.0));
    stbl.extend(full(b"stco", 0, 0, &stco.0));

    let mut minf = full(b"vmhd", 0, 1, &vmhd.0);
    minf.extend(dinf);
    minf.extend(boxed(b"stbl", &stbl));

    let mut mdia = full(b"mdhd", 0, 0, &mdhd.0);
    mdia.extend(full(b"hdlr", 0, 0, &hdlr.0));
    mdia.extend(boxed(b"minf", &minf));

    let mut trak = full(b"tkhd", 0, 3, &tkhd.0);
    trak.extend(boxed(b"mdia", &mdia));

    let mut body = full(b"mvhd", 0, 0, &mvhd.0);
    body.extend(boxed(b"trak", &trak));
    boxed(b"moov", &body)
}

/// The whole file.
pub fn write(v: &Video) -> Result<Vec<u8>, String> {
    if v.samples.is_empty() {
        return Err("no frames".into());
    }
    if v.width == 0 || v.height == 0 || v.fps == 0 || v.avcc.is_empty() {
        return Err("bad video header".into());
    }
    let total: u64 = v.samples.iter().map(|s| u64::from(s.size)).sum();
    if total != v.data.len() as u64 {
        return Err("sample sizes do not add up to the data".into());
    }
    if !v.samples[0].key {
        return Err("the first frame is not a key frame".into());
    }
    let mut ftyp = Buf(Vec::new());
    ftyp.bytes(b"isom").u32(0x200).bytes(b"isomiso2avc1mp41");
    let ftyp = boxed(b"ftyp", &ftyp.0);
    // moov's size does not depend on the offset it holds.
    let moov_len = moov(v, 0).len();
    let offset = ftyp.len() as u64 + moov_len as u64 + 8;
    let end = offset + total;
    if end > u64::from(u32::MAX) {
        return Err("the video is over 4 GB".into());
    }
    let moov = moov(v, offset as u32);
    let mut out = Vec::with_capacity(end as usize);
    out.extend(ftyp);
    out.extend(moov);
    out.extend_from_slice(&(total as u32 + 8).to_be_bytes());
    out.extend_from_slice(b"mdat");
    out.extend_from_slice(v.data);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The boxes in `data`, as (kind, start of the body, end).
    fn boxes(data: &[u8], from: usize, to: usize) -> Vec<([u8; 4], usize, usize)> {
        let mut out = Vec::new();
        let mut at = from;
        while at + 8 <= to {
            let size = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
            let kind: [u8; 4] = data[at + 4..at + 8].try_into().unwrap();
            assert!(size >= 8 && at + size <= to, "box {:?} overflows", std::str::from_utf8(&kind));
            out.push((kind, at + 8, at + size));
            at += size;
        }
        assert_eq!(at, to, "trailing bytes");
        out
    }

    fn find(data: &[u8], path: &[&[u8; 4]]) -> (usize, usize) {
        let (mut from, mut to) = (0, data.len());
        for (depth, kind) in path.iter().enumerate() {
            let (_, b, e) = *boxes(data, from, to).iter().find(|(k, _, _)| k == *kind).expect("box");
            // Full boxes with children: stsd has 4 + 4 bytes before its entries, dref the same.
            (from, to) = (b, e);
            if depth + 1 < path.len() && matches!(*kind, b"stsd" | b"dref") {
                from += 8;
            }
        }
        (from, to)
    }

    fn u32_at(data: &[u8], at: usize) -> u32 {
        u32::from_be_bytes(data[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn writes_a_playable_layout() {
        let samples = [
            Sample { size: 5, key: true },
            Sample { size: 3, key: false },
            Sample { size: 4, key: false },
            Sample { size: 2, key: true },
        ];
        let data: Vec<u8> = (0..14).collect();
        let avcc = [1, 0x64, 0, 0x2a, 0xff, 0xe0, 0];
        let v = Video { width: 1080, height: 1920, fps: 30, avcc: &avcc, samples: &samples, data: &data };
        let file = write(&v).unwrap();
        let top = boxes(&file, 0, file.len());
        let kinds: Vec<&[u8; 4]> = top.iter().map(|(k, _, _)| k).collect();
        assert_eq!(kinds, [b"ftyp", b"moov", b"mdat"]);
        // The chunk offset points at the first sample.
        let (stco, _) = find(&file, &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stco"]);
        let offset = u32_at(&file, stco + 8) as usize;
        assert_eq!(&file[offset..offset + 14], &data[..]);
        assert_eq!(offset, top[2].1);
        // Four frames at 30 fps: 133 ms.
        let (mvhd, _) = find(&file, &[b"moov", b"mvhd"]);
        assert_eq!(u32_at(&file, mvhd + 12), 1000);
        assert_eq!(u32_at(&file, mvhd + 16), 133);
        let (mdhd, _) = find(&file, &[b"moov", b"trak", b"mdia", b"mdhd"]);
        assert_eq!((u32_at(&file, mdhd + 12), u32_at(&file, mdhd + 16)), (30_000, 4000));
        // Key frames 1 and 4; sizes as given.
        let (stss, _) = find(&file, &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stss"]);
        assert_eq!((u32_at(&file, stss + 4), u32_at(&file, stss + 8), u32_at(&file, stss + 12)), (2, 1, 4));
        let (stsz, _) = find(&file, &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsz"]);
        let sizes: Vec<u32> = (0..4).map(|i| u32_at(&file, stsz + 12 + i * 4)).collect();
        assert_eq!(sizes, [5, 3, 4, 2]);
        // The avcC record is carried as given.
        let (avcc_at, avcc_end) = find(&file, &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd", b"avc1"]);
        let inner = boxes(&file, avcc_at + 78, avcc_end);
        assert_eq!(&inner[0].0, b"avcC");
        assert_eq!(&file[inner[0].1..inner[0].2], &avcc[..]);
    }

    #[test]
    fn refuses_bad_input() {
        let avcc = [1];
        let key = [Sample { size: 2, key: true }];
        let video = |samples: &[Sample], data: &[u8]| {
            write(&Video { width: 2, height: 2, fps: 30, avcc: &avcc, samples, data }).is_ok()
        };
        assert!(!video(&[], &[]));
        assert!(!video(&key, &[1]));
        assert!(!video(&[Sample { size: 1, key: false }], &[1]));
        assert!(video(&key, &[1, 2]));
    }
}
