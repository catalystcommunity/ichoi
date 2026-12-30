//! Generated self-contained canonical-CBOR codec from CSIL specification.
//!
//! CSIL is the CBOR Service Interface Language; this codec owns the payload
//! wire (a CBOR map keyed by the verbatim CSIL field name in canonical RFC
//! 8949 order) so the generated types need no serde derive. One
//! `encode_`/`decode_` pair is emitted per record type.
#![allow(dead_code, clippy::vec_init_then_push)]

use super::types::*;

/// A decode failure: the CBOR was malformed or did not match the expected shape.
#[derive(Debug, Clone, PartialEq)]
pub struct CsilCborError(pub String);

impl std::fmt::Display for CsilCborError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CsilCborError {}

/// A minimal canonical-CBOR value tree: a closed set of variants the generated codec
/// builds and walks. A map is an ordered list of pairs, so the encoder controls the
/// wire order of a record's keys explicitly (laid down in canonical order).
#[derive(Debug, Clone, PartialEq)]
pub enum CsilCborValue {
    Uint(u64),
    Int(i64),
    Bool(bool),
    Float(f64),
    Null,
    Text(String),
    Bytes(Vec<u8>),
    Array(Vec<CsilCborValue>),
    Map(Vec<(CsilCborValue, CsilCborValue)>),
    Tag(u64, Box<CsilCborValue>),
}

fn cbor_int(x: i64) -> CsilCborValue {
    CsilCborValue::Int(x)
}
fn cbor_uint(x: u64) -> CsilCborValue {
    CsilCborValue::Uint(x)
}
fn cbor_float(x: f64) -> CsilCborValue {
    CsilCborValue::Float(x)
}
fn cbor_bool(x: bool) -> CsilCborValue {
    CsilCborValue::Bool(x)
}
fn cbor_text(x: &str) -> CsilCborValue {
    CsilCborValue::Text(x.to_string())
}
fn cbor_bytes(x: &[u8]) -> CsilCborValue {
    CsilCborValue::Bytes(x.to_vec())
}

/// Serialize a value tree to canonical CBOR bytes.
fn cbor_encode(v: &CsilCborValue) -> Vec<u8> {
    let mut out = Vec::new();
    cbor_enc(v, &mut out);
    out
}

fn cbor_head(major: u8, n: u64, out: &mut Vec<u8>) {
    let mt = major << 5;
    if n < 24 {
        out.push(mt | n as u8);
    } else if n < 0x100 {
        out.push(mt | 24);
        out.push(n as u8);
    } else if n < 0x10000 {
        out.push(mt | 25);
        out.extend_from_slice(&(n as u16).to_be_bytes());
    } else if n < 0x1_0000_0000 {
        out.push(mt | 26);
        out.extend_from_slice(&(n as u32).to_be_bytes());
    } else {
        out.push(mt | 27);
        out.extend_from_slice(&n.to_be_bytes());
    }
}

fn cbor_enc(v: &CsilCborValue, out: &mut Vec<u8>) {
    match v {
        CsilCborValue::Uint(x) => cbor_head(0, *x, out),
        // A non-negative `Int` rides major type 0 so it is byte-identical to a `Uint`
        // of the same magnitude; only a genuinely negative value uses major type 1.
        CsilCborValue::Int(x) => {
            if *x >= 0 {
                cbor_head(0, *x as u64, out);
            } else {
                cbor_head(1, (-(*x + 1)) as u64, out);
            }
        }
        CsilCborValue::Bool(x) => out.push(if *x { 0xf5 } else { 0xf4 }),
        CsilCborValue::Null => out.push(0xf6),
        CsilCborValue::Float(x) => {
            out.push(0xfb);
            out.extend_from_slice(&x.to_bits().to_be_bytes());
        }
        CsilCborValue::Text(s) => {
            let bytes = s.as_bytes();
            cbor_head(3, bytes.len() as u64, out);
            out.extend_from_slice(bytes);
        }
        CsilCborValue::Bytes(b) => {
            cbor_head(2, b.len() as u64, out);
            out.extend_from_slice(b);
        }
        CsilCborValue::Array(items) => {
            cbor_head(4, items.len() as u64, out);
            for item in items {
                cbor_enc(item, out);
            }
        }
        CsilCborValue::Map(entries) => {
            cbor_head(5, entries.len() as u64, out);
            for (k, val) in entries {
                cbor_enc(k, out);
                cbor_enc(val, out);
            }
        }
        CsilCborValue::Tag(num, inner) => {
            cbor_head(6, *num, out);
            cbor_enc(inner, out);
        }
    }
}

/// Parse a full CBOR item and reject trailing bytes, so a payload that is not
/// exactly one value is an error rather than a silently-truncated read.
fn cbor_decode(b: &[u8]) -> Result<CsilCborValue, CsilCborError> {
    let mut pos = 0usize;
    let v = cbor_dec(b, &mut pos, 0)?;
    if pos != b.len() {
        return Err(CsilCborError(format!(
            "csil cbor: {} trailing bytes",
            b.len() - pos
        )));
    }
    Ok(v)
}

fn cbor_read_arg(b: &[u8], pos: &mut usize, low: u8) -> Result<u64, CsilCborError> {
    if low < 24 {
        *pos += 1;
        return Ok(low as u64);
    }
    let width = match low {
        24 => 1usize,
        25 => 2,
        26 => 4,
        27 => 8,
        _ => {
            return Err(CsilCborError(format!(
                "csil cbor: reserved additional info {low}"
            )))
        }
    };
    if *pos >= b.len() || width > b.len() - *pos - 1 {
        return Err(CsilCborError("csil cbor: truncated argument".to_string()));
    }
    let mut v = 0u64;
    for &byte in &b[*pos + 1..*pos + 1 + width] {
        v = (v << 8) | byte as u64;
    }
    *pos += 1 + width;
    Ok(v)
}

/// The most elements a decoded array or map reserves before it reads them. The
/// declared length is checked against the remaining input, but one input byte can
/// become a much larger value, so reserving the full declared length lets a small
/// frame reserve a large multiple of its size at every nesting level. Past this
/// bound, the vector grows only as elements are actually read.
const CSIL_CBOR_PREALLOC_LIMIT: usize = 1024;

fn cbor_dec(b: &[u8], pos: &mut usize, depth: usize) -> Result<CsilCborValue, CsilCborError> {
    if depth > 64 {
        return Err(CsilCborError(
            "csil cbor: nesting limit exceeded".to_string(),
        ));
    }
    if *pos >= b.len() {
        return Err(CsilCborError(
            "csil cbor: unexpected end of input".to_string(),
        ));
    }
    let ib = b[*pos];
    let major = ib >> 5;
    let low = ib & 0x1f;
    if major == 7 {
        return match low {
            20 => {
                *pos += 1;
                Ok(CsilCborValue::Bool(false))
            }
            21 => {
                *pos += 1;
                Ok(CsilCborValue::Bool(true))
            }
            22 | 23 => {
                *pos += 1;
                Ok(CsilCborValue::Null)
            }
            26 => {
                let bits = cbor_read_arg(b, pos, low)?;
                Ok(CsilCborValue::Float(f32::from_bits(bits as u32) as f64))
            }
            27 => {
                let bits = cbor_read_arg(b, pos, low)?;
                Ok(CsilCborValue::Float(f64::from_bits(bits)))
            }
            _ => Err(CsilCborError(format!(
                "csil cbor: unsupported simple value {low}"
            ))),
        };
    }
    let arg = cbor_read_arg(b, pos, low)?;
    match major {
        0 => Ok(CsilCborValue::Uint(arg)),
        1 => {
            if arg > i64::MAX as u64 {
                return Err(CsilCborError(
                    "csil cbor: negative integer out of range".to_string(),
                ));
            }
            Ok(CsilCborValue::Int(-1 - arg as i64))
        }
        2 => {
            if arg > (b.len() - *pos) as u64 {
                return Err(CsilCborError(
                    "csil cbor: truncated byte string".to_string(),
                ));
            }
            let n = arg as usize;
            let slice = b[*pos..*pos + n].to_vec();
            *pos += n;
            Ok(CsilCborValue::Bytes(slice))
        }
        3 => {
            if arg > (b.len() - *pos) as u64 {
                return Err(CsilCborError(
                    "csil cbor: truncated text string".to_string(),
                ));
            }
            let n = arg as usize;
            let s = std::str::from_utf8(&b[*pos..*pos + n])
                .map_err(|e| CsilCborError(format!("csil cbor: invalid utf-8: {e}")))?
                .to_string();
            *pos += n;
            Ok(CsilCborValue::Text(s))
        }
        4 => {
            if arg > (b.len() - *pos) as u64 {
                return Err(CsilCborError(
                    "csil cbor: array length exceeds remaining input".to_string(),
                ));
            }
            let n = arg as usize;
            let mut items = Vec::with_capacity(n.min(CSIL_CBOR_PREALLOC_LIMIT));
            for _ in 0..n {
                items.push(cbor_dec(b, pos, depth + 1)?);
            }
            Ok(CsilCborValue::Array(items))
        }
        5 => {
            if arg > (b.len() - *pos) as u64 {
                return Err(CsilCborError(
                    "csil cbor: map length exceeds remaining input".to_string(),
                ));
            }
            let n = arg as usize;
            let mut entries = Vec::with_capacity(n.min(CSIL_CBOR_PREALLOC_LIMIT));
            for _ in 0..n {
                let k = cbor_dec(b, pos, depth + 1)?;
                let val = cbor_dec(b, pos, depth + 1)?;
                entries.push((k, val));
            }
            Ok(CsilCborValue::Map(entries))
        }
        6 => {
            let inner = cbor_dec(b, pos, depth + 1)?;
            Ok(CsilCborValue::Tag(arg, Box::new(inner)))
        }
        _ => Err(CsilCborError(format!(
            "csil cbor: unexpected major type {major}"
        ))),
    }
}

/// Map a typed slice to a CBOR array via the per-element encoder.
fn cbor_enc_array<E>(xs: &[E], f: impl Fn(&E) -> CsilCborValue) -> CsilCborValue {
    CsilCborValue::Array(xs.iter().map(f).collect())
}

/// Map a typed map to a CBOR map. Rust `HashMap` iteration is unordered, so the inner
/// map's entry order is not canonicalized; the record's own keys (laid down at
/// generation time) are what the cross-language wire contract pins.
fn cbor_enc_map<K, V>(
    m: &std::collections::HashMap<K, V>,
    kf: impl Fn(&K) -> CsilCborValue,
    vf: impl Fn(&V) -> CsilCborValue,
) -> CsilCborValue {
    CsilCborValue::Map(m.iter().map(|(k, v)| (kf(k), vf(v))).collect())
}

fn cbor_dec_array<E>(
    v: &CsilCborValue,
    f: impl Fn(&CsilCborValue) -> Result<E, CsilCborError>,
) -> Result<Vec<E>, CsilCborError> {
    cbor_as_array(v)?.iter().map(f).collect()
}

fn cbor_dec_map<K: std::cmp::Eq + std::hash::Hash, V>(
    v: &CsilCborValue,
    kf: impl Fn(&CsilCborValue) -> Result<K, CsilCborError>,
    vf: impl Fn(&CsilCborValue) -> Result<V, CsilCborError>,
) -> Result<std::collections::HashMap<K, V>, CsilCborError> {
    let entries = cbor_as_map(v)?;
    let mut out = std::collections::HashMap::with_capacity(entries.len());
    for (k, val) in entries {
        out.insert(kf(k)?, vf(val)?);
    }
    Ok(out)
}

fn cbor_map_get<'a>(v: &'a CsilCborValue, key: &str) -> Option<&'a CsilCborValue> {
    if let CsilCborValue::Map(entries) = v {
        for (k, val) in entries {
            if matches!(k, CsilCborValue::Text(name) if name == key) {
                return Some(val);
            }
        }
    }
    None
}

fn cbor_expect_value(v: &CsilCborValue, expected: &CsilCborValue) -> Result<(), CsilCborError> {
    if v == expected {
        Ok(())
    } else {
        Err(CsilCborError(format!(
            "csil cbor: expected literal {expected:?}, got {v:?}"
        )))
    }
}

fn cbor_require<'a>(v: &'a CsilCborValue, key: &str) -> Result<&'a CsilCborValue, CsilCborError> {
    cbor_map_get(v, key).ok_or_else(|| CsilCborError(format!("csil cbor: missing field {key:?}")))
}

fn cbor_as_i64(v: &CsilCborValue) -> Result<i64, CsilCborError> {
    match v {
        CsilCborValue::Uint(x) => i64::try_from(*x)
            .map_err(|_| CsilCborError("csil cbor: integer overflows i64".to_string())),
        CsilCborValue::Int(x) => Ok(*x),
        _ => Err(CsilCborError("csil cbor: expected integer".to_string())),
    }
}

fn cbor_as_u64(v: &CsilCborValue) -> Result<u64, CsilCborError> {
    match v {
        CsilCborValue::Uint(x) => Ok(*x),
        CsilCborValue::Int(x) if *x >= 0 => Ok(*x as u64),
        CsilCborValue::Int(_) => Err(CsilCborError(
            "csil cbor: negative integer where unsigned expected".to_string(),
        )),
        _ => Err(CsilCborError(
            "csil cbor: expected unsigned integer".to_string(),
        )),
    }
}

fn cbor_as_f64(v: &CsilCborValue) -> Result<f64, CsilCborError> {
    match v {
        CsilCborValue::Float(x) => Ok(*x),
        CsilCborValue::Uint(x) => Ok(*x as f64),
        CsilCborValue::Int(x) => Ok(*x as f64),
        _ => Err(CsilCborError("csil cbor: expected float".to_string())),
    }
}

fn cbor_as_bool(v: &CsilCborValue) -> Result<bool, CsilCborError> {
    match v {
        CsilCborValue::Bool(b) => Ok(*b),
        _ => Err(CsilCborError("csil cbor: expected bool".to_string())),
    }
}

fn cbor_as_text(v: &CsilCborValue) -> Result<String, CsilCborError> {
    match v {
        CsilCborValue::Text(s) => Ok(s.clone()),
        _ => Err(CsilCborError("csil cbor: expected text".to_string())),
    }
}

fn cbor_as_bytes(v: &CsilCborValue) -> Result<Vec<u8>, CsilCborError> {
    match v {
        CsilCborValue::Bytes(b) => Ok(b.clone()),
        _ => Err(CsilCborError("csil cbor: expected byte string".to_string())),
    }
}

fn cbor_as_array(v: &CsilCborValue) -> Result<&[CsilCborValue], CsilCborError> {
    match v {
        CsilCborValue::Array(a) => Ok(a),
        _ => Err(CsilCborError("csil cbor: expected array".to_string())),
    }
}

fn cbor_as_map(v: &CsilCborValue) -> Result<&[(CsilCborValue, CsilCborValue)], CsilCborError> {
    match v {
        CsilCborValue::Map(m) => Ok(m),
        _ => Err(CsilCborError("csil cbor: expected map".to_string())),
    }
}

/// Encode a UTC instant as CBOR tag 0 RFC3339 text in UTC, per the wire contract;
/// sub-second precision is preserved when present and the `Z` offset is forced.
fn csil_enc_timestamp(t: &chrono::DateTime<chrono::Utc>) -> CsilCborValue {
    let text = t.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
    CsilCborValue::Tag(0, Box::new(CsilCborValue::Text(text)))
}

/// Decode a CBOR tag 0 RFC3339 timestamp back to a UTC instant.
fn csil_as_timestamp(v: &CsilCborValue) -> Result<chrono::DateTime<chrono::Utc>, CsilCborError> {
    let CsilCborValue::Tag(0, inner) = v else {
        return Err(CsilCborError(
            "csil cbor: expected CBOR tag 0 timestamp".to_string(),
        ));
    };
    let CsilCborValue::Text(s) = inner.as_ref() else {
        return Err(CsilCborError(
            "csil cbor: timestamp content must be text".to_string(),
        ));
    };
    chrono::DateTime::parse_from_rfc3339(s)
        .map(|dt| dt.with_timezone(&chrono::Utc))
        .map_err(|e| CsilCborError(format!("csil cbor: invalid timestamp: {e}")))
}

/// Build the canonical CBOR value tree for a StreamPref.
fn csil_enc_stream_pref(csil_v: &StreamPref) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    if let Some(csil_inner) = &csil_v.prefer_original {
        csil_entries.push((cbor_text("prefer_original"), cbor_bool(*csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.transcode_codec {
        csil_entries.push((
            cbor_text("transcode_codec"),
            csil_enc_transcode_codec(csil_inner),
        ));
    }
    if let Some(csil_inner) = &csil_v.max_bitrate_kbps {
        csil_entries.push((cbor_text("max_bitrate_kbps"), cbor_uint(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a StreamPref from a decoded CBOR value tree.
fn csil_dec_stream_pref(csil_root: &CsilCborValue) -> Result<StreamPref, CsilCborError> {
    let max_bitrate_kbps = match cbor_map_get(csil_root, "max_bitrate_kbps") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let prefer_original = match cbor_map_get(csil_root, "prefer_original") {
        Some(csil_field) => {
            let csil_decode = cbor_as_bool;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let transcode_codec = match cbor_map_get(csil_root, "transcode_codec") {
        Some(csil_field) => {
            let csil_decode = csil_dec_transcode_codec;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(StreamPref {
        max_bitrate_kbps,
        prefer_original,
        transcode_codec,
    })
}

/// Encode a StreamPref to canonical CSIL CBOR bytes.
pub fn encode_stream_pref(csil_v: &StreamPref) -> Vec<u8> {
    cbor_encode(&csil_enc_stream_pref(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a StreamPref.
pub fn decode_stream_pref(csil_data: &[u8]) -> Result<StreamPref, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_stream_pref(&csil_root)
}

/// Build the canonical CBOR value tree for a Page.
fn csil_enc_page(csil_v: &Page) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    if let Some(csil_inner) = &csil_v.limit {
        csil_entries.push((cbor_text("limit"), cbor_uint(*csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.offset {
        csil_entries.push((cbor_text("offset"), cbor_uint(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a Page from a decoded CBOR value tree.
fn csil_dec_page(csil_root: &CsilCborValue) -> Result<Page, CsilCborError> {
    let offset = match cbor_map_get(csil_root, "offset") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let limit = match cbor_map_get(csil_root, "limit") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(Page { offset, limit })
}

/// Encode a Page to canonical CSIL CBOR bytes.
pub fn encode_page(csil_v: &Page) -> Vec<u8> {
    cbor_encode(&csil_enc_page(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a Page.
pub fn decode_page(csil_data: &[u8]) -> Result<Page, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_page(&csil_root)
}

/// Build the canonical CBOR value tree for a Ok.
fn csil_enc_ok(csil_v: &Ok) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("ok"), cbor_bool(csil_v.ok)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a Ok from a decoded CBOR value tree.
fn csil_dec_ok(csil_root: &CsilCborValue) -> Result<Ok, CsilCborError> {
    let ok = {
        let csil_field = cbor_require(csil_root, "ok")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    Ok(Ok { ok })
}

/// Encode a Ok to canonical CSIL CBOR bytes.
pub fn encode_ok(csil_v: &Ok) -> Vec<u8> {
    cbor_encode(&csil_enc_ok(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a Ok.
pub fn decode_ok(csil_data: &[u8]) -> Result<Ok, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_ok(&csil_root)
}

/// Build the canonical CBOR value tree for a ContentReport.
fn csil_enc_content_report(csil_v: &ContentReport) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(9);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((
        cbor_text("reason"),
        csil_enc_content_report_reason(&csil_v.reason),
    ));
    csil_entries.push((
        cbor_text("status"),
        csil_enc_content_report_status(&csil_v.status),
    ));
    if let Some(csil_inner) = &csil_v.details {
        csil_entries.push((cbor_text("details"), cbor_text(csil_inner)));
    }
    csil_entries.push((cbor_text("target_id"), cbor_text(&csil_v.target_id)));
    csil_entries.push((
        cbor_text("created_at"),
        csil_enc_timestamp(&csil_v.created_at),
    ));
    if let Some(csil_inner) = &csil_v.resolved_at {
        csil_entries.push((cbor_text("resolved_at"), csil_enc_timestamp(csil_inner)));
    }
    csil_entries.push((
        cbor_text("target_type"),
        csil_enc_content_report_target_type(&csil_v.target_type),
    ));
    csil_entries.push((
        cbor_text("reporter_account_id"),
        cbor_text(&csil_v.reporter_account_id),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ContentReport from a decoded CBOR value tree.
fn csil_dec_content_report(csil_root: &CsilCborValue) -> Result<ContentReport, CsilCborError> {
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let reporter_account_id = {
        let csil_field = cbor_require(csil_root, "reporter_account_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let target_type = {
        let csil_field = cbor_require(csil_root, "target_type")?;
        let csil_decode = csil_dec_content_report_target_type;
        csil_decode(csil_field)?
    };
    let target_id = {
        let csil_field = cbor_require(csil_root, "target_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let reason = {
        let csil_field = cbor_require(csil_root, "reason")?;
        let csil_decode = csil_dec_content_report_reason;
        csil_decode(csil_field)?
    };
    let details = match cbor_map_get(csil_root, "details") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let status = {
        let csil_field = cbor_require(csil_root, "status")?;
        let csil_decode = csil_dec_content_report_status;
        csil_decode(csil_field)?
    };
    let created_at = {
        let csil_field = cbor_require(csil_root, "created_at")?;
        let csil_decode = csil_as_timestamp;
        csil_decode(csil_field)?
    };
    let resolved_at = match cbor_map_get(csil_root, "resolved_at") {
        Some(csil_field) => {
            let csil_decode = csil_as_timestamp;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(ContentReport {
        id,
        reporter_account_id,
        target_type,
        target_id,
        reason,
        details,
        status,
        created_at,
        resolved_at,
    })
}

/// Encode a ContentReport to canonical CSIL CBOR bytes.
pub fn encode_content_report(csil_v: &ContentReport) -> Vec<u8> {
    cbor_encode(&csil_enc_content_report(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ContentReport.
pub fn decode_content_report(csil_data: &[u8]) -> Result<ContentReport, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_content_report(&csil_root)
}

/// Build the canonical CBOR value tree for a ServiceError.
fn csil_enc_service_error(csil_v: &ServiceError) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("code"), cbor_int(csil_v.code)));
    csil_entries.push((cbor_text("message"), cbor_text(&csil_v.message)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ServiceError from a decoded CBOR value tree.
fn csil_dec_service_error(csil_root: &CsilCborValue) -> Result<ServiceError, CsilCborError> {
    let code = {
        let csil_field = cbor_require(csil_root, "code")?;
        let csil_decode = cbor_as_i64;
        csil_decode(csil_field)?
    };
    let message = {
        let csil_field = cbor_require(csil_root, "message")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(ServiceError { code, message })
}

/// Encode a ServiceError to canonical CSIL CBOR bytes.
pub fn encode_service_error(csil_v: &ServiceError) -> Vec<u8> {
    cbor_encode(&csil_enc_service_error(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ServiceError.
pub fn decode_service_error(csil_data: &[u8]) -> Result<ServiceError, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_service_error(&csil_root)
}

/// Build the canonical CBOR value tree for a AuthRequest.
fn csil_enc_auth_request(csil_v: &AuthRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    if let Some(csil_inner) = &csil_v.bootstrap_token {
        csil_entries.push((cbor_text("bootstrap_token"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.linkkeys_assertion {
        csil_entries.push((cbor_text("linkkeys_assertion"), cbor_bytes(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.linkkeys_exchange_code {
        csil_entries.push((cbor_text("linkkeys_exchange_code"), cbor_text(csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a AuthRequest from a decoded CBOR value tree.
fn csil_dec_auth_request(csil_root: &CsilCborValue) -> Result<AuthRequest, CsilCborError> {
    let linkkeys_assertion = match cbor_map_get(csil_root, "linkkeys_assertion") {
        Some(csil_field) => {
            let csil_decode = cbor_as_bytes;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let linkkeys_exchange_code = match cbor_map_get(csil_root, "linkkeys_exchange_code") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let bootstrap_token = match cbor_map_get(csil_root, "bootstrap_token") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(AuthRequest {
        linkkeys_assertion,
        linkkeys_exchange_code,
        bootstrap_token,
    })
}

/// Encode a AuthRequest to canonical CSIL CBOR bytes.
pub fn encode_auth_request(csil_v: &AuthRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_auth_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a AuthRequest.
pub fn decode_auth_request(csil_data: &[u8]) -> Result<AuthRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_auth_request(&csil_root)
}

/// Build the canonical CBOR value tree for a SessionInfo.
fn csil_enc_session_info(csil_v: &SessionInfo) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(7);
    csil_entries.push((cbor_text("role"), csil_enc_role(&csil_v.role)));
    if let Some(csil_inner) = &csil_v.token {
        csil_entries.push((cbor_text("token"), cbor_text(csil_inner)));
    }
    csil_entries.push((cbor_text("handle"), cbor_text(&csil_v.handle)));
    csil_entries.push((cbor_text("can_admin"), cbor_bool(csil_v.can_admin)));
    csil_entries.push((cbor_text("account_id"), cbor_text(&csil_v.account_id)));
    if let Some(csil_inner) = &csil_v.display_name {
        csil_entries.push((cbor_text("display_name"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.can_edit_library {
        csil_entries.push((cbor_text("can_edit_library"), cbor_bool(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a SessionInfo from a decoded CBOR value tree.
fn csil_dec_session_info(csil_root: &CsilCborValue) -> Result<SessionInfo, CsilCborError> {
    let account_id = {
        let csil_field = cbor_require(csil_root, "account_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let handle = {
        let csil_field = cbor_require(csil_root, "handle")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let display_name = match cbor_map_get(csil_root, "display_name") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let role = {
        let csil_field = cbor_require(csil_root, "role")?;
        let csil_decode = csil_dec_role;
        csil_decode(csil_field)?
    };
    let can_admin = {
        let csil_field = cbor_require(csil_root, "can_admin")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    let can_edit_library = match cbor_map_get(csil_root, "can_edit_library") {
        Some(csil_field) => {
            let csil_decode = cbor_as_bool;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let token = match cbor_map_get(csil_root, "token") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(SessionInfo {
        account_id,
        handle,
        display_name,
        role,
        can_admin,
        can_edit_library,
        token,
    })
}

/// Encode a SessionInfo to canonical CSIL CBOR bytes.
pub fn encode_session_info(csil_v: &SessionInfo) -> Vec<u8> {
    cbor_encode(&csil_enc_session_info(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a SessionInfo.
pub fn decode_session_info(csil_data: &[u8]) -> Result<SessionInfo, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_session_info(&csil_root)
}

/// Build the canonical CBOR value tree for a DeleteAccountRequest.
fn csil_enc_delete_account_request(csil_v: &DeleteAccountRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((
        cbor_text("confirmation_handle"),
        cbor_text(&csil_v.confirmation_handle),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a DeleteAccountRequest from a decoded CBOR value tree.
fn csil_dec_delete_account_request(
    csil_root: &CsilCborValue,
) -> Result<DeleteAccountRequest, CsilCborError> {
    let confirmation_handle = {
        let csil_field = cbor_require(csil_root, "confirmation_handle")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(DeleteAccountRequest {
        confirmation_handle,
    })
}

/// Encode a DeleteAccountRequest to canonical CSIL CBOR bytes.
pub fn encode_delete_account_request(csil_v: &DeleteAccountRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_delete_account_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a DeleteAccountRequest.
pub fn decode_delete_account_request(
    csil_data: &[u8],
) -> Result<DeleteAccountRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_delete_account_request(&csil_root)
}

/// Build the canonical CBOR value tree for a Track.
fn csil_enc_track(csil_v: &Track) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(17);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((cbor_text("codec"), csil_enc_codec(&csil_v.codec)));
    csil_entries.push((cbor_text("title"), cbor_text(&csil_v.title)));
    if let Some(csil_inner) = &csil_v.disc_no {
        csil_entries.push((cbor_text("disc_no"), cbor_uint(*csil_inner)));
    }
    csil_entries.push((cbor_text("library"), csil_enc_library(&csil_v.library)));
    if let Some(csil_inner) = &csil_v.album_id {
        csil_entries.push((cbor_text("album_id"), cbor_text(csil_inner)));
    }
    csil_entries.push((cbor_text("channels"), cbor_uint(csil_v.channels)));
    if let Some(csil_inner) = &csil_v.track_no {
        csil_entries.push((cbor_text("track_no"), cbor_uint(*csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.artist_id {
        csil_entries.push((cbor_text("artist_id"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.bit_depth {
        csil_entries.push((cbor_text("bit_depth"), cbor_uint(*csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.album_title {
        csil_entries.push((cbor_text("album_title"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.artist_name {
        csil_entries.push((cbor_text("artist_name"), cbor_text(csil_inner)));
    }
    csil_entries.push((cbor_text("duration_ms"), cbor_uint(csil_v.duration_ms)));
    csil_entries.push((cbor_text("sample_rate"), cbor_uint(csil_v.sample_rate)));
    if let Some(csil_inner) = &csil_v.bitrate_kbps {
        csil_entries.push((cbor_text("bitrate_kbps"), cbor_uint(*csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.content_hash {
        csil_entries.push((cbor_text("content_hash"), cbor_text(csil_inner)));
    }
    csil_entries.push((
        cbor_text("root_relative_path"),
        cbor_text(&csil_v.root_relative_path),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a Track from a decoded CBOR value tree.
fn csil_dec_track(csil_root: &CsilCborValue) -> Result<Track, CsilCborError> {
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let library = {
        let csil_field = cbor_require(csil_root, "library")?;
        let csil_decode = csil_dec_library;
        csil_decode(csil_field)?
    };
    let title = {
        let csil_field = cbor_require(csil_root, "title")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let artist_id = match cbor_map_get(csil_root, "artist_id") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let artist_name = match cbor_map_get(csil_root, "artist_name") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let album_id = match cbor_map_get(csil_root, "album_id") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let album_title = match cbor_map_get(csil_root, "album_title") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let track_no = match cbor_map_get(csil_root, "track_no") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let disc_no = match cbor_map_get(csil_root, "disc_no") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let duration_ms = {
        let csil_field = cbor_require(csil_root, "duration_ms")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let codec = {
        let csil_field = cbor_require(csil_root, "codec")?;
        let csil_decode = csil_dec_codec;
        csil_decode(csil_field)?
    };
    let bitrate_kbps = match cbor_map_get(csil_root, "bitrate_kbps") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let sample_rate = {
        let csil_field = cbor_require(csil_root, "sample_rate")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let channels = {
        let csil_field = cbor_require(csil_root, "channels")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let bit_depth = match cbor_map_get(csil_root, "bit_depth") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let root_relative_path = {
        let csil_field = cbor_require(csil_root, "root_relative_path")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let content_hash = match cbor_map_get(csil_root, "content_hash") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(Track {
        id,
        library,
        title,
        artist_id,
        artist_name,
        album_id,
        album_title,
        track_no,
        disc_no,
        duration_ms,
        codec,
        bitrate_kbps,
        sample_rate,
        channels,
        bit_depth,
        root_relative_path,
        content_hash,
    })
}

/// Encode a Track to canonical CSIL CBOR bytes.
pub fn encode_track(csil_v: &Track) -> Vec<u8> {
    cbor_encode(&csil_enc_track(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a Track.
pub fn decode_track(csil_data: &[u8]) -> Result<Track, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_track(&csil_root)
}

/// Build the canonical CBOR value tree for a Album.
fn csil_enc_album(csil_v: &Album) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(7);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    if let Some(csil_inner) = &csil_v.year {
        csil_entries.push((cbor_text("year"), cbor_uint(*csil_inner)));
    }
    csil_entries.push((cbor_text("title"), cbor_text(&csil_v.title)));
    if let Some(csil_inner) = &csil_v.artist_id {
        csil_entries.push((cbor_text("artist_id"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.artist_name {
        csil_entries.push((cbor_text("artist_name"), cbor_text(csil_inner)));
    }
    csil_entries.push((cbor_text("track_count"), cbor_uint(csil_v.track_count)));
    csil_entries.push((cbor_text("has_cover_art"), cbor_bool(csil_v.has_cover_art)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a Album from a decoded CBOR value tree.
fn csil_dec_album(csil_root: &CsilCborValue) -> Result<Album, CsilCborError> {
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let title = {
        let csil_field = cbor_require(csil_root, "title")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let artist_id = match cbor_map_get(csil_root, "artist_id") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let artist_name = match cbor_map_get(csil_root, "artist_name") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let year = match cbor_map_get(csil_root, "year") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let has_cover_art = {
        let csil_field = cbor_require(csil_root, "has_cover_art")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    let track_count = {
        let csil_field = cbor_require(csil_root, "track_count")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(Album {
        id,
        title,
        artist_id,
        artist_name,
        year,
        has_cover_art,
        track_count,
    })
}

/// Encode a Album to canonical CSIL CBOR bytes.
pub fn encode_album(csil_v: &Album) -> Vec<u8> {
    cbor_encode(&csil_enc_album(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a Album.
pub fn decode_album(csil_data: &[u8]) -> Result<Album, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_album(&csil_root)
}

/// Build the canonical CBOR value tree for a Artist.
fn csil_enc_artist(csil_v: &Artist) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((cbor_text("name"), cbor_text(&csil_v.name)));
    csil_entries.push((cbor_text("album_count"), cbor_uint(csil_v.album_count)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a Artist from a decoded CBOR value tree.
fn csil_dec_artist(csil_root: &CsilCborValue) -> Result<Artist, CsilCborError> {
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let name = {
        let csil_field = cbor_require(csil_root, "name")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let album_count = {
        let csil_field = cbor_require(csil_root, "album_count")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(Artist {
        id,
        name,
        album_count,
    })
}

/// Encode a Artist to canonical CSIL CBOR bytes.
pub fn encode_artist(csil_v: &Artist) -> Vec<u8> {
    cbor_encode(&csil_enc_artist(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a Artist.
pub fn decode_artist(csil_data: &[u8]) -> Result<Artist, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_artist(&csil_root)
}

/// Build the canonical CBOR value tree for a Playlist.
fn csil_enc_playlist(csil_v: &Playlist) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(5);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((cbor_text("name"), cbor_text(&csil_v.name)));
    if let Some(csil_inner) = &csil_v.owner {
        csil_entries.push((cbor_text("owner"), cbor_text(csil_inner)));
    }
    csil_entries.push((cbor_text("entry_count"), cbor_uint(csil_v.entry_count)));
    csil_entries.push((
        cbor_text("root_relative_path"),
        cbor_text(&csil_v.root_relative_path),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a Playlist from a decoded CBOR value tree.
fn csil_dec_playlist(csil_root: &CsilCborValue) -> Result<Playlist, CsilCborError> {
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let name = {
        let csil_field = cbor_require(csil_root, "name")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let owner = match cbor_map_get(csil_root, "owner") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let entry_count = {
        let csil_field = cbor_require(csil_root, "entry_count")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let root_relative_path = {
        let csil_field = cbor_require(csil_root, "root_relative_path")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(Playlist {
        id,
        name,
        owner,
        entry_count,
        root_relative_path,
    })
}

/// Encode a Playlist to canonical CSIL CBOR bytes.
pub fn encode_playlist(csil_v: &Playlist) -> Vec<u8> {
    cbor_encode(&csil_enc_playlist(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a Playlist.
pub fn decode_playlist(csil_data: &[u8]) -> Result<Playlist, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_playlist(&csil_root)
}

/// Build the canonical CBOR value tree for a BrowseRequest.
fn csil_enc_browse_request(csil_v: &BrowseRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    if let Some(csil_inner) = &csil_v.limit {
        csil_entries.push((cbor_text("limit"), cbor_uint(*csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.offset {
        csil_entries.push((cbor_text("offset"), cbor_uint(*csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.library {
        csil_entries.push((cbor_text("library"), csil_enc_library(csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a BrowseRequest from a decoded CBOR value tree.
fn csil_dec_browse_request(csil_root: &CsilCborValue) -> Result<BrowseRequest, CsilCborError> {
    let library = match cbor_map_get(csil_root, "library") {
        Some(csil_field) => {
            let csil_decode = csil_dec_library;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let offset = match cbor_map_get(csil_root, "offset") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let limit = match cbor_map_get(csil_root, "limit") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(BrowseRequest {
        library,
        offset,
        limit,
    })
}

/// Encode a BrowseRequest to canonical CSIL CBOR bytes.
pub fn encode_browse_request(csil_v: &BrowseRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_browse_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a BrowseRequest.
pub fn decode_browse_request(csil_data: &[u8]) -> Result<BrowseRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_browse_request(&csil_root)
}

/// Build the canonical CBOR value tree for a LibraryInfo.
fn csil_enc_library_info(csil_v: &LibraryInfo) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("kind"), csil_enc_library(&csil_v.kind)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a LibraryInfo from a decoded CBOR value tree.
fn csil_dec_library_info(csil_root: &CsilCborValue) -> Result<LibraryInfo, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = csil_dec_library;
        csil_decode(csil_field)?
    };
    Ok(LibraryInfo { kind })
}

/// Encode a LibraryInfo to canonical CSIL CBOR bytes.
pub fn encode_library_info(csil_v: &LibraryInfo) -> Vec<u8> {
    cbor_encode(&csil_enc_library_info(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a LibraryInfo.
pub fn decode_library_info(csil_data: &[u8]) -> Result<LibraryInfo, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_library_info(&csil_root)
}

/// Build the canonical CBOR value tree for a LibrariesResponse.
fn csil_enc_libraries_response(csil_v: &LibrariesResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((
        cbor_text("libraries"),
        cbor_enc_array(&csil_v.libraries, csil_enc_library_info),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a LibrariesResponse from a decoded CBOR value tree.
fn csil_dec_libraries_response(
    csil_root: &CsilCborValue,
) -> Result<LibrariesResponse, CsilCborError> {
    let libraries = {
        let csil_field = cbor_require(csil_root, "libraries")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_library_info);
        csil_decode(csil_field)?
    };
    Ok(LibrariesResponse { libraries })
}

/// Encode a LibrariesResponse to canonical CSIL CBOR bytes.
pub fn encode_libraries_response(csil_v: &LibrariesResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_libraries_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a LibrariesResponse.
pub fn decode_libraries_response(csil_data: &[u8]) -> Result<LibrariesResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_libraries_response(&csil_root)
}

/// Build the canonical CBOR value tree for a AlbumsResponse.
fn csil_enc_albums_response(csil_v: &AlbumsResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("total"), cbor_uint(csil_v.total)));
    csil_entries.push((
        cbor_text("albums"),
        cbor_enc_array(&csil_v.albums, csil_enc_album),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a AlbumsResponse from a decoded CBOR value tree.
fn csil_dec_albums_response(csil_root: &CsilCborValue) -> Result<AlbumsResponse, CsilCborError> {
    let albums = {
        let csil_field = cbor_require(csil_root, "albums")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_album);
        csil_decode(csil_field)?
    };
    let total = {
        let csil_field = cbor_require(csil_root, "total")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(AlbumsResponse { albums, total })
}

/// Encode a AlbumsResponse to canonical CSIL CBOR bytes.
pub fn encode_albums_response(csil_v: &AlbumsResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_albums_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a AlbumsResponse.
pub fn decode_albums_response(csil_data: &[u8]) -> Result<AlbumsResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_albums_response(&csil_root)
}

/// Build the canonical CBOR value tree for a ArtistsResponse.
fn csil_enc_artists_response(csil_v: &ArtistsResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("total"), cbor_uint(csil_v.total)));
    csil_entries.push((
        cbor_text("artists"),
        cbor_enc_array(&csil_v.artists, csil_enc_artist),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ArtistsResponse from a decoded CBOR value tree.
fn csil_dec_artists_response(csil_root: &CsilCborValue) -> Result<ArtistsResponse, CsilCborError> {
    let artists = {
        let csil_field = cbor_require(csil_root, "artists")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_artist);
        csil_decode(csil_field)?
    };
    let total = {
        let csil_field = cbor_require(csil_root, "total")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(ArtistsResponse { artists, total })
}

/// Encode a ArtistsResponse to canonical CSIL CBOR bytes.
pub fn encode_artists_response(csil_v: &ArtistsResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_artists_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ArtistsResponse.
pub fn decode_artists_response(csil_data: &[u8]) -> Result<ArtistsResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_artists_response(&csil_root)
}

/// Build the canonical CBOR value tree for a MusicFolder.
fn csil_enc_music_folder(csil_v: &MusicFolder) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("path"), cbor_text(&csil_v.path)));
    csil_entries.push((
        cbor_text("release_heading"),
        cbor_bool(csil_v.release_heading),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a MusicFolder from a decoded CBOR value tree.
fn csil_dec_music_folder(csil_root: &CsilCborValue) -> Result<MusicFolder, CsilCborError> {
    let path = {
        let csil_field = cbor_require(csil_root, "path")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let release_heading = {
        let csil_field = cbor_require(csil_root, "release_heading")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    Ok(MusicFolder {
        path,
        release_heading,
    })
}

/// Encode a MusicFolder to canonical CSIL CBOR bytes.
pub fn encode_music_folder(csil_v: &MusicFolder) -> Vec<u8> {
    cbor_encode(&csil_enc_music_folder(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a MusicFolder.
pub fn decode_music_folder(csil_data: &[u8]) -> Result<MusicFolder, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_music_folder(&csil_root)
}

/// Build the canonical CBOR value tree for a MusicFolders.
fn csil_enc_music_folders(csil_v: &MusicFolders) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((
        cbor_text("folders"),
        cbor_enc_array(&csil_v.folders, csil_enc_music_folder),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a MusicFolders from a decoded CBOR value tree.
fn csil_dec_music_folders(csil_root: &CsilCborValue) -> Result<MusicFolders, CsilCborError> {
    let folders = {
        let csil_field = cbor_require(csil_root, "folders")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_music_folder);
        csil_decode(csil_field)?
    };
    Ok(MusicFolders { folders })
}

/// Encode a MusicFolders to canonical CSIL CBOR bytes.
pub fn encode_music_folders(csil_v: &MusicFolders) -> Vec<u8> {
    cbor_encode(&csil_enc_music_folders(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a MusicFolders.
pub fn decode_music_folders(csil_data: &[u8]) -> Result<MusicFolders, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_music_folders(&csil_root)
}

/// Build the canonical CBOR value tree for a MusicFolderDetail.
fn csil_enc_music_folder_detail(csil_v: &MusicFolderDetail) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((
        cbor_text("albums"),
        cbor_enc_array(&csil_v.albums, csil_enc_album),
    ));
    csil_entries.push((
        cbor_text("tracks"),
        cbor_enc_array(&csil_v.tracks, csil_enc_track),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a MusicFolderDetail from a decoded CBOR value tree.
fn csil_dec_music_folder_detail(
    csil_root: &CsilCborValue,
) -> Result<MusicFolderDetail, CsilCborError> {
    let albums = {
        let csil_field = cbor_require(csil_root, "albums")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_album);
        csil_decode(csil_field)?
    };
    let tracks = {
        let csil_field = cbor_require(csil_root, "tracks")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_track);
        csil_decode(csil_field)?
    };
    Ok(MusicFolderDetail { albums, tracks })
}

/// Encode a MusicFolderDetail to canonical CSIL CBOR bytes.
pub fn encode_music_folder_detail(csil_v: &MusicFolderDetail) -> Vec<u8> {
    cbor_encode(&csil_enc_music_folder_detail(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a MusicFolderDetail.
pub fn decode_music_folder_detail(csil_data: &[u8]) -> Result<MusicFolderDetail, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_music_folder_detail(&csil_root)
}

/// Build the canonical CBOR value tree for a AlbumRequest.
fn csil_enc_album_request(csil_v: &AlbumRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("album_id"), cbor_text(&csil_v.album_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a AlbumRequest from a decoded CBOR value tree.
fn csil_dec_album_request(csil_root: &CsilCborValue) -> Result<AlbumRequest, CsilCborError> {
    let album_id = {
        let csil_field = cbor_require(csil_root, "album_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(AlbumRequest { album_id })
}

/// Encode a AlbumRequest to canonical CSIL CBOR bytes.
pub fn encode_album_request(csil_v: &AlbumRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_album_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a AlbumRequest.
pub fn decode_album_request(csil_data: &[u8]) -> Result<AlbumRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_album_request(&csil_root)
}

/// Build the canonical CBOR value tree for a AlbumDetail.
fn csil_enc_album_detail(csil_v: &AlbumDetail) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("album"), csil_enc_album(&csil_v.album)));
    csil_entries.push((
        cbor_text("tracks"),
        cbor_enc_array(&csil_v.tracks, csil_enc_track),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a AlbumDetail from a decoded CBOR value tree.
fn csil_dec_album_detail(csil_root: &CsilCborValue) -> Result<AlbumDetail, CsilCborError> {
    let album = {
        let csil_field = cbor_require(csil_root, "album")?;
        let csil_decode = csil_dec_album;
        csil_decode(csil_field)?
    };
    let tracks = {
        let csil_field = cbor_require(csil_root, "tracks")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_track);
        csil_decode(csil_field)?
    };
    Ok(AlbumDetail { album, tracks })
}

/// Encode a AlbumDetail to canonical CSIL CBOR bytes.
pub fn encode_album_detail(csil_v: &AlbumDetail) -> Vec<u8> {
    cbor_encode(&csil_enc_album_detail(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a AlbumDetail.
pub fn decode_album_detail(csil_data: &[u8]) -> Result<AlbumDetail, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_album_detail(&csil_root)
}

/// Build the canonical CBOR value tree for a ArtistRequest.
fn csil_enc_artist_request(csil_v: &ArtistRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    if let Some(csil_inner) = &csil_v.library {
        csil_entries.push((cbor_text("library"), csil_enc_library(csil_inner)));
    }
    csil_entries.push((cbor_text("artist_id"), cbor_text(&csil_v.artist_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ArtistRequest from a decoded CBOR value tree.
fn csil_dec_artist_request(csil_root: &CsilCborValue) -> Result<ArtistRequest, CsilCborError> {
    let artist_id = {
        let csil_field = cbor_require(csil_root, "artist_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let library = match cbor_map_get(csil_root, "library") {
        Some(csil_field) => {
            let csil_decode = csil_dec_library;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(ArtistRequest { artist_id, library })
}

/// Encode a ArtistRequest to canonical CSIL CBOR bytes.
pub fn encode_artist_request(csil_v: &ArtistRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_artist_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ArtistRequest.
pub fn decode_artist_request(csil_data: &[u8]) -> Result<ArtistRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_artist_request(&csil_root)
}

/// Build the canonical CBOR value tree for a ArtistDetail.
fn csil_enc_artist_detail(csil_v: &ArtistDetail) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((
        cbor_text("albums"),
        cbor_enc_array(&csil_v.albums, csil_enc_album),
    ));
    csil_entries.push((cbor_text("artist"), csil_enc_artist(&csil_v.artist)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ArtistDetail from a decoded CBOR value tree.
fn csil_dec_artist_detail(csil_root: &CsilCborValue) -> Result<ArtistDetail, CsilCborError> {
    let artist = {
        let csil_field = cbor_require(csil_root, "artist")?;
        let csil_decode = csil_dec_artist;
        csil_decode(csil_field)?
    };
    let albums = {
        let csil_field = cbor_require(csil_root, "albums")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_album);
        csil_decode(csil_field)?
    };
    Ok(ArtistDetail { artist, albums })
}

/// Encode a ArtistDetail to canonical CSIL CBOR bytes.
pub fn encode_artist_detail(csil_v: &ArtistDetail) -> Vec<u8> {
    cbor_encode(&csil_enc_artist_detail(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ArtistDetail.
pub fn decode_artist_detail(csil_data: &[u8]) -> Result<ArtistDetail, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_artist_detail(&csil_root)
}

/// Build the canonical CBOR value tree for a SearchRequest.
fn csil_enc_search_request(csil_v: &SearchRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    if let Some(csil_inner) = &csil_v.limit {
        csil_entries.push((cbor_text("limit"), cbor_uint(*csil_inner)));
    }
    csil_entries.push((cbor_text("query"), cbor_text(&csil_v.query)));
    if let Some(csil_inner) = &csil_v.library {
        csil_entries.push((cbor_text("library"), csil_enc_library(csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a SearchRequest from a decoded CBOR value tree.
fn csil_dec_search_request(csil_root: &CsilCborValue) -> Result<SearchRequest, CsilCborError> {
    let query = {
        let csil_field = cbor_require(csil_root, "query")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let library = match cbor_map_get(csil_root, "library") {
        Some(csil_field) => {
            let csil_decode = csil_dec_library;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let limit = match cbor_map_get(csil_root, "limit") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(SearchRequest {
        query,
        library,
        limit,
    })
}

/// Encode a SearchRequest to canonical CSIL CBOR bytes.
pub fn encode_search_request(csil_v: &SearchRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_search_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a SearchRequest.
pub fn decode_search_request(csil_data: &[u8]) -> Result<SearchRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_search_request(&csil_root)
}

/// Build the canonical CBOR value tree for a SearchResponse.
fn csil_enc_search_response(csil_v: &SearchResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((
        cbor_text("albums"),
        cbor_enc_array(&csil_v.albums, csil_enc_album),
    ));
    csil_entries.push((
        cbor_text("tracks"),
        cbor_enc_array(&csil_v.tracks, csil_enc_track),
    ));
    csil_entries.push((
        cbor_text("artists"),
        cbor_enc_array(&csil_v.artists, csil_enc_artist),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a SearchResponse from a decoded CBOR value tree.
fn csil_dec_search_response(csil_root: &CsilCborValue) -> Result<SearchResponse, CsilCborError> {
    let artists = {
        let csil_field = cbor_require(csil_root, "artists")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_artist);
        csil_decode(csil_field)?
    };
    let albums = {
        let csil_field = cbor_require(csil_root, "albums")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_album);
        csil_decode(csil_field)?
    };
    let tracks = {
        let csil_field = cbor_require(csil_root, "tracks")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_track);
        csil_decode(csil_field)?
    };
    Ok(SearchResponse {
        artists,
        albums,
        tracks,
    })
}

/// Encode a SearchResponse to canonical CSIL CBOR bytes.
pub fn encode_search_response(csil_v: &SearchResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_search_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a SearchResponse.
pub fn decode_search_response(csil_data: &[u8]) -> Result<SearchResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_search_response(&csil_root)
}

/// Build the canonical CBOR value tree for a TransferChunk.
fn csil_enc_transfer_chunk(csil_v: &TransferChunk) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((cbor_text("size"), cbor_uint(csil_v.size)));
    csil_entries.push((cbor_text("index"), cbor_uint(csil_v.index)));
    csil_entries.push((cbor_text("offset"), cbor_uint(csil_v.offset)));
    csil_entries.push((cbor_text("sha256"), cbor_text(&csil_v.sha256)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a TransferChunk from a decoded CBOR value tree.
fn csil_dec_transfer_chunk(csil_root: &CsilCborValue) -> Result<TransferChunk, CsilCborError> {
    let index = {
        let csil_field = cbor_require(csil_root, "index")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let offset = {
        let csil_field = cbor_require(csil_root, "offset")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let size = {
        let csil_field = cbor_require(csil_root, "size")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let sha256 = {
        let csil_field = cbor_require(csil_root, "sha256")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(TransferChunk {
        index,
        offset,
        size,
        sha256,
    })
}

/// Encode a TransferChunk to canonical CSIL CBOR bytes.
pub fn encode_transfer_chunk(csil_v: &TransferChunk) -> Vec<u8> {
    cbor_encode(&csil_enc_transfer_chunk(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a TransferChunk.
pub fn decode_transfer_chunk(csil_data: &[u8]) -> Result<TransferChunk, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_transfer_chunk(&csil_root)
}

/// Build the canonical CBOR value tree for a TransferFile.
fn csil_enc_transfer_file(csil_v: &TransferFile) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(5);
    csil_entries.push((
        cbor_text("chunks"),
        cbor_enc_array(&csil_v.chunks, csil_enc_transfer_chunk),
    ));
    csil_entries.push((cbor_text("sha256"), cbor_text(&csil_v.sha256)));
    csil_entries.push((cbor_text("size_bytes"), cbor_uint(csil_v.size_bytes)));
    csil_entries.push((cbor_text("content_type"), cbor_text(&csil_v.content_type)));
    csil_entries.push((
        cbor_text("root_relative_path"),
        cbor_text(&csil_v.root_relative_path),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a TransferFile from a decoded CBOR value tree.
fn csil_dec_transfer_file(csil_root: &CsilCborValue) -> Result<TransferFile, CsilCborError> {
    let root_relative_path = {
        let csil_field = cbor_require(csil_root, "root_relative_path")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let content_type = {
        let csil_field = cbor_require(csil_root, "content_type")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let size_bytes = {
        let csil_field = cbor_require(csil_root, "size_bytes")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let sha256 = {
        let csil_field = cbor_require(csil_root, "sha256")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let chunks = {
        let csil_field = cbor_require(csil_root, "chunks")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_transfer_chunk);
        csil_decode(csil_field)?
    };
    Ok(TransferFile {
        root_relative_path,
        content_type,
        size_bytes,
        sha256,
        chunks,
    })
}

/// Encode a TransferFile to canonical CSIL CBOR bytes.
pub fn encode_transfer_file(csil_v: &TransferFile) -> Vec<u8> {
    cbor_encode(&csil_enc_transfer_file(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a TransferFile.
pub fn decode_transfer_file(csil_data: &[u8]) -> Result<TransferFile, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_transfer_file(&csil_root)
}

/// Build the canonical CBOR value tree for a ExportManifestRequest.
fn csil_enc_export_manifest_request(csil_v: &ExportManifestRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("track_id"), cbor_text(&csil_v.track_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ExportManifestRequest from a decoded CBOR value tree.
fn csil_dec_export_manifest_request(
    csil_root: &CsilCborValue,
) -> Result<ExportManifestRequest, CsilCborError> {
    let track_id = {
        let csil_field = cbor_require(csil_root, "track_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(ExportManifestRequest { track_id })
}

/// Encode a ExportManifestRequest to canonical CSIL CBOR bytes.
pub fn encode_export_manifest_request(csil_v: &ExportManifestRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_export_manifest_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ExportManifestRequest.
pub fn decode_export_manifest_request(
    csil_data: &[u8],
) -> Result<ExportManifestRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_export_manifest_request(&csil_root)
}

/// Build the canonical CBOR value tree for a ExportManifest.
fn csil_enc_export_manifest(csil_v: &ExportManifest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((
        cbor_text("files"),
        cbor_enc_array(&csil_v.files, csil_enc_transfer_file),
    ));
    csil_entries.push((cbor_text("track"), csil_enc_track(&csil_v.track)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ExportManifest from a decoded CBOR value tree.
fn csil_dec_export_manifest(csil_root: &CsilCborValue) -> Result<ExportManifest, CsilCborError> {
    let track = {
        let csil_field = cbor_require(csil_root, "track")?;
        let csil_decode = csil_dec_track;
        csil_decode(csil_field)?
    };
    let files = {
        let csil_field = cbor_require(csil_root, "files")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_transfer_file);
        csil_decode(csil_field)?
    };
    Ok(ExportManifest { track, files })
}

/// Encode a ExportManifest to canonical CSIL CBOR bytes.
pub fn encode_export_manifest(csil_v: &ExportManifest) -> Vec<u8> {
    cbor_encode(&csil_enc_export_manifest(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ExportManifest.
pub fn decode_export_manifest(csil_data: &[u8]) -> Result<ExportManifest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_export_manifest(&csil_root)
}

/// Build the canonical CBOR value tree for a ExportChunkRequest.
fn csil_enc_export_chunk_request(csil_v: &ExportChunkRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("track_id"), cbor_text(&csil_v.track_id)));
    csil_entries.push((cbor_text("chunk_index"), cbor_uint(csil_v.chunk_index)));
    csil_entries.push((
        cbor_text("root_relative_path"),
        cbor_text(&csil_v.root_relative_path),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ExportChunkRequest from a decoded CBOR value tree.
fn csil_dec_export_chunk_request(
    csil_root: &CsilCborValue,
) -> Result<ExportChunkRequest, CsilCborError> {
    let track_id = {
        let csil_field = cbor_require(csil_root, "track_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let root_relative_path = {
        let csil_field = cbor_require(csil_root, "root_relative_path")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let chunk_index = {
        let csil_field = cbor_require(csil_root, "chunk_index")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(ExportChunkRequest {
        track_id,
        root_relative_path,
        chunk_index,
    })
}

/// Encode a ExportChunkRequest to canonical CSIL CBOR bytes.
pub fn encode_export_chunk_request(csil_v: &ExportChunkRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_export_chunk_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ExportChunkRequest.
pub fn decode_export_chunk_request(csil_data: &[u8]) -> Result<ExportChunkRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_export_chunk_request(&csil_root)
}

/// Build the canonical CBOR value tree for a ExportChunk.
fn csil_enc_export_chunk(csil_v: &ExportChunk) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("data"), cbor_bytes(&csil_v.data)));
    csil_entries.push((cbor_text("chunk_index"), cbor_uint(csil_v.chunk_index)));
    csil_entries.push((
        cbor_text("root_relative_path"),
        cbor_text(&csil_v.root_relative_path),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ExportChunk from a decoded CBOR value tree.
fn csil_dec_export_chunk(csil_root: &CsilCborValue) -> Result<ExportChunk, CsilCborError> {
    let root_relative_path = {
        let csil_field = cbor_require(csil_root, "root_relative_path")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let chunk_index = {
        let csil_field = cbor_require(csil_root, "chunk_index")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let data = {
        let csil_field = cbor_require(csil_root, "data")?;
        let csil_decode = cbor_as_bytes;
        csil_decode(csil_field)?
    };
    Ok(ExportChunk {
        root_relative_path,
        chunk_index,
        data,
    })
}

/// Encode a ExportChunk to canonical CSIL CBOR bytes.
pub fn encode_export_chunk(csil_v: &ExportChunk) -> Vec<u8> {
    cbor_encode(&csil_enc_export_chunk(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ExportChunk.
pub fn decode_export_chunk(csil_data: &[u8]) -> Result<ExportChunk, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_export_chunk(&csil_root)
}

/// Build the canonical CBOR value tree for a AudiobookProgress.
fn csil_enc_audiobook_progress(csil_v: &AudiobookProgress) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((cbor_text("track_id"), cbor_text(&csil_v.track_id)));
    csil_entries.push((cbor_text("completed"), cbor_bool(csil_v.completed)));
    csil_entries.push((
        cbor_text("updated_at"),
        csil_enc_timestamp(&csil_v.updated_at),
    ));
    csil_entries.push((cbor_text("position_ms"), cbor_uint(csil_v.position_ms)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a AudiobookProgress from a decoded CBOR value tree.
fn csil_dec_audiobook_progress(
    csil_root: &CsilCborValue,
) -> Result<AudiobookProgress, CsilCborError> {
    let track_id = {
        let csil_field = cbor_require(csil_root, "track_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let position_ms = {
        let csil_field = cbor_require(csil_root, "position_ms")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let completed = {
        let csil_field = cbor_require(csil_root, "completed")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    let updated_at = {
        let csil_field = cbor_require(csil_root, "updated_at")?;
        let csil_decode = csil_as_timestamp;
        csil_decode(csil_field)?
    };
    Ok(AudiobookProgress {
        track_id,
        position_ms,
        completed,
        updated_at,
    })
}

/// Encode a AudiobookProgress to canonical CSIL CBOR bytes.
pub fn encode_audiobook_progress(csil_v: &AudiobookProgress) -> Vec<u8> {
    cbor_encode(&csil_enc_audiobook_progress(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a AudiobookProgress.
pub fn decode_audiobook_progress(csil_data: &[u8]) -> Result<AudiobookProgress, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_audiobook_progress(&csil_root)
}

/// Build the canonical CBOR value tree for a AudiobookProgressRequest.
fn csil_enc_audiobook_progress_request(csil_v: &AudiobookProgressRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((
        cbor_text("track_ids"),
        cbor_enc_array(&csil_v.track_ids, |csil_elem| cbor_text(csil_elem)),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a AudiobookProgressRequest from a decoded CBOR value tree.
fn csil_dec_audiobook_progress_request(
    csil_root: &CsilCborValue,
) -> Result<AudiobookProgressRequest, CsilCborError> {
    let track_ids = {
        let csil_field = cbor_require(csil_root, "track_ids")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_text);
        csil_decode(csil_field)?
    };
    Ok(AudiobookProgressRequest { track_ids })
}

/// Encode a AudiobookProgressRequest to canonical CSIL CBOR bytes.
pub fn encode_audiobook_progress_request(csil_v: &AudiobookProgressRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_audiobook_progress_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a AudiobookProgressRequest.
pub fn decode_audiobook_progress_request(
    csil_data: &[u8],
) -> Result<AudiobookProgressRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_audiobook_progress_request(&csil_root)
}

/// Build the canonical CBOR value tree for a AudiobookProgressResponse.
fn csil_enc_audiobook_progress_response(csil_v: &AudiobookProgressResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((
        cbor_text("progress"),
        cbor_enc_array(&csil_v.progress, csil_enc_audiobook_progress),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a AudiobookProgressResponse from a decoded CBOR value tree.
fn csil_dec_audiobook_progress_response(
    csil_root: &CsilCborValue,
) -> Result<AudiobookProgressResponse, CsilCborError> {
    let progress = {
        let csil_field = cbor_require(csil_root, "progress")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_audiobook_progress);
        csil_decode(csil_field)?
    };
    Ok(AudiobookProgressResponse { progress })
}

/// Encode a AudiobookProgressResponse to canonical CSIL CBOR bytes.
pub fn encode_audiobook_progress_response(csil_v: &AudiobookProgressResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_audiobook_progress_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a AudiobookProgressResponse.
pub fn decode_audiobook_progress_response(
    csil_data: &[u8],
) -> Result<AudiobookProgressResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_audiobook_progress_response(&csil_root)
}

/// Build the canonical CBOR value tree for a UpdateAudiobookProgressRequest.
fn csil_enc_update_audiobook_progress_request(
    csil_v: &UpdateAudiobookProgressRequest,
) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("track_id"), cbor_text(&csil_v.track_id)));
    csil_entries.push((cbor_text("completed"), cbor_bool(csil_v.completed)));
    csil_entries.push((cbor_text("position_ms"), cbor_uint(csil_v.position_ms)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a UpdateAudiobookProgressRequest from a decoded CBOR value tree.
fn csil_dec_update_audiobook_progress_request(
    csil_root: &CsilCborValue,
) -> Result<UpdateAudiobookProgressRequest, CsilCborError> {
    let track_id = {
        let csil_field = cbor_require(csil_root, "track_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let position_ms = {
        let csil_field = cbor_require(csil_root, "position_ms")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let completed = {
        let csil_field = cbor_require(csil_root, "completed")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    Ok(UpdateAudiobookProgressRequest {
        track_id,
        position_ms,
        completed,
    })
}

/// Encode a UpdateAudiobookProgressRequest to canonical CSIL CBOR bytes.
pub fn encode_update_audiobook_progress_request(
    csil_v: &UpdateAudiobookProgressRequest,
) -> Vec<u8> {
    cbor_encode(&csil_enc_update_audiobook_progress_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a UpdateAudiobookProgressRequest.
pub fn decode_update_audiobook_progress_request(
    csil_data: &[u8],
) -> Result<UpdateAudiobookProgressRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_update_audiobook_progress_request(&csil_root)
}

/// Build the canonical CBOR value tree for a PlaylistsResponse.
fn csil_enc_playlists_response(csil_v: &PlaylistsResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("total"), cbor_uint(csil_v.total)));
    csil_entries.push((
        cbor_text("playlists"),
        cbor_enc_array(&csil_v.playlists, csil_enc_playlist),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a PlaylistsResponse from a decoded CBOR value tree.
fn csil_dec_playlists_response(
    csil_root: &CsilCborValue,
) -> Result<PlaylistsResponse, CsilCborError> {
    let playlists = {
        let csil_field = cbor_require(csil_root, "playlists")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_playlist);
        csil_decode(csil_field)?
    };
    let total = {
        let csil_field = cbor_require(csil_root, "total")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(PlaylistsResponse { playlists, total })
}

/// Encode a PlaylistsResponse to canonical CSIL CBOR bytes.
pub fn encode_playlists_response(csil_v: &PlaylistsResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_playlists_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a PlaylistsResponse.
pub fn decode_playlists_response(csil_data: &[u8]) -> Result<PlaylistsResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_playlists_response(&csil_root)
}

/// Build the canonical CBOR value tree for a PlaylistRequest.
fn csil_enc_playlist_request(csil_v: &PlaylistRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("playlist_id"), cbor_text(&csil_v.playlist_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a PlaylistRequest from a decoded CBOR value tree.
fn csil_dec_playlist_request(csil_root: &CsilCborValue) -> Result<PlaylistRequest, CsilCborError> {
    let playlist_id = {
        let csil_field = cbor_require(csil_root, "playlist_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(PlaylistRequest { playlist_id })
}

/// Encode a PlaylistRequest to canonical CSIL CBOR bytes.
pub fn encode_playlist_request(csil_v: &PlaylistRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_playlist_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a PlaylistRequest.
pub fn decode_playlist_request(csil_data: &[u8]) -> Result<PlaylistRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_playlist_request(&csil_root)
}

/// Build the canonical CBOR value tree for a DeletePlaylistRequest.
fn csil_enc_delete_playlist_request(csil_v: &DeletePlaylistRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("playlist_id"), cbor_text(&csil_v.playlist_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a DeletePlaylistRequest from a decoded CBOR value tree.
fn csil_dec_delete_playlist_request(
    csil_root: &CsilCborValue,
) -> Result<DeletePlaylistRequest, CsilCborError> {
    let playlist_id = {
        let csil_field = cbor_require(csil_root, "playlist_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(DeletePlaylistRequest { playlist_id })
}

/// Encode a DeletePlaylistRequest to canonical CSIL CBOR bytes.
pub fn encode_delete_playlist_request(csil_v: &DeletePlaylistRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_delete_playlist_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a DeletePlaylistRequest.
pub fn decode_delete_playlist_request(
    csil_data: &[u8],
) -> Result<DeletePlaylistRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_delete_playlist_request(&csil_root)
}

/// Build the canonical CBOR value tree for a PlaylistDetail.
fn csil_enc_playlist_detail(csil_v: &PlaylistDetail) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((
        cbor_text("tracks"),
        cbor_enc_array(&csil_v.tracks, csil_enc_track),
    ));
    csil_entries.push((cbor_text("playlist"), csil_enc_playlist(&csil_v.playlist)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a PlaylistDetail from a decoded CBOR value tree.
fn csil_dec_playlist_detail(csil_root: &CsilCborValue) -> Result<PlaylistDetail, CsilCborError> {
    let playlist = {
        let csil_field = cbor_require(csil_root, "playlist")?;
        let csil_decode = csil_dec_playlist;
        csil_decode(csil_field)?
    };
    let tracks = {
        let csil_field = cbor_require(csil_root, "tracks")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_track);
        csil_decode(csil_field)?
    };
    Ok(PlaylistDetail { playlist, tracks })
}

/// Encode a PlaylistDetail to canonical CSIL CBOR bytes.
pub fn encode_playlist_detail(csil_v: &PlaylistDetail) -> Vec<u8> {
    cbor_encode(&csil_enc_playlist_detail(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a PlaylistDetail.
pub fn decode_playlist_detail(csil_data: &[u8]) -> Result<PlaylistDetail, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_playlist_detail(&csil_root)
}

/// Build the canonical CBOR value tree for a BlockAccountRequest.
fn csil_enc_block_account_request(csil_v: &BlockAccountRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("account_id"), cbor_text(&csil_v.account_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a BlockAccountRequest from a decoded CBOR value tree.
fn csil_dec_block_account_request(
    csil_root: &CsilCborValue,
) -> Result<BlockAccountRequest, CsilCborError> {
    let account_id = {
        let csil_field = cbor_require(csil_root, "account_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(BlockAccountRequest { account_id })
}

/// Encode a BlockAccountRequest to canonical CSIL CBOR bytes.
pub fn encode_block_account_request(csil_v: &BlockAccountRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_block_account_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a BlockAccountRequest.
pub fn decode_block_account_request(
    csil_data: &[u8],
) -> Result<BlockAccountRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_block_account_request(&csil_root)
}

/// Build the canonical CBOR value tree for a BlockedAccount.
fn csil_enc_blocked_account(csil_v: &BlockedAccount) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((cbor_text("handle"), cbor_text(&csil_v.handle)));
    csil_entries.push((cbor_text("account_id"), cbor_text(&csil_v.account_id)));
    csil_entries.push((
        cbor_text("blocked_at"),
        csil_enc_timestamp(&csil_v.blocked_at),
    ));
    if let Some(csil_inner) = &csil_v.display_name {
        csil_entries.push((cbor_text("display_name"), cbor_text(csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a BlockedAccount from a decoded CBOR value tree.
fn csil_dec_blocked_account(csil_root: &CsilCborValue) -> Result<BlockedAccount, CsilCborError> {
    let account_id = {
        let csil_field = cbor_require(csil_root, "account_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let handle = {
        let csil_field = cbor_require(csil_root, "handle")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let display_name = match cbor_map_get(csil_root, "display_name") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let blocked_at = {
        let csil_field = cbor_require(csil_root, "blocked_at")?;
        let csil_decode = csil_as_timestamp;
        csil_decode(csil_field)?
    };
    Ok(BlockedAccount {
        account_id,
        handle,
        display_name,
        blocked_at,
    })
}

/// Encode a BlockedAccount to canonical CSIL CBOR bytes.
pub fn encode_blocked_account(csil_v: &BlockedAccount) -> Vec<u8> {
    cbor_encode(&csil_enc_blocked_account(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a BlockedAccount.
pub fn decode_blocked_account(csil_data: &[u8]) -> Result<BlockedAccount, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_blocked_account(&csil_root)
}

/// Build the canonical CBOR value tree for a BlockedAccountsResponse.
fn csil_enc_blocked_accounts_response(csil_v: &BlockedAccountsResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("total"), cbor_uint(csil_v.total)));
    csil_entries.push((
        cbor_text("accounts"),
        cbor_enc_array(&csil_v.accounts, csil_enc_blocked_account),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a BlockedAccountsResponse from a decoded CBOR value tree.
fn csil_dec_blocked_accounts_response(
    csil_root: &CsilCborValue,
) -> Result<BlockedAccountsResponse, CsilCborError> {
    let accounts = {
        let csil_field = cbor_require(csil_root, "accounts")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_blocked_account);
        csil_decode(csil_field)?
    };
    let total = {
        let csil_field = cbor_require(csil_root, "total")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(BlockedAccountsResponse { accounts, total })
}

/// Encode a BlockedAccountsResponse to canonical CSIL CBOR bytes.
pub fn encode_blocked_accounts_response(csil_v: &BlockedAccountsResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_blocked_accounts_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a BlockedAccountsResponse.
pub fn decode_blocked_accounts_response(
    csil_data: &[u8],
) -> Result<BlockedAccountsResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_blocked_accounts_response(&csil_root)
}

/// Build the canonical CBOR value tree for a CoverArtRequest.
fn csil_enc_cover_art_request(csil_v: &CoverArtRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("album_id"), cbor_text(&csil_v.album_id)));
    if let Some(csil_inner) = &csil_v.max_size {
        csil_entries.push((cbor_text("max_size"), cbor_uint(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CoverArtRequest from a decoded CBOR value tree.
fn csil_dec_cover_art_request(csil_root: &CsilCborValue) -> Result<CoverArtRequest, CsilCborError> {
    let album_id = {
        let csil_field = cbor_require(csil_root, "album_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let max_size = match cbor_map_get(csil_root, "max_size") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(CoverArtRequest { album_id, max_size })
}

/// Encode a CoverArtRequest to canonical CSIL CBOR bytes.
pub fn encode_cover_art_request(csil_v: &CoverArtRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_cover_art_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CoverArtRequest.
pub fn decode_cover_art_request(csil_data: &[u8]) -> Result<CoverArtRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cover_art_request(&csil_root)
}

/// Build the canonical CBOR value tree for a CoverArt.
fn csil_enc_cover_art(csil_v: &CoverArt) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("data"), cbor_bytes(&csil_v.data)));
    csil_entries.push((cbor_text("content_type"), cbor_text(&csil_v.content_type)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CoverArt from a decoded CBOR value tree.
fn csil_dec_cover_art(csil_root: &CsilCborValue) -> Result<CoverArt, CsilCborError> {
    let content_type = {
        let csil_field = cbor_require(csil_root, "content_type")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let data = {
        let csil_field = cbor_require(csil_root, "data")?;
        let csil_decode = cbor_as_bytes;
        csil_decode(csil_field)?
    };
    Ok(CoverArt { content_type, data })
}

/// Encode a CoverArt to canonical CSIL CBOR bytes.
pub fn encode_cover_art(csil_v: &CoverArt) -> Vec<u8> {
    cbor_encode(&csil_enc_cover_art(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CoverArt.
pub fn decode_cover_art(csil_data: &[u8]) -> Result<CoverArt, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cover_art(&csil_root)
}

/// Build the canonical CBOR value tree for a ArtworkRequest.
fn csil_enc_artwork_request(csil_v: &ArtworkRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((cbor_text("kind"), csil_enc_artwork_kind(&csil_v.kind)));
    if let Some(csil_inner) = &csil_v.max_size {
        csil_entries.push((cbor_text("max_size"), cbor_uint(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ArtworkRequest from a decoded CBOR value tree.
fn csil_dec_artwork_request(csil_root: &CsilCborValue) -> Result<ArtworkRequest, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = csil_dec_artwork_kind;
        csil_decode(csil_field)?
    };
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let max_size = match cbor_map_get(csil_root, "max_size") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(ArtworkRequest { kind, id, max_size })
}

/// Encode a ArtworkRequest to canonical CSIL CBOR bytes.
pub fn encode_artwork_request(csil_v: &ArtworkRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_artwork_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ArtworkRequest.
pub fn decode_artwork_request(csil_data: &[u8]) -> Result<ArtworkRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_artwork_request(&csil_root)
}

/// Build the canonical CBOR value tree for a SetArtworkRequest.
fn csil_enc_set_artwork_request(csil_v: &SetArtworkRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    if let Some(csil_inner) = &csil_v.data {
        csil_entries.push((cbor_text("data"), cbor_bytes(csil_inner)));
    }
    csil_entries.push((cbor_text("kind"), csil_enc_artwork_kind(&csil_v.kind)));
    if let Some(csil_inner) = &csil_v.candidate_id {
        csil_entries.push((cbor_text("candidate_id"), cbor_text(csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a SetArtworkRequest from a decoded CBOR value tree.
fn csil_dec_set_artwork_request(
    csil_root: &CsilCborValue,
) -> Result<SetArtworkRequest, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = csil_dec_artwork_kind;
        csil_decode(csil_field)?
    };
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let data = match cbor_map_get(csil_root, "data") {
        Some(csil_field) => {
            let csil_decode = cbor_as_bytes;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let candidate_id = match cbor_map_get(csil_root, "candidate_id") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(SetArtworkRequest {
        kind,
        id,
        data,
        candidate_id,
    })
}

/// Encode a SetArtworkRequest to canonical CSIL CBOR bytes.
pub fn encode_set_artwork_request(csil_v: &SetArtworkRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_set_artwork_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a SetArtworkRequest.
pub fn decode_set_artwork_request(csil_data: &[u8]) -> Result<SetArtworkRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_set_artwork_request(&csil_root)
}

/// Build the canonical CBOR value tree for a ArtworkCandidatesRequest.
fn csil_enc_artwork_candidates_request(csil_v: &ArtworkCandidatesRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((cbor_text("kind"), csil_enc_artwork_kind(&csil_v.kind)));
    if let Some(csil_inner) = &csil_v.limit {
        csil_entries.push((cbor_text("limit"), cbor_uint(*csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.offset {
        csil_entries.push((cbor_text("offset"), cbor_uint(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ArtworkCandidatesRequest from a decoded CBOR value tree.
fn csil_dec_artwork_candidates_request(
    csil_root: &CsilCborValue,
) -> Result<ArtworkCandidatesRequest, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = csil_dec_artwork_kind;
        csil_decode(csil_field)?
    };
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let offset = match cbor_map_get(csil_root, "offset") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let limit = match cbor_map_get(csil_root, "limit") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(ArtworkCandidatesRequest {
        kind,
        id,
        offset,
        limit,
    })
}

/// Encode a ArtworkCandidatesRequest to canonical CSIL CBOR bytes.
pub fn encode_artwork_candidates_request(csil_v: &ArtworkCandidatesRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_artwork_candidates_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ArtworkCandidatesRequest.
pub fn decode_artwork_candidates_request(
    csil_data: &[u8],
) -> Result<ArtworkCandidatesRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_artwork_candidates_request(&csil_root)
}

/// Build the canonical CBOR value tree for a ArtworkCandidateRequest.
fn csil_enc_artwork_candidate_request(csil_v: &ArtworkCandidateRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((cbor_text("kind"), csil_enc_artwork_kind(&csil_v.kind)));
    if let Some(csil_inner) = &csil_v.max_size {
        csil_entries.push((cbor_text("max_size"), cbor_uint(*csil_inner)));
    }
    csil_entries.push((cbor_text("candidate_id"), cbor_text(&csil_v.candidate_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ArtworkCandidateRequest from a decoded CBOR value tree.
fn csil_dec_artwork_candidate_request(
    csil_root: &CsilCborValue,
) -> Result<ArtworkCandidateRequest, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = csil_dec_artwork_kind;
        csil_decode(csil_field)?
    };
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let candidate_id = {
        let csil_field = cbor_require(csil_root, "candidate_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let max_size = match cbor_map_get(csil_root, "max_size") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(ArtworkCandidateRequest {
        kind,
        id,
        candidate_id,
        max_size,
    })
}

/// Encode a ArtworkCandidateRequest to canonical CSIL CBOR bytes.
pub fn encode_artwork_candidate_request(csil_v: &ArtworkCandidateRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_artwork_candidate_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ArtworkCandidateRequest.
pub fn decode_artwork_candidate_request(
    csil_data: &[u8],
) -> Result<ArtworkCandidateRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_artwork_candidate_request(&csil_root)
}

/// Build the canonical CBOR value tree for a ArtworkCandidate.
fn csil_enc_artwork_candidate(csil_v: &ArtworkCandidate) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(6);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((cbor_text("role"), cbor_text(&csil_v.role)));
    csil_entries.push((cbor_text("label"), cbor_text(&csil_v.label)));
    csil_entries.push((cbor_text("width"), cbor_uint(csil_v.width)));
    csil_entries.push((cbor_text("height"), cbor_uint(csil_v.height)));
    csil_entries.push((cbor_text("suggested"), cbor_bool(csil_v.suggested)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ArtworkCandidate from a decoded CBOR value tree.
fn csil_dec_artwork_candidate(
    csil_root: &CsilCborValue,
) -> Result<ArtworkCandidate, CsilCborError> {
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let label = {
        let csil_field = cbor_require(csil_root, "label")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let width = {
        let csil_field = cbor_require(csil_root, "width")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let height = {
        let csil_field = cbor_require(csil_root, "height")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let role = {
        let csil_field = cbor_require(csil_root, "role")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let suggested = {
        let csil_field = cbor_require(csil_root, "suggested")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    Ok(ArtworkCandidate {
        id,
        label,
        width,
        height,
        role,
        suggested,
    })
}

/// Encode a ArtworkCandidate to canonical CSIL CBOR bytes.
pub fn encode_artwork_candidate(csil_v: &ArtworkCandidate) -> Vec<u8> {
    cbor_encode(&csil_enc_artwork_candidate(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ArtworkCandidate.
pub fn decode_artwork_candidate(csil_data: &[u8]) -> Result<ArtworkCandidate, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_artwork_candidate(&csil_root)
}

/// Build the canonical CBOR value tree for a ArtworkCandidates.
fn csil_enc_artwork_candidates(csil_v: &ArtworkCandidates) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("total"), cbor_uint(csil_v.total)));
    csil_entries.push((
        cbor_text("candidates"),
        cbor_enc_array(&csil_v.candidates, csil_enc_artwork_candidate),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ArtworkCandidates from a decoded CBOR value tree.
fn csil_dec_artwork_candidates(
    csil_root: &CsilCborValue,
) -> Result<ArtworkCandidates, CsilCborError> {
    let candidates = {
        let csil_field = cbor_require(csil_root, "candidates")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_artwork_candidate);
        csil_decode(csil_field)?
    };
    let total = {
        let csil_field = cbor_require(csil_root, "total")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(ArtworkCandidates { candidates, total })
}

/// Encode a ArtworkCandidates to canonical CSIL CBOR bytes.
pub fn encode_artwork_candidates(csil_v: &ArtworkCandidates) -> Vec<u8> {
    cbor_encode(&csil_enc_artwork_candidates(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ArtworkCandidates.
pub fn decode_artwork_candidates(csil_data: &[u8]) -> Result<ArtworkCandidates, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_artwork_candidates(&csil_root)
}

/// Build the canonical CBOR value tree for a ReportContentRequest.
fn csil_enc_report_content_request(csil_v: &ReportContentRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((
        cbor_text("reason"),
        csil_enc_content_report_reason(&csil_v.reason),
    ));
    if let Some(csil_inner) = &csil_v.details {
        csil_entries.push((cbor_text("details"), cbor_text(csil_inner)));
    }
    csil_entries.push((cbor_text("target_id"), cbor_text(&csil_v.target_id)));
    csil_entries.push((
        cbor_text("target_type"),
        csil_enc_content_report_target_type(&csil_v.target_type),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ReportContentRequest from a decoded CBOR value tree.
fn csil_dec_report_content_request(
    csil_root: &CsilCborValue,
) -> Result<ReportContentRequest, CsilCborError> {
    let target_type = {
        let csil_field = cbor_require(csil_root, "target_type")?;
        let csil_decode = csil_dec_content_report_target_type;
        csil_decode(csil_field)?
    };
    let target_id = {
        let csil_field = cbor_require(csil_root, "target_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let reason = {
        let csil_field = cbor_require(csil_root, "reason")?;
        let csil_decode = csil_dec_content_report_reason;
        csil_decode(csil_field)?
    };
    let details = match cbor_map_get(csil_root, "details") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(ReportContentRequest {
        target_type,
        target_id,
        reason,
        details,
    })
}

/// Encode a ReportContentRequest to canonical CSIL CBOR bytes.
pub fn encode_report_content_request(csil_v: &ReportContentRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_report_content_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ReportContentRequest.
pub fn decode_report_content_request(
    csil_data: &[u8],
) -> Result<ReportContentRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_report_content_request(&csil_root)
}

/// Build the canonical CBOR value tree for a Player.
fn csil_enc_player(csil_v: &Player) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(7);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((cbor_text("kind"), csil_enc_player_kind(&csil_v.kind)));
    csil_entries.push((cbor_text("name"), cbor_text(&csil_v.name)));
    if let Some(csil_inner) = &csil_v.owner {
        csil_entries.push((cbor_text("owner"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.node_id {
        csil_entries.push((cbor_text("node_id"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.device_id {
        csil_entries.push((cbor_text("device_id"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.audio_blocked {
        csil_entries.push((cbor_text("audio_blocked"), cbor_bool(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a Player from a decoded CBOR value tree.
fn csil_dec_player(csil_root: &CsilCborValue) -> Result<Player, CsilCborError> {
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = csil_dec_player_kind;
        csil_decode(csil_field)?
    };
    let name = {
        let csil_field = cbor_require(csil_root, "name")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let node_id = match cbor_map_get(csil_root, "node_id") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let device_id = match cbor_map_get(csil_root, "device_id") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let owner = match cbor_map_get(csil_root, "owner") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let audio_blocked = match cbor_map_get(csil_root, "audio_blocked") {
        Some(csil_field) => {
            let csil_decode = cbor_as_bool;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(Player {
        id,
        kind,
        name,
        node_id,
        device_id,
        owner,
        audio_blocked,
    })
}

/// Encode a Player to canonical CSIL CBOR bytes.
pub fn encode_player(csil_v: &Player) -> Vec<u8> {
    cbor_encode(&csil_enc_player(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a Player.
pub fn decode_player(csil_data: &[u8]) -> Result<Player, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_player(&csil_root)
}

/// Build the canonical CBOR value tree for a QueueItem.
fn csil_enc_queue_item(csil_v: &QueueItem) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(6);
    if let Some(csil_inner) = &csil_v.title {
        csil_entries.push((cbor_text("title"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.artist {
        csil_entries.push((cbor_text("artist"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.library {
        csil_entries.push((cbor_text("library"), csil_enc_library(csil_inner)));
    }
    csil_entries.push((cbor_text("track_id"), cbor_text(&csil_v.track_id)));
    if let Some(csil_inner) = &csil_v.duration_ms {
        csil_entries.push((cbor_text("duration_ms"), cbor_uint(*csil_inner)));
    }
    csil_entries.push((cbor_text("queue_item_id"), cbor_uint(csil_v.queue_item_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a QueueItem from a decoded CBOR value tree.
fn csil_dec_queue_item(csil_root: &CsilCborValue) -> Result<QueueItem, CsilCborError> {
    let queue_item_id = {
        let csil_field = cbor_require(csil_root, "queue_item_id")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let track_id = {
        let csil_field = cbor_require(csil_root, "track_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let library = match cbor_map_get(csil_root, "library") {
        Some(csil_field) => {
            let csil_decode = csil_dec_library;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let title = match cbor_map_get(csil_root, "title") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let artist = match cbor_map_get(csil_root, "artist") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let duration_ms = match cbor_map_get(csil_root, "duration_ms") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(QueueItem {
        queue_item_id,
        track_id,
        library,
        title,
        artist,
        duration_ms,
    })
}

/// Encode a QueueItem to canonical CSIL CBOR bytes.
pub fn encode_queue_item(csil_v: &QueueItem) -> Vec<u8> {
    cbor_encode(&csil_enc_queue_item(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a QueueItem.
pub fn decode_queue_item(csil_data: &[u8]) -> Result<QueueItem, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_queue_item(&csil_root)
}

/// Build the canonical CBOR value tree for a PlayerState.
fn csil_enc_player_state(csil_v: &PlayerState) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(12);
    if let Some(csil_inner) = &csil_v.error {
        csil_entries.push((cbor_text("error"), cbor_text(csil_inner)));
    }
    csil_entries.push((
        cbor_text("queue"),
        cbor_enc_array(&csil_v.queue, csil_enc_queue_item),
    ));
    csil_entries.push((cbor_text("status"), csil_enc_player_status(&csil_v.status)));
    csil_entries.push((cbor_text("volume"), cbor_uint(csil_v.volume)));
    csil_entries.push((cbor_text("shuffle"), cbor_bool(csil_v.shuffle)));
    csil_entries.push((cbor_text("can_undo"), cbor_bool(csil_v.can_undo)));
    csil_entries.push((cbor_text("revision"), cbor_uint(csil_v.revision)));
    csil_entries.push((cbor_text("player_id"), cbor_text(&csil_v.player_id)));
    if let Some(csil_inner) = &csil_v.playback_id {
        csil_entries.push((cbor_text("playback_id"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.position_ms {
        csil_entries.push((cbor_text("position_ms"), cbor_uint(*csil_inner)));
    }
    csil_entries.push((
        cbor_text("repeat_mode"),
        csil_enc_repeat_mode(&csil_v.repeat_mode),
    ));
    if let Some(csil_inner) = &csil_v.current_index {
        csil_entries.push((cbor_text("current_index"), cbor_uint(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a PlayerState from a decoded CBOR value tree.
fn csil_dec_player_state(csil_root: &CsilCborValue) -> Result<PlayerState, CsilCborError> {
    let player_id = {
        let csil_field = cbor_require(csil_root, "player_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let revision = {
        let csil_field = cbor_require(csil_root, "revision")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let status = {
        let csil_field = cbor_require(csil_root, "status")?;
        let csil_decode = csil_dec_player_status;
        csil_decode(csil_field)?
    };
    let current_index = match cbor_map_get(csil_root, "current_index") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let playback_id = match cbor_map_get(csil_root, "playback_id") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let position_ms = match cbor_map_get(csil_root, "position_ms") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let volume = {
        let csil_field = cbor_require(csil_root, "volume")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let repeat_mode = {
        let csil_field = cbor_require(csil_root, "repeat_mode")?;
        let csil_decode = csil_dec_repeat_mode;
        csil_decode(csil_field)?
    };
    let shuffle = {
        let csil_field = cbor_require(csil_root, "shuffle")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    let error = match cbor_map_get(csil_root, "error") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let can_undo = {
        let csil_field = cbor_require(csil_root, "can_undo")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    let queue = {
        let csil_field = cbor_require(csil_root, "queue")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_queue_item);
        csil_decode(csil_field)?
    };
    Ok(PlayerState {
        player_id,
        revision,
        status,
        current_index,
        playback_id,
        position_ms,
        volume,
        repeat_mode,
        shuffle,
        error,
        can_undo,
        queue,
    })
}

/// Encode a PlayerState to canonical CSIL CBOR bytes.
pub fn encode_player_state(csil_v: &PlayerState) -> Vec<u8> {
    cbor_encode(&csil_enc_player_state(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a PlayerState.
pub fn decode_player_state(csil_data: &[u8]) -> Result<PlayerState, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_player_state(&csil_root)
}

/// Build the canonical CBOR value tree for a ListPlayersRequest.
fn csil_enc_list_players_request(csil_v: &ListPlayersRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    if let Some(csil_inner) = &csil_v.kind {
        csil_entries.push((cbor_text("kind"), csil_enc_player_kind(csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ListPlayersRequest from a decoded CBOR value tree.
fn csil_dec_list_players_request(
    csil_root: &CsilCborValue,
) -> Result<ListPlayersRequest, CsilCborError> {
    let kind = match cbor_map_get(csil_root, "kind") {
        Some(csil_field) => {
            let csil_decode = csil_dec_player_kind;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(ListPlayersRequest { kind })
}

/// Encode a ListPlayersRequest to canonical CSIL CBOR bytes.
pub fn encode_list_players_request(csil_v: &ListPlayersRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_list_players_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ListPlayersRequest.
pub fn decode_list_players_request(csil_data: &[u8]) -> Result<ListPlayersRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_list_players_request(&csil_root)
}

/// Build the canonical CBOR value tree for a ListPlayersResponse.
fn csil_enc_list_players_response(csil_v: &ListPlayersResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((
        cbor_text("players"),
        cbor_enc_array(&csil_v.players, csil_enc_player),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ListPlayersResponse from a decoded CBOR value tree.
fn csil_dec_list_players_response(
    csil_root: &CsilCborValue,
) -> Result<ListPlayersResponse, CsilCborError> {
    let players = {
        let csil_field = cbor_require(csil_root, "players")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_player);
        csil_decode(csil_field)?
    };
    Ok(ListPlayersResponse { players })
}

/// Encode a ListPlayersResponse to canonical CSIL CBOR bytes.
pub fn encode_list_players_response(csil_v: &ListPlayersResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_list_players_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ListPlayersResponse.
pub fn decode_list_players_response(
    csil_data: &[u8],
) -> Result<ListPlayersResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_list_players_response(&csil_root)
}

/// Build the canonical CBOR value tree for a SubscribeRequest.
fn csil_enc_subscribe_request(csil_v: &SubscribeRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    if let Some(csil_inner) = &csil_v.active {
        csil_entries.push((cbor_text("active"), cbor_bool(*csil_inner)));
    }
    csil_entries.push((cbor_text("player_id"), cbor_text(&csil_v.player_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a SubscribeRequest from a decoded CBOR value tree.
fn csil_dec_subscribe_request(
    csil_root: &CsilCborValue,
) -> Result<SubscribeRequest, CsilCborError> {
    let player_id = {
        let csil_field = cbor_require(csil_root, "player_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let active = match cbor_map_get(csil_root, "active") {
        Some(csil_field) => {
            let csil_decode = cbor_as_bool;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(SubscribeRequest { player_id, active })
}

/// Encode a SubscribeRequest to canonical CSIL CBOR bytes.
pub fn encode_subscribe_request(csil_v: &SubscribeRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_subscribe_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a SubscribeRequest.
pub fn decode_subscribe_request(csil_data: &[u8]) -> Result<SubscribeRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_subscribe_request(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdEnqueue.
fn csil_enc_cmd_enqueue(csil_v: &CmdEnqueue) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("op"), cbor_text("enqueue")));
    if let Some(csil_inner) = &csil_v.at_index {
        csil_entries.push((cbor_text("at_index"), cbor_uint(*csil_inner)));
    }
    csil_entries.push((
        cbor_text("track_ids"),
        cbor_enc_array(&csil_v.track_ids, |csil_elem| cbor_text(csil_elem)),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdEnqueue from a decoded CBOR value tree.
fn csil_dec_cmd_enqueue(csil_root: &CsilCborValue) -> Result<CmdEnqueue, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("enqueue"))?;
            Ok("enqueue".to_string())
        };
        csil_decode(csil_field)?
    };
    let track_ids = {
        let csil_field = cbor_require(csil_root, "track_ids")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_text);
        csil_decode(csil_field)?
    };
    let at_index = match cbor_map_get(csil_root, "at_index") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(CmdEnqueue {
        op,
        track_ids,
        at_index,
    })
}

/// Encode a CmdEnqueue to canonical CSIL CBOR bytes.
pub fn encode_cmd_enqueue(csil_v: &CmdEnqueue) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_enqueue(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdEnqueue.
pub fn decode_cmd_enqueue(csil_data: &[u8]) -> Result<CmdEnqueue, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_enqueue(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdEnqueueNext.
fn csil_enc_cmd_enqueue_next(csil_v: &CmdEnqueueNext) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("op"), cbor_text("enqueue-next")));
    csil_entries.push((
        cbor_text("track_ids"),
        cbor_enc_array(&csil_v.track_ids, |csil_elem| cbor_text(csil_elem)),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdEnqueueNext from a decoded CBOR value tree.
fn csil_dec_cmd_enqueue_next(csil_root: &CsilCborValue) -> Result<CmdEnqueueNext, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("enqueue-next"))?;
            Ok("enqueue-next".to_string())
        };
        csil_decode(csil_field)?
    };
    let track_ids = {
        let csil_field = cbor_require(csil_root, "track_ids")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_text);
        csil_decode(csil_field)?
    };
    Ok(CmdEnqueueNext { op, track_ids })
}

/// Encode a CmdEnqueueNext to canonical CSIL CBOR bytes.
pub fn encode_cmd_enqueue_next(csil_v: &CmdEnqueueNext) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_enqueue_next(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdEnqueueNext.
pub fn decode_cmd_enqueue_next(csil_data: &[u8]) -> Result<CmdEnqueueNext, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_enqueue_next(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdRemove.
fn csil_enc_cmd_remove(csil_v: &CmdRemove) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("op"), cbor_text("remove")));
    csil_entries.push((cbor_text("index"), cbor_uint(csil_v.index)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdRemove from a decoded CBOR value tree.
fn csil_dec_cmd_remove(csil_root: &CsilCborValue) -> Result<CmdRemove, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("remove"))?;
            Ok("remove".to_string())
        };
        csil_decode(csil_field)?
    };
    let index = {
        let csil_field = cbor_require(csil_root, "index")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(CmdRemove { op, index })
}

/// Encode a CmdRemove to canonical CSIL CBOR bytes.
pub fn encode_cmd_remove(csil_v: &CmdRemove) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_remove(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdRemove.
pub fn decode_cmd_remove(csil_data: &[u8]) -> Result<CmdRemove, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_remove(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdRemoveItem.
fn csil_enc_cmd_remove_item(csil_v: &CmdRemoveItem) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("op"), cbor_text("remove-item")));
    csil_entries.push((cbor_text("queue_item_id"), cbor_uint(csil_v.queue_item_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdRemoveItem from a decoded CBOR value tree.
fn csil_dec_cmd_remove_item(csil_root: &CsilCborValue) -> Result<CmdRemoveItem, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("remove-item"))?;
            Ok("remove-item".to_string())
        };
        csil_decode(csil_field)?
    };
    let queue_item_id = {
        let csil_field = cbor_require(csil_root, "queue_item_id")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(CmdRemoveItem { op, queue_item_id })
}

/// Encode a CmdRemoveItem to canonical CSIL CBOR bytes.
pub fn encode_cmd_remove_item(csil_v: &CmdRemoveItem) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_remove_item(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdRemoveItem.
pub fn decode_cmd_remove_item(csil_data: &[u8]) -> Result<CmdRemoveItem, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_remove_item(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdReorder.
fn csil_enc_cmd_reorder(csil_v: &CmdReorder) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("op"), cbor_text("reorder")));
    csil_entries.push((cbor_text("to_index"), cbor_uint(csil_v.to_index)));
    csil_entries.push((cbor_text("from_index"), cbor_uint(csil_v.from_index)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdReorder from a decoded CBOR value tree.
fn csil_dec_cmd_reorder(csil_root: &CsilCborValue) -> Result<CmdReorder, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("reorder"))?;
            Ok("reorder".to_string())
        };
        csil_decode(csil_field)?
    };
    let from_index = {
        let csil_field = cbor_require(csil_root, "from_index")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let to_index = {
        let csil_field = cbor_require(csil_root, "to_index")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(CmdReorder {
        op,
        from_index,
        to_index,
    })
}

/// Encode a CmdReorder to canonical CSIL CBOR bytes.
pub fn encode_cmd_reorder(csil_v: &CmdReorder) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_reorder(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdReorder.
pub fn decode_cmd_reorder(csil_data: &[u8]) -> Result<CmdReorder, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_reorder(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdMoveItem.
fn csil_enc_cmd_move_item(csil_v: &CmdMoveItem) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("op"), cbor_text("move-item")));
    csil_entries.push((cbor_text("queue_item_id"), cbor_uint(csil_v.queue_item_id)));
    if let Some(csil_inner) = &csil_v.before_queue_item_id {
        csil_entries.push((cbor_text("before_queue_item_id"), cbor_uint(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdMoveItem from a decoded CBOR value tree.
fn csil_dec_cmd_move_item(csil_root: &CsilCborValue) -> Result<CmdMoveItem, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("move-item"))?;
            Ok("move-item".to_string())
        };
        csil_decode(csil_field)?
    };
    let queue_item_id = {
        let csil_field = cbor_require(csil_root, "queue_item_id")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let before_queue_item_id = match cbor_map_get(csil_root, "before_queue_item_id") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(CmdMoveItem {
        op,
        queue_item_id,
        before_queue_item_id,
    })
}

/// Encode a CmdMoveItem to canonical CSIL CBOR bytes.
pub fn encode_cmd_move_item(csil_v: &CmdMoveItem) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_move_item(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdMoveItem.
pub fn decode_cmd_move_item(csil_data: &[u8]) -> Result<CmdMoveItem, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_move_item(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdClear.
fn csil_enc_cmd_clear(_csil_v: &CmdClear) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("op"), cbor_text("clear")));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdClear from a decoded CBOR value tree.
fn csil_dec_cmd_clear(csil_root: &CsilCborValue) -> Result<CmdClear, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("clear"))?;
            Ok("clear".to_string())
        };
        csil_decode(csil_field)?
    };
    Ok(CmdClear { op })
}

/// Encode a CmdClear to canonical CSIL CBOR bytes.
pub fn encode_cmd_clear(csil_v: &CmdClear) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_clear(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdClear.
pub fn decode_cmd_clear(csil_data: &[u8]) -> Result<CmdClear, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_clear(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdPlay.
fn csil_enc_cmd_play(csil_v: &CmdPlay) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("op"), cbor_text("play")));
    if let Some(csil_inner) = &csil_v.index {
        csil_entries.push((cbor_text("index"), cbor_uint(*csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.queue_item_id {
        csil_entries.push((cbor_text("queue_item_id"), cbor_uint(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdPlay from a decoded CBOR value tree.
fn csil_dec_cmd_play(csil_root: &CsilCborValue) -> Result<CmdPlay, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("play"))?;
            Ok("play".to_string())
        };
        csil_decode(csil_field)?
    };
    let index = match cbor_map_get(csil_root, "index") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let queue_item_id = match cbor_map_get(csil_root, "queue_item_id") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(CmdPlay {
        op,
        index,
        queue_item_id,
    })
}

/// Encode a CmdPlay to canonical CSIL CBOR bytes.
pub fn encode_cmd_play(csil_v: &CmdPlay) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_play(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdPlay.
pub fn decode_cmd_play(csil_data: &[u8]) -> Result<CmdPlay, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_play(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdReplaceAndPlay.
fn csil_enc_cmd_replace_and_play(csil_v: &CmdReplaceAndPlay) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((cbor_text("op"), cbor_text("replace-and-play")));
    csil_entries.push((
        cbor_text("track_ids"),
        cbor_enc_array(&csil_v.track_ids, |csil_elem| cbor_text(csil_elem)),
    ));
    if let Some(csil_inner) = &csil_v.position_ms {
        csil_entries.push((cbor_text("position_ms"), cbor_uint(*csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.start_index {
        csil_entries.push((cbor_text("start_index"), cbor_uint(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdReplaceAndPlay from a decoded CBOR value tree.
fn csil_dec_cmd_replace_and_play(
    csil_root: &CsilCborValue,
) -> Result<CmdReplaceAndPlay, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("replace-and-play"))?;
            Ok("replace-and-play".to_string())
        };
        csil_decode(csil_field)?
    };
    let track_ids = {
        let csil_field = cbor_require(csil_root, "track_ids")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_text);
        csil_decode(csil_field)?
    };
    let start_index = match cbor_map_get(csil_root, "start_index") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let position_ms = match cbor_map_get(csil_root, "position_ms") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(CmdReplaceAndPlay {
        op,
        track_ids,
        start_index,
        position_ms,
    })
}

/// Encode a CmdReplaceAndPlay to canonical CSIL CBOR bytes.
pub fn encode_cmd_replace_and_play(csil_v: &CmdReplaceAndPlay) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_replace_and_play(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdReplaceAndPlay.
pub fn decode_cmd_replace_and_play(csil_data: &[u8]) -> Result<CmdReplaceAndPlay, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_replace_and_play(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdPause.
fn csil_enc_cmd_pause(_csil_v: &CmdPause) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("op"), cbor_text("pause")));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdPause from a decoded CBOR value tree.
fn csil_dec_cmd_pause(csil_root: &CsilCborValue) -> Result<CmdPause, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("pause"))?;
            Ok("pause".to_string())
        };
        csil_decode(csil_field)?
    };
    Ok(CmdPause { op })
}

/// Encode a CmdPause to canonical CSIL CBOR bytes.
pub fn encode_cmd_pause(csil_v: &CmdPause) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_pause(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdPause.
pub fn decode_cmd_pause(csil_data: &[u8]) -> Result<CmdPause, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_pause(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdNext.
fn csil_enc_cmd_next(_csil_v: &CmdNext) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("op"), cbor_text("next")));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdNext from a decoded CBOR value tree.
fn csil_dec_cmd_next(csil_root: &CsilCborValue) -> Result<CmdNext, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("next"))?;
            Ok("next".to_string())
        };
        csil_decode(csil_field)?
    };
    Ok(CmdNext { op })
}

/// Encode a CmdNext to canonical CSIL CBOR bytes.
pub fn encode_cmd_next(csil_v: &CmdNext) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_next(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdNext.
pub fn decode_cmd_next(csil_data: &[u8]) -> Result<CmdNext, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_next(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdPrevious.
fn csil_enc_cmd_previous(_csil_v: &CmdPrevious) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("op"), cbor_text("previous")));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdPrevious from a decoded CBOR value tree.
fn csil_dec_cmd_previous(csil_root: &CsilCborValue) -> Result<CmdPrevious, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("previous"))?;
            Ok("previous".to_string())
        };
        csil_decode(csil_field)?
    };
    Ok(CmdPrevious { op })
}

/// Encode a CmdPrevious to canonical CSIL CBOR bytes.
pub fn encode_cmd_previous(csil_v: &CmdPrevious) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_previous(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdPrevious.
pub fn decode_cmd_previous(csil_data: &[u8]) -> Result<CmdPrevious, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_previous(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdSeek.
fn csil_enc_cmd_seek(csil_v: &CmdSeek) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("op"), cbor_text("seek")));
    csil_entries.push((cbor_text("position_ms"), cbor_uint(csil_v.position_ms)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdSeek from a decoded CBOR value tree.
fn csil_dec_cmd_seek(csil_root: &CsilCborValue) -> Result<CmdSeek, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("seek"))?;
            Ok("seek".to_string())
        };
        csil_decode(csil_field)?
    };
    let position_ms = {
        let csil_field = cbor_require(csil_root, "position_ms")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(CmdSeek { op, position_ms })
}

/// Encode a CmdSeek to canonical CSIL CBOR bytes.
pub fn encode_cmd_seek(csil_v: &CmdSeek) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_seek(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdSeek.
pub fn decode_cmd_seek(csil_data: &[u8]) -> Result<CmdSeek, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_seek(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdVolume.
fn csil_enc_cmd_volume(csil_v: &CmdVolume) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("op"), cbor_text("volume")));
    csil_entries.push((cbor_text("volume"), cbor_uint(csil_v.volume)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdVolume from a decoded CBOR value tree.
fn csil_dec_cmd_volume(csil_root: &CsilCborValue) -> Result<CmdVolume, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("volume"))?;
            Ok("volume".to_string())
        };
        csil_decode(csil_field)?
    };
    let volume = {
        let csil_field = cbor_require(csil_root, "volume")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(CmdVolume { op, volume })
}

/// Encode a CmdVolume to canonical CSIL CBOR bytes.
pub fn encode_cmd_volume(csil_v: &CmdVolume) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_volume(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdVolume.
pub fn decode_cmd_volume(csil_data: &[u8]) -> Result<CmdVolume, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_volume(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdSetRepeat.
fn csil_enc_cmd_set_repeat(csil_v: &CmdSetRepeat) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("op"), cbor_text("set-repeat")));
    csil_entries.push((
        cbor_text("repeat_mode"),
        csil_enc_repeat_mode(&csil_v.repeat_mode),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdSetRepeat from a decoded CBOR value tree.
fn csil_dec_cmd_set_repeat(csil_root: &CsilCborValue) -> Result<CmdSetRepeat, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("set-repeat"))?;
            Ok("set-repeat".to_string())
        };
        csil_decode(csil_field)?
    };
    let repeat_mode = {
        let csil_field = cbor_require(csil_root, "repeat_mode")?;
        let csil_decode = csil_dec_repeat_mode;
        csil_decode(csil_field)?
    };
    Ok(CmdSetRepeat { op, repeat_mode })
}

/// Encode a CmdSetRepeat to canonical CSIL CBOR bytes.
pub fn encode_cmd_set_repeat(csil_v: &CmdSetRepeat) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_set_repeat(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdSetRepeat.
pub fn decode_cmd_set_repeat(csil_data: &[u8]) -> Result<CmdSetRepeat, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_set_repeat(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdSetShuffle.
fn csil_enc_cmd_set_shuffle(csil_v: &CmdSetShuffle) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("op"), cbor_text("set-shuffle")));
    csil_entries.push((cbor_text("shuffle"), cbor_bool(csil_v.shuffle)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdSetShuffle from a decoded CBOR value tree.
fn csil_dec_cmd_set_shuffle(csil_root: &CsilCborValue) -> Result<CmdSetShuffle, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("set-shuffle"))?;
            Ok("set-shuffle".to_string())
        };
        csil_decode(csil_field)?
    };
    let shuffle = {
        let csil_field = cbor_require(csil_root, "shuffle")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    Ok(CmdSetShuffle { op, shuffle })
}

/// Encode a CmdSetShuffle to canonical CSIL CBOR bytes.
pub fn encode_cmd_set_shuffle(csil_v: &CmdSetShuffle) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_set_shuffle(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdSetShuffle.
pub fn decode_cmd_set_shuffle(csil_data: &[u8]) -> Result<CmdSetShuffle, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_set_shuffle(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdUndo.
fn csil_enc_cmd_undo(_csil_v: &CmdUndo) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("op"), cbor_text("undo")));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdUndo from a decoded CBOR value tree.
fn csil_dec_cmd_undo(csil_root: &CsilCborValue) -> Result<CmdUndo, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("undo"))?;
            Ok("undo".to_string())
        };
        csil_decode(csil_field)?
    };
    Ok(CmdUndo { op })
}

/// Encode a CmdUndo to canonical CSIL CBOR bytes.
pub fn encode_cmd_undo(csil_v: &CmdUndo) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_undo(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdUndo.
pub fn decode_cmd_undo(csil_data: &[u8]) -> Result<CmdUndo, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_undo(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdPlaybackCompleted.
fn csil_enc_cmd_playback_completed(csil_v: &CmdPlaybackCompleted) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("op"), cbor_text("playback-completed")));
    csil_entries.push((cbor_text("playback_id"), cbor_text(&csil_v.playback_id)));
    csil_entries.push((cbor_text("queue_item_id"), cbor_uint(csil_v.queue_item_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdPlaybackCompleted from a decoded CBOR value tree.
fn csil_dec_cmd_playback_completed(
    csil_root: &CsilCborValue,
) -> Result<CmdPlaybackCompleted, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("playback-completed"))?;
            Ok("playback-completed".to_string())
        };
        csil_decode(csil_field)?
    };
    let playback_id = {
        let csil_field = cbor_require(csil_root, "playback_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let queue_item_id = {
        let csil_field = cbor_require(csil_root, "queue_item_id")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(CmdPlaybackCompleted {
        op,
        playback_id,
        queue_item_id,
    })
}

/// Encode a CmdPlaybackCompleted to canonical CSIL CBOR bytes.
pub fn encode_cmd_playback_completed(csil_v: &CmdPlaybackCompleted) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_playback_completed(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdPlaybackCompleted.
pub fn decode_cmd_playback_completed(
    csil_data: &[u8],
) -> Result<CmdPlaybackCompleted, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_playback_completed(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdPlaybackFailed.
fn csil_enc_cmd_playback_failed(csil_v: &CmdPlaybackFailed) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((cbor_text("op"), cbor_text("playback-failed")));
    csil_entries.push((cbor_text("error"), cbor_text(&csil_v.error)));
    csil_entries.push((cbor_text("playback_id"), cbor_text(&csil_v.playback_id)));
    csil_entries.push((cbor_text("queue_item_id"), cbor_uint(csil_v.queue_item_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdPlaybackFailed from a decoded CBOR value tree.
fn csil_dec_cmd_playback_failed(
    csil_root: &CsilCborValue,
) -> Result<CmdPlaybackFailed, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("playback-failed"))?;
            Ok("playback-failed".to_string())
        };
        csil_decode(csil_field)?
    };
    let playback_id = {
        let csil_field = cbor_require(csil_root, "playback_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let queue_item_id = {
        let csil_field = cbor_require(csil_root, "queue_item_id")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let error = {
        let csil_field = cbor_require(csil_root, "error")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(CmdPlaybackFailed {
        op,
        playback_id,
        queue_item_id,
        error,
    })
}

/// Encode a CmdPlaybackFailed to canonical CSIL CBOR bytes.
pub fn encode_cmd_playback_failed(csil_v: &CmdPlaybackFailed) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_playback_failed(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdPlaybackFailed.
pub fn decode_cmd_playback_failed(csil_data: &[u8]) -> Result<CmdPlaybackFailed, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_playback_failed(&csil_root)
}

/// Build the canonical CBOR value tree for a CmdPlaybackState.
fn csil_enc_cmd_playback_state(csil_v: &CmdPlaybackState) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(5);
    csil_entries.push((cbor_text("op"), cbor_text("playback-state")));
    csil_entries.push((cbor_text("status"), csil_enc_player_status(&csil_v.status)));
    csil_entries.push((cbor_text("playback_id"), cbor_text(&csil_v.playback_id)));
    csil_entries.push((cbor_text("position_ms"), cbor_uint(csil_v.position_ms)));
    csil_entries.push((cbor_text("queue_item_id"), cbor_uint(csil_v.queue_item_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CmdPlaybackState from a decoded CBOR value tree.
fn csil_dec_cmd_playback_state(
    csil_root: &CsilCborValue,
) -> Result<CmdPlaybackState, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("playback-state"))?;
            Ok("playback-state".to_string())
        };
        csil_decode(csil_field)?
    };
    let playback_id = {
        let csil_field = cbor_require(csil_root, "playback_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let queue_item_id = {
        let csil_field = cbor_require(csil_root, "queue_item_id")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let status = {
        let csil_field = cbor_require(csil_root, "status")?;
        let csil_decode = csil_dec_player_status;
        csil_decode(csil_field)?
    };
    let position_ms = {
        let csil_field = cbor_require(csil_root, "position_ms")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(CmdPlaybackState {
        op,
        playback_id,
        queue_item_id,
        status,
        position_ms,
    })
}

/// Encode a CmdPlaybackState to canonical CSIL CBOR bytes.
pub fn encode_cmd_playback_state(csil_v: &CmdPlaybackState) -> Vec<u8> {
    cbor_encode(&csil_enc_cmd_playback_state(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CmdPlaybackState.
pub fn decode_cmd_playback_state(csil_data: &[u8]) -> Result<CmdPlaybackState, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cmd_playback_state(&csil_root)
}

/// Build the canonical CBOR value tree for a CommandRequest.
fn csil_enc_command_request(csil_v: &CommandRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((
        cbor_text("command"),
        csil_enc_player_command(&csil_v.command),
    ));
    csil_entries.push((cbor_text("player_id"), cbor_text(&csil_v.player_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CommandRequest from a decoded CBOR value tree.
fn csil_dec_command_request(csil_root: &CsilCborValue) -> Result<CommandRequest, CsilCborError> {
    let player_id = {
        let csil_field = cbor_require(csil_root, "player_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let command = {
        let csil_field = cbor_require(csil_root, "command")?;
        let csil_decode = csil_dec_player_command;
        csil_decode(csil_field)?
    };
    Ok(CommandRequest { player_id, command })
}

/// Encode a CommandRequest to canonical CSIL CBOR bytes.
pub fn encode_command_request(csil_v: &CommandRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_command_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CommandRequest.
pub fn decode_command_request(csil_data: &[u8]) -> Result<CommandRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_command_request(&csil_root)
}

/// Build the canonical CBOR value tree for a EnableShareRequest.
fn csil_enc_enable_share_request(csil_v: &EnableShareRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    if let Some(csil_inner) = &csil_v.suffix {
        csil_entries.push((cbor_text("suffix"), cbor_text(csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a EnableShareRequest from a decoded CBOR value tree.
fn csil_dec_enable_share_request(
    csil_root: &CsilCborValue,
) -> Result<EnableShareRequest, CsilCborError> {
    let suffix = match cbor_map_get(csil_root, "suffix") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(EnableShareRequest { suffix })
}

/// Encode a EnableShareRequest to canonical CSIL CBOR bytes.
pub fn encode_enable_share_request(csil_v: &EnableShareRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_enable_share_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a EnableShareRequest.
pub fn decode_enable_share_request(csil_data: &[u8]) -> Result<EnableShareRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_enable_share_request(&csil_root)
}

/// Build the canonical CBOR value tree for a DisableShareRequest.
fn csil_enc_disable_share_request(csil_v: &DisableShareRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("player_id"), cbor_text(&csil_v.player_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a DisableShareRequest from a decoded CBOR value tree.
fn csil_dec_disable_share_request(
    csil_root: &CsilCborValue,
) -> Result<DisableShareRequest, CsilCborError> {
    let player_id = {
        let csil_field = cbor_require(csil_root, "player_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(DisableShareRequest { player_id })
}

/// Encode a DisableShareRequest to canonical CSIL CBOR bytes.
pub fn encode_disable_share_request(csil_v: &DisableShareRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_disable_share_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a DisableShareRequest.
pub fn decode_disable_share_request(
    csil_data: &[u8],
) -> Result<DisableShareRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_disable_share_request(&csil_root)
}

/// Build the canonical CBOR value tree for a ShareResult.
fn csil_enc_share_result(csil_v: &ShareResult) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("player"), csil_enc_player(&csil_v.player)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ShareResult from a decoded CBOR value tree.
fn csil_dec_share_result(csil_root: &CsilCborValue) -> Result<ShareResult, CsilCborError> {
    let player = {
        let csil_field = cbor_require(csil_root, "player")?;
        let csil_decode = csil_dec_player;
        csil_decode(csil_field)?
    };
    Ok(ShareResult { player })
}

/// Encode a ShareResult to canonical CSIL CBOR bytes.
pub fn encode_share_result(csil_v: &ShareResult) -> Vec<u8> {
    cbor_encode(&csil_enc_share_result(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ShareResult.
pub fn decode_share_result(csil_data: &[u8]) -> Result<ShareResult, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_share_result(&csil_root)
}

/// Build the canonical CBOR value tree for a ShareAccessRequest.
fn csil_enc_share_access_request(csil_v: &ShareAccessRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("player_id"), cbor_text(&csil_v.player_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ShareAccessRequest from a decoded CBOR value tree.
fn csil_dec_share_access_request(
    csil_root: &CsilCborValue,
) -> Result<ShareAccessRequest, CsilCborError> {
    let player_id = {
        let csil_field = cbor_require(csil_root, "player_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(ShareAccessRequest { player_id })
}

/// Encode a ShareAccessRequest to canonical CSIL CBOR bytes.
pub fn encode_share_access_request(csil_v: &ShareAccessRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_share_access_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ShareAccessRequest.
pub fn decode_share_access_request(csil_data: &[u8]) -> Result<ShareAccessRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_share_access_request(&csil_root)
}

/// Build the canonical CBOR value tree for a ShareCandidate.
fn csil_enc_share_candidate(csil_v: &ShareCandidate) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((cbor_text("handle"), cbor_text(&csil_v.handle)));
    csil_entries.push((cbor_text("selected"), cbor_bool(csil_v.selected)));
    csil_entries.push((cbor_text("account_id"), cbor_text(&csil_v.account_id)));
    if let Some(csil_inner) = &csil_v.display_name {
        csil_entries.push((cbor_text("display_name"), cbor_text(csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ShareCandidate from a decoded CBOR value tree.
fn csil_dec_share_candidate(csil_root: &CsilCborValue) -> Result<ShareCandidate, CsilCborError> {
    let account_id = {
        let csil_field = cbor_require(csil_root, "account_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let handle = {
        let csil_field = cbor_require(csil_root, "handle")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let display_name = match cbor_map_get(csil_root, "display_name") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let selected = {
        let csil_field = cbor_require(csil_root, "selected")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    Ok(ShareCandidate {
        account_id,
        handle,
        display_name,
        selected,
    })
}

/// Encode a ShareCandidate to canonical CSIL CBOR bytes.
pub fn encode_share_candidate(csil_v: &ShareCandidate) -> Vec<u8> {
    cbor_encode(&csil_enc_share_candidate(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ShareCandidate.
pub fn decode_share_candidate(csil_data: &[u8]) -> Result<ShareCandidate, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_share_candidate(&csil_root)
}

/// Build the canonical CBOR value tree for a ShareAccessInfo.
fn csil_enc_share_access_info(csil_v: &ShareAccessInfo) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("access"), csil_enc_share_access(&csil_v.access)));
    csil_entries.push((
        cbor_text("accounts"),
        cbor_enc_array(&csil_v.accounts, csil_enc_share_candidate),
    ));
    csil_entries.push((cbor_text("player_id"), cbor_text(&csil_v.player_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ShareAccessInfo from a decoded CBOR value tree.
fn csil_dec_share_access_info(csil_root: &CsilCborValue) -> Result<ShareAccessInfo, CsilCborError> {
    let player_id = {
        let csil_field = cbor_require(csil_root, "player_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let access = {
        let csil_field = cbor_require(csil_root, "access")?;
        let csil_decode = csil_dec_share_access;
        csil_decode(csil_field)?
    };
    let accounts = {
        let csil_field = cbor_require(csil_root, "accounts")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_share_candidate);
        csil_decode(csil_field)?
    };
    Ok(ShareAccessInfo {
        player_id,
        access,
        accounts,
    })
}

/// Encode a ShareAccessInfo to canonical CSIL CBOR bytes.
pub fn encode_share_access_info(csil_v: &ShareAccessInfo) -> Vec<u8> {
    cbor_encode(&csil_enc_share_access_info(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ShareAccessInfo.
pub fn decode_share_access_info(csil_data: &[u8]) -> Result<ShareAccessInfo, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_share_access_info(&csil_root)
}

/// Build the canonical CBOR value tree for a SetShareAccessRequest.
fn csil_enc_set_share_access_request(csil_v: &SetShareAccessRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("access"), csil_enc_share_access(&csil_v.access)));
    csil_entries.push((cbor_text("player_id"), cbor_text(&csil_v.player_id)));
    csil_entries.push((
        cbor_text("account_ids"),
        cbor_enc_array(&csil_v.account_ids, |csil_elem| cbor_text(csil_elem)),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a SetShareAccessRequest from a decoded CBOR value tree.
fn csil_dec_set_share_access_request(
    csil_root: &CsilCborValue,
) -> Result<SetShareAccessRequest, CsilCborError> {
    let player_id = {
        let csil_field = cbor_require(csil_root, "player_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let access = {
        let csil_field = cbor_require(csil_root, "access")?;
        let csil_decode = csil_dec_share_access;
        csil_decode(csil_field)?
    };
    let account_ids = {
        let csil_field = cbor_require(csil_root, "account_ids")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_text);
        csil_decode(csil_field)?
    };
    Ok(SetShareAccessRequest {
        player_id,
        access,
        account_ids,
    })
}

/// Encode a SetShareAccessRequest to canonical CSIL CBOR bytes.
pub fn encode_set_share_access_request(csil_v: &SetShareAccessRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_set_share_access_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a SetShareAccessRequest.
pub fn decode_set_share_access_request(
    csil_data: &[u8],
) -> Result<SetShareAccessRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_set_share_access_request(&csil_root)
}

/// Build the canonical CBOR value tree for a MediaOpen.
fn csil_enc_media_open(csil_v: &MediaOpen) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((cbor_text("kind"), cbor_text("open")));
    csil_entries.push((cbor_text("pref"), csil_enc_stream_pref(&csil_v.pref)));
    csil_entries.push((cbor_text("track_id"), cbor_text(&csil_v.track_id)));
    csil_entries.push((cbor_text("stream_id"), cbor_text(&csil_v.stream_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a MediaOpen from a decoded CBOR value tree.
fn csil_dec_media_open(csil_root: &CsilCborValue) -> Result<MediaOpen, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("open"))?;
            Ok("open".to_string())
        };
        csil_decode(csil_field)?
    };
    let stream_id = {
        let csil_field = cbor_require(csil_root, "stream_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let track_id = {
        let csil_field = cbor_require(csil_root, "track_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let pref = {
        let csil_field = cbor_require(csil_root, "pref")?;
        let csil_decode = csil_dec_stream_pref;
        csil_decode(csil_field)?
    };
    Ok(MediaOpen {
        kind,
        stream_id,
        track_id,
        pref,
    })
}

/// Encode a MediaOpen to canonical CSIL CBOR bytes.
pub fn encode_media_open(csil_v: &MediaOpen) -> Vec<u8> {
    cbor_encode(&csil_enc_media_open(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a MediaOpen.
pub fn decode_media_open(csil_data: &[u8]) -> Result<MediaOpen, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_media_open(&csil_root)
}

/// Build the canonical CBOR value tree for a MediaSeek.
fn csil_enc_media_seek(csil_v: &MediaSeek) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("kind"), cbor_text("seek")));
    csil_entries.push((cbor_text("stream_id"), cbor_text(&csil_v.stream_id)));
    csil_entries.push((cbor_text("position_ms"), cbor_uint(csil_v.position_ms)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a MediaSeek from a decoded CBOR value tree.
fn csil_dec_media_seek(csil_root: &CsilCborValue) -> Result<MediaSeek, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("seek"))?;
            Ok("seek".to_string())
        };
        csil_decode(csil_field)?
    };
    let stream_id = {
        let csil_field = cbor_require(csil_root, "stream_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let position_ms = {
        let csil_field = cbor_require(csil_root, "position_ms")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(MediaSeek {
        kind,
        stream_id,
        position_ms,
    })
}

/// Encode a MediaSeek to canonical CSIL CBOR bytes.
pub fn encode_media_seek(csil_v: &MediaSeek) -> Vec<u8> {
    cbor_encode(&csil_enc_media_seek(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a MediaSeek.
pub fn decode_media_seek(csil_data: &[u8]) -> Result<MediaSeek, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_media_seek(&csil_root)
}

/// Build the canonical CBOR value tree for a MediaPause.
fn csil_enc_media_pause(csil_v: &MediaPause) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("kind"), cbor_text("pause")));
    csil_entries.push((cbor_text("stream_id"), cbor_text(&csil_v.stream_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a MediaPause from a decoded CBOR value tree.
fn csil_dec_media_pause(csil_root: &CsilCborValue) -> Result<MediaPause, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("pause"))?;
            Ok("pause".to_string())
        };
        csil_decode(csil_field)?
    };
    let stream_id = {
        let csil_field = cbor_require(csil_root, "stream_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(MediaPause { kind, stream_id })
}

/// Encode a MediaPause to canonical CSIL CBOR bytes.
pub fn encode_media_pause(csil_v: &MediaPause) -> Vec<u8> {
    cbor_encode(&csil_enc_media_pause(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a MediaPause.
pub fn decode_media_pause(csil_data: &[u8]) -> Result<MediaPause, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_media_pause(&csil_root)
}

/// Build the canonical CBOR value tree for a MediaResume.
fn csil_enc_media_resume(csil_v: &MediaResume) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("kind"), cbor_text("resume")));
    csil_entries.push((cbor_text("stream_id"), cbor_text(&csil_v.stream_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a MediaResume from a decoded CBOR value tree.
fn csil_dec_media_resume(csil_root: &CsilCborValue) -> Result<MediaResume, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("resume"))?;
            Ok("resume".to_string())
        };
        csil_decode(csil_field)?
    };
    let stream_id = {
        let csil_field = cbor_require(csil_root, "stream_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(MediaResume { kind, stream_id })
}

/// Encode a MediaResume to canonical CSIL CBOR bytes.
pub fn encode_media_resume(csil_v: &MediaResume) -> Vec<u8> {
    cbor_encode(&csil_enc_media_resume(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a MediaResume.
pub fn decode_media_resume(csil_data: &[u8]) -> Result<MediaResume, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_media_resume(&csil_root)
}

/// Build the canonical CBOR value tree for a MediaStop.
fn csil_enc_media_stop(csil_v: &MediaStop) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("kind"), cbor_text("stop")));
    csil_entries.push((cbor_text("stream_id"), cbor_text(&csil_v.stream_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a MediaStop from a decoded CBOR value tree.
fn csil_dec_media_stop(csil_root: &CsilCborValue) -> Result<MediaStop, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("stop"))?;
            Ok("stop".to_string())
        };
        csil_decode(csil_field)?
    };
    let stream_id = {
        let csil_field = cbor_require(csil_root, "stream_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(MediaStop { kind, stream_id })
}

/// Encode a MediaStop to canonical CSIL CBOR bytes.
pub fn encode_media_stop(csil_v: &MediaStop) -> Vec<u8> {
    cbor_encode(&csil_enc_media_stop(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a MediaStop.
pub fn decode_media_stop(csil_data: &[u8]) -> Result<MediaStop, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_media_stop(&csil_root)
}

/// Build the canonical CBOR value tree for a MediaHeader.
fn csil_enc_media_header(csil_v: &MediaHeader) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(10);
    csil_entries.push((cbor_text("kind"), cbor_text("header")));
    csil_entries.push((cbor_text("codec"), csil_enc_codec(&csil_v.codec)));
    csil_entries.push((cbor_text("channels"), cbor_uint(csil_v.channels)));
    csil_entries.push((cbor_text("stream_id"), cbor_text(&csil_v.stream_id)));
    csil_entries.push((cbor_text("transcoded"), cbor_bool(csil_v.transcoded)));
    if let Some(csil_inner) = &csil_v.duration_ms {
        csil_entries.push((cbor_text("duration_ms"), cbor_uint(*csil_inner)));
    }
    csil_entries.push((cbor_text("sample_rate"), cbor_uint(csil_v.sample_rate)));
    if let Some(csil_inner) = &csil_v.codec_config {
        csil_entries.push((cbor_text("codec_config"), cbor_bytes(csil_inner)));
    }
    csil_entries.push((
        cbor_text("trim_end_samples"),
        cbor_uint(csil_v.trim_end_samples),
    ));
    csil_entries.push((
        cbor_text("trim_start_samples"),
        cbor_uint(csil_v.trim_start_samples),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a MediaHeader from a decoded CBOR value tree.
fn csil_dec_media_header(csil_root: &CsilCborValue) -> Result<MediaHeader, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("header"))?;
            Ok("header".to_string())
        };
        csil_decode(csil_field)?
    };
    let stream_id = {
        let csil_field = cbor_require(csil_root, "stream_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let codec = {
        let csil_field = cbor_require(csil_root, "codec")?;
        let csil_decode = csil_dec_codec;
        csil_decode(csil_field)?
    };
    let transcoded = {
        let csil_field = cbor_require(csil_root, "transcoded")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    let sample_rate = {
        let csil_field = cbor_require(csil_root, "sample_rate")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let channels = {
        let csil_field = cbor_require(csil_root, "channels")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let duration_ms = match cbor_map_get(csil_root, "duration_ms") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let trim_start_samples = {
        let csil_field = cbor_require(csil_root, "trim_start_samples")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let trim_end_samples = {
        let csil_field = cbor_require(csil_root, "trim_end_samples")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let codec_config = match cbor_map_get(csil_root, "codec_config") {
        Some(csil_field) => {
            let csil_decode = cbor_as_bytes;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(MediaHeader {
        kind,
        stream_id,
        codec,
        transcoded,
        sample_rate,
        channels,
        duration_ms,
        trim_start_samples,
        trim_end_samples,
        codec_config,
    })
}

/// Encode a MediaHeader to canonical CSIL CBOR bytes.
pub fn encode_media_header(csil_v: &MediaHeader) -> Vec<u8> {
    cbor_encode(&csil_enc_media_header(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a MediaHeader.
pub fn decode_media_header(csil_data: &[u8]) -> Result<MediaHeader, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_media_header(&csil_root)
}

/// Build the canonical CBOR value tree for a MediaChunk.
fn csil_enc_media_chunk(csil_v: &MediaChunk) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(5);
    csil_entries.push((cbor_text("seq"), cbor_uint(csil_v.seq)));
    csil_entries.push((cbor_text("data"), cbor_bytes(&csil_v.data)));
    csil_entries.push((cbor_text("kind"), cbor_text("chunk")));
    csil_entries.push((cbor_text("stream_id"), cbor_text(&csil_v.stream_id)));
    if let Some(csil_inner) = &csil_v.timestamp_ms {
        csil_entries.push((cbor_text("timestamp_ms"), cbor_uint(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a MediaChunk from a decoded CBOR value tree.
fn csil_dec_media_chunk(csil_root: &CsilCborValue) -> Result<MediaChunk, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("chunk"))?;
            Ok("chunk".to_string())
        };
        csil_decode(csil_field)?
    };
    let stream_id = {
        let csil_field = cbor_require(csil_root, "stream_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let seq = {
        let csil_field = cbor_require(csil_root, "seq")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let timestamp_ms = match cbor_map_get(csil_root, "timestamp_ms") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let data = {
        let csil_field = cbor_require(csil_root, "data")?;
        let csil_decode = cbor_as_bytes;
        csil_decode(csil_field)?
    };
    Ok(MediaChunk {
        kind,
        stream_id,
        seq,
        timestamp_ms,
        data,
    })
}

/// Encode a MediaChunk to canonical CSIL CBOR bytes.
pub fn encode_media_chunk(csil_v: &MediaChunk) -> Vec<u8> {
    cbor_encode(&csil_enc_media_chunk(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a MediaChunk.
pub fn decode_media_chunk(csil_data: &[u8]) -> Result<MediaChunk, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_media_chunk(&csil_root)
}

/// Build the canonical CBOR value tree for a MediaEnd.
fn csil_enc_media_end(csil_v: &MediaEnd) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("kind"), cbor_text("end")));
    if let Some(csil_inner) = &csil_v.reason {
        csil_entries.push((cbor_text("reason"), csil_enc_media_end_reason(csil_inner)));
    }
    csil_entries.push((cbor_text("stream_id"), cbor_text(&csil_v.stream_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a MediaEnd from a decoded CBOR value tree.
fn csil_dec_media_end(csil_root: &CsilCborValue) -> Result<MediaEnd, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("end"))?;
            Ok("end".to_string())
        };
        csil_decode(csil_field)?
    };
    let stream_id = {
        let csil_field = cbor_require(csil_root, "stream_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let reason = match cbor_map_get(csil_root, "reason") {
        Some(csil_field) => {
            let csil_decode = csil_dec_media_end_reason;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(MediaEnd {
        kind,
        stream_id,
        reason,
    })
}

/// Encode a MediaEnd to canonical CSIL CBOR bytes.
pub fn encode_media_end(csil_v: &MediaEnd) -> Vec<u8> {
    cbor_encode(&csil_enc_media_end(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a MediaEnd.
pub fn decode_media_end(csil_data: &[u8]) -> Result<MediaEnd, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_media_end(&csil_root)
}

/// Build the canonical CBOR value tree for a MediaFail.
fn csil_enc_media_fail(csil_v: &MediaFail) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("kind"), cbor_text("error")));
    csil_entries.push((cbor_text("error"), csil_enc_service_error(&csil_v.error)));
    csil_entries.push((cbor_text("stream_id"), cbor_text(&csil_v.stream_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a MediaFail from a decoded CBOR value tree.
fn csil_dec_media_fail(csil_root: &CsilCborValue) -> Result<MediaFail, CsilCborError> {
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("error"))?;
            Ok("error".to_string())
        };
        csil_decode(csil_field)?
    };
    let stream_id = {
        let csil_field = cbor_require(csil_root, "stream_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let error = {
        let csil_field = cbor_require(csil_root, "error")?;
        let csil_decode = csil_dec_service_error;
        csil_decode(csil_field)?
    };
    Ok(MediaFail {
        kind,
        stream_id,
        error,
    })
}

/// Encode a MediaFail to canonical CSIL CBOR bytes.
pub fn encode_media_fail(csil_v: &MediaFail) -> Vec<u8> {
    cbor_encode(&csil_enc_media_fail(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a MediaFail.
pub fn decode_media_fail(csil_data: &[u8]) -> Result<MediaFail, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_media_fail(&csil_root)
}

/// Build the canonical CBOR value tree for a AudioOutput.
fn csil_enc_audio_output(csil_v: &AudioOutput) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(5);
    csil_entries.push((cbor_text("channels"), cbor_uint(csil_v.channels)));
    csil_entries.push((cbor_text("is_default"), cbor_bool(csil_v.is_default)));
    csil_entries.push((cbor_text("os_device_id"), cbor_text(&csil_v.os_device_id)));
    csil_entries.push((
        cbor_text("sample_rates"),
        cbor_enc_array(&csil_v.sample_rates, |csil_elem| cbor_uint(*csil_elem)),
    ));
    if let Some(csil_inner) = &csil_v.friendly_name {
        csil_entries.push((cbor_text("friendly_name"), cbor_text(csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a AudioOutput from a decoded CBOR value tree.
fn csil_dec_audio_output(csil_root: &CsilCborValue) -> Result<AudioOutput, CsilCborError> {
    let os_device_id = {
        let csil_field = cbor_require(csil_root, "os_device_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let friendly_name = match cbor_map_get(csil_root, "friendly_name") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let channels = {
        let csil_field = cbor_require(csil_root, "channels")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let sample_rates = {
        let csil_field = cbor_require(csil_root, "sample_rates")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_u64);
        csil_decode(csil_field)?
    };
    let is_default = {
        let csil_field = cbor_require(csil_root, "is_default")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    Ok(AudioOutput {
        os_device_id,
        friendly_name,
        channels,
        sample_rates,
        is_default,
    })
}

/// Encode a AudioOutput to canonical CSIL CBOR bytes.
pub fn encode_audio_output(csil_v: &AudioOutput) -> Vec<u8> {
    cbor_encode(&csil_enc_audio_output(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a AudioOutput.
pub fn decode_audio_output(csil_data: &[u8]) -> Result<AudioOutput, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_audio_output(&csil_root)
}

/// Build the canonical CBOR value tree for a RegisterNodeRequest.
fn csil_enc_register_node_request(csil_v: &RegisterNodeRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((cbor_text("arch"), cbor_text(&csil_v.arch)));
    csil_entries.push((
        cbor_text("outputs"),
        cbor_enc_array(&csil_v.outputs, csil_enc_audio_output),
    ));
    csil_entries.push((cbor_text("hostname"), cbor_text(&csil_v.hostname)));
    csil_entries.push((cbor_text("platform"), cbor_text(&csil_v.platform)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a RegisterNodeRequest from a decoded CBOR value tree.
fn csil_dec_register_node_request(
    csil_root: &CsilCborValue,
) -> Result<RegisterNodeRequest, CsilCborError> {
    let hostname = {
        let csil_field = cbor_require(csil_root, "hostname")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let platform = {
        let csil_field = cbor_require(csil_root, "platform")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let arch = {
        let csil_field = cbor_require(csil_root, "arch")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let outputs = {
        let csil_field = cbor_require(csil_root, "outputs")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_audio_output);
        csil_decode(csil_field)?
    };
    Ok(RegisterNodeRequest {
        hostname,
        platform,
        arch,
        outputs,
    })
}

/// Encode a RegisterNodeRequest to canonical CSIL CBOR bytes.
pub fn encode_register_node_request(csil_v: &RegisterNodeRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_register_node_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a RegisterNodeRequest.
pub fn decode_register_node_request(
    csil_data: &[u8],
) -> Result<RegisterNodeRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_register_node_request(&csil_root)
}

/// Build the canonical CBOR value tree for a RegisterNodeResponse.
fn csil_enc_register_node_response(csil_v: &RegisterNodeResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("node_id"), cbor_text(&csil_v.node_id)));
    csil_entries.push((
        cbor_text("players"),
        cbor_enc_array(&csil_v.players, csil_enc_player),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a RegisterNodeResponse from a decoded CBOR value tree.
fn csil_dec_register_node_response(
    csil_root: &CsilCborValue,
) -> Result<RegisterNodeResponse, CsilCborError> {
    let node_id = {
        let csil_field = cbor_require(csil_root, "node_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let players = {
        let csil_field = cbor_require(csil_root, "players")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_player);
        csil_decode(csil_field)?
    };
    Ok(RegisterNodeResponse { node_id, players })
}

/// Encode a RegisterNodeResponse to canonical CSIL CBOR bytes.
pub fn encode_register_node_response(csil_v: &RegisterNodeResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_register_node_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a RegisterNodeResponse.
pub fn decode_register_node_response(
    csil_data: &[u8],
) -> Result<RegisterNodeResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_register_node_response(&csil_root)
}

/// Build the canonical CBOR value tree for a DirLoad.
fn csil_enc_dir_load(csil_v: &DirLoad) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(7);
    csil_entries.push((cbor_text("op"), cbor_text("load")));
    csil_entries.push((cbor_text("pref"), csil_enc_stream_pref(&csil_v.pref)));
    csil_entries.push((cbor_text("track_id"), cbor_text(&csil_v.track_id)));
    csil_entries.push((cbor_text("player_id"), cbor_text(&csil_v.player_id)));
    csil_entries.push((cbor_text("playback_id"), cbor_text(&csil_v.playback_id)));
    if let Some(csil_inner) = &csil_v.position_ms {
        csil_entries.push((cbor_text("position_ms"), cbor_uint(*csil_inner)));
    }
    csil_entries.push((cbor_text("queue_item_id"), cbor_uint(csil_v.queue_item_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a DirLoad from a decoded CBOR value tree.
fn csil_dec_dir_load(csil_root: &CsilCborValue) -> Result<DirLoad, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("load"))?;
            Ok("load".to_string())
        };
        csil_decode(csil_field)?
    };
    let player_id = {
        let csil_field = cbor_require(csil_root, "player_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let queue_item_id = {
        let csil_field = cbor_require(csil_root, "queue_item_id")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let playback_id = {
        let csil_field = cbor_require(csil_root, "playback_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let track_id = {
        let csil_field = cbor_require(csil_root, "track_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let pref = {
        let csil_field = cbor_require(csil_root, "pref")?;
        let csil_decode = csil_dec_stream_pref;
        csil_decode(csil_field)?
    };
    let position_ms = match cbor_map_get(csil_root, "position_ms") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(DirLoad {
        op,
        player_id,
        queue_item_id,
        playback_id,
        track_id,
        pref,
        position_ms,
    })
}

/// Encode a DirLoad to canonical CSIL CBOR bytes.
pub fn encode_dir_load(csil_v: &DirLoad) -> Vec<u8> {
    cbor_encode(&csil_enc_dir_load(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a DirLoad.
pub fn decode_dir_load(csil_data: &[u8]) -> Result<DirLoad, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_dir_load(&csil_root)
}

/// Build the canonical CBOR value tree for a DirPause.
fn csil_enc_dir_pause(csil_v: &DirPause) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("op"), cbor_text("pause")));
    csil_entries.push((cbor_text("player_id"), cbor_text(&csil_v.player_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a DirPause from a decoded CBOR value tree.
fn csil_dec_dir_pause(csil_root: &CsilCborValue) -> Result<DirPause, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("pause"))?;
            Ok("pause".to_string())
        };
        csil_decode(csil_field)?
    };
    let player_id = {
        let csil_field = cbor_require(csil_root, "player_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(DirPause { op, player_id })
}

/// Encode a DirPause to canonical CSIL CBOR bytes.
pub fn encode_dir_pause(csil_v: &DirPause) -> Vec<u8> {
    cbor_encode(&csil_enc_dir_pause(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a DirPause.
pub fn decode_dir_pause(csil_data: &[u8]) -> Result<DirPause, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_dir_pause(&csil_root)
}

/// Build the canonical CBOR value tree for a DirResume.
fn csil_enc_dir_resume(csil_v: &DirResume) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("op"), cbor_text("resume")));
    csil_entries.push((cbor_text("player_id"), cbor_text(&csil_v.player_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a DirResume from a decoded CBOR value tree.
fn csil_dec_dir_resume(csil_root: &CsilCborValue) -> Result<DirResume, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("resume"))?;
            Ok("resume".to_string())
        };
        csil_decode(csil_field)?
    };
    let player_id = {
        let csil_field = cbor_require(csil_root, "player_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(DirResume { op, player_id })
}

/// Encode a DirResume to canonical CSIL CBOR bytes.
pub fn encode_dir_resume(csil_v: &DirResume) -> Vec<u8> {
    cbor_encode(&csil_enc_dir_resume(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a DirResume.
pub fn decode_dir_resume(csil_data: &[u8]) -> Result<DirResume, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_dir_resume(&csil_root)
}

/// Build the canonical CBOR value tree for a DirStop.
fn csil_enc_dir_stop(csil_v: &DirStop) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("op"), cbor_text("stop")));
    csil_entries.push((cbor_text("player_id"), cbor_text(&csil_v.player_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a DirStop from a decoded CBOR value tree.
fn csil_dec_dir_stop(csil_root: &CsilCborValue) -> Result<DirStop, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("stop"))?;
            Ok("stop".to_string())
        };
        csil_decode(csil_field)?
    };
    let player_id = {
        let csil_field = cbor_require(csil_root, "player_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(DirStop { op, player_id })
}

/// Encode a DirStop to canonical CSIL CBOR bytes.
pub fn encode_dir_stop(csil_v: &DirStop) -> Vec<u8> {
    cbor_encode(&csil_enc_dir_stop(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a DirStop.
pub fn decode_dir_stop(csil_data: &[u8]) -> Result<DirStop, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_dir_stop(&csil_root)
}

/// Build the canonical CBOR value tree for a DirVolume.
fn csil_enc_dir_volume(csil_v: &DirVolume) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("op"), cbor_text("volume")));
    csil_entries.push((cbor_text("volume"), cbor_uint(csil_v.volume)));
    csil_entries.push((cbor_text("player_id"), cbor_text(&csil_v.player_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a DirVolume from a decoded CBOR value tree.
fn csil_dec_dir_volume(csil_root: &CsilCborValue) -> Result<DirVolume, CsilCborError> {
    let op = {
        let csil_field = cbor_require(csil_root, "op")?;
        let csil_decode = |csil_v| {
            cbor_expect_value(csil_v, &cbor_text("volume"))?;
            Ok("volume".to_string())
        };
        csil_decode(csil_field)?
    };
    let player_id = {
        let csil_field = cbor_require(csil_root, "player_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let volume = {
        let csil_field = cbor_require(csil_root, "volume")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(DirVolume {
        op,
        player_id,
        volume,
    })
}

/// Encode a DirVolume to canonical CSIL CBOR bytes.
pub fn encode_dir_volume(csil_v: &DirVolume) -> Vec<u8> {
    cbor_encode(&csil_enc_dir_volume(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a DirVolume.
pub fn decode_dir_volume(csil_data: &[u8]) -> Result<DirVolume, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_dir_volume(&csil_root)
}

/// Build the canonical CBOR value tree for a NodeReport.
fn csil_enc_node_report(csil_v: &NodeReport) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(8);
    if let Some(csil_inner) = &csil_v.error {
        csil_entries.push((cbor_text("error"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.event {
        csil_entries.push((cbor_text("event"), csil_enc_node_event(csil_inner)));
    }
    csil_entries.push((cbor_text("status"), csil_enc_player_status(&csil_v.status)));
    csil_entries.push((cbor_text("player_id"), cbor_text(&csil_v.player_id)));
    if let Some(csil_inner) = &csil_v.playback_id {
        csil_entries.push((cbor_text("playback_id"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.position_ms {
        csil_entries.push((cbor_text("position_ms"), cbor_uint(*csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.audio_blocked {
        csil_entries.push((cbor_text("audio_blocked"), cbor_bool(*csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.queue_item_id {
        csil_entries.push((cbor_text("queue_item_id"), cbor_uint(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a NodeReport from a decoded CBOR value tree.
fn csil_dec_node_report(csil_root: &CsilCborValue) -> Result<NodeReport, CsilCborError> {
    let player_id = {
        let csil_field = cbor_require(csil_root, "player_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let event = match cbor_map_get(csil_root, "event") {
        Some(csil_field) => {
            let csil_decode = csil_dec_node_event;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let status = {
        let csil_field = cbor_require(csil_root, "status")?;
        let csil_decode = csil_dec_player_status;
        csil_decode(csil_field)?
    };
    let queue_item_id = match cbor_map_get(csil_root, "queue_item_id") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let playback_id = match cbor_map_get(csil_root, "playback_id") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let position_ms = match cbor_map_get(csil_root, "position_ms") {
        Some(csil_field) => {
            let csil_decode = cbor_as_u64;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let error = match cbor_map_get(csil_root, "error") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let audio_blocked = match cbor_map_get(csil_root, "audio_blocked") {
        Some(csil_field) => {
            let csil_decode = cbor_as_bool;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(NodeReport {
        player_id,
        event,
        status,
        queue_item_id,
        playback_id,
        position_ms,
        error,
        audio_blocked,
    })
}

/// Encode a NodeReport to canonical CSIL CBOR bytes.
pub fn encode_node_report(csil_v: &NodeReport) -> Vec<u8> {
    cbor_encode(&csil_enc_node_report(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a NodeReport.
pub fn decode_node_report(csil_data: &[u8]) -> Result<NodeReport, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_node_report(&csil_root)
}

/// Build the canonical CBOR value tree for a Account.
fn csil_enc_account(csil_v: &Account) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(6);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((cbor_text("role"), csil_enc_role(&csil_v.role)));
    csil_entries.push((cbor_text("handle"), cbor_text(&csil_v.handle)));
    csil_entries.push((
        cbor_text("created_at"),
        csil_enc_timestamp(&csil_v.created_at),
    ));
    if let Some(csil_inner) = &csil_v.display_name {
        csil_entries.push((cbor_text("display_name"), cbor_text(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.can_edit_library {
        csil_entries.push((cbor_text("can_edit_library"), cbor_bool(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a Account from a decoded CBOR value tree.
fn csil_dec_account(csil_root: &CsilCborValue) -> Result<Account, CsilCborError> {
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let handle = {
        let csil_field = cbor_require(csil_root, "handle")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let display_name = match cbor_map_get(csil_root, "display_name") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let role = {
        let csil_field = cbor_require(csil_root, "role")?;
        let csil_decode = csil_dec_role;
        csil_decode(csil_field)?
    };
    let created_at = {
        let csil_field = cbor_require(csil_root, "created_at")?;
        let csil_decode = csil_as_timestamp;
        csil_decode(csil_field)?
    };
    let can_edit_library = match cbor_map_get(csil_root, "can_edit_library") {
        Some(csil_field) => {
            let csil_decode = cbor_as_bool;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(Account {
        id,
        handle,
        display_name,
        role,
        created_at,
        can_edit_library,
    })
}

/// Encode a Account to canonical CSIL CBOR bytes.
pub fn encode_account(csil_v: &Account) -> Vec<u8> {
    cbor_encode(&csil_enc_account(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a Account.
pub fn decode_account(csil_data: &[u8]) -> Result<Account, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_account(&csil_root)
}

/// Build the canonical CBOR value tree for a ListAccountsResponse.
fn csil_enc_list_accounts_response(csil_v: &ListAccountsResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((
        cbor_text("accounts"),
        cbor_enc_array(&csil_v.accounts, csil_enc_account),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ListAccountsResponse from a decoded CBOR value tree.
fn csil_dec_list_accounts_response(
    csil_root: &CsilCborValue,
) -> Result<ListAccountsResponse, CsilCborError> {
    let accounts = {
        let csil_field = cbor_require(csil_root, "accounts")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_account);
        csil_decode(csil_field)?
    };
    Ok(ListAccountsResponse { accounts })
}

/// Encode a ListAccountsResponse to canonical CSIL CBOR bytes.
pub fn encode_list_accounts_response(csil_v: &ListAccountsResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_list_accounts_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ListAccountsResponse.
pub fn decode_list_accounts_response(
    csil_data: &[u8],
) -> Result<ListAccountsResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_list_accounts_response(&csil_root)
}

/// Build the canonical CBOR value tree for a SetLibraryEditorRequest.
fn csil_enc_set_library_editor_request(csil_v: &SetLibraryEditorRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("enabled"), cbor_bool(csil_v.enabled)));
    csil_entries.push((cbor_text("account_id"), cbor_text(&csil_v.account_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a SetLibraryEditorRequest from a decoded CBOR value tree.
fn csil_dec_set_library_editor_request(
    csil_root: &CsilCborValue,
) -> Result<SetLibraryEditorRequest, CsilCborError> {
    let account_id = {
        let csil_field = cbor_require(csil_root, "account_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let enabled = {
        let csil_field = cbor_require(csil_root, "enabled")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    Ok(SetLibraryEditorRequest {
        account_id,
        enabled,
    })
}

/// Encode a SetLibraryEditorRequest to canonical CSIL CBOR bytes.
pub fn encode_set_library_editor_request(csil_v: &SetLibraryEditorRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_set_library_editor_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a SetLibraryEditorRequest.
pub fn decode_set_library_editor_request(
    csil_data: &[u8],
) -> Result<SetLibraryEditorRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_set_library_editor_request(&csil_root)
}

/// Build the canonical CBOR value tree for a SetRoleRequest.
fn csil_enc_set_role_request(csil_v: &SetRoleRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("role"), csil_enc_role(&csil_v.role)));
    csil_entries.push((cbor_text("account_id"), cbor_text(&csil_v.account_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a SetRoleRequest from a decoded CBOR value tree.
fn csil_dec_set_role_request(csil_root: &CsilCborValue) -> Result<SetRoleRequest, CsilCborError> {
    let account_id = {
        let csil_field = cbor_require(csil_root, "account_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let role = {
        let csil_field = cbor_require(csil_root, "role")?;
        let csil_decode = csil_dec_role;
        csil_decode(csil_field)?
    };
    Ok(SetRoleRequest { account_id, role })
}

/// Encode a SetRoleRequest to canonical CSIL CBOR bytes.
pub fn encode_set_role_request(csil_v: &SetRoleRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_set_role_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a SetRoleRequest.
pub fn decode_set_role_request(csil_data: &[u8]) -> Result<SetRoleRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_set_role_request(&csil_root)
}

/// Build the canonical CBOR value tree for a AdminDeleteAccountRequest.
fn csil_enc_admin_delete_account_request(csil_v: &AdminDeleteAccountRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("account_id"), cbor_text(&csil_v.account_id)));
    csil_entries.push((
        cbor_text("confirmation_handle"),
        cbor_text(&csil_v.confirmation_handle),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a AdminDeleteAccountRequest from a decoded CBOR value tree.
fn csil_dec_admin_delete_account_request(
    csil_root: &CsilCborValue,
) -> Result<AdminDeleteAccountRequest, CsilCborError> {
    let account_id = {
        let csil_field = cbor_require(csil_root, "account_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let confirmation_handle = {
        let csil_field = cbor_require(csil_root, "confirmation_handle")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(AdminDeleteAccountRequest {
        account_id,
        confirmation_handle,
    })
}

/// Encode a AdminDeleteAccountRequest to canonical CSIL CBOR bytes.
pub fn encode_admin_delete_account_request(csil_v: &AdminDeleteAccountRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_admin_delete_account_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a AdminDeleteAccountRequest.
pub fn decode_admin_delete_account_request(
    csil_data: &[u8],
) -> Result<AdminDeleteAccountRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_admin_delete_account_request(&csil_root)
}

/// Build the canonical CBOR value tree for a TrustDomainRequest.
fn csil_enc_trust_domain_request(csil_v: &TrustDomainRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("domain"), cbor_text(&csil_v.domain)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a TrustDomainRequest from a decoded CBOR value tree.
fn csil_dec_trust_domain_request(
    csil_root: &CsilCborValue,
) -> Result<TrustDomainRequest, CsilCborError> {
    let domain = {
        let csil_field = cbor_require(csil_root, "domain")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(TrustDomainRequest { domain })
}

/// Encode a TrustDomainRequest to canonical CSIL CBOR bytes.
pub fn encode_trust_domain_request(csil_v: &TrustDomainRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_trust_domain_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a TrustDomainRequest.
pub fn decode_trust_domain_request(csil_data: &[u8]) -> Result<TrustDomainRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_trust_domain_request(&csil_root)
}

/// Build the canonical CBOR value tree for a TrustedDomains.
fn csil_enc_trusted_domains(csil_v: &TrustedDomains) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((
        cbor_text("domains"),
        cbor_enc_array(&csil_v.domains, |csil_elem| cbor_text(csil_elem)),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a TrustedDomains from a decoded CBOR value tree.
fn csil_dec_trusted_domains(csil_root: &CsilCborValue) -> Result<TrustedDomains, CsilCborError> {
    let domains = {
        let csil_field = cbor_require(csil_root, "domains")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_text);
        csil_decode(csil_field)?
    };
    Ok(TrustedDomains { domains })
}

/// Encode a TrustedDomains to canonical CSIL CBOR bytes.
pub fn encode_trusted_domains(csil_v: &TrustedDomains) -> Vec<u8> {
    cbor_encode(&csil_enc_trusted_domains(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a TrustedDomains.
pub fn decode_trusted_domains(csil_data: &[u8]) -> Result<TrustedDomains, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_trusted_domains(&csil_root)
}

/// Build the canonical CBOR value tree for a TrustedIdentity.
fn csil_enc_trusted_identity(csil_v: &TrustedIdentity) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((cbor_text("domain"), cbor_text(&csil_v.domain)));
    if let Some(csil_inner) = &csil_v.handle {
        csil_entries.push((cbor_text("handle"), cbor_text(csil_inner)));
    }
    csil_entries.push((cbor_text("source"), cbor_text(&csil_v.source)));
    csil_entries.push((
        cbor_text("created_at"),
        csil_enc_timestamp(&csil_v.created_at),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a TrustedIdentity from a decoded CBOR value tree.
fn csil_dec_trusted_identity(csil_root: &CsilCborValue) -> Result<TrustedIdentity, CsilCborError> {
    let domain = {
        let csil_field = cbor_require(csil_root, "domain")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let handle = match cbor_map_get(csil_root, "handle") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let source = {
        let csil_field = cbor_require(csil_root, "source")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let created_at = {
        let csil_field = cbor_require(csil_root, "created_at")?;
        let csil_decode = csil_as_timestamp;
        csil_decode(csil_field)?
    };
    Ok(TrustedIdentity {
        domain,
        handle,
        source,
        created_at,
    })
}

/// Encode a TrustedIdentity to canonical CSIL CBOR bytes.
pub fn encode_trusted_identity(csil_v: &TrustedIdentity) -> Vec<u8> {
    cbor_encode(&csil_enc_trusted_identity(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a TrustedIdentity.
pub fn decode_trusted_identity(csil_data: &[u8]) -> Result<TrustedIdentity, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_trusted_identity(&csil_root)
}

/// Build the canonical CBOR value tree for a TrustedIdentities.
fn csil_enc_trusted_identities(csil_v: &TrustedIdentities) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((
        cbor_text("identities"),
        cbor_enc_array(&csil_v.identities, csil_enc_trusted_identity),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a TrustedIdentities from a decoded CBOR value tree.
fn csil_dec_trusted_identities(
    csil_root: &CsilCborValue,
) -> Result<TrustedIdentities, CsilCborError> {
    let identities = {
        let csil_field = cbor_require(csil_root, "identities")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_trusted_identity);
        csil_decode(csil_field)?
    };
    Ok(TrustedIdentities { identities })
}

/// Encode a TrustedIdentities to canonical CSIL CBOR bytes.
pub fn encode_trusted_identities(csil_v: &TrustedIdentities) -> Vec<u8> {
    cbor_encode(&csil_enc_trusted_identities(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a TrustedIdentities.
pub fn decode_trusted_identities(csil_data: &[u8]) -> Result<TrustedIdentities, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_trusted_identities(&csil_root)
}

/// Build the canonical CBOR value tree for a TrustIdentityRequest.
fn csil_enc_trust_identity_request(csil_v: &TrustIdentityRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("identity"), cbor_text(&csil_v.identity)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a TrustIdentityRequest from a decoded CBOR value tree.
fn csil_dec_trust_identity_request(
    csil_root: &CsilCborValue,
) -> Result<TrustIdentityRequest, CsilCborError> {
    let identity = {
        let csil_field = cbor_require(csil_root, "identity")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(TrustIdentityRequest { identity })
}

/// Encode a TrustIdentityRequest to canonical CSIL CBOR bytes.
pub fn encode_trust_identity_request(csil_v: &TrustIdentityRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_trust_identity_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a TrustIdentityRequest.
pub fn decode_trust_identity_request(
    csil_data: &[u8],
) -> Result<TrustIdentityRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_trust_identity_request(&csil_root)
}

/// Build the canonical CBOR value tree for a RevokeTrustedIdentityRequest.
fn csil_enc_revoke_trusted_identity_request(
    csil_v: &RevokeTrustedIdentityRequest,
) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("identity"), cbor_text(&csil_v.identity)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a RevokeTrustedIdentityRequest from a decoded CBOR value tree.
fn csil_dec_revoke_trusted_identity_request(
    csil_root: &CsilCborValue,
) -> Result<RevokeTrustedIdentityRequest, CsilCborError> {
    let identity = {
        let csil_field = cbor_require(csil_root, "identity")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(RevokeTrustedIdentityRequest { identity })
}

/// Encode a RevokeTrustedIdentityRequest to canonical CSIL CBOR bytes.
pub fn encode_revoke_trusted_identity_request(csil_v: &RevokeTrustedIdentityRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_revoke_trusted_identity_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a RevokeTrustedIdentityRequest.
pub fn decode_revoke_trusted_identity_request(
    csil_data: &[u8],
) -> Result<RevokeTrustedIdentityRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_revoke_trusted_identity_request(&csil_root)
}

/// Build the canonical CBOR value tree for a DeviceInfo.
fn csil_enc_device_info(csil_v: &DeviceInfo) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(6);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((cbor_text("enabled"), cbor_bool(csil_v.enabled)));
    csil_entries.push((
        cbor_text("group_ids"),
        cbor_enc_array(&csil_v.group_ids, |csil_elem| cbor_text(csil_elem)),
    ));
    csil_entries.push((cbor_text("is_default"), cbor_bool(csil_v.is_default)));
    csil_entries.push((cbor_text("os_device_id"), cbor_text(&csil_v.os_device_id)));
    csil_entries.push((cbor_text("friendly_name"), cbor_text(&csil_v.friendly_name)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a DeviceInfo from a decoded CBOR value tree.
fn csil_dec_device_info(csil_root: &CsilCborValue) -> Result<DeviceInfo, CsilCborError> {
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let os_device_id = {
        let csil_field = cbor_require(csil_root, "os_device_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let friendly_name = {
        let csil_field = cbor_require(csil_root, "friendly_name")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let is_default = {
        let csil_field = cbor_require(csil_root, "is_default")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    let enabled = {
        let csil_field = cbor_require(csil_root, "enabled")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    let group_ids = {
        let csil_field = cbor_require(csil_root, "group_ids")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_text);
        csil_decode(csil_field)?
    };
    Ok(DeviceInfo {
        id,
        os_device_id,
        friendly_name,
        is_default,
        enabled,
        group_ids,
    })
}

/// Encode a DeviceInfo to canonical CSIL CBOR bytes.
pub fn encode_device_info(csil_v: &DeviceInfo) -> Vec<u8> {
    cbor_encode(&csil_enc_device_info(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a DeviceInfo.
pub fn decode_device_info(csil_data: &[u8]) -> Result<DeviceInfo, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_device_info(&csil_root)
}

/// Build the canonical CBOR value tree for a NodeInfo.
fn csil_enc_node_info(csil_v: &NodeInfo) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(9);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((cbor_text("arch"), cbor_text(&csil_v.arch)));
    csil_entries.push((cbor_text("kind"), csil_enc_node_kind(&csil_v.kind)));
    csil_entries.push((
        cbor_text("devices"),
        cbor_enc_array(&csil_v.devices, csil_enc_device_info),
    ));
    csil_entries.push((cbor_text("hostname"), cbor_text(&csil_v.hostname)));
    csil_entries.push((cbor_text("platform"), cbor_text(&csil_v.platform)));
    if let Some(csil_inner) = &csil_v.last_seen {
        csil_entries.push((cbor_text("last_seen"), csil_enc_timestamp(csil_inner)));
    }
    csil_entries.push((
        cbor_text("audio_outputs"),
        csil_enc_audio_outputs_state(&csil_v.audio_outputs),
    ));
    csil_entries.push((cbor_text("friendly_name"), cbor_text(&csil_v.friendly_name)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a NodeInfo from a decoded CBOR value tree.
fn csil_dec_node_info(csil_root: &CsilCborValue) -> Result<NodeInfo, CsilCborError> {
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let kind = {
        let csil_field = cbor_require(csil_root, "kind")?;
        let csil_decode = csil_dec_node_kind;
        csil_decode(csil_field)?
    };
    let hostname = {
        let csil_field = cbor_require(csil_root, "hostname")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let friendly_name = {
        let csil_field = cbor_require(csil_root, "friendly_name")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let platform = {
        let csil_field = cbor_require(csil_root, "platform")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let arch = {
        let csil_field = cbor_require(csil_root, "arch")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let last_seen = match cbor_map_get(csil_root, "last_seen") {
        Some(csil_field) => {
            let csil_decode = csil_as_timestamp;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let audio_outputs = {
        let csil_field = cbor_require(csil_root, "audio_outputs")?;
        let csil_decode = csil_dec_audio_outputs_state;
        csil_decode(csil_field)?
    };
    let devices = {
        let csil_field = cbor_require(csil_root, "devices")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_device_info);
        csil_decode(csil_field)?
    };
    Ok(NodeInfo {
        id,
        kind,
        hostname,
        friendly_name,
        platform,
        arch,
        last_seen,
        audio_outputs,
        devices,
    })
}

/// Encode a NodeInfo to canonical CSIL CBOR bytes.
pub fn encode_node_info(csil_v: &NodeInfo) -> Vec<u8> {
    cbor_encode(&csil_enc_node_info(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a NodeInfo.
pub fn decode_node_info(csil_data: &[u8]) -> Result<NodeInfo, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_node_info(&csil_root)
}

/// Build the canonical CBOR value tree for a ListNodesResponse.
fn csil_enc_list_nodes_response(csil_v: &ListNodesResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((
        cbor_text("nodes"),
        cbor_enc_array(&csil_v.nodes, csil_enc_node_info),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ListNodesResponse from a decoded CBOR value tree.
fn csil_dec_list_nodes_response(
    csil_root: &CsilCborValue,
) -> Result<ListNodesResponse, CsilCborError> {
    let nodes = {
        let csil_field = cbor_require(csil_root, "nodes")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_node_info);
        csil_decode(csil_field)?
    };
    Ok(ListNodesResponse { nodes })
}

/// Encode a ListNodesResponse to canonical CSIL CBOR bytes.
pub fn encode_list_nodes_response(csil_v: &ListNodesResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_list_nodes_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ListNodesResponse.
pub fn decode_list_nodes_response(csil_data: &[u8]) -> Result<ListNodesResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_list_nodes_response(&csil_root)
}

/// Build the canonical CBOR value tree for a RenameNodeRequest.
fn csil_enc_rename_node_request(csil_v: &RenameNodeRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("node_id"), cbor_text(&csil_v.node_id)));
    csil_entries.push((cbor_text("friendly_name"), cbor_text(&csil_v.friendly_name)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a RenameNodeRequest from a decoded CBOR value tree.
fn csil_dec_rename_node_request(
    csil_root: &CsilCborValue,
) -> Result<RenameNodeRequest, CsilCborError> {
    let node_id = {
        let csil_field = cbor_require(csil_root, "node_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let friendly_name = {
        let csil_field = cbor_require(csil_root, "friendly_name")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(RenameNodeRequest {
        node_id,
        friendly_name,
    })
}

/// Encode a RenameNodeRequest to canonical CSIL CBOR bytes.
pub fn encode_rename_node_request(csil_v: &RenameNodeRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_rename_node_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a RenameNodeRequest.
pub fn decode_rename_node_request(csil_data: &[u8]) -> Result<RenameNodeRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_rename_node_request(&csil_root)
}

/// Build the canonical CBOR value tree for a RenameDeviceRequest.
fn csil_enc_rename_device_request(csil_v: &RenameDeviceRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("device_id"), cbor_text(&csil_v.device_id)));
    csil_entries.push((cbor_text("friendly_name"), cbor_text(&csil_v.friendly_name)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a RenameDeviceRequest from a decoded CBOR value tree.
fn csil_dec_rename_device_request(
    csil_root: &CsilCborValue,
) -> Result<RenameDeviceRequest, CsilCborError> {
    let device_id = {
        let csil_field = cbor_require(csil_root, "device_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let friendly_name = {
        let csil_field = cbor_require(csil_root, "friendly_name")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(RenameDeviceRequest {
        device_id,
        friendly_name,
    })
}

/// Encode a RenameDeviceRequest to canonical CSIL CBOR bytes.
pub fn encode_rename_device_request(csil_v: &RenameDeviceRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_rename_device_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a RenameDeviceRequest.
pub fn decode_rename_device_request(
    csil_data: &[u8],
) -> Result<RenameDeviceRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_rename_device_request(&csil_root)
}

/// Build the canonical CBOR value tree for a SetDeviceAccessRequest.
fn csil_enc_set_device_access_request(csil_v: &SetDeviceAccessRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("enabled"), cbor_bool(csil_v.enabled)));
    csil_entries.push((cbor_text("device_id"), cbor_text(&csil_v.device_id)));
    csil_entries.push((
        cbor_text("group_ids"),
        cbor_enc_array(&csil_v.group_ids, |csil_elem| cbor_text(csil_elem)),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a SetDeviceAccessRequest from a decoded CBOR value tree.
fn csil_dec_set_device_access_request(
    csil_root: &CsilCborValue,
) -> Result<SetDeviceAccessRequest, CsilCborError> {
    let device_id = {
        let csil_field = cbor_require(csil_root, "device_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let enabled = {
        let csil_field = cbor_require(csil_root, "enabled")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    let group_ids = {
        let csil_field = cbor_require(csil_root, "group_ids")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_text);
        csil_decode(csil_field)?
    };
    Ok(SetDeviceAccessRequest {
        device_id,
        enabled,
        group_ids,
    })
}

/// Encode a SetDeviceAccessRequest to canonical CSIL CBOR bytes.
pub fn encode_set_device_access_request(csil_v: &SetDeviceAccessRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_set_device_access_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a SetDeviceAccessRequest.
pub fn decode_set_device_access_request(
    csil_data: &[u8],
) -> Result<SetDeviceAccessRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_set_device_access_request(&csil_root)
}

/// Build the canonical CBOR value tree for a GroupInfo.
fn csil_enc_group_info(csil_v: &GroupInfo) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((cbor_text("name"), cbor_text(&csil_v.name)));
    csil_entries.push((
        cbor_text("member_account_ids"),
        cbor_enc_array(&csil_v.member_account_ids, |csil_elem| cbor_text(csil_elem)),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a GroupInfo from a decoded CBOR value tree.
fn csil_dec_group_info(csil_root: &CsilCborValue) -> Result<GroupInfo, CsilCborError> {
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let name = {
        let csil_field = cbor_require(csil_root, "name")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let member_account_ids = {
        let csil_field = cbor_require(csil_root, "member_account_ids")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_text);
        csil_decode(csil_field)?
    };
    Ok(GroupInfo {
        id,
        name,
        member_account_ids,
    })
}

/// Encode a GroupInfo to canonical CSIL CBOR bytes.
pub fn encode_group_info(csil_v: &GroupInfo) -> Vec<u8> {
    cbor_encode(&csil_enc_group_info(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a GroupInfo.
pub fn decode_group_info(csil_data: &[u8]) -> Result<GroupInfo, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_group_info(&csil_root)
}

/// Build the canonical CBOR value tree for a ListGroupsResponse.
fn csil_enc_list_groups_response(csil_v: &ListGroupsResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((
        cbor_text("groups"),
        cbor_enc_array(&csil_v.groups, csil_enc_group_info),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ListGroupsResponse from a decoded CBOR value tree.
fn csil_dec_list_groups_response(
    csil_root: &CsilCborValue,
) -> Result<ListGroupsResponse, CsilCborError> {
    let groups = {
        let csil_field = cbor_require(csil_root, "groups")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_group_info);
        csil_decode(csil_field)?
    };
    Ok(ListGroupsResponse { groups })
}

/// Encode a ListGroupsResponse to canonical CSIL CBOR bytes.
pub fn encode_list_groups_response(csil_v: &ListGroupsResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_list_groups_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ListGroupsResponse.
pub fn decode_list_groups_response(csil_data: &[u8]) -> Result<ListGroupsResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_list_groups_response(&csil_root)
}

/// Build the canonical CBOR value tree for a CreateGroupRequest.
fn csil_enc_create_group_request(csil_v: &CreateGroupRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("name"), cbor_text(&csil_v.name)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CreateGroupRequest from a decoded CBOR value tree.
fn csil_dec_create_group_request(
    csil_root: &CsilCborValue,
) -> Result<CreateGroupRequest, CsilCborError> {
    let name = {
        let csil_field = cbor_require(csil_root, "name")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(CreateGroupRequest { name })
}

/// Encode a CreateGroupRequest to canonical CSIL CBOR bytes.
pub fn encode_create_group_request(csil_v: &CreateGroupRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_create_group_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CreateGroupRequest.
pub fn decode_create_group_request(csil_data: &[u8]) -> Result<CreateGroupRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_create_group_request(&csil_root)
}

/// Build the canonical CBOR value tree for a SetGroupMembersRequest.
fn csil_enc_set_group_members_request(csil_v: &SetGroupMembersRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("group_id"), cbor_text(&csil_v.group_id)));
    csil_entries.push((
        cbor_text("member_account_ids"),
        cbor_enc_array(&csil_v.member_account_ids, |csil_elem| cbor_text(csil_elem)),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a SetGroupMembersRequest from a decoded CBOR value tree.
fn csil_dec_set_group_members_request(
    csil_root: &CsilCborValue,
) -> Result<SetGroupMembersRequest, CsilCborError> {
    let group_id = {
        let csil_field = cbor_require(csil_root, "group_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let member_account_ids = {
        let csil_field = cbor_require(csil_root, "member_account_ids")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_text);
        csil_decode(csil_field)?
    };
    Ok(SetGroupMembersRequest {
        group_id,
        member_account_ids,
    })
}

/// Encode a SetGroupMembersRequest to canonical CSIL CBOR bytes.
pub fn encode_set_group_members_request(csil_v: &SetGroupMembersRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_set_group_members_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a SetGroupMembersRequest.
pub fn decode_set_group_members_request(
    csil_data: &[u8],
) -> Result<SetGroupMembersRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_set_group_members_request(&csil_root)
}

/// Build the canonical CBOR value tree for a DeleteGroupRequest.
fn csil_enc_delete_group_request(csil_v: &DeleteGroupRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("group_id"), cbor_text(&csil_v.group_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a DeleteGroupRequest from a decoded CBOR value tree.
fn csil_dec_delete_group_request(
    csil_root: &CsilCborValue,
) -> Result<DeleteGroupRequest, CsilCborError> {
    let group_id = {
        let csil_field = cbor_require(csil_root, "group_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(DeleteGroupRequest { group_id })
}

/// Encode a DeleteGroupRequest to canonical CSIL CBOR bytes.
pub fn encode_delete_group_request(csil_v: &DeleteGroupRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_delete_group_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a DeleteGroupRequest.
pub fn decode_delete_group_request(csil_data: &[u8]) -> Result<DeleteGroupRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_delete_group_request(&csil_root)
}

/// Build the canonical CBOR value tree for a SatelliteTokenInfo.
fn csil_enc_satellite_token_info(csil_v: &SatelliteTokenInfo) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(5);
    csil_entries.push((cbor_text("id"), cbor_text(&csil_v.id)));
    csil_entries.push((cbor_text("name"), cbor_text(&csil_v.name)));
    csil_entries.push((
        cbor_text("created_at"),
        csil_enc_timestamp(&csil_v.created_at),
    ));
    csil_entries.push((
        cbor_text("default_enabled"),
        cbor_bool(csil_v.default_enabled),
    ));
    csil_entries.push((
        cbor_text("default_group_ids"),
        cbor_enc_array(&csil_v.default_group_ids, |csil_elem| cbor_text(csil_elem)),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a SatelliteTokenInfo from a decoded CBOR value tree.
fn csil_dec_satellite_token_info(
    csil_root: &CsilCborValue,
) -> Result<SatelliteTokenInfo, CsilCborError> {
    let id = {
        let csil_field = cbor_require(csil_root, "id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let name = {
        let csil_field = cbor_require(csil_root, "name")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let default_enabled = {
        let csil_field = cbor_require(csil_root, "default_enabled")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    let default_group_ids = {
        let csil_field = cbor_require(csil_root, "default_group_ids")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_text);
        csil_decode(csil_field)?
    };
    let created_at = {
        let csil_field = cbor_require(csil_root, "created_at")?;
        let csil_decode = csil_as_timestamp;
        csil_decode(csil_field)?
    };
    Ok(SatelliteTokenInfo {
        id,
        name,
        default_enabled,
        default_group_ids,
        created_at,
    })
}

/// Encode a SatelliteTokenInfo to canonical CSIL CBOR bytes.
pub fn encode_satellite_token_info(csil_v: &SatelliteTokenInfo) -> Vec<u8> {
    cbor_encode(&csil_enc_satellite_token_info(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a SatelliteTokenInfo.
pub fn decode_satellite_token_info(csil_data: &[u8]) -> Result<SatelliteTokenInfo, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_satellite_token_info(&csil_root)
}

/// Build the canonical CBOR value tree for a ListSatelliteTokensResponse.
fn csil_enc_list_satellite_tokens_response(csil_v: &ListSatelliteTokensResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((
        cbor_text("satellites"),
        cbor_enc_array(&csil_v.satellites, csil_enc_satellite_token_info),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ListSatelliteTokensResponse from a decoded CBOR value tree.
fn csil_dec_list_satellite_tokens_response(
    csil_root: &CsilCborValue,
) -> Result<ListSatelliteTokensResponse, CsilCborError> {
    let satellites = {
        let csil_field = cbor_require(csil_root, "satellites")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_satellite_token_info);
        csil_decode(csil_field)?
    };
    Ok(ListSatelliteTokensResponse { satellites })
}

/// Encode a ListSatelliteTokensResponse to canonical CSIL CBOR bytes.
pub fn encode_list_satellite_tokens_response(csil_v: &ListSatelliteTokensResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_list_satellite_tokens_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ListSatelliteTokensResponse.
pub fn decode_list_satellite_tokens_response(
    csil_data: &[u8],
) -> Result<ListSatelliteTokensResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_list_satellite_tokens_response(&csil_root)
}

/// Build the canonical CBOR value tree for a CreateNodeTokenRequest.
fn csil_enc_create_node_token_request(csil_v: &CreateNodeTokenRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    if let Some(csil_inner) = &csil_v.label {
        csil_entries.push((cbor_text("label"), cbor_text(csil_inner)));
    }
    csil_entries.push((
        cbor_text("default_enabled"),
        cbor_bool(csil_v.default_enabled),
    ));
    csil_entries.push((
        cbor_text("default_group_ids"),
        cbor_enc_array(&csil_v.default_group_ids, |csil_elem| cbor_text(csil_elem)),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CreateNodeTokenRequest from a decoded CBOR value tree.
fn csil_dec_create_node_token_request(
    csil_root: &CsilCborValue,
) -> Result<CreateNodeTokenRequest, CsilCborError> {
    let label = match cbor_map_get(csil_root, "label") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let default_enabled = {
        let csil_field = cbor_require(csil_root, "default_enabled")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    let default_group_ids = {
        let csil_field = cbor_require(csil_root, "default_group_ids")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_text);
        csil_decode(csil_field)?
    };
    Ok(CreateNodeTokenRequest {
        label,
        default_enabled,
        default_group_ids,
    })
}

/// Encode a CreateNodeTokenRequest to canonical CSIL CBOR bytes.
pub fn encode_create_node_token_request(csil_v: &CreateNodeTokenRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_create_node_token_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CreateNodeTokenRequest.
pub fn decode_create_node_token_request(
    csil_data: &[u8],
) -> Result<CreateNodeTokenRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_create_node_token_request(&csil_root)
}

/// Build the canonical CBOR value tree for a NodeTokenResult.
fn csil_enc_node_token_result(csil_v: &NodeTokenResult) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((cbor_text("token"), cbor_text(&csil_v.token)));
    csil_entries.push((
        cbor_text("satellite"),
        csil_enc_satellite_token_info(&csil_v.satellite),
    ));
    csil_entries.push((
        cbor_text("fingerprints"),
        cbor_enc_array(&csil_v.fingerprints, |csil_elem| cbor_text(csil_elem)),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a NodeTokenResult from a decoded CBOR value tree.
fn csil_dec_node_token_result(csil_root: &CsilCborValue) -> Result<NodeTokenResult, CsilCborError> {
    let token = {
        let csil_field = cbor_require(csil_root, "token")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let fingerprints = {
        let csil_field = cbor_require(csil_root, "fingerprints")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, cbor_as_text);
        csil_decode(csil_field)?
    };
    let satellite = {
        let csil_field = cbor_require(csil_root, "satellite")?;
        let csil_decode = csil_dec_satellite_token_info;
        csil_decode(csil_field)?
    };
    Ok(NodeTokenResult {
        token,
        fingerprints,
        satellite,
    })
}

/// Encode a NodeTokenResult to canonical CSIL CBOR bytes.
pub fn encode_node_token_result(csil_v: &NodeTokenResult) -> Vec<u8> {
    cbor_encode(&csil_enc_node_token_result(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a NodeTokenResult.
pub fn decode_node_token_result(csil_data: &[u8]) -> Result<NodeTokenResult, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_node_token_result(&csil_root)
}

/// Build the canonical CBOR value tree for a RevokeSatelliteTokenRequest.
fn csil_enc_revoke_satellite_token_request(csil_v: &RevokeSatelliteTokenRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("satellite_id"), cbor_text(&csil_v.satellite_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a RevokeSatelliteTokenRequest from a decoded CBOR value tree.
fn csil_dec_revoke_satellite_token_request(
    csil_root: &CsilCborValue,
) -> Result<RevokeSatelliteTokenRequest, CsilCborError> {
    let satellite_id = {
        let csil_field = cbor_require(csil_root, "satellite_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(RevokeSatelliteTokenRequest { satellite_id })
}

/// Encode a RevokeSatelliteTokenRequest to canonical CSIL CBOR bytes.
pub fn encode_revoke_satellite_token_request(csil_v: &RevokeSatelliteTokenRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_revoke_satellite_token_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a RevokeSatelliteTokenRequest.
pub fn decode_revoke_satellite_token_request(
    csil_data: &[u8],
) -> Result<RevokeSatelliteTokenRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_revoke_satellite_token_request(&csil_root)
}

/// Build the canonical CBOR value tree for a ImportTrackRequest.
fn csil_enc_import_track_request(csil_v: &ImportTrackRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(5);
    csil_entries.push((cbor_text("data"), cbor_bytes(&csil_v.data)));
    if let Some(csil_inner) = &csil_v.library {
        csil_entries.push((cbor_text("library"), csil_enc_library(csil_inner)));
    }
    if let Some(csil_inner) = &csil_v.content_hash {
        csil_entries.push((cbor_text("content_hash"), cbor_text(csil_inner)));
    }
    csil_entries.push((cbor_text("content_type"), cbor_text(&csil_v.content_type)));
    csil_entries.push((
        cbor_text("root_relative_path"),
        cbor_text(&csil_v.root_relative_path),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ImportTrackRequest from a decoded CBOR value tree.
fn csil_dec_import_track_request(
    csil_root: &CsilCborValue,
) -> Result<ImportTrackRequest, CsilCborError> {
    let library = match cbor_map_get(csil_root, "library") {
        Some(csil_field) => {
            let csil_decode = csil_dec_library;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let root_relative_path = {
        let csil_field = cbor_require(csil_root, "root_relative_path")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let content_type = {
        let csil_field = cbor_require(csil_root, "content_type")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let content_hash = match cbor_map_get(csil_root, "content_hash") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let data = {
        let csil_field = cbor_require(csil_root, "data")?;
        let csil_decode = cbor_as_bytes;
        csil_decode(csil_field)?
    };
    Ok(ImportTrackRequest {
        library,
        root_relative_path,
        content_type,
        content_hash,
        data,
    })
}

/// Encode a ImportTrackRequest to canonical CSIL CBOR bytes.
pub fn encode_import_track_request(csil_v: &ImportTrackRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_import_track_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ImportTrackRequest.
pub fn decode_import_track_request(csil_data: &[u8]) -> Result<ImportTrackRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_import_track_request(&csil_root)
}

/// Build the canonical CBOR value tree for a ImportResult.
fn csil_enc_import_result(csil_v: &ImportResult) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    if let Some(csil_inner) = &csil_v.track {
        csil_entries.push((cbor_text("track"), csil_enc_track(csil_inner)));
    }
    csil_entries.push((cbor_text("imported"), cbor_bool(csil_v.imported)));
    if let Some(csil_inner) = &csil_v.track_id {
        csil_entries.push((cbor_text("track_id"), cbor_text(csil_inner)));
    }
    csil_entries.push((
        cbor_text("skipped_existing"),
        cbor_bool(csil_v.skipped_existing),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ImportResult from a decoded CBOR value tree.
fn csil_dec_import_result(csil_root: &CsilCborValue) -> Result<ImportResult, CsilCborError> {
    let imported = {
        let csil_field = cbor_require(csil_root, "imported")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    let track_id = match cbor_map_get(csil_root, "track_id") {
        Some(csil_field) => {
            let csil_decode = cbor_as_text;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let track = match cbor_map_get(csil_root, "track") {
        Some(csil_field) => {
            let csil_decode = csil_dec_track;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let skipped_existing = {
        let csil_field = cbor_require(csil_root, "skipped_existing")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    Ok(ImportResult {
        imported,
        track_id,
        track,
        skipped_existing,
    })
}

/// Encode a ImportResult to canonical CSIL CBOR bytes.
pub fn encode_import_result(csil_v: &ImportResult) -> Vec<u8> {
    cbor_encode(&csil_enc_import_result(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ImportResult.
pub fn decode_import_result(csil_data: &[u8]) -> Result<ImportResult, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_import_result(&csil_root)
}

/// Build the canonical CBOR value tree for a MissingChunk.
fn csil_enc_missing_chunk(csil_v: &MissingChunk) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("file_index"), cbor_uint(csil_v.file_index)));
    csil_entries.push((cbor_text("chunk_index"), cbor_uint(csil_v.chunk_index)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a MissingChunk from a decoded CBOR value tree.
fn csil_dec_missing_chunk(csil_root: &CsilCborValue) -> Result<MissingChunk, CsilCborError> {
    let file_index = {
        let csil_field = cbor_require(csil_root, "file_index")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let chunk_index = {
        let csil_field = cbor_require(csil_root, "chunk_index")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(MissingChunk {
        file_index,
        chunk_index,
    })
}

/// Encode a MissingChunk to canonical CSIL CBOR bytes.
pub fn encode_missing_chunk(csil_v: &MissingChunk) -> Vec<u8> {
    cbor_encode(&csil_enc_missing_chunk(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a MissingChunk.
pub fn decode_missing_chunk(csil_data: &[u8]) -> Result<MissingChunk, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_missing_chunk(&csil_root)
}

/// Build the canonical CBOR value tree for a BeginImportRequest.
fn csil_enc_begin_import_request(csil_v: &BeginImportRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(3);
    csil_entries.push((
        cbor_text("files"),
        cbor_enc_array(&csil_v.files, csil_enc_transfer_file),
    ));
    if let Some(csil_inner) = &csil_v.library {
        csil_entries.push((cbor_text("library"), csil_enc_library(csil_inner)));
    }
    csil_entries.push((
        cbor_text("track_file_index"),
        cbor_uint(csil_v.track_file_index),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a BeginImportRequest from a decoded CBOR value tree.
fn csil_dec_begin_import_request(
    csil_root: &CsilCborValue,
) -> Result<BeginImportRequest, CsilCborError> {
    let library = match cbor_map_get(csil_root, "library") {
        Some(csil_field) => {
            let csil_decode = csil_dec_library;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    let track_file_index = {
        let csil_field = cbor_require(csil_root, "track_file_index")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let files = {
        let csil_field = cbor_require(csil_root, "files")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_transfer_file);
        csil_decode(csil_field)?
    };
    Ok(BeginImportRequest {
        library,
        track_file_index,
        files,
    })
}

/// Encode a BeginImportRequest to canonical CSIL CBOR bytes.
pub fn encode_begin_import_request(csil_v: &BeginImportRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_begin_import_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a BeginImportRequest.
pub fn decode_begin_import_request(csil_data: &[u8]) -> Result<BeginImportRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_begin_import_request(&csil_root)
}

/// Build the canonical CBOR value tree for a BeginImportResult.
fn csil_enc_begin_import_result(csil_v: &BeginImportResult) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("transfer_id"), cbor_text(&csil_v.transfer_id)));
    csil_entries.push((
        cbor_text("missing_chunks"),
        cbor_enc_array(&csil_v.missing_chunks, csil_enc_missing_chunk),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a BeginImportResult from a decoded CBOR value tree.
fn csil_dec_begin_import_result(
    csil_root: &CsilCborValue,
) -> Result<BeginImportResult, CsilCborError> {
    let transfer_id = {
        let csil_field = cbor_require(csil_root, "transfer_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let missing_chunks = {
        let csil_field = cbor_require(csil_root, "missing_chunks")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_missing_chunk);
        csil_decode(csil_field)?
    };
    Ok(BeginImportResult {
        transfer_id,
        missing_chunks,
    })
}

/// Encode a BeginImportResult to canonical CSIL CBOR bytes.
pub fn encode_begin_import_result(csil_v: &BeginImportResult) -> Vec<u8> {
    cbor_encode(&csil_enc_begin_import_result(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a BeginImportResult.
pub fn decode_begin_import_result(csil_data: &[u8]) -> Result<BeginImportResult, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_begin_import_result(&csil_root)
}

/// Build the canonical CBOR value tree for a ImportChunkRequest.
fn csil_enc_import_chunk_request(csil_v: &ImportChunkRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(4);
    csil_entries.push((cbor_text("data"), cbor_bytes(&csil_v.data)));
    csil_entries.push((cbor_text("file_index"), cbor_uint(csil_v.file_index)));
    csil_entries.push((cbor_text("chunk_index"), cbor_uint(csil_v.chunk_index)));
    csil_entries.push((cbor_text("transfer_id"), cbor_text(&csil_v.transfer_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ImportChunkRequest from a decoded CBOR value tree.
fn csil_dec_import_chunk_request(
    csil_root: &CsilCborValue,
) -> Result<ImportChunkRequest, CsilCborError> {
    let transfer_id = {
        let csil_field = cbor_require(csil_root, "transfer_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let file_index = {
        let csil_field = cbor_require(csil_root, "file_index")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let chunk_index = {
        let csil_field = cbor_require(csil_root, "chunk_index")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    let data = {
        let csil_field = cbor_require(csil_root, "data")?;
        let csil_decode = cbor_as_bytes;
        csil_decode(csil_field)?
    };
    Ok(ImportChunkRequest {
        transfer_id,
        file_index,
        chunk_index,
        data,
    })
}

/// Encode a ImportChunkRequest to canonical CSIL CBOR bytes.
pub fn encode_import_chunk_request(csil_v: &ImportChunkRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_import_chunk_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ImportChunkRequest.
pub fn decode_import_chunk_request(csil_data: &[u8]) -> Result<ImportChunkRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_import_chunk_request(&csil_root)
}

/// Build the canonical CBOR value tree for a FinishImportRequest.
fn csil_enc_finish_import_request(csil_v: &FinishImportRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("transfer_id"), cbor_text(&csil_v.transfer_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a FinishImportRequest from a decoded CBOR value tree.
fn csil_dec_finish_import_request(
    csil_root: &CsilCborValue,
) -> Result<FinishImportRequest, CsilCborError> {
    let transfer_id = {
        let csil_field = cbor_require(csil_root, "transfer_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(FinishImportRequest { transfer_id })
}

/// Encode a FinishImportRequest to canonical CSIL CBOR bytes.
pub fn encode_finish_import_request(csil_v: &FinishImportRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_finish_import_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a FinishImportRequest.
pub fn decode_finish_import_request(
    csil_data: &[u8],
) -> Result<FinishImportRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_finish_import_request(&csil_root)
}

/// Build the canonical CBOR value tree for a CancelImportRequest.
fn csil_enc_cancel_import_request(csil_v: &CancelImportRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((cbor_text("transfer_id"), cbor_text(&csil_v.transfer_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a CancelImportRequest from a decoded CBOR value tree.
fn csil_dec_cancel_import_request(
    csil_root: &CsilCborValue,
) -> Result<CancelImportRequest, CsilCborError> {
    let transfer_id = {
        let csil_field = cbor_require(csil_root, "transfer_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(CancelImportRequest { transfer_id })
}

/// Encode a CancelImportRequest to canonical CSIL CBOR bytes.
pub fn encode_cancel_import_request(csil_v: &CancelImportRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_cancel_import_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a CancelImportRequest.
pub fn decode_cancel_import_request(
    csil_data: &[u8],
) -> Result<CancelImportRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_cancel_import_request(&csil_root)
}

/// Build the canonical CBOR value tree for a Settings.
fn csil_enc_settings(csil_v: &Settings) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    csil_entries.push((
        cbor_text("entries"),
        cbor_enc_map(
            &csil_v.entries,
            |csil_mk| cbor_text(csil_mk),
            |csil_mv| cbor_text(csil_mv),
        ),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a Settings from a decoded CBOR value tree.
fn csil_dec_settings(csil_root: &CsilCborValue) -> Result<Settings, CsilCborError> {
    let entries = {
        let csil_field = cbor_require(csil_root, "entries")?;
        let csil_decode = |csil_v| cbor_dec_map(csil_v, cbor_as_text, cbor_as_text);
        csil_decode(csil_field)?
    };
    Ok(Settings { entries })
}

/// Encode a Settings to canonical CSIL CBOR bytes.
pub fn encode_settings(csil_v: &Settings) -> Vec<u8> {
    cbor_encode(&csil_enc_settings(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a Settings.
pub fn decode_settings(csil_data: &[u8]) -> Result<Settings, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_settings(&csil_root)
}

/// Build the canonical CBOR value tree for a SetSettingRequest.
fn csil_enc_set_setting_request(csil_v: &SetSettingRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("key"), cbor_text(&csil_v.key)));
    csil_entries.push((cbor_text("value"), cbor_text(&csil_v.value)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a SetSettingRequest from a decoded CBOR value tree.
fn csil_dec_set_setting_request(
    csil_root: &CsilCborValue,
) -> Result<SetSettingRequest, CsilCborError> {
    let key = {
        let csil_field = cbor_require(csil_root, "key")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let value = {
        let csil_field = cbor_require(csil_root, "value")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    Ok(SetSettingRequest { key, value })
}

/// Encode a SetSettingRequest to canonical CSIL CBOR bytes.
pub fn encode_set_setting_request(csil_v: &SetSettingRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_set_setting_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a SetSettingRequest.
pub fn decode_set_setting_request(csil_data: &[u8]) -> Result<SetSettingRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_set_setting_request(&csil_root)
}

/// Build the canonical CBOR value tree for a LibraryResyncStatus.
fn csil_enc_library_resync_status(csil_v: &LibraryResyncStatus) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("running"), cbor_bool(csil_v.running)));
    csil_entries.push((cbor_text("started"), cbor_bool(csil_v.started)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a LibraryResyncStatus from a decoded CBOR value tree.
fn csil_dec_library_resync_status(
    csil_root: &CsilCborValue,
) -> Result<LibraryResyncStatus, CsilCborError> {
    let running = {
        let csil_field = cbor_require(csil_root, "running")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    let started = {
        let csil_field = cbor_require(csil_root, "started")?;
        let csil_decode = cbor_as_bool;
        csil_decode(csil_field)?
    };
    Ok(LibraryResyncStatus { running, started })
}

/// Encode a LibraryResyncStatus to canonical CSIL CBOR bytes.
pub fn encode_library_resync_status(csil_v: &LibraryResyncStatus) -> Vec<u8> {
    cbor_encode(&csil_enc_library_resync_status(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a LibraryResyncStatus.
pub fn decode_library_resync_status(
    csil_data: &[u8],
) -> Result<LibraryResyncStatus, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_library_resync_status(&csil_root)
}

/// Build the canonical CBOR value tree for a ListContentReportsResponse.
fn csil_enc_list_content_reports_response(csil_v: &ListContentReportsResponse) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("total"), cbor_uint(csil_v.total)));
    csil_entries.push((
        cbor_text("reports"),
        cbor_enc_array(&csil_v.reports, csil_enc_content_report),
    ));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a ListContentReportsResponse from a decoded CBOR value tree.
fn csil_dec_list_content_reports_response(
    csil_root: &CsilCborValue,
) -> Result<ListContentReportsResponse, CsilCborError> {
    let reports = {
        let csil_field = cbor_require(csil_root, "reports")?;
        let csil_decode = |csil_v| cbor_dec_array(csil_v, csil_dec_content_report);
        csil_decode(csil_field)?
    };
    let total = {
        let csil_field = cbor_require(csil_root, "total")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(ListContentReportsResponse { reports, total })
}

/// Encode a ListContentReportsResponse to canonical CSIL CBOR bytes.
pub fn encode_list_content_reports_response(csil_v: &ListContentReportsResponse) -> Vec<u8> {
    cbor_encode(&csil_enc_list_content_reports_response(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a ListContentReportsResponse.
pub fn decode_list_content_reports_response(
    csil_data: &[u8],
) -> Result<ListContentReportsResponse, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_list_content_reports_response(&csil_root)
}

/// Build the canonical CBOR value tree for a UpdateContentReportStatusRequest.
fn csil_enc_update_content_report_status_request(
    csil_v: &UpdateContentReportStatusRequest,
) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((
        cbor_text("status"),
        csil_enc_content_report_status(&csil_v.status),
    ));
    csil_entries.push((cbor_text("report_id"), cbor_text(&csil_v.report_id)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a UpdateContentReportStatusRequest from a decoded CBOR value tree.
fn csil_dec_update_content_report_status_request(
    csil_root: &CsilCborValue,
) -> Result<UpdateContentReportStatusRequest, CsilCborError> {
    let report_id = {
        let csil_field = cbor_require(csil_root, "report_id")?;
        let csil_decode = cbor_as_text;
        csil_decode(csil_field)?
    };
    let status = {
        let csil_field = cbor_require(csil_root, "status")?;
        let csil_decode = csil_dec_content_report_status;
        csil_decode(csil_field)?
    };
    Ok(UpdateContentReportStatusRequest { report_id, status })
}

/// Encode a UpdateContentReportStatusRequest to canonical CSIL CBOR bytes.
pub fn encode_update_content_report_status_request(
    csil_v: &UpdateContentReportStatusRequest,
) -> Vec<u8> {
    cbor_encode(&csil_enc_update_content_report_status_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a UpdateContentReportStatusRequest.
pub fn decode_update_content_report_status_request(
    csil_data: &[u8],
) -> Result<UpdateContentReportStatusRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_update_content_report_status_request(&csil_root)
}

/// Build the canonical CBOR value tree for a WatchChangesRequest.
fn csil_enc_watch_changes_request(csil_v: &WatchChangesRequest) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(1);
    if let Some(csil_inner) = &csil_v.active {
        csil_entries.push((cbor_text("active"), cbor_bool(*csil_inner)));
    }
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a WatchChangesRequest from a decoded CBOR value tree.
fn csil_dec_watch_changes_request(
    csil_root: &CsilCborValue,
) -> Result<WatchChangesRequest, CsilCborError> {
    let active = match cbor_map_get(csil_root, "active") {
        Some(csil_field) => {
            let csil_decode = cbor_as_bool;
            Some(csil_decode(csil_field)?)
        }
        None => None,
    };
    Ok(WatchChangesRequest { active })
}

/// Encode a WatchChangesRequest to canonical CSIL CBOR bytes.
pub fn encode_watch_changes_request(csil_v: &WatchChangesRequest) -> Vec<u8> {
    cbor_encode(&csil_enc_watch_changes_request(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a WatchChangesRequest.
pub fn decode_watch_changes_request(
    csil_data: &[u8],
) -> Result<WatchChangesRequest, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_watch_changes_request(&csil_root)
}

/// Build the canonical CBOR value tree for a DataChange.
fn csil_enc_data_change(csil_v: &DataChange) -> CsilCborValue {
    let mut csil_entries: Vec<(CsilCborValue, CsilCborValue)> = Vec::with_capacity(2);
    csil_entries.push((cbor_text("topic"), csil_enc_change_topic(&csil_v.topic)));
    csil_entries.push((cbor_text("revision"), cbor_uint(csil_v.revision)));
    CsilCborValue::Map(csil_entries)
}

/// Reconstruct a DataChange from a decoded CBOR value tree.
fn csil_dec_data_change(csil_root: &CsilCborValue) -> Result<DataChange, CsilCborError> {
    let topic = {
        let csil_field = cbor_require(csil_root, "topic")?;
        let csil_decode = csil_dec_change_topic;
        csil_decode(csil_field)?
    };
    let revision = {
        let csil_field = cbor_require(csil_root, "revision")?;
        let csil_decode = cbor_as_u64;
        csil_decode(csil_field)?
    };
    Ok(DataChange { topic, revision })
}

/// Encode a DataChange to canonical CSIL CBOR bytes.
pub fn encode_data_change(csil_v: &DataChange) -> Vec<u8> {
    cbor_encode(&csil_enc_data_change(csil_v))
}

/// Decode canonical CSIL CBOR bytes into a DataChange.
pub fn decode_data_change(csil_data: &[u8]) -> Result<DataChange, CsilCborError> {
    let csil_root = cbor_decode(csil_data)?;
    csil_dec_data_change(&csil_root)
}

/// Encode a Role enum as its CBOR value.
fn csil_enc_role(csil_v: &Role) -> CsilCborValue {
    match csil_v {
        Role::Admin => cbor_text("admin"),
        Role::Member => cbor_text("member"),
        Role::Guest => cbor_text("guest"),
    }
}

/// Decode a bare literal value into a Role enum.
fn csil_dec_role(csil_v: &CsilCborValue) -> Result<Role, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "admin" => Ok(Role::Admin),
        "member" => Ok(Role::Member),
        "guest" => Ok(Role::Guest),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown Role value {csil_other:?}"
        ))),
    }
}

/// Encode a PlayerStatus enum as its CBOR value.
fn csil_enc_player_status(csil_v: &PlayerStatus) -> CsilCborValue {
    match csil_v {
        PlayerStatus::Stopped => cbor_text("stopped"),
        PlayerStatus::Playing => cbor_text("playing"),
        PlayerStatus::Paused => cbor_text("paused"),
    }
}

/// Decode a bare literal value into a PlayerStatus enum.
fn csil_dec_player_status(csil_v: &CsilCborValue) -> Result<PlayerStatus, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "stopped" => Ok(PlayerStatus::Stopped),
        "playing" => Ok(PlayerStatus::Playing),
        "paused" => Ok(PlayerStatus::Paused),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown PlayerStatus value {csil_other:?}"
        ))),
    }
}

/// Encode a RepeatMode enum as its CBOR value.
fn csil_enc_repeat_mode(csil_v: &RepeatMode) -> CsilCborValue {
    match csil_v {
        RepeatMode::Off => cbor_text("off"),
        RepeatMode::All => cbor_text("all"),
        RepeatMode::One => cbor_text("one"),
    }
}

/// Decode a bare literal value into a RepeatMode enum.
fn csil_dec_repeat_mode(csil_v: &CsilCborValue) -> Result<RepeatMode, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "off" => Ok(RepeatMode::Off),
        "all" => Ok(RepeatMode::All),
        "one" => Ok(RepeatMode::One),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown RepeatMode value {csil_other:?}"
        ))),
    }
}

/// Encode a NodeEvent enum as its CBOR value.
fn csil_enc_node_event(csil_v: &NodeEvent) -> CsilCborValue {
    match csil_v {
        NodeEvent::Ready => cbor_text("ready"),
        NodeEvent::State => cbor_text("state"),
        NodeEvent::Completed => cbor_text("completed"),
        NodeEvent::Failed => cbor_text("failed"),
    }
}

/// Decode a bare literal value into a NodeEvent enum.
fn csil_dec_node_event(csil_v: &CsilCborValue) -> Result<NodeEvent, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "ready" => Ok(NodeEvent::Ready),
        "state" => Ok(NodeEvent::State),
        "completed" => Ok(NodeEvent::Completed),
        "failed" => Ok(NodeEvent::Failed),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown NodeEvent value {csil_other:?}"
        ))),
    }
}

/// Encode a Codec enum as its CBOR value.
fn csil_enc_codec(csil_v: &Codec) -> CsilCborValue {
    match csil_v {
        Codec::Mp3 => cbor_text("mp3"),
        Codec::Aac => cbor_text("aac"),
        Codec::Vorbis => cbor_text("vorbis"),
        Codec::Flac => cbor_text("flac"),
        Codec::Alac => cbor_text("alac"),
        Codec::Opus => cbor_text("opus"),
        Codec::Wav => cbor_text("wav"),
        Codec::Wma => cbor_text("wma"),
    }
}

/// Decode a bare literal value into a Codec enum.
fn csil_dec_codec(csil_v: &CsilCborValue) -> Result<Codec, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "mp3" => Ok(Codec::Mp3),
        "aac" => Ok(Codec::Aac),
        "vorbis" => Ok(Codec::Vorbis),
        "flac" => Ok(Codec::Flac),
        "alac" => Ok(Codec::Alac),
        "opus" => Ok(Codec::Opus),
        "wav" => Ok(Codec::Wav),
        "wma" => Ok(Codec::Wma),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown Codec value {csil_other:?}"
        ))),
    }
}

/// Encode a TranscodeCodec enum as its CBOR value.
fn csil_enc_transcode_codec(csil_v: &TranscodeCodec) -> CsilCborValue {
    match csil_v {
        TranscodeCodec::Aac => cbor_text("aac"),
        TranscodeCodec::Mp3 => cbor_text("mp3"),
    }
}

/// Decode a bare literal value into a TranscodeCodec enum.
fn csil_dec_transcode_codec(csil_v: &CsilCborValue) -> Result<TranscodeCodec, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "aac" => Ok(TranscodeCodec::Aac),
        "mp3" => Ok(TranscodeCodec::Mp3),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown TranscodeCodec value {csil_other:?}"
        ))),
    }
}

/// Encode a ContentReportTargetType enum as its CBOR value.
fn csil_enc_content_report_target_type(csil_v: &ContentReportTargetType) -> CsilCborValue {
    match csil_v {
        ContentReportTargetType::Playlist => cbor_text("playlist"),
        ContentReportTargetType::Account => cbor_text("account"),
    }
}

/// Decode a bare literal value into a ContentReportTargetType enum.
fn csil_dec_content_report_target_type(
    csil_v: &CsilCborValue,
) -> Result<ContentReportTargetType, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "playlist" => Ok(ContentReportTargetType::Playlist),
        "account" => Ok(ContentReportTargetType::Account),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown ContentReportTargetType value {csil_other:?}"
        ))),
    }
}

/// Encode a ContentReportReason enum as its CBOR value.
fn csil_enc_content_report_reason(csil_v: &ContentReportReason) -> CsilCborValue {
    match csil_v {
        ContentReportReason::ObjectionableContent => cbor_text("objectionable-content"),
        ContentReportReason::Harassment => cbor_text("harassment"),
        ContentReportReason::Spam => cbor_text("spam"),
        ContentReportReason::Other => cbor_text("other"),
    }
}

/// Decode a bare literal value into a ContentReportReason enum.
fn csil_dec_content_report_reason(
    csil_v: &CsilCborValue,
) -> Result<ContentReportReason, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "objectionable-content" => Ok(ContentReportReason::ObjectionableContent),
        "harassment" => Ok(ContentReportReason::Harassment),
        "spam" => Ok(ContentReportReason::Spam),
        "other" => Ok(ContentReportReason::Other),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown ContentReportReason value {csil_other:?}"
        ))),
    }
}

/// Encode a ContentReportStatus enum as its CBOR value.
fn csil_enc_content_report_status(csil_v: &ContentReportStatus) -> CsilCborValue {
    match csil_v {
        ContentReportStatus::Open => cbor_text("open"),
        ContentReportStatus::Resolved => cbor_text("resolved"),
        ContentReportStatus::Dismissed => cbor_text("dismissed"),
    }
}

/// Decode a bare literal value into a ContentReportStatus enum.
fn csil_dec_content_report_status(
    csil_v: &CsilCborValue,
) -> Result<ContentReportStatus, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "open" => Ok(ContentReportStatus::Open),
        "resolved" => Ok(ContentReportStatus::Resolved),
        "dismissed" => Ok(ContentReportStatus::Dismissed),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown ContentReportStatus value {csil_other:?}"
        ))),
    }
}

/// Encode a Library enum as its CBOR value.
fn csil_enc_library(csil_v: &Library) -> CsilCborValue {
    match csil_v {
        Library::Music => cbor_text("music"),
        Library::Audiobook => cbor_text("audiobook"),
    }
}

/// Decode a bare literal value into a Library enum.
fn csil_dec_library(csil_v: &CsilCborValue) -> Result<Library, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "music" => Ok(Library::Music),
        "audiobook" => Ok(Library::Audiobook),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown Library value {csil_other:?}"
        ))),
    }
}

/// Encode a ArtworkKind enum as its CBOR value.
fn csil_enc_artwork_kind(csil_v: &ArtworkKind) -> CsilCborValue {
    match csil_v {
        ArtworkKind::Album => cbor_text("album"),
        ArtworkKind::Artist => cbor_text("artist"),
    }
}

/// Decode a bare literal value into a ArtworkKind enum.
fn csil_dec_artwork_kind(csil_v: &CsilCborValue) -> Result<ArtworkKind, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "album" => Ok(ArtworkKind::Album),
        "artist" => Ok(ArtworkKind::Artist),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown ArtworkKind value {csil_other:?}"
        ))),
    }
}

/// Encode a PlayerKind enum as its CBOR value.
fn csil_enc_player_kind(csil_v: &PlayerKind) -> CsilCborValue {
    match csil_v {
        PlayerKind::Shared => cbor_text("shared"),
        PlayerKind::Private => cbor_text("private"),
    }
}

/// Decode a bare literal value into a PlayerKind enum.
fn csil_dec_player_kind(csil_v: &CsilCborValue) -> Result<PlayerKind, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "shared" => Ok(PlayerKind::Shared),
        "private" => Ok(PlayerKind::Private),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown PlayerKind value {csil_other:?}"
        ))),
    }
}

/// Encode a PlayerCommand union as a tagged sum `[variant_index, value]`.
fn csil_enc_player_command(csil_v: &PlayerCommand) -> CsilCborValue {
    match csil_v {
        PlayerCommand::Variant0(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(0), csil_enc_cmd_enqueue(csil_x)])
        }
        PlayerCommand::Variant1(csil_x) => CsilCborValue::Array(vec![
            CsilCborValue::Uint(1),
            csil_enc_cmd_enqueue_next(csil_x),
        ]),
        PlayerCommand::Variant2(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(2), csil_enc_cmd_remove(csil_x)])
        }
        PlayerCommand::Variant3(csil_x) => CsilCborValue::Array(vec![
            CsilCborValue::Uint(3),
            csil_enc_cmd_remove_item(csil_x),
        ]),
        PlayerCommand::Variant4(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(4), csil_enc_cmd_reorder(csil_x)])
        }
        PlayerCommand::Variant5(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(5), csil_enc_cmd_move_item(csil_x)])
        }
        PlayerCommand::Variant6(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(6), csil_enc_cmd_clear(csil_x)])
        }
        PlayerCommand::Variant7(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(7), csil_enc_cmd_play(csil_x)])
        }
        PlayerCommand::Variant8(csil_x) => CsilCborValue::Array(vec![
            CsilCborValue::Uint(8),
            csil_enc_cmd_replace_and_play(csil_x),
        ]),
        PlayerCommand::Variant9(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(9), csil_enc_cmd_pause(csil_x)])
        }
        PlayerCommand::Variant10(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(10), csil_enc_cmd_next(csil_x)])
        }
        PlayerCommand::Variant11(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(11), csil_enc_cmd_previous(csil_x)])
        }
        PlayerCommand::Variant12(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(12), csil_enc_cmd_seek(csil_x)])
        }
        PlayerCommand::Variant13(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(13), csil_enc_cmd_volume(csil_x)])
        }
        PlayerCommand::Variant14(csil_x) => CsilCborValue::Array(vec![
            CsilCborValue::Uint(14),
            csil_enc_cmd_set_repeat(csil_x),
        ]),
        PlayerCommand::Variant15(csil_x) => CsilCborValue::Array(vec![
            CsilCborValue::Uint(15),
            csil_enc_cmd_set_shuffle(csil_x),
        ]),
        PlayerCommand::Variant16(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(16), csil_enc_cmd_undo(csil_x)])
        }
        PlayerCommand::Variant17(csil_x) => CsilCborValue::Array(vec![
            CsilCborValue::Uint(17),
            csil_enc_cmd_playback_completed(csil_x),
        ]),
        PlayerCommand::Variant18(csil_x) => CsilCborValue::Array(vec![
            CsilCborValue::Uint(18),
            csil_enc_cmd_playback_failed(csil_x),
        ]),
        PlayerCommand::Variant19(csil_x) => CsilCborValue::Array(vec![
            CsilCborValue::Uint(19),
            csil_enc_cmd_playback_state(csil_x),
        ]),
    }
}

/// Decode a tagged sum `[variant_index, value]` into a PlayerCommand union.
fn csil_dec_player_command(csil_v: &CsilCborValue) -> Result<PlayerCommand, CsilCborError> {
    let csil_arr = match csil_v {
        CsilCborValue::Array(csil_a) => csil_a,
        _ => {
            return Err(CsilCborError(
                "csil cbor: union expects a 2-element array".to_string(),
            ))
        }
    };
    if csil_arr.len() != 2 {
        return Err(CsilCborError(format!(
            "csil cbor: union array has {} elements, expected 2",
            csil_arr.len()
        )));
    }
    let csil_idx = cbor_as_u64(&csil_arr[0])?;
    match csil_idx {
        0 => {
            let csil_decode = csil_dec_cmd_enqueue;
            Ok(PlayerCommand::Variant0(csil_decode(&csil_arr[1])?))
        }
        1 => {
            let csil_decode = csil_dec_cmd_enqueue_next;
            Ok(PlayerCommand::Variant1(csil_decode(&csil_arr[1])?))
        }
        2 => {
            let csil_decode = csil_dec_cmd_remove;
            Ok(PlayerCommand::Variant2(csil_decode(&csil_arr[1])?))
        }
        3 => {
            let csil_decode = csil_dec_cmd_remove_item;
            Ok(PlayerCommand::Variant3(csil_decode(&csil_arr[1])?))
        }
        4 => {
            let csil_decode = csil_dec_cmd_reorder;
            Ok(PlayerCommand::Variant4(csil_decode(&csil_arr[1])?))
        }
        5 => {
            let csil_decode = csil_dec_cmd_move_item;
            Ok(PlayerCommand::Variant5(csil_decode(&csil_arr[1])?))
        }
        6 => {
            let csil_decode = csil_dec_cmd_clear;
            Ok(PlayerCommand::Variant6(csil_decode(&csil_arr[1])?))
        }
        7 => {
            let csil_decode = csil_dec_cmd_play;
            Ok(PlayerCommand::Variant7(csil_decode(&csil_arr[1])?))
        }
        8 => {
            let csil_decode = csil_dec_cmd_replace_and_play;
            Ok(PlayerCommand::Variant8(csil_decode(&csil_arr[1])?))
        }
        9 => {
            let csil_decode = csil_dec_cmd_pause;
            Ok(PlayerCommand::Variant9(csil_decode(&csil_arr[1])?))
        }
        10 => {
            let csil_decode = csil_dec_cmd_next;
            Ok(PlayerCommand::Variant10(csil_decode(&csil_arr[1])?))
        }
        11 => {
            let csil_decode = csil_dec_cmd_previous;
            Ok(PlayerCommand::Variant11(csil_decode(&csil_arr[1])?))
        }
        12 => {
            let csil_decode = csil_dec_cmd_seek;
            Ok(PlayerCommand::Variant12(csil_decode(&csil_arr[1])?))
        }
        13 => {
            let csil_decode = csil_dec_cmd_volume;
            Ok(PlayerCommand::Variant13(csil_decode(&csil_arr[1])?))
        }
        14 => {
            let csil_decode = csil_dec_cmd_set_repeat;
            Ok(PlayerCommand::Variant14(csil_decode(&csil_arr[1])?))
        }
        15 => {
            let csil_decode = csil_dec_cmd_set_shuffle;
            Ok(PlayerCommand::Variant15(csil_decode(&csil_arr[1])?))
        }
        16 => {
            let csil_decode = csil_dec_cmd_undo;
            Ok(PlayerCommand::Variant16(csil_decode(&csil_arr[1])?))
        }
        17 => {
            let csil_decode = csil_dec_cmd_playback_completed;
            Ok(PlayerCommand::Variant17(csil_decode(&csil_arr[1])?))
        }
        18 => {
            let csil_decode = csil_dec_cmd_playback_failed;
            Ok(PlayerCommand::Variant18(csil_decode(&csil_arr[1])?))
        }
        19 => {
            let csil_decode = csil_dec_cmd_playback_state;
            Ok(PlayerCommand::Variant19(csil_decode(&csil_arr[1])?))
        }
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown PlayerCommand variant {csil_other}"
        ))),
    }
}

/// Encode a ShareAccess enum as its CBOR value.
fn csil_enc_share_access(csil_v: &ShareAccess) -> CsilCborValue {
    match csil_v {
        ShareAccess::Everyone => cbor_text("everyone"),
        ShareAccess::Selected => cbor_text("selected"),
    }
}

/// Decode a bare literal value into a ShareAccess enum.
fn csil_dec_share_access(csil_v: &CsilCborValue) -> Result<ShareAccess, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "everyone" => Ok(ShareAccess::Everyone),
        "selected" => Ok(ShareAccess::Selected),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown ShareAccess value {csil_other:?}"
        ))),
    }
}

/// Encode a MediaControl union as a tagged sum `[variant_index, value]`.
fn csil_enc_media_control(csil_v: &MediaControl) -> CsilCborValue {
    match csil_v {
        MediaControl::Variant0(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(0), csil_enc_media_open(csil_x)])
        }
        MediaControl::Variant1(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(1), csil_enc_media_seek(csil_x)])
        }
        MediaControl::Variant2(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(2), csil_enc_media_pause(csil_x)])
        }
        MediaControl::Variant3(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(3), csil_enc_media_resume(csil_x)])
        }
        MediaControl::Variant4(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(4), csil_enc_media_stop(csil_x)])
        }
    }
}

/// Decode a tagged sum `[variant_index, value]` into a MediaControl union.
fn csil_dec_media_control(csil_v: &CsilCborValue) -> Result<MediaControl, CsilCborError> {
    let csil_arr = match csil_v {
        CsilCborValue::Array(csil_a) => csil_a,
        _ => {
            return Err(CsilCborError(
                "csil cbor: union expects a 2-element array".to_string(),
            ))
        }
    };
    if csil_arr.len() != 2 {
        return Err(CsilCborError(format!(
            "csil cbor: union array has {} elements, expected 2",
            csil_arr.len()
        )));
    }
    let csil_idx = cbor_as_u64(&csil_arr[0])?;
    match csil_idx {
        0 => {
            let csil_decode = csil_dec_media_open;
            Ok(MediaControl::Variant0(csil_decode(&csil_arr[1])?))
        }
        1 => {
            let csil_decode = csil_dec_media_seek;
            Ok(MediaControl::Variant1(csil_decode(&csil_arr[1])?))
        }
        2 => {
            let csil_decode = csil_dec_media_pause;
            Ok(MediaControl::Variant2(csil_decode(&csil_arr[1])?))
        }
        3 => {
            let csil_decode = csil_dec_media_resume;
            Ok(MediaControl::Variant3(csil_decode(&csil_arr[1])?))
        }
        4 => {
            let csil_decode = csil_dec_media_stop;
            Ok(MediaControl::Variant4(csil_decode(&csil_arr[1])?))
        }
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown MediaControl variant {csil_other}"
        ))),
    }
}

/// Encode a MediaEndReason enum as its CBOR value.
fn csil_enc_media_end_reason(csil_v: &MediaEndReason) -> CsilCborValue {
    match csil_v {
        MediaEndReason::Eos => cbor_text("eos"),
        MediaEndReason::Stopped => cbor_text("stopped"),
    }
}

/// Decode a bare literal value into a MediaEndReason enum.
fn csil_dec_media_end_reason(csil_v: &CsilCborValue) -> Result<MediaEndReason, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "eos" => Ok(MediaEndReason::Eos),
        "stopped" => Ok(MediaEndReason::Stopped),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown MediaEndReason value {csil_other:?}"
        ))),
    }
}

/// Encode a MediaEvent union as a tagged sum `[variant_index, value]`.
fn csil_enc_media_event(csil_v: &MediaEvent) -> CsilCborValue {
    match csil_v {
        MediaEvent::Variant0(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(0), csil_enc_media_header(csil_x)])
        }
        MediaEvent::Variant1(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(1), csil_enc_media_chunk(csil_x)])
        }
        MediaEvent::Variant2(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(2), csil_enc_media_end(csil_x)])
        }
        MediaEvent::Variant3(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(3), csil_enc_media_fail(csil_x)])
        }
    }
}

/// Decode a tagged sum `[variant_index, value]` into a MediaEvent union.
fn csil_dec_media_event(csil_v: &CsilCborValue) -> Result<MediaEvent, CsilCborError> {
    let csil_arr = match csil_v {
        CsilCborValue::Array(csil_a) => csil_a,
        _ => {
            return Err(CsilCborError(
                "csil cbor: union expects a 2-element array".to_string(),
            ))
        }
    };
    if csil_arr.len() != 2 {
        return Err(CsilCborError(format!(
            "csil cbor: union array has {} elements, expected 2",
            csil_arr.len()
        )));
    }
    let csil_idx = cbor_as_u64(&csil_arr[0])?;
    match csil_idx {
        0 => {
            let csil_decode = csil_dec_media_header;
            Ok(MediaEvent::Variant0(csil_decode(&csil_arr[1])?))
        }
        1 => {
            let csil_decode = csil_dec_media_chunk;
            Ok(MediaEvent::Variant1(csil_decode(&csil_arr[1])?))
        }
        2 => {
            let csil_decode = csil_dec_media_end;
            Ok(MediaEvent::Variant2(csil_decode(&csil_arr[1])?))
        }
        3 => {
            let csil_decode = csil_dec_media_fail;
            Ok(MediaEvent::Variant3(csil_decode(&csil_arr[1])?))
        }
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown MediaEvent variant {csil_other}"
        ))),
    }
}

/// Encode a NodeDirective union as a tagged sum `[variant_index, value]`.
fn csil_enc_node_directive(csil_v: &NodeDirective) -> CsilCborValue {
    match csil_v {
        NodeDirective::Variant0(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(0), csil_enc_dir_load(csil_x)])
        }
        NodeDirective::Variant1(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(1), csil_enc_dir_pause(csil_x)])
        }
        NodeDirective::Variant2(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(2), csil_enc_dir_resume(csil_x)])
        }
        NodeDirective::Variant3(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(3), csil_enc_dir_stop(csil_x)])
        }
        NodeDirective::Variant4(csil_x) => {
            CsilCborValue::Array(vec![CsilCborValue::Uint(4), csil_enc_dir_volume(csil_x)])
        }
    }
}

/// Decode a tagged sum `[variant_index, value]` into a NodeDirective union.
fn csil_dec_node_directive(csil_v: &CsilCborValue) -> Result<NodeDirective, CsilCborError> {
    let csil_arr = match csil_v {
        CsilCborValue::Array(csil_a) => csil_a,
        _ => {
            return Err(CsilCborError(
                "csil cbor: union expects a 2-element array".to_string(),
            ))
        }
    };
    if csil_arr.len() != 2 {
        return Err(CsilCborError(format!(
            "csil cbor: union array has {} elements, expected 2",
            csil_arr.len()
        )));
    }
    let csil_idx = cbor_as_u64(&csil_arr[0])?;
    match csil_idx {
        0 => {
            let csil_decode = csil_dec_dir_load;
            Ok(NodeDirective::Variant0(csil_decode(&csil_arr[1])?))
        }
        1 => {
            let csil_decode = csil_dec_dir_pause;
            Ok(NodeDirective::Variant1(csil_decode(&csil_arr[1])?))
        }
        2 => {
            let csil_decode = csil_dec_dir_resume;
            Ok(NodeDirective::Variant2(csil_decode(&csil_arr[1])?))
        }
        3 => {
            let csil_decode = csil_dec_dir_stop;
            Ok(NodeDirective::Variant3(csil_decode(&csil_arr[1])?))
        }
        4 => {
            let csil_decode = csil_dec_dir_volume;
            Ok(NodeDirective::Variant4(csil_decode(&csil_arr[1])?))
        }
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown NodeDirective variant {csil_other}"
        ))),
    }
}

/// Encode a NodeKind enum as its CBOR value.
fn csil_enc_node_kind(csil_v: &NodeKind) -> CsilCborValue {
    match csil_v {
        NodeKind::Core => cbor_text("core"),
        NodeKind::Satellite => cbor_text("satellite"),
        NodeKind::Client => cbor_text("client"),
    }
}

/// Decode a bare literal value into a NodeKind enum.
fn csil_dec_node_kind(csil_v: &CsilCborValue) -> Result<NodeKind, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "core" => Ok(NodeKind::Core),
        "satellite" => Ok(NodeKind::Satellite),
        "client" => Ok(NodeKind::Client),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown NodeKind value {csil_other:?}"
        ))),
    }
}

/// Encode a AudioOutputsState enum as its CBOR value.
fn csil_enc_audio_outputs_state(csil_v: &AudioOutputsState) -> CsilCborValue {
    match csil_v {
        AudioOutputsState::None => cbor_text("none"),
        AudioOutputsState::Some => cbor_text("some"),
    }
}

/// Decode a bare literal value into a AudioOutputsState enum.
fn csil_dec_audio_outputs_state(
    csil_v: &CsilCborValue,
) -> Result<AudioOutputsState, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "none" => Ok(AudioOutputsState::None),
        "some" => Ok(AudioOutputsState::Some),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown AudioOutputsState value {csil_other:?}"
        ))),
    }
}

/// Encode a ChangeTopic enum as its CBOR value.
fn csil_enc_change_topic(csil_v: &ChangeTopic) -> CsilCborValue {
    match csil_v {
        ChangeTopic::Players => cbor_text("players"),
        ChangeTopic::Libraries => cbor_text("libraries"),
        ChangeTopic::Playlists => cbor_text("playlists"),
        ChangeTopic::Progress => cbor_text("progress"),
        ChangeTopic::Session => cbor_text("session"),
        ChangeTopic::Accounts => cbor_text("accounts"),
        ChangeTopic::Trust => cbor_text("trust"),
        ChangeTopic::Nodes => cbor_text("nodes"),
        ChangeTopic::Groups => cbor_text("groups"),
        ChangeTopic::Settings => cbor_text("settings"),
        ChangeTopic::Imports => cbor_text("imports"),
    }
}

/// Decode a bare literal value into a ChangeTopic enum.
fn csil_dec_change_topic(csil_v: &CsilCborValue) -> Result<ChangeTopic, CsilCborError> {
    let csil_val = cbor_as_text(csil_v)?;
    match csil_val.as_str() {
        "players" => Ok(ChangeTopic::Players),
        "libraries" => Ok(ChangeTopic::Libraries),
        "playlists" => Ok(ChangeTopic::Playlists),
        "progress" => Ok(ChangeTopic::Progress),
        "session" => Ok(ChangeTopic::Session),
        "accounts" => Ok(ChangeTopic::Accounts),
        "trust" => Ok(ChangeTopic::Trust),
        "nodes" => Ok(ChangeTopic::Nodes),
        "groups" => Ok(ChangeTopic::Groups),
        "settings" => Ok(ChangeTopic::Settings),
        "imports" => Ok(ChangeTopic::Imports),
        csil_other => Err(CsilCborError(format!(
            "csil cbor: unknown ChangeTopic value {csil_other:?}"
        ))),
    }
}

pub fn encode_session_authenticate_reply(
    reply: Result<SessionInfo, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("SessionInfo", encode_session_info(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_session_whoami_reply(
    reply: Result<SessionInfo, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("SessionInfo", encode_session_info(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_session_logout_reply(reply: Result<Ok, ServiceError>) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Ok", encode_ok(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_session_delete_account_reply(
    reply: Result<Ok, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Ok", encode_ok(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_list_libraries_reply(
    reply: Result<LibrariesResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("LibrariesResponse", encode_libraries_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_list_music_folders_reply(
    reply: Result<MusicFolders, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("MusicFolders", encode_music_folders(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_get_music_folder_reply(
    reply: Result<MusicFolderDetail, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("MusicFolderDetail", encode_music_folder_detail(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_list_albums_reply(
    reply: Result<AlbumsResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("AlbumsResponse", encode_albums_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_list_artists_reply(
    reply: Result<ArtistsResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ArtistsResponse", encode_artists_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_get_album_reply(
    reply: Result<AlbumDetail, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("AlbumDetail", encode_album_detail(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_get_artist_reply(
    reply: Result<ArtistDetail, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ArtistDetail", encode_artist_detail(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_search_reply(
    reply: Result<SearchResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("SearchResponse", encode_search_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_export_manifest_reply(
    reply: Result<ExportManifest, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ExportManifest", encode_export_manifest(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_export_chunk_reply(
    reply: Result<ExportChunk, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ExportChunk", encode_export_chunk(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_list_playlists_reply(
    reply: Result<PlaylistsResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("PlaylistsResponse", encode_playlists_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_get_playlist_reply(
    reply: Result<PlaylistDetail, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("PlaylistDetail", encode_playlist_detail(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_delete_playlist_reply(
    reply: Result<Ok, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Ok", encode_ok(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_block_account_reply(
    reply: Result<Ok, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Ok", encode_ok(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_unblock_account_reply(
    reply: Result<Ok, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Ok", encode_ok(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_list_blocked_accounts_reply(
    reply: Result<BlockedAccountsResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("BlockedAccountsResponse", encode_blocked_accounts_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_get_cover_art_reply(
    reply: Result<CoverArt, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("CoverArt", encode_cover_art(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_get_artwork_reply(
    reply: Result<CoverArt, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("CoverArt", encode_cover_art(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_list_artwork_candidates_reply(
    reply: Result<ArtworkCandidates, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ArtworkCandidates", encode_artwork_candidates(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_get_artwork_candidate_reply(
    reply: Result<CoverArt, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("CoverArt", encode_cover_art(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_set_artwork_reply(
    reply: Result<Ok, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Ok", encode_ok(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_get_audiobook_progress_reply(
    reply: Result<AudiobookProgressResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("AudiobookProgressResponse", encode_audiobook_progress_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_update_audiobook_progress_reply(
    reply: Result<AudiobookProgress, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("AudiobookProgress", encode_audiobook_progress(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_library_report_content_reply(
    reply: Result<ContentReport, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ContentReport", encode_content_report(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_player_list_players_reply(
    reply: Result<ListPlayersResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ListPlayersResponse", encode_list_players_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_player_get_state_reply(
    reply: Result<PlayerState, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("PlayerState", encode_player_state(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_player_control_reply(
    reply: Result<PlayerState, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("PlayerState", encode_player_state(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_player_enable_share_reply(
    reply: Result<ShareResult, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ShareResult", encode_share_result(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_player_disable_share_reply(
    reply: Result<Ok, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Ok", encode_ok(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_player_get_share_access_reply(
    reply: Result<ShareAccessInfo, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ShareAccessInfo", encode_share_access_info(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_player_set_share_access_reply(
    reply: Result<ShareAccessInfo, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ShareAccessInfo", encode_share_access_info(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_node_register_reply(
    reply: Result<RegisterNodeResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("RegisterNodeResponse", encode_register_node_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_list_accounts_reply(
    reply: Result<ListAccountsResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ListAccountsResponse", encode_list_accounts_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_set_role_reply(
    reply: Result<Account, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Account", encode_account(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_set_library_editor_reply(
    reply: Result<Ok, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Ok", encode_ok(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_delete_account_reply(
    reply: Result<Ok, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Ok", encode_ok(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_trust_domain_reply(
    reply: Result<TrustedDomains, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("TrustedDomains", encode_trusted_domains(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_list_trusted_domains_reply(
    reply: Result<TrustedDomains, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("TrustedDomains", encode_trusted_domains(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_list_trusted_identities_reply(
    reply: Result<TrustedIdentities, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("TrustedIdentities", encode_trusted_identities(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_trust_identity_reply(
    reply: Result<TrustedIdentities, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("TrustedIdentities", encode_trusted_identities(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_revoke_trusted_identity_reply(
    reply: Result<TrustedIdentities, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("TrustedIdentities", encode_trusted_identities(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_list_nodes_reply(
    reply: Result<ListNodesResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ListNodesResponse", encode_list_nodes_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_rename_node_reply(
    reply: Result<NodeInfo, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("NodeInfo", encode_node_info(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_rename_device_reply(
    reply: Result<DeviceInfo, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("DeviceInfo", encode_device_info(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_set_device_access_reply(
    reply: Result<DeviceInfo, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("DeviceInfo", encode_device_info(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_list_groups_reply(
    reply: Result<ListGroupsResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ListGroupsResponse", encode_list_groups_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_create_group_reply(
    reply: Result<GroupInfo, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("GroupInfo", encode_group_info(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_set_group_members_reply(
    reply: Result<GroupInfo, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("GroupInfo", encode_group_info(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_delete_group_reply(reply: Result<Ok, ServiceError>) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Ok", encode_ok(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_list_satellite_tokens_reply(
    reply: Result<ListSatelliteTokensResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ListSatelliteTokensResponse", encode_list_satellite_tokens_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_create_node_token_reply(
    reply: Result<NodeTokenResult, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("NodeTokenResult", encode_node_token_result(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_revoke_satellite_token_reply(
    reply: Result<Ok, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Ok", encode_ok(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_import_track_reply(
    reply: Result<ImportResult, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ImportResult", encode_import_result(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_begin_import_reply(
    reply: Result<BeginImportResult, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("BeginImportResult", encode_begin_import_result(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_import_chunk_reply(reply: Result<Ok, ServiceError>) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Ok", encode_ok(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_finish_import_reply(
    reply: Result<ImportResult, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ImportResult", encode_import_result(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_cancel_import_reply(
    reply: Result<Ok, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Ok", encode_ok(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_get_settings_reply(
    reply: Result<Settings, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Settings", encode_settings(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_set_setting_reply(
    reply: Result<Settings, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("Settings", encode_settings(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_resync_library_reply(
    reply: Result<LibraryResyncStatus, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("LibraryResyncStatus", encode_library_resync_status(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_get_resync_status_reply(
    reply: Result<LibraryResyncStatus, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("LibraryResyncStatus", encode_library_resync_status(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_list_content_reports_reply(
    reply: Result<ListContentReportsResponse, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ListContentReportsResponse", encode_list_content_reports_response(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}

pub fn encode_admin_update_content_report_status_reply(
    reply: Result<ContentReport, ServiceError>,
) -> (&'static str, Vec<u8>) {
    match reply {
        Ok(value) => ("ContentReport", encode_content_report(&value)),
        Err(value) => ("ServiceError", encode_service_error(&value)),
    }
}
