use crate::common::{
    fetch_bytes, parse_date_robust, read_first_text_file_from_zip, read_zip_entry_with_extension,
};
use crate::error::{FinanceError, FinanceResult};
use bytes::Bytes;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::Client;

/// Fetches the F&O Bhavcopy for a given date and segment.
///
/// `segment` must be one of: `"FO"`, `"F&O"`, `"CO"`, `"COMMODITY"`, `"CD"`, `"CURRENCY"`.
pub async fn bhav_copy_derivatives(
    client: &Client,
    date: &str,
    segment: &str,
) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    // Each arm carries the archive base path and the segment code to avoid a
    // runtime `.to_lowercase()` allocation on a known static value.
    let (seg_base, seg_upper) = match segment.to_uppercase().as_str() {
        "FO" | "F&O" => ("https://nsearchives.nseindia.com/content/fo", "FO"),
        "CO" | "COMMODITY" => ("https://nsearchives.nseindia.com/content/com", "CO"),
        "CD" | "CURRENCY" => ("https://nsearchives.nseindia.com/archives/cd/bhav", "CD"),
        _ => {
            return Err(FinanceError::Runtime(
                "Invalid segment. Use FO, CO, or CD.".to_string(),
            ));
        }
    };

    let url = format!(
        "{}/BhavCopy_NSE_{}_0_0_0_{}_F_0000.csv.zip",
        seg_base,
        seg_upper,
        d.format("%Y%m%d")
    );

    let bytes = fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/all-reports-derivatives"),
    )
    .await?;
    read_first_text_file_from_zip(bytes)
}

/// Fetches the legacy (pre-UDiFF) F&O Bhavcopy for a given date.
///
/// NSE served this format from 2000-06-12 until 2024-07-05; later dates return
/// HTTP 404 (use [`bhav_copy_derivatives`] for UDiFF instead). The two formats
/// overlap from 2024-01-01 to 2024-07-05, which is handy for regression tests.
pub async fn bhav_copy_fo_legacy(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/content/historical/DERIVATIVES/{}/{}/fo{}bhav.csv.zip",
        d.format("%Y"),
        d.format("%b").to_string().to_uppercase(),
        d.format("%d%b%Y").to_string().to_uppercase()
    );
    let bytes = fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/all-reports-derivatives"),
    )
    .await?;
    read_first_text_file_from_zip(bytes)
}

/// Fetches participant-wise open interest (CSV, with a title line) for a given date.
pub async fn participant_oi(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/content/nsccl/fao_participant_oi_{}.csv",
        d.format("%d%m%Y")
    );
    fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/all-reports-derivatives"),
    )
    .await
}

/// Fetches the market-wide position limit (MWPL) report for a given date.
///
/// NSE zips a CSV and an XML; the CSV is returned. Only stocks whose open
/// interest is near the limit are listed, with the "Limit for Next Day" status.
pub async fn mwpl(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/archives/nsccl/mwpl/combineoi_{}.zip",
        d.format("%d%m%Y")
    );
    let bytes = fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/all-reports-derivatives"),
    )
    .await?;
    read_zip_entry_with_extension(bytes, ".csv")
}

/// Fetches the current F&O lot-size table (`fo_mktlots.csv`).
///
/// This is a snapshot with one column per expiry month. NSE publishes no dated
/// history; take daily snapshots or use `NewBrdLotQty` from UDiFF bhavcopies.
pub async fn fo_lot_sizes(client: &Client) -> FinanceResult<Bytes> {
    fetch_bytes(
        client,
        "https://nsearchives.nseindia.com/content/fo/fo_mktlots.csv",
        Some("https://www.nseindia.com/all-reports-derivatives"),
    )
    .await
}

/// Fetches the option chain for a given symbol.
///
/// Set `is_index = true` for index option chains (e.g. NIFTY), `false` for equity chains.
///
/// Index chains use the current `option-chain-v3` endpoint, which requires an `expiry`
/// parameter; the nearest expiry is resolved via `option-chain-contract-info`.
/// Equity chains keep the `option-chain-equities` endpoint.
pub async fn option_chain(client: &Client, symbol: &str, is_index: bool) -> FinanceResult<Bytes> {
    crate::common::validate_string_param(symbol, "symbol", 20)?;
    let encoded_symbol = utf8_percent_encode(symbol, NON_ALPHANUMERIC).to_string();

    if !is_index {
        let url = format!(
            "https://www.nseindia.com/api/option-chain-equities?symbol={}",
            encoded_symbol
        );
        return fetch_bytes(client, &url, Some("https://www.nseindia.com/option-chain")).await;
    }

    // Resolve the nearest expiry from the contract-info endpoint.
    let contract_url = format!(
        "https://www.nseindia.com/api/option-chain-contract-info?symbol={}",
        encoded_symbol
    );
    let info_bytes = fetch_bytes(
        client,
        &contract_url,
        Some("https://www.nseindia.com/option-chain"),
    )
    .await?;
    let info: serde_json::Value = serde_json::from_slice(&info_bytes)?;
    let expiry = info
        .get("expiryDates")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            FinanceError::Runtime(format!(
                "No expiry dates found for index option chain: {}",
                symbol
            ))
        })?;

    crate::common::validate_string_param(expiry, "expiry", 20)?;

    let url = format!(
        "https://www.nseindia.com/api/option-chain-v3?type=Indices&symbol={}&expiry={}",
        encoded_symbol,
        utf8_percent_encode(expiry, NON_ALPHANUMERIC)
    );
    fetch_bytes(client, &url, Some("https://www.nseindia.com/option-chain")).await
}

/// Fetches the live F&O security ban list.
pub async fn fo_sec_ban(client: &Client) -> FinanceResult<Bytes> {
    let url = "https://www.nseindia.com/api/equity-stock-indices?index=SECURITIES%20IN%20F%26O%20BAN%20PERIOD";
    fetch_bytes(
        client,
        url,
        Some("https://www.nseindia.com/market-data/live-equity-market"),
    )
    .await
}

/// Fetches SPAN margins (extracts first file from ZIP archive).
pub async fn span_margins(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/archives/nsccl/span/nsccl.{}.i1.zip",
        d.format("%Y%m%d")
    );
    let bytes = fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/all-reports-derivatives"),
    )
    .await?;
    read_first_text_file_from_zip(bytes)
}

/// Fetches the F&O security ban list as a CSV for a specific date.
pub async fn fo_sec_ban_csv(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/archives/fo/sec_ban/fo_secban_{}.csv",
        d.format("%d%m%Y")
    );
    fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/all-reports-derivatives"),
    )
    .await
}

/// Fetches participant-wise trading volumes (CSV) for a given date.
pub async fn participant_volume(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/content/nsccl/fao_participant_vol_{}.csv",
        d.format("%d%m%Y")
    );
    fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/all-reports-derivatives"),
    )
    .await
}

/// Fetches client-wise OI limits (LST file) for a given date.
pub async fn oi_client_limits(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    // NSE expects the date in UPPERCASE DD-MON-YYYY form (e.g. "15-JAN-2024").
    let date_str = d.format("%d-%b-%Y").to_string().to_uppercase();
    let url = format!(
        "https://nsearchives.nseindia.com/content/nsccl/oi_cli_limit_{}.lst",
        date_str
    );
    fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/all-reports-derivatives"),
    )
    .await
}
