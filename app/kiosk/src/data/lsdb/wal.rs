//! Write-ahead-log recovery for the LSDB reader.
//!
//! https://sqlite.org/fileformat2.html#walformat — a 32-byte WAL header
//! (magic, version 3007000, page size, checkpoint sequence, two salts, two
//! checksum words) followed by frames of 24 + page-size bytes. Each frame
//! header carries the page number, the database size after commit (0 = not a
//! commit frame), the same two salts, and the cumulative checksum of everything
//! from the WAL header up to and including that frame's page data. Frame data
//! with a stale salt or a broken checksum chain is ignored, and only frames up
//! to the last commit frame are applied — everything after it is uncommitted.
use super::{LsdbError, MAX_PAGES};

/// Overlay committed WAL frames onto the main-file image, shrinking it to the
/// last commit frame's database size.
pub(super) fn apply(
    image: &mut Vec<u8>,
    npages: &mut usize,
    page_size: usize,
    wal: &[u8],
) -> Result<(), LsdbError> {
    if wal.len() < 32 {
        return Err(LsdbError::Truncated("wal header"));
    }
    let be_words = match u32::from_be_bytes([wal[0], wal[1], wal[2], wal[3]]) {
        0x377f_0682 => false,
        0x377f_0683 => true,
        _ => return Err(LsdbError::Corrupt("wal magic")),
    };
    let version = u32::from_be_bytes([wal[4], wal[5], wal[6], wal[7]]);
    if version != 3_007_000 {
        return Err(LsdbError::Unsupported("wal format version"));
    }
    let raw_ps = u32::from_be_bytes([wal[8], wal[9], wal[10], wal[11]]) as usize;
    let ps = if raw_ps == 1 { 65536 } else { raw_ps };
    if ps != page_size {
        return Err(LsdbError::Unsupported("wal page size differs from database"));
    }
    let salt0 = &wal[16..20];
    let salt1 = &wal[20..24];
    let mut sum = (
        u32::from_be_bytes([wal[24], wal[25], wal[26], wal[27]]),
        u32::from_be_bytes([wal[28], wal[29], wal[30], wal[31]]),
    );
    if checksum(be_words, (0, 0), &wal[..24]) != sum {
        return Err(LsdbError::Corrupt("wal header checksum"));
    }
    let frame_size = 24 + ps;
    let avail = (wal.len() - 32) / frame_size;
    let mut frames: Vec<(u32, usize)> = Vec::new();
    let mut last_commit: Option<usize> = None;
    let mut db_pages = *npages;
    let mut committed_pages = *npages;
    for i in 0..avail {
        let off = 32 + i * frame_size;
        let fh = &wal[off..off + 24];
        if fh[8..12] != *salt0 || fh[12..16] != *salt1 {
            break;
        }
        sum = checksum(be_words, sum, &fh[..8]);
        sum = checksum(be_words, sum, &wal[off + 24..off + frame_size]);
        let stored = (
            u32::from_be_bytes([fh[16], fh[17], fh[18], fh[19]]),
            u32::from_be_bytes([fh[20], fh[21], fh[22], fh[23]]),
        );
        if stored != sum {
            break;
        }
        let pgno = u32::from_be_bytes([fh[0], fh[1], fh[2], fh[3]]);
        let dbsize = u32::from_be_bytes([fh[4], fh[5], fh[6], fh[7]]) as usize;
        if pgno as usize > MAX_PAGES || dbsize > MAX_PAGES {
            return Err(LsdbError::Unsupported("wal page count"));
        }
        frames.push((pgno, off + 24));
        if dbsize != 0 {
            last_commit = Some(frames.len() - 1);
            db_pages = dbsize;
            committed_pages = dbsize;
        }
    }
    let Some(end) = last_commit else {
        return Ok(());
    };
    for (pgno, off) in &frames[..=end] {
        if *pgno == 0 || *pgno as usize > db_pages {
            return Err(LsdbError::Corrupt("wal frame page number"));
        }
        let start = (*pgno as usize - 1) * ps;
        if image.len() < start + ps {
            image.resize(start + ps, 0);
        }
        image[start..start + ps].copy_from_slice(&wal[*off..*off + ps]);
    }
    image.truncate(committed_pages * ps);
    *npages = committed_pages;
    Ok(())
}

/// Cumulative checksum over 32-bit words in the magic's byte order; a short
/// tail chunk is zero-padded.
fn checksum(be_words: bool, s: (u32, u32), data: &[u8]) -> (u32, u32) {
    let (mut s0, mut s1) = s;
    for chunk in data.chunks(8) {
        let mut buf = [0u8; 8];
        buf[..chunk.len()].copy_from_slice(chunk);
        let (x0, x1) = if be_words {
            (
                u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]),
                u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]),
            )
        } else {
            (
                u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]),
                u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]),
            )
        };
        s0 = s0.wrapping_add(x0).wrapping_add(s1);
        s1 = s1.wrapping_add(x1).wrapping_add(s0);
    }
    (s0, s1)
}
