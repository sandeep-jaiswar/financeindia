use crate::common::{fetch_bytes, parse_date_range, parse_date_robust};
use crate::error::FinanceResult;
use bytes::Bytes;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::Client;

/// Fetches the end-of-day close file for every NSE index on a given date.
///
/// Includes OHLC, volume, turnover, P/E, P/B and dividend yield per index.
/// NSE also keeps these files for past dates; depth varies, so treat failures
/// on old dates as missing data rather than an outage.
pub async fn index_close_all(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/content/indices/ind_close_all_{}.csv",
        d.format("%d%m%Y")
    );
    fetch_bytes(client, &url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches a list of all NSE market indices.
pub async fn all_indices(client: &Client) -> FinanceResult<Bytes> {
    let url = "https://www.nseindia.com/api/allIndices";
    fetch_bytes(client, url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches constituent stocks for a given index (e.g. `"NIFTY 50"`).
pub async fn index_constituents(client: &Client, index: &str) -> FinanceResult<Bytes> {
    crate::common::validate_string_param(index, "index", 50)?;
    let encoded_index = utf8_percent_encode(index, NON_ALPHANUMERIC).to_string();
    let url = format!(
        "https://www.nseindia.com/api/equity-stock-indices?index={}",
        encoded_index
    );
    fetch_bytes(client, &url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches historical OHLCV data for a specific index.
pub async fn index_history(
    client: &Client,
    index: &str,
    from_date: &str,
    to_date: &str,
) -> FinanceResult<Bytes> {
    crate::common::validate_string_param(index, "index", 50)?;
    let (from, to) = parse_date_range(from_date, to_date)?;
    let encoded_index = utf8_percent_encode(index, NON_ALPHANUMERIC).to_string();
    let url = format!(
        "https://www.nseindia.com/api/historicalOR/indicesHistory?indexType={}&from={}&to={}",
        encoded_index,
        from.format(crate::common::NSE_DATE_FMT),
        to.format(crate::common::NSE_DATE_FMT)
    );
    fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/reports-indices-historical-index-data"),
    )
    .await
}

/// Fetches P/E, P/B, and Dividend Yield for a specific index.
pub async fn index_yield(
    client: &Client,
    index: &str,
    from_date: &str,
    to_date: &str,
) -> FinanceResult<Bytes> {
    crate::common::validate_string_param(index, "index", 50)?;
    let (from, to) = parse_date_range(from_date, to_date)?;
    let encoded_index = utf8_percent_encode(index, NON_ALPHANUMERIC).to_string();
    let url = format!(
        "https://www.nseindia.com/api/historicalOR/indicesYield?indexType={}&from={}&to={}",
        encoded_index,
        from.format(crate::common::NSE_DATE_FMT),
        to.format(crate::common::NSE_DATE_FMT)
    );
    fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/reports-indices-yield"),
    )
    .await
}

/// Fetches India VIX historical data.
pub async fn india_vix_history(
    client: &Client,
    from_date: &str,
    to_date: &str,
) -> FinanceResult<Bytes> {
    let (from, to) = parse_date_range(from_date, to_date)?;
    let url = format!(
        "https://www.nseindia.com/api/historicalOR/vixHistory?from={}&to={}",
        from.format(crate::common::NSE_DATE_FMT),
        to.format(crate::common::NSE_DATE_FMT)
    );
    fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/reports-indices-historical-vix"),
    )
    .await
}

/// Fetches Total Returns Index (TRI) historical values.
///
/// Delegates to `index_history` with the `tri=true` query parameter.
pub async fn total_returns_index(
    client: &Client,
    index: &str,
    from_date: &str,
    to_date: &str,
) -> FinanceResult<Bytes> {
    crate::common::validate_string_param(index, "index", 50)?;
    let (from, to) = parse_date_range(from_date, to_date)?;
    let encoded_index = utf8_percent_encode(index, NON_ALPHANUMERIC).to_string();
    let url = format!(
        "https://www.nseindia.com/api/historicalOR/indicesHistory?indexType={}&from={}&to={}&tri=true",
        encoded_index,
        from.format(crate::common::NSE_DATE_FMT),
        to.format(crate::common::NSE_DATE_FMT)
    );
    fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/reports-indices-historical-index-data"),
    )
    .await
}
