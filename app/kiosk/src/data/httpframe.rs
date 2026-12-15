//! FX39 — the body-framing half of the S1 HTTP client: chunked de-framing and the byte search the
//! framing paths share. Split out of `http.rs` (which is at its size_guard line cap) so the total
//! decode can carry the checks it needs.
//!
//! Both entry points take bytes that came off a socket. A size line is UNTRUSTED input: it is
//! parsed as `usize` and then arithmetic is done with it, so every use is checked against the
//! bytes actually in hand — a wrapped `start + n` used to land the chunk's end INSIDE its own size
//! line, pass the CRLF test, and panic on the slice.
use super::http::HttpError;

/// De-frame one `Transfer-Encoding: chunked` body (trailers after the 0-size chunk are ignored).
pub(super) fn decode_chunked(body: &[u8]) -> Result<Vec<u8>, HttpError> {
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0usize;
    loop {
        let line_end = find_subslice(&body[i..], b"\r\n").ok_or_else(|| HttpError("chunked: truncated size line".into()))? + i;
        let line = String::from_utf8_lossy(&body[i..line_end]);
        let size_hex = line.split(';').next().unwrap_or("").trim(); // strip chunk extensions
        let n = usize::from_str_radix(size_hex, 16).map_err(|_| HttpError(format!("chunked: bad size line {line:?}")))?;
        if n == 0 {
            break; // trailers (if any) are ignored: the body ends at the 0-size chunk
        }
        let start = line_end + 2;
        let left = body.len().saturating_sub(start);
        // `n` is a u64 off the wire: `start + n` wraps for a size line near usize::MAX, and the
        // wrapped end lands inside the size line (whose CRLF then satisfies the test below).
        let end = start.checked_add(n).filter(|_| n <= left)
            .ok_or_else(|| HttpError(format!("chunked: {n}-byte chunk exceeds the {left} bytes left")))?;
        if body.len() < end + 2 || &body[end..end + 2] != b"\r\n" {
            return Err(HttpError(format!("chunked: truncated {n}-byte chunk")));
        }
        out.extend_from_slice(&body[start..end]);
        i = end + 2;
    }
    Ok(out)
}

pub(super) fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A size line whose `start + n` wraps: the wrapped end (16) sits INSIDE the size line, so
    /// `body[16..18]` was that line's own CRLF and the CRLF test passed -> `body[18..16]` panicked.
    /// FX39: rejected by the checked add, with the byte count in the message.
    #[test]
    fn a_size_line_that_wraps_is_rejected_not_a_slice_panic() {
        let e = decode_chunked(b"fffffffffffffffe\r\n").expect_err("a wrapping size line must be an error");
        assert!(e.0.contains("exceeds the 0 bytes left"), "{}", e.0);
    }

    /// The ordinary shapes still decode: one chunk, extensions, a split-free multi-chunk body.
    #[test]
    fn ordinary_chunked_bodies_still_decode() {
        assert_eq!(decode_chunked(b"5\r\nhello\r\n0\r\n\r\n").unwrap(), b"hello");
        assert_eq!(decode_chunked(b"5;ext=1\r\nhello\r\n6\r\n world\r\n0\r\n").unwrap(), b"hello world");
        assert!(decode_chunked(b"5\r\nhel").is_err());
    }
}
