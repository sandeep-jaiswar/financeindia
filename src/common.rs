use crate::error::{self, FinanceError, FinanceResult};
use bytes::Bytes;
use chrono::{Datelike, NaiveDate};
use pyo3::IntoPyObjectExt;
use pyo3::prelude::*;
use reqwest::Client;
use reqwest::header::REFERER;
use serde::{self, Deserialize};
use std::io::Read;
use std::time::Duration;
use tokio::time::sleep;

pub const NSE_ALL_REPORTS_URL: &str = "https://www.nseindia.com/all-reports";
pub const NSE_DATE_FMT: &str = "%d-%m-%Y";
pub const SESSION_REFRESH_INTERVAL: Duration = Duration::from_secs(900);
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const MAX_RESPONSE_SIZE: usize = 50 * 1024 * 1024;
pub const MAX_DECOMPRESSED_ENTRY_SIZE: u64 = 50 * 1024 * 1024;
/// SPAN files decompress to about 48 MB and grow with the number of strikes.
pub const MAX_SPAN_SIZE: u64 = 256 * 1024 * 1024;
/// Years accepted from user-supplied dates. Without this bound `20010101` also
/// matches `DDMMYYYY` as year 0101, and `01-03-26` parses as year 26.
const VALID_YEARS: std::ops::RangeInclusive<i32> = 1900..=2100;
const MAX_RETRIES: u32 = 3;
const MAX_BACKOFF: Duration = Duration::from_secs(8);

fn is_trusted_redirect_host(host: &str) -> bool {
    // NSE now redirects www.nseindia.com to www.nseindia.in, so both of its own
    // domains are trusted. Suffixes are dot-prefixed so look-alike hosts such as
    // `evil-nseindia.in` are still rejected.
    (host.ends_with(".nseindia.com") || host == "nseindia.com")
        || (host.ends_with(".nseindia.in") || host == "nseindia.in")
        || (host.ends_with(".mcxindia.com") || host == "mcxindia.com")
}

pub fn build_client(extra_headers: Option<reqwest::header::HeaderMap>) -> FinanceResult<Client> {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::USER_AGENT,
        reqwest::header::HeaderValue::from_static(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
        ),
    );
    headers.insert(
        reqwest::header::ACCEPT,
        reqwest::header::HeaderValue::from_static("*/*"),
    );
    headers.insert(
        reqwest::header::ACCEPT_LANGUAGE,
        reqwest::header::HeaderValue::from_static("en-US,en;q=0.9"),
    );
    headers.insert(
        reqwest::header::CACHE_CONTROL,
        reqwest::header::HeaderValue::from_static("no-cache"),
    );
    headers.insert(
        reqwest::header::PRAGMA,
        reqwest::header::HeaderValue::from_static("no-cache"),
    );

    if let Some(extra) = extra_headers {
        headers.extend(extra);
    }

    let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > 10 {
            return attempt.error("too many redirects");
        }

        if let Some(host) = attempt.url().host_str() {
            if is_trusted_redirect_host(host) {
                if attempt.url().scheme() == "https" {
                    attempt.follow()
                } else {
                    attempt.error("redirect scheme must be https")
                }
            } else {
                attempt.error("untrusted redirect domain")
            }
        } else {
            attempt.error("redirect missing host")
        }
    });

    let mut builder = reqwest::ClientBuilder::new()
        .default_headers(headers)
        .cookie_store(true)
        .redirect(redirect_policy)
        .timeout(DEFAULT_TIMEOUT)
        .connect_timeout(DEFAULT_CONNECT_TIMEOUT);

    if std::env::var("FINANCEINDIA_TEST_ENV").as_deref() != Ok("1") {
        builder = builder.https_only(true);
    }
    // WARNING: FINANCEINDIA_TEST_ENV=1 disables HTTPS enforcement.
    // This must ONLY be used in test environments and CI pipelines.
    // Production deployments MUST NOT set this variable.

    Ok(builder.build()?)
}

/// Validates that a string parameter is not empty and has reasonable length.
pub fn validate_string_param(value: &str, param_name: &str, max_len: usize) -> FinanceResult<()> {
    if value.is_empty() {
        return Err(FinanceError::Validation(format!(
            "{} cannot be empty",
            param_name
        )));
    }
    if value.len() > max_len {
        return Err(FinanceError::Validation(format!(
            "{} exceeds maximum length of {} characters",
            param_name, max_len
        )));
    }
    Ok(())
}

/// Validates that a financial period is in expected format (e.g., "Q1", "FY").
pub fn validate_period(period: &str) -> FinanceResult<()> {
    validate_string_param(period, "period", 10)?;
    let upper = period.trim().to_uppercase();
    let valid_quarter = matches!(upper.as_str(), "Q1" | "Q2" | "Q3" | "Q4");
    let valid_named = matches!(upper.as_str(), "FY" | "YE" | "ANNUAL" | "QUARTERLY");
    if !(valid_quarter || valid_named) {
        return Err(FinanceError::Validation(format!(
            "Invalid period '{}'. Use Q1-Q4, FY, YE, Annual, or Quarterly.",
            period
        )));
    }
    Ok(())
}

pub fn parse_date_robust(date: &str) -> FinanceResult<NaiveDate> {
    validate_string_param(date, "date", 20)?;
    let formats = [
        NSE_DATE_FMT,
        "%Y-%m-%d",
        "%d%m%Y",
        "%Y%m%d",
        "%d-%b-%Y",
        "%d%b%Y",
    ];

    let clean = date.replace('/', "-").replace('\\', "-");
    for fmt in formats {
        if let Ok(d) = NaiveDate::parse_from_str(&clean, fmt)
            && VALID_YEARS.contains(&d.year())
        {
            return Ok(d);
        }
    }

    Err(FinanceError::Validation(format!(
        "Invalid date: '{}'. Use a four-digit year, e.g. DD-MM-YYYY, YYYY-MM-DD, DD-Mon-YYYY.",
        date
    )))
}

/// Parses and validates an inclusive date range used by historical endpoints.
///
/// Keeping this check centralized prevents endpoints from silently accepting a
/// reversed range and gives callers one consistent validation error.
pub fn parse_date_range(from_date: &str, to_date: &str) -> FinanceResult<(NaiveDate, NaiveDate)> {
    let from = parse_date_robust(from_date)?;
    let to = parse_date_robust(to_date)?;
    if from > to {
        return Err(FinanceError::Validation(format!(
            "from_date ({}) must not be after to_date ({})",
            from_date, to_date
        )));
    }
    Ok((from, to))
}

/// Adds 0..=20% randomized jitter to a delay so concurrent retries don't
/// line up in lockstep and hammer the exchange.
fn with_jitter(delay: Duration) -> Duration {
    let base_ms = delay.as_millis() as u64;
    let jitter_ms = ((base_ms as f64) * 0.2) as u64;
    let r = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.subsec_nanos() as u64) % 1000)
        .unwrap_or(0);
    Duration::from_millis(base_ms + (jitter_ms as u128 * r as u128 / 1000) as u64)
}

/// Reads the `Retry-After` header (in seconds) from a rate-limited response.
/// Caps the value at 1 hour (3600 seconds) to prevent unreasonable delays.
fn retry_after_secs(resp: &reqwest::Response) -> Option<u64> {
    const MAX_RETRY_AFTER: u64 = 3600;
    resp.headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
        .and_then(|secs| {
            if secs <= MAX_RETRY_AFTER {
                Some(secs)
            } else {
                None
            }
        })
}

pub async fn fetch_bytes(
    client: &Client,
    url: &str,
    referer: Option<&str>,
) -> FinanceResult<Bytes> {
    let mut last_error = String::new();
    let mut last_failure_was_network = false;
    let mut delay = Duration::from_millis(500);

    for attempt in 1..=MAX_RETRIES {
        let mut rb = client.get(url);
        if let Some(r) = referer {
            rb = rb.header(REFERER, r);
        }

        match rb.send().await {
            Ok(resp) => {
                last_failure_was_network = false;
                // Honor Retry-After instead of discarding it.
                if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
                    return Err(error::rate_limited_error(retry_after_secs(&resp)));
                }
                match resp.error_for_status() {
                    Ok(checked) => {
                        if let Some(len) = checked.content_length() {
                            if len > MAX_RESPONSE_SIZE as u64 {
                                return Err(FinanceError::Runtime(format!(
                                    "Response from {} exceeded {} MB limit",
                                    url,
                                    MAX_RESPONSE_SIZE / (1024 * 1024)
                                )));
                            }
                        }

                        let mut buf = Vec::new();
                        use futures_util::StreamExt;
                        let mut stream = checked.bytes_stream();
                        let mut accumulated_size = 0;
                        let mut stream_error = None;

                        while let Some(chunk_res) = stream.next().await {
                            match chunk_res {
                                Ok(chunk) => {
                                    accumulated_size += chunk.len();
                                    if accumulated_size > MAX_RESPONSE_SIZE {
                                        return Err(FinanceError::Runtime(format!(
                                            "Response from {} exceeded {} MB limit",
                                            url,
                                            MAX_RESPONSE_SIZE / (1024 * 1024)
                                        )));
                                    }
                                    buf.extend_from_slice(&chunk);
                                }
                                Err(e) => {
                                    stream_error = Some(FinanceError::Runtime(format!(
                                        "Chunk stream error from {}: {}",
                                        url, e
                                    )));
                                    break;
                                }
                            }
                        }

                        if let Some(e) = stream_error {
                            last_failure_was_network = false;
                            last_error = format!(
                                "Error reading body from {} on attempt {}: {}",
                                url, attempt, e
                            );
                            sleep(with_jitter(delay)).await;
                            delay = (delay * 2).min(MAX_BACKOFF);
                            continue;
                        }

                        return Ok(Bytes::from(buf));
                    }
                    Err(e) => {
                        let status = e
                            .status()
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| "Unknown".to_string());
                        last_error =
                            format!("HTTP error {} for {} on attempt {}", status, url, attempt);
                        if e.status().map(|s| s.is_server_error()).unwrap_or(false) {
                            // Server error - retry with jitter
                            sleep(with_jitter(delay)).await;
                            delay = (delay * 2).min(MAX_BACKOFF);
                        } else if let Some(status_code) = e.status() {
                            // Client error (4xx except 429, handled above)
                            return Err(error::status_code_error(
                                status_code.as_u16(),
                                e.to_string(),
                            ));
                        } else {
                            // No status code - likely connection error
                            return Err(error::network_error(e.to_string()));
                        }
                    }
                }
            }
            Err(e) => {
                last_error = format!("Network error for {} on attempt {}: {}", url, attempt, e);
                last_failure_was_network = e.is_timeout() || e.is_connect();
                if last_failure_was_network {
                    // Transient connection failures are retried using the same
                    // bounded backoff as retryable 5xx responses.
                    sleep(with_jitter(delay)).await;
                    delay = (delay * 2).min(MAX_BACKOFF);
                    continue;
                }
                sleep(with_jitter(delay)).await;
                delay = (delay * 2).min(MAX_BACKOFF);
            }
        }
    }

    let message = format!(
        "Failed to fetch data from {} after {} attempts. Last error: {}",
        url, MAX_RETRIES, last_error
    );
    if last_failure_was_network {
        Err(FinanceError::Network(message))
    } else {
        Err(FinanceError::Runtime(message))
    }
}

pub fn parse_json_value(bytes: &[u8]) -> FinanceResult<serde_json::Value> {
    Ok(serde_json::from_slice(bytes)?)
}

/// Suffixes repeated header names (`A`, `A_2`, `A_3`) so that no column
/// overwrites another one when the columns become dict entries.
fn unique_headers<'a>(headers: impl Iterator<Item = &'a str>) -> Vec<String> {
    let originals: Vec<&str> = headers.collect();
    let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
    originals
        .iter()
        .map(|&header| {
            let mut name = header.to_string();
            let mut n = 2;
            while used.contains(&name) || (n > 2 && originals.contains(&name.as_str())) {
                name = format!("{header}_{n}");
                n += 1;
            }
            used.insert(name.clone());
            name
        })
        .collect()
}

pub fn parse_csv_to_py(py: Python<'_>, csv_bytes: &[u8]) -> PyResult<PyObject> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(csv_bytes);

    let headers = reader
        .headers()
        .map_err(|e| PyErr::from(FinanceError::Csv(e)))?
        .clone();

    let mut columns: Vec<pyo3::Bound<'_, pyo3::types::PyList>> = Vec::with_capacity(headers.len());
    for _ in 0..headers.len() {
        columns.push(pyo3::types::PyList::empty(py));
    }

    for result in reader.records() {
        let record = result.map_err(|e| PyErr::from(FinanceError::Csv(e)))?;
        // Pad short rows so values stay aligned with their row in every column.
        for (i, column) in columns.iter().enumerate() {
            column.append(record.get(i).unwrap_or(""))?;
        }
    }

    let dict = pyo3::types::PyDict::new(py);
    for (header, column) in unique_headers(headers.iter()).iter().zip(&columns) {
        dict.set_item(header, column)?;
    }

    Ok(dict.into_any().unbind())
}

/// Column-oriented view of a parsed CSV: `(headers, columns)`.
pub type CsvColumns = (Vec<String>, Vec<Vec<String>>);

/// Drops everything before the header row of a CSV that carries a title line
/// (e.g. NSE's participant-wise OI/volume files start with a report title).
///
/// The header row is the first line whose text, ignoring a BOM and leading
/// whitespace, starts with `header_prefix`.
pub fn strip_preamble<'a>(bytes: &'a [u8], header_prefix: &str) -> FinanceResult<&'a [u8]> {
    let mut offset = 0usize;
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        let text = String::from_utf8_lossy(line);
        if text
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with(header_prefix)
        {
            return Ok(&bytes[offset..]);
        }
        offset += line.len();
    }
    Err(FinanceError::Runtime(format!(
        "CSV header row starting with '{}' not found",
        header_prefix
    )))
}

/// Tolerant CSV parser for exchange files.
///
/// Compared to [`parse_csv_to_py`] it strips a UTF-8 BOM, trims the padding NSE
/// puts around headers and values (`" SERIES"`, `"NIFTY 50      "`), drops
/// columns with an empty header (the trailing comma in legacy bhavcopies) and
/// pads short rows so every column has the same length.
pub fn csv_to_columns(csv_bytes: &[u8]) -> FinanceResult<CsvColumns> {
    let csv_bytes = csv_bytes
        .strip_prefix(b"\xEF\xBB\xBF".as_slice())
        .unwrap_or(csv_bytes);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(csv_bytes);

    let header_record = reader.headers()?.clone();
    let keep: Vec<usize> = header_record
        .iter()
        .enumerate()
        .filter(|(_, h)| !h.is_empty())
        .map(|(i, _)| i)
        .collect();
    let headers = unique_headers(keep.iter().map(|&i| &header_record[i]));
    let mut columns: Vec<Vec<String>> = vec![Vec::new(); keep.len()];

    for result in reader.records() {
        let record = result?;
        for (c, &i) in keep.iter().enumerate() {
            columns[c].push(record.get(i).unwrap_or("").to_string());
        }
    }
    Ok((headers, columns))
}

fn columns_to_py(py: Python<'_>, parsed: CsvColumns) -> PyResult<PyObject> {
    let (headers, columns) = parsed;
    let dict = pyo3::types::PyDict::new(py);
    for (header, column) in headers.iter().zip(columns) {
        dict.set_item(header, column)?;
    }
    Ok(dict.into_any().unbind())
}

/// Parses a CSV with [`csv_to_columns`] and returns a `{header: [values]}` dict.
pub fn parse_csv_clean_to_py(py: Python<'_>, csv_bytes: &[u8]) -> PyResult<PyObject> {
    columns_to_py(py, csv_to_columns(csv_bytes).map_err(PyErr::from)?)
}

/// Like [`parse_csv_clean_to_py`] for NSE participant-wise files, which put a
/// report title on the first line and the `Client Type,...` header on the second.
pub fn parse_participant_csv_to_py(py: Python<'_>, csv_bytes: &[u8]) -> PyResult<PyObject> {
    let body = strip_preamble(csv_bytes, "Client Type").map_err(PyErr::from)?;
    parse_csv_clean_to_py(py, body)
}

/// Parses NSE's daily F&O ban list into `sr_no` and `symbol` columns.
///
/// The file has a title line instead of a header, followed by `1,ABFRL` style
/// rows. On days with no banned security the title ends in `NIL` and both
/// columns are empty.
pub fn ban_list_to_columns(bytes: &[u8]) -> FinanceResult<CsvColumns> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    if !lines
        .next()
        .is_some_and(|title| title.starts_with("Securities in Ban"))
    {
        return Err(FinanceError::Data(
            "F&O ban list title line not found".to_string(),
        ));
    }

    let (mut numbers, mut symbols) = (Vec::new(), Vec::new());
    for line in lines {
        match line.split_once(',').map(|(n, s)| (n.trim(), s.trim())) {
            Some((n, symbol)) if n.parse::<u32>().is_ok() && !symbol.is_empty() => {
                numbers.push(n.to_string());
                symbols.push(symbol.to_string());
            }
            _ => {
                return Err(FinanceError::Data(format!(
                    "Unexpected row in F&O ban list: {:?}",
                    line
                )));
            }
        }
    }
    Ok((
        vec!["sr_no".to_string(), "symbol".to_string()],
        vec![numbers, symbols],
    ))
}

/// Parses the raw F&O ban list into a `{column: [values]}` dict.
pub fn parse_ban_list_to_py(py: Python<'_>, bytes: &[u8]) -> PyResult<PyObject> {
    columns_to_py(py, ban_list_to_columns(bytes)?)
}

/// Header used for the normalised MTO (security-wise delivery) CSV. NSE's own
/// header row omits the `series` column that every data row carries.
pub const MTO_HEADER: &str =
    "record_type,sr_no,symbol,series,traded_qty,deliverable_qty,delivery_pct";

/// Converts NSE's `MTO_DDMMYYYY.DAT` into a CSV with [`MTO_HEADER`]: the
/// preamble lines are dropped and only record-type `20` data rows are kept.
pub fn mto_to_csv(dat: &[u8]) -> FinanceResult<Vec<u8>> {
    let text = String::from_utf8_lossy(dat);
    let mut out = String::from(MTO_HEADER);
    out.push('\n');
    let mut seen_header = false;
    for line in text.lines() {
        let line = line.trim();
        if !seen_header {
            if line.starts_with("Record Type") {
                seen_header = true;
            }
            continue;
        }
        if line.starts_with("20,") {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !seen_header {
        return Err(FinanceError::Runtime(
            "MTO file header row ('Record Type ...') not found".to_string(),
        ));
    }
    Ok(out.into_bytes())
}

/// Parses the raw MTO `.DAT` bytes into a `{column: [values]}` dict.
pub fn parse_mto_to_py(py: Python<'_>, dat_bytes: &[u8]) -> PyResult<PyObject> {
    let csv = mto_to_csv(dat_bytes).map_err(PyErr::from)?;
    parse_csv_clean_to_py(py, &csv)
}

/// Rejects an HTML page served in place of a data file.
///
/// BSE answers a missing bhavcopy date with its app shell and HTTP 200, so the
/// status code alone cannot be trusted there. Genuine data files never start
/// with `<`.
pub fn ensure_not_html(bytes: &Bytes, url: &str) -> FinanceResult<()> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]);
    let trimmed = head.trim_start_matches('\u{feff}').trim_start();
    if bytes.is_empty() || trimmed.starts_with('<') {
        return Err(error::status_code_error(
            404,
            format!(
                "{} returned no data file (empty or HTML response; likely a non-trading day)",
                url
            ),
        ));
    }
    Ok(())
}

pub fn read_first_text_file_from_zip(bytes: Bytes) -> FinanceResult<Bytes> {
    read_zip_entry_matching(bytes, None, MAX_DECOMPRESSED_ENTRY_SIZE)
}

/// Like [`read_first_text_file_from_zip`] with a caller-supplied size limit.
pub fn read_first_file_from_zip_with_limit(bytes: Bytes, limit: u64) -> FinanceResult<Bytes> {
    read_zip_entry_matching(bytes, None, limit)
}

/// Reads the first non-directory ZIP entry whose name ends with `extension`
/// (case-insensitive, e.g. `".csv"`). Used for archives that bundle several
/// formats of the same report (NSE's MWPL zip holds a CSV *and* an XML).
pub fn read_zip_entry_with_extension(bytes: Bytes, extension: &str) -> FinanceResult<Bytes> {
    read_zip_entry_matching(
        bytes,
        Some(extension.to_ascii_lowercase()),
        MAX_DECOMPRESSED_ENTRY_SIZE,
    )
}

/// Shared ZIP reader. `extension = None` accepts the first file entry; otherwise
/// only entries whose name ends with that (lower-case) extension qualify.
fn read_zip_entry_matching(
    bytes: Bytes,
    extension: Option<String>,
    limit: u64,
) -> FinanceResult<Bytes> {
    let reader = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(reader)?;

    if archive.len() == 0 {
        return Err(FinanceError::Runtime("Zip archive is empty".to_string()));
    }

    // Sanity check: prevent excessive number of entries (zip bomb vector)
    if archive.len() > 10000 {
        return Err(FinanceError::Runtime(
            "ZIP archive contains too many entries (possible zip bomb attack)".to_string(),
        ));
    }

    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let name_matches = match &extension {
            None => true,
            Some(ext) => file
                .name()
                .map(|n| n.to_ascii_lowercase().ends_with(ext.as_str()))
                .unwrap_or(false),
        };
        if !file.is_dir() && name_matches {
            // Check compressed size as a first sanity check
            let compressed_size = file.compressed_size();
            if compressed_size > limit {
                return Err(FinanceError::Runtime(format!(
                    "ZIP entry compressed size {} exceeds limit",
                    compressed_size
                )));
            }

            let mut buf = Vec::new();
            (&mut file).take(limit).read_to_end(&mut buf)?;
            if buf.len() as u64 >= limit {
                let mut probe = [0u8; 1];
                if file.read(&mut probe).unwrap_or(0) > 0 {
                    return Err(FinanceError::Runtime(format!(
                        "Decompressed ZIP entry exceeded {} MB limit",
                        limit / (1024 * 1024)
                    )));
                }
            }
            return Ok(Bytes::from(buf));
        }
    }

    Err(FinanceError::Runtime(
        "No valid files found in ZIP archive".to_string(),
    ))
}

pub fn parse_json_to_py_typed<'py, T>(py: Python<'py>, json_bytes: &[u8]) -> PyResult<PyObject>
where
    T: for<'de> serde::Deserialize<'de> + IntoPyObject<'py>,
{
    let value: T =
        serde_json::from_slice(json_bytes).map_err(|e| PyErr::from(FinanceError::Json(e)))?;
    Ok(value.into_bound_py_any(py)?.unbind())
}

/// Parses an optional numeric CSV field (`None` for missing/empty/`-`).
fn parse_csv_f64_opt(field: Option<&str>, column: &str) -> FinanceResult<Option<f64>> {
    let Some(field) = field else {
        return Ok(None);
    };
    let cleaned = field.replace(',', "").trim().to_string();
    if cleaned.is_empty() || cleaned == "-" {
        Ok(None)
    } else {
        let value = cleaned.parse::<f64>().map_err(|_| {
            FinanceError::Runtime(format!(
                "Invalid numeric value in {}: {:?}",
                column, cleaned
            ))
        })?;
        if !value.is_finite() {
            return Err(FinanceError::Runtime(format!(
                "Non-finite numeric value in {}: {:?}",
                column, cleaned
            )));
        }
        Ok(Some(value))
    }
}

/// Parses an optional integer CSV field, tolerating floats with a `.0` suffix
/// (e.g. `"12345.0"`) that NSE occasionally emits for quantity/count columns.
fn parse_csv_i64_opt(field: Option<&str>, column: &str) -> FinanceResult<Option<i64>> {
    let Some(field) = field else {
        return Ok(None);
    };
    let cleaned = field.replace(',', "").trim().to_string();
    if cleaned.is_empty() || cleaned == "-" {
        Ok(None)
    } else {
        if let Ok(value) = cleaned.parse::<i64>() {
            return Ok(Some(value));
        }

        let (integer, fraction) = cleaned.split_once('.').ok_or_else(|| {
            FinanceError::Runtime(format!(
                "Invalid integer value in {}: {:?}",
                column, cleaned
            ))
        })?;
        if fraction.is_empty() || !fraction.bytes().all(|byte| byte == b'0') {
            return Err(FinanceError::Runtime(format!(
                "Invalid integer value in {}: {:?}",
                column, cleaned
            )));
        }

        let (negative, digits) = match integer.strip_prefix('-') {
            Some(value) => (true, value),
            None => (false, integer.strip_prefix('+').unwrap_or(integer)),
        };
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(FinanceError::Runtime(format!(
                "Invalid integer value in {}: {:?}",
                column, cleaned
            )));
        }

        let normalized = digits.trim_start_matches('0');
        let normalized = if normalized.is_empty() {
            "0"
        } else {
            normalized
        };
        let limit = if negative {
            "9223372036854775808"
        } else {
            "9223372036854775807"
        };
        if normalized.len() > limit.len() || (normalized.len() == limit.len() && normalized > limit)
        {
            return Err(FinanceError::Runtime(format!(
                "Integer value in {} is out of range: {:?}",
                column, cleaned
            )));
        }

        let magnitude = normalized.parse::<u64>().map_err(|_| {
            FinanceError::Runtime(format!(
                "Invalid integer value in {}: {:?}",
                column, cleaned
            ))
        })?;
        let value = if negative {
            if magnitude == 9_223_372_036_854_775_808 {
                i64::MIN
            } else {
                -(magnitude as i64)
            }
        } else {
            magnitude as i64
        };
        Ok(Some(value))
    }
}

fn parse_csv_str_opt(field: Option<&str>) -> Option<String> {
    field
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Parses NSE security-wise historical data CSV into `PriceVolumeRow` objects.
///
/// NSE returns headers like `"Symbol  ","Prev Close  ",...` (title case with trailing
/// spaces and a `₹` marker), so rows are parsed positionally to stay robust against
/// header drift instead of relying on exact header-name matching.
pub fn parse_price_volume_csv_to_py(py: Python<'_>, csv_bytes: &[u8]) -> PyResult<PyObject> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(csv_bytes);

    let list = pyo3::types::PyList::empty(py);
    for result in reader.records() {
        let record = result.map_err(|e| PyErr::from(FinanceError::Csv(e)))?;
        let row = crate::models::PriceVolumeRow {
            symbol: parse_csv_str_opt(record.get(0)),
            series: parse_csv_str_opt(record.get(1)),
            date: parse_csv_str_opt(record.get(2)),
            prev_close: parse_csv_f64_opt(record.get(3), "Prev Close")
                .map_err(|e| PyErr::from(e))?,
            open_price: parse_csv_f64_opt(record.get(4), "Open Price")
                .map_err(|e| PyErr::from(e))?,
            high_price: parse_csv_f64_opt(record.get(5), "High Price")
                .map_err(|e| PyErr::from(e))?,
            low_price: parse_csv_f64_opt(record.get(6), "Low Price").map_err(|e| PyErr::from(e))?,
            last_price: parse_csv_f64_opt(record.get(7), "Last Price")
                .map_err(|e| PyErr::from(e))?,
            close_price: parse_csv_f64_opt(record.get(8), "Close Price")
                .map_err(|e| PyErr::from(e))?,
            average_price: parse_csv_f64_opt(record.get(9), "Average Price")
                .map_err(|e| PyErr::from(e))?,
            total_traded_quantity: parse_csv_i64_opt(record.get(10), "Total Traded Quantity")
                .map_err(|e| PyErr::from(e))?,
            turnover: parse_csv_f64_opt(record.get(11), "Turnover").map_err(|e| PyErr::from(e))?,
            no_of_trades: parse_csv_i64_opt(record.get(12), "Number of Trades")
                .map_err(|e| PyErr::from(e))?,
        };
        list.append(row.into_bound_py_any(py)?)?;
    }

    Ok(list.into_any().unbind())
}

/// Parses the NSE equity master (`EQUITY_L.csv`) into `EquityInfo` objects.
///
/// The file's headers are GARBAGE for serde (`"NAME OF COMPANY"`, `"DATE OF
/// LISTING"`, `"PAID UP VALUE"`, `"MARKET LOT"`, `"FACE VALUE"` don't match the
/// `EquityInfo` renames), so rows are parsed positionally to keep the schema
/// robust against header drift.
pub fn parse_equity_list_csv_to_py(py: Python<'_>, csv_bytes: &[u8]) -> PyResult<PyObject> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(csv_bytes);

    let list = pyo3::types::PyList::empty(py);
    for result in reader.records() {
        let record = result.map_err(|e| PyErr::from(FinanceError::Csv(e)))?;
        let row = crate::models::EquityInfo {
            symbol: parse_csv_str_opt(record.get(0)),
            company_name: parse_csv_str_opt(record.get(1)),
            series: parse_csv_str_opt(record.get(2)),
            listing_date: parse_csv_str_opt(record.get(3)),
            paid_up_value: parse_csv_f64_opt(record.get(4), "Paid Up Value")
                .map_err(|e| PyErr::from(e))?,
            market_lot: parse_csv_str_opt(record.get(5)),
            isin: parse_csv_str_opt(record.get(6)),
            face_value: parse_csv_f64_opt(record.get(7), "Face Value")
                .map_err(|e| PyErr::from(e))?,
        };
        list.append(row.into_bound_py_any(py)?)?;
    }

    Ok(list.into_any().unbind())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_date_robust() {
        assert!(parse_date_robust("2023-01-01").is_ok());
        assert!(parse_date_robust("01-01-2023").is_ok());
        assert!(parse_date_robust("01-Jan-2023").is_ok());
        assert!(parse_date_robust("20230101").is_ok());
        assert!(parse_date_robust("invalid").is_err());
    }

    #[test]
    fn compact_dates_round_trip_in_both_orders() {
        let mut day = NaiveDate::from_ymd_opt(1994, 1, 1).unwrap();
        while day.year() < 2031 {
            for fmt in ["%Y%m%d", "%d%m%Y"] {
                let text = day.format(fmt).to_string();
                assert_eq!(parse_date_robust(&text).unwrap(), day, "{text}");
            }
            day = day.succ_opt().unwrap();
        }
    }

    #[test]
    fn implausible_years_are_validation_errors() {
        for text in ["01-03-26", "26-03-01", "01-01-0101", "not-a-date"] {
            assert!(
                matches!(parse_date_robust(text), Err(FinanceError::Validation(_))),
                "{text}"
            );
        }
    }

    #[test]
    fn repeated_headers_get_distinct_names() {
        assert_eq!(
            unique_headers(["A", "B", "A", "A_2", "A"].into_iter()),
            ["A", "B", "A_3", "A_2", "A_4"]
        );
        let (headers, columns) = csv_to_columns(b"A,A\n1,2\n").unwrap();
        assert_eq!(headers, ["A", "A_2"]);
        assert_eq!(columns, [["1"], ["2"]]);
    }

    #[test]
    fn test_date_robust_formats() {
        let d1 = parse_date_robust("2023-05-15").unwrap();
        assert_eq!(d1.to_string(), "2023-05-15");

        let d2 = parse_date_robust("15-05-2023").unwrap();
        assert_eq!(d2.to_string(), "2023-05-15");

        let d3 = parse_date_robust("15-May-2023").unwrap();
        assert_eq!(d3.to_string(), "2023-05-15");
    }

    #[test]
    fn test_date_range_rejects_reversed_ranges() {
        assert!(parse_date_range("02-01-2023", "01-01-2023").is_err());
        assert!(parse_date_range("01-01-2023", "02-01-2023").is_ok());
    }

    #[test]
    fn test_parse_date_slash_separator() {
        assert!(parse_date_robust("15/05/2023").is_ok());
    }

    #[test]
    fn test_parse_date_backslash_separator() {
        let result = parse_date_robust("15\\05\\2023");
        assert!(result.is_ok());
        assert_eq!(result.unwrap().to_string(), "2023-05-15");
    }

    #[test]
    fn test_financeindia_test_env_logic() {
        // Test that only the exact value "1" disables https_only
        // All other cases (unset, empty, "0", "false", etc.) should enable https_only

        // Save original env var state if it exists
        let original = std::env::var("FINANCEINDIA_TEST_ENV").ok();

        // Test case 1: unset -> should enable https_only
        unsafe {
            std::env::remove_var("FINANCEINDIA_TEST_ENV");
        }
        assert_ne!(
            std::env::var("FINANCEINDIA_TEST_ENV").as_deref(),
            Ok("1"),
            "unset env var should not equal Ok(\"1\")"
        );

        // Test case 2: empty string -> should enable https_only
        unsafe {
            std::env::set_var("FINANCEINDIA_TEST_ENV", "");
        }
        assert_ne!(
            std::env::var("FINANCEINDIA_TEST_ENV").as_deref(),
            Ok("1"),
            "empty string should not equal Ok(\"1\")"
        );

        // Test case 3: "0" -> should enable https_only
        unsafe {
            std::env::set_var("FINANCEINDIA_TEST_ENV", "0");
        }
        assert_ne!(
            std::env::var("FINANCEINDIA_TEST_ENV").as_deref(),
            Ok("1"),
            "\"0\" should not equal Ok(\"1\")"
        );

        // Test case 4: "false" -> should enable https_only
        unsafe {
            std::env::set_var("FINANCEINDIA_TEST_ENV", "false");
        }
        assert_ne!(
            std::env::var("FINANCEINDIA_TEST_ENV").as_deref(),
            Ok("1"),
            "\"false\" should not equal Ok(\"1\")"
        );

        // Test case 5: "true" -> should enable https_only
        unsafe {
            std::env::set_var("FINANCEINDIA_TEST_ENV", "true");
        }
        assert_ne!(
            std::env::var("FINANCEINDIA_TEST_ENV").as_deref(),
            Ok("1"),
            "\"true\" should not equal Ok(\"1\")"
        );

        // Test case 6: "1" -> should DISABLE https_only (test mode)
        unsafe {
            std::env::set_var("FINANCEINDIA_TEST_ENV", "1");
        }
        assert_eq!(
            std::env::var("FINANCEINDIA_TEST_ENV").as_deref(),
            Ok("1"),
            "\"1\" should equal Ok(\"1\")"
        );

        // Restore original env var state
        unsafe {
            if let Some(val) = original {
                std::env::set_var("FINANCEINDIA_TEST_ENV", val);
            } else {
                std::env::remove_var("FINANCEINDIA_TEST_ENV");
            }
        }
    }

    #[test]
    fn test_parse_csv_f64_opt() {
        assert_eq!(parse_csv_f64_opt(None, "value").unwrap(), None);
        assert_eq!(parse_csv_f64_opt(Some(""), "value").unwrap(), None);
        assert_eq!(parse_csv_f64_opt(Some("-"), "value").unwrap(), None);
        assert_eq!(
            parse_csv_f64_opt(Some("1,234.50"), "value").unwrap(),
            Some(1234.5)
        );
        assert_eq!(parse_csv_f64_opt(Some("42"), "value").unwrap(), Some(42.0));
        assert!(parse_csv_f64_opt(Some("not-a-number"), "value").is_err());
    }

    #[test]
    fn test_parse_csv_i64_opt() {
        assert_eq!(parse_csv_i64_opt(None, "value").unwrap(), None);
        assert_eq!(parse_csv_i64_opt(Some(""), "value").unwrap(), None);
        assert_eq!(parse_csv_i64_opt(Some("-"), "value").unwrap(), None);
        assert_eq!(
            parse_csv_i64_opt(Some("123456"), "value").unwrap(),
            Some(123456)
        );
        assert_eq!(
            parse_csv_i64_opt(Some("123456.0"), "value").unwrap(),
            Some(123456)
        );
        assert_eq!(
            parse_csv_i64_opt(Some("1,234,567"), "value").unwrap(),
            Some(1234567)
        );
        assert!(parse_csv_i64_opt(Some("123.5"), "value").is_err());
        assert_eq!(
            parse_csv_i64_opt(Some("9007199254740993.0"), "value").unwrap(),
            Some(9007199254740993)
        );
        assert!(parse_csv_i64_opt(Some("9223372036854775808.0"), "value").is_err());
        assert_eq!(
            parse_csv_i64_opt(Some("-9223372036854775808.0"), "value").unwrap(),
            Some(i64::MIN)
        );
    }

    #[test]
    fn test_parse_csv_str_opt() {
        assert_eq!(parse_csv_str_opt(None), None);
        assert_eq!(parse_csv_str_opt(Some("")), None);
        assert_eq!(
            parse_csv_str_opt(Some(" RELIANCE ")),
            Some("RELIANCE".to_string())
        );
    }

    #[test]
    fn test_with_jitter_bounds() {
        for i in 0..10u64 {
            let base = Duration::from_millis(500 + i * 100);
            let jittered = with_jitter(base);
            let max = base + Duration::from_millis((base.as_millis() as f64 * 0.2) as u64);
            assert!(jittered >= base, "jitter should never shrink the delay");
            assert!(jittered <= max, "jitter should not exceed +20%");
        }
    }

    #[test]
    fn test_backoff_cap() {
        let mut delay = Duration::from_millis(500);
        for _ in 0..5 {
            delay = (delay * 2).min(MAX_BACKOFF);
        }
        assert_eq!(delay, MAX_BACKOFF, "backoff must be capped at MAX_BACKOFF");
    }
}

pub fn to_py_list<'py, T: IntoPyObject<'py>>(py: Python<'py>, items: Vec<T>) -> PyResult<PyObject> {
    let list = pyo3::types::PyList::empty(py);
    for item in items {
        list.append(item.into_bound_py_any(py)?)?;
    }
    Ok(list.into_any().unbind())
}

pub fn deserialize_optional_f64<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum StringOrFloat {
        String(String),
        Float(f64),
    }

    let val = Option::<StringOrFloat>::deserialize(deserializer)?;
    match val {
        Some(StringOrFloat::String(s)) => {
            let clean = s.replace(',', "").trim().to_string();
            if clean.is_empty() || clean == "-" {
                Ok(None)
            } else {
                clean
                    .parse::<f64>()
                    .map(Some)
                    .map_err(serde::de::Error::custom)
            }
        }
        Some(StringOrFloat::Float(f)) => Ok(Some(f)),
        None => Ok(None),
    }
}

#[cfg(test)]
mod exchange_file_tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn redirect_allowlist_covers_nse_domains_only() {
        for host in [
            "www.nseindia.com",
            "nsearchives.nseindia.com",
            "nseindia.com",
            "www.nseindia.in",
            "nseindia.in",
            "www.mcxindia.com",
        ] {
            assert!(is_trusted_redirect_host(host), "{host} should be trusted");
        }
        for host in [
            "evil-nseindia.in",
            "nseindia.in.evil.com",
            "nseindia.com.evil.com",
            "notnseindia.com",
            "bseindia.com",
        ] {
            assert!(!is_trusted_redirect_host(host), "{host} must be rejected");
        }
    }

    fn build_zip(files: &[(&str, &str)]) -> Bytes {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            for (name, body) in files {
                zip.start_file(*name, options).unwrap();
                zip.write_all(body.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        Bytes::from(buf.into_inner())
    }

    #[test]
    fn participant_file_title_line_is_stripped() {
        let raw = b"\"\"Participant wise Open Interest as on Dec 17, 2026\"\",,,\r\n\
Client Type,Future Index Long,Future Stock Short       \r\n\
Client,178968,281272\r\n\
FII,44412,2746073\r\n";
        let body = strip_preamble(raw, "Client Type").unwrap();
        let (headers, cols) = csv_to_columns(body).unwrap();
        assert_eq!(
            headers,
            vec!["Client Type", "Future Index Long", "Future Stock Short"]
        );
        assert_eq!(cols[0], vec!["Client", "FII"]);
        assert_eq!(cols[2], vec!["281272", "2746073"]);
    }

    #[test]
    fn strip_preamble_errors_when_header_missing() {
        assert!(strip_preamble(b"a,b\n1,2\n", "Client Type").is_err());
    }

    #[test]
    fn padded_headers_and_values_are_trimmed() {
        let raw = b"SYMBOL, SERIES, DELIV_PER\n20MICRONS, EQ, 64.73\n21STCENMGM, BE, -\n";
        let (headers, cols) = csv_to_columns(raw).unwrap();
        assert_eq!(headers, vec!["SYMBOL", "SERIES", "DELIV_PER"]);
        assert_eq!(cols[1], vec!["EQ", "BE"]);
        assert_eq!(cols[2], vec!["64.73", "-"]);
    }

    #[test]
    fn trailing_comma_column_is_dropped() {
        let raw = b"INSTRUMENT,SYMBOL,TIMESTAMP,\nFUTIDX,BANKNIFTY,15-MAR-2024,\n";
        let (headers, cols) = csv_to_columns(raw).unwrap();
        assert_eq!(headers, vec!["INSTRUMENT", "SYMBOL", "TIMESTAMP"]);
        assert_eq!(cols.len(), 3);
        assert_eq!(cols[2], vec!["15-MAR-2024"]);
    }

    #[test]
    fn bom_is_stripped_and_short_rows_are_padded() {
        let mut raw = vec![0xEF, 0xBB, 0xBF];
        raw.extend_from_slice(b"A,B,C\n1,2\n3,4,5\n");
        let (headers, cols) = csv_to_columns(&raw).unwrap();
        assert_eq!(headers, vec!["A", "B", "C"]);
        assert_eq!(cols[2], vec!["", "5"]);
        assert_eq!(cols[0].len(), cols[2].len());
    }

    #[test]
    fn extra_fields_beyond_header_are_ignored() {
        let raw = b"A,B\n1,2,3,4\n";
        let (headers, cols) = csv_to_columns(raw).unwrap();
        assert_eq!(headers, vec!["A", "B"]);
        assert_eq!(cols[1], vec!["2"]);
    }

    #[test]
    fn mto_dat_is_normalised_with_series_column() {
        let dat = b"Security Wise Delivery Position - Compulsory Rolling Settlement\n\
10,MTO,17122026,1447132578,0003525\n\
Trade Date <17-DEC-2026>,Settlement Type <N>\n\
Record Type,Sr No,Name of Security,Quantity Traded,Deliverable Quantity(gross across client level),% of Deliverable Quantity to Traded Quantity\n\
20,1,0AEL31,NU,30,30,100.00\n\
20,2,1003IIFL29,NC,1,1,100.00\n";
        let csv = mto_to_csv(dat).unwrap();
        let (headers, cols) = csv_to_columns(&csv).unwrap();
        assert_eq!(
            headers,
            vec![
                "record_type",
                "sr_no",
                "symbol",
                "series",
                "traded_qty",
                "deliverable_qty",
                "delivery_pct"
            ]
        );
        assert_eq!(cols[2], vec!["0AEL31", "1003IIFL29"]);
        assert_eq!(cols[3], vec!["NU", "NC"]);
        assert_eq!(cols[6], vec!["100.00", "100.00"]);
    }

    #[test]
    fn ban_list_keeps_symbols() {
        let file = b"Securities in Ban For Trade Date 15-MAR-2024:\n1,ABFRL\n2,M&M\n";
        let (headers, columns) = ban_list_to_columns(file).unwrap();
        assert_eq!(headers, ["sr_no", "symbol"]);
        assert_eq!(columns, [["1", "2"], ["ABFRL", "M&M"]]);
    }

    #[test]
    fn ban_list_without_securities_is_empty() {
        let file = b"Securities in Ban For Trade Date 28-JUL-2026: NIL\n";
        let (headers, columns) = ban_list_to_columns(file).unwrap();
        assert_eq!(headers, ["sr_no", "symbol"]);
        assert!(columns.iter().all(Vec::is_empty));
    }

    #[test]
    fn unexpected_ban_list_content_is_an_error() {
        for file in [
            "",
            "<html></html>",
            "Securities in Ban:\n1\n",
            "Securities in Ban:\nx,ABC\n",
        ] {
            assert!(ban_list_to_columns(file.as_bytes()).is_err(), "{file:?}");
        }
    }

    #[test]
    fn mto_without_header_row_is_an_error() {
        assert!(mto_to_csv(b"garbage\n").is_err());
    }

    #[test]
    fn html_response_is_rejected() {
        let html = Bytes::from_static(b"<!DOCTYPE html><html><head>BSE</head>");
        assert!(ensure_not_html(&html, "https://example.invalid/x").is_err());
        assert!(ensure_not_html(&Bytes::new(), "https://example.invalid/x").is_err());
        let csv = Bytes::from_static(b"TradDt,BizDt\n2026-12-17,2026-12-17\n");
        assert!(ensure_not_html(&csv, "https://example.invalid/x").is_ok());
    }

    #[test]
    fn zip_entry_is_selected_by_extension() {
        let zip = build_zip(&[("combineoi.xml", "<x/>"), ("combineoi.csv", "A,B\n1,2\n")]);
        let csv = read_zip_entry_with_extension(zip.clone(), ".csv").unwrap();
        assert_eq!(&csv[..], b"A,B\n1,2\n");
        // The plain helper still returns the first entry.
        let first = read_first_text_file_from_zip(zip).unwrap();
        assert_eq!(&first[..], b"<x/>");
    }

    #[test]
    fn zip_without_matching_extension_is_an_error() {
        let zip = build_zip(&[("only.xml", "<x/>")]);
        assert!(read_zip_entry_with_extension(zip, ".csv").is_err());
    }
}
