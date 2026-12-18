use crate::common::{
    fetch_bytes, parse_date_range, parse_date_robust, read_first_text_file_from_zip,
};
use crate::error::{FinanceError, FinanceResult};
use bytes::Bytes;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::Client;

// --- Private helpers -----------------------------------------------------------

/// Shared implementation for bulk/block/short-selling deal endpoints.
/// The `option_type` parameter maps to the NSE API's `optionType` query parameter.
async fn fetch_deal_data(
    client: &Client,
    option_type: &str,
    from_date: &str,
    to_date: &str,
) -> FinanceResult<Bytes> {
    let (from, to) = parse_date_range(from_date, to_date)?;
    let url = format!(
        "https://www.nseindia.com/api/historicalOR/bulk-block-short-deals?optionType={}&from={}&to={}&csv=true",
        option_type,
        from.format(crate::common::NSE_DATE_FMT),
        to.format(crate::common::NSE_DATE_FMT)
    );
    fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/report-detail/display-bulk-and-block-deals"),
    )
    .await
}

// --- Public API functions ------------------------------------------------------

/// Fetches the Equity Bhavcopy (UDiFF format) for a given date.
pub async fn bhav_copy_equities(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/content/cm/BhavCopy_NSE_CM_0_0_0_{}_F_0000.csv.zip",
        d.format("%Y%m%d")
    );
    let bytes = fetch_bytes(client, &url, Some(crate::common::NSE_ALL_REPORTS_URL)).await?;
    read_first_text_file_from_zip(bytes)
}

/// Fetches the legacy (pre-UDiFF) Equity Bhavcopy for a given date.
///
/// NSE served this format from 1994-11-03 until 2024-07-05; later dates return
/// HTTP 404 (use [`bhav_copy_equities`] for the UDiFF format instead). The
/// header row ends with a trailing comma, so parse it with the tolerant parser.
pub async fn bhav_copy_equities_legacy(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/content/historical/EQUITIES/{}/{}/cm{}bhav.csv.zip",
        d.format("%Y"),
        d.format("%b").to_string().to_uppercase(),
        d.format("%d%b%Y").to_string().to_uppercase()
    );
    let bytes = fetch_bytes(client, &url, Some(crate::common::NSE_ALL_REPORTS_URL)).await?;
    read_first_text_file_from_zip(bytes)
}

/// Fetches the full-market "security-wise bhavcopy with delivery" CSV for a date.
///
/// One request returns OHLC, volume, turnover, trades, delivery quantity and
/// delivery percentage for every listed security (unlike
/// [`deliverable_position_data`], which is per symbol).
pub async fn delivery_bhavcopy(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/products/content/sec_bhavdata_full_{}.csv",
        d.format("%d%m%Y")
    );
    fetch_bytes(client, &url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches the security-wise delivery position file (`MTO_DDMMYYYY.DAT`) for a date.
///
/// The raw `.DAT` is returned; [`crate::common::mto_to_csv`] normalises it.
pub async fn mto_delivery(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/archives/equities/mto/MTO_{}.DAT",
        d.format("%d%m%Y")
    );
    fetch_bytes(client, &url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches NSCCL's daily EWMA volatility file (`CMVOLT`) for a date.
///
/// Columns include the underlying close, log return and the daily/annualised
/// volatility NSE uses as an input to margining.
pub async fn daily_volatility(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/archives/nsccl/volt/CMVOLT_{}.CSV",
        d.format("%d%m%Y")
    );
    fetch_bytes(client, &url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches the consolidated daily surveillance indicator file (`REG1_IND`) for a date.
///
/// One row per security with its GSM stage, long/short-term ASM, ESM, pledge
/// and similar flags, which makes it usable as a daily point-in-time archive.
pub async fn surveillance_indicators(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/content/cm/REG1_IND{}.csv",
        d.format("%d%m%y")
    );
    fetch_bytes(client, &url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches historical price and volume data for a given security.
pub async fn price_volume_data(
    client: &Client,
    symbol: &str,
    from_date: &str,
    to_date: &str,
) -> FinanceResult<Bytes> {
    crate::common::validate_string_param(symbol, "symbol", 20)?;
    let (from, to) = parse_date_range(from_date, to_date)?;
    let encoded_symbol = utf8_percent_encode(symbol, NON_ALPHANUMERIC).to_string();
    let url = format!(
        "https://www.nseindia.com/api/historicalOR/generateSecurityWiseHistoricalData?from={}&to={}&symbol={}&type=priceVolume&series=ALL&csv=true",
        from.format(crate::common::NSE_DATE_FMT),
        to.format(crate::common::NSE_DATE_FMT),
        encoded_symbol
    );
    fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/report-detail/eq_security"),
    )
    .await
}

/// Fetches bulk deal data for a date range.
pub async fn bulk_deal_data(
    client: &Client,
    from_date: &str,
    to_date: &str,
) -> FinanceResult<Bytes> {
    fetch_deal_data(client, "bulk_deals", from_date, to_date).await
}

/// Fetches block deals data for a date range.
pub async fn block_deals_data(
    client: &Client,
    from_date: &str,
    to_date: &str,
) -> FinanceResult<Bytes> {
    fetch_deal_data(client, "block_deals", from_date, to_date).await
}

/// Fetches short selling data for a date range.
pub async fn short_selling_data(
    client: &Client,
    from_date: &str,
    to_date: &str,
) -> FinanceResult<Bytes> {
    fetch_deal_data(client, "short_selling", from_date, to_date).await
}

/// Fetches advances and declines data.
pub async fn advances_declines(client: &Client) -> FinanceResult<Bytes> {
    let url = "https://www.nseindia.com/api/equity-stock-indices?index=ALL%20INDICES";
    fetch_bytes(
        client,
        url,
        Some("https://www.nseindia.com/market-data/live-equity-market"),
    )
    .await
}

/// Fetches monthly settlement statistics for a financial year (`"YYYY-YYYY"`).
pub async fn monthly_settlement_stats(client: &Client, fin_year: &str) -> FinanceResult<Bytes> {
    let parts: Vec<&str> = fin_year.split('-').collect();
    if parts.len() != 2 || parts[0].len() != 4 || parts[1].len() != 4 {
        return Err(FinanceError::Runtime(
            "Invalid fin_year format. Expected YYYY-YYYY (e.g., 2024-2025).".to_string(),
        ));
    }

    let y1: u32 = parts[0]
        .parse()
        .map_err(|_| FinanceError::Runtime("Invalid start year".to_string()))?;
    let y2: u32 = parts[1]
        .parse()
        .map_err(|_| FinanceError::Runtime("Invalid end year".to_string()))?;

    if y2 != y1 + 1 {
        return Err(FinanceError::Runtime(
            "Invalid financial year. End year must be Start year + 1.".to_string(),
        ));
    }

    let url = format!(
        "https://www.nseindia.com/api/historicalOR/monthly-sett-stats-data?finYear={}",
        fin_year
    );
    fetch_bytes(client, &url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches 52-week high or low data.
///
/// `mode` must be exactly `"high"` or `"low"`.
pub async fn fifty_two_week_high_low(client: &Client, mode: &str) -> FinanceResult<Bytes> {
    let url = match mode {
        "low" => "https://www.nseindia.com/api/live-analysis-data-52weeklowstock",
        "high" => "https://www.nseindia.com/api/live-analysis-data-52weekhighstock",
        other => {
            return Err(FinanceError::Runtime(format!(
                "Invalid mode '{}'. Use \"high\" or \"low\".",
                other
            )));
        }
    };
    fetch_bytes(client, url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches most active securities for a given index name.
pub async fn most_active(client: &Client, mode: &str) -> FinanceResult<Bytes> {
    crate::common::validate_string_param(mode, "mode", 20)?;
    let encoded_mode = utf8_percent_encode(mode, NON_ALPHANUMERIC).to_string();
    let url = format!(
        "https://www.nseindia.com/api/live-analysis-most-active-securities?index={}",
        encoded_mode
    );
    fetch_bytes(client, &url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches top gainers.
pub async fn top_gainers(client: &Client) -> FinanceResult<Bytes> {
    let url = "https://www.nseindia.com/api/live-analysis-variations?index=gainers";
    fetch_bytes(client, url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches top losers.
///
/// Note: NSE's API endpoint uses "loosers" (their intentional spelling). Do not correct it.
pub async fn top_losers(client: &Client) -> FinanceResult<Bytes> {
    let url = "https://www.nseindia.com/api/live-analysis-variations?index=loosers";
    fetch_bytes(client, url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches deliverable position data for a given security.
pub async fn deliverable_position_data(
    client: &Client,
    symbol: &str,
    from_date: &str,
    to_date: &str,
) -> FinanceResult<Bytes> {
    crate::common::validate_string_param(symbol, "symbol", 20)?;
    let (from, to) = parse_date_range(from_date, to_date)?;
    let encoded_symbol = utf8_percent_encode(symbol, NON_ALPHANUMERIC).to_string();
    let url = format!(
        "https://www.nseindia.com/api/historicalOR/generateSecurityWiseHistoricalData?from={}&to={}&symbol={}&type=deliverable&series=ALL&csv=true",
        from.format(crate::common::NSE_DATE_FMT),
        to.format(crate::common::NSE_DATE_FMT),
        encoded_symbol
    );
    fetch_bytes(
        client,
        &url,
        Some("https://www.nseindia.com/report-detail/eq_security"),
    )
    .await
}

/// Fetches the list of all active equities.
pub async fn equity_list(client: &Client) -> FinanceResult<Bytes> {
    let url = "https://archives.nseindia.com/content/equities/EQUITY_L.csv";
    fetch_bytes(client, url, Some("https://www.nseindia.com")).await
}

/// Fetches a detailed quote for an equity symbol.
///
/// NSE deprecated the `/api/quote-equity` endpoint (Akamai-blocked from most
/// non-browser clients) in favour of the NextApi `GetQuoteApi` client. The
/// response wraps the quote under `equityResponse[0]`, which is unwrapped here
/// so the Python API shape is unchanged.
pub async fn equity_quote(client: &Client, symbol: &str) -> FinanceResult<Bytes> {
    crate::common::validate_string_param(symbol, "symbol", 20)?;
    let encoded_symbol = utf8_percent_encode(symbol, NON_ALPHANUMERIC).to_string();
    let url = format!(
        "https://www.nseindia.com/api/NextApi/apiClient/GetQuoteApi?functionName=getSymbolData&marketType=N&series=EQ&symbol={}",
        encoded_symbol
    );
    let bytes = fetch_bytes(
        client,
        &url,
        Some(&format!(
            "https://www.nseindia.com/get-quotes/equity?symbol={}",
            encoded_symbol
        )),
    )
    .await?;

    let value: serde_json::Value = serde_json::from_slice(&bytes)?;
    let quote = value
        .get("equityResponse")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .cloned()
        .ok_or_else(|| {
            FinanceError::Runtime(format!(
                "No equity quote data returned for symbol: {}",
                symbol
            ))
        })?;
    Ok(Bytes::from(serde_json::to_vec(&quote)?))
}

/// Fetches Additional Surveillance Measure (ASM) stocks.
pub async fn asm_stocks(client: &Client) -> FinanceResult<Bytes> {
    let url = "https://www.nseindia.com/api/reportASM";
    fetch_bytes(client, url, Some("https://www.nseindia.com/reports/asm")).await
}

/// Fetches Graded Surveillance Measure (GSM) stocks.
pub async fn gsm_stocks(client: &Client) -> FinanceResult<Bytes> {
    let url = "https://www.nseindia.com/api/reportGSM";
    fetch_bytes(client, url, Some("https://www.nseindia.com/reports/gsm")).await
}

/// Fetches FII/DII trading activity.
pub async fn fii_dii_activity(client: &Client) -> FinanceResult<Bytes> {
    let url = "https://www.nseindia.com/api/fiidiiTradeReact";
    fetch_bytes(
        client,
        url,
        Some("https://www.nseindia.com/reports/fii-dii"),
    )
    .await
}

/// Fetches detailed FII statistics (Excel/XLS binary).
pub async fn fii_stats(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://nsearchives.nseindia.com/content/fo/fii_stats_{}.xls",
        d.format("%d-%b-%Y")
    );
    fetch_bytes(client, &url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches market turnover.
pub async fn market_turnover(client: &Client) -> FinanceResult<Bytes> {
    let url = "https://www.nseindia.com/api/market-turnover-popup";
    fetch_bytes(client, url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Fetches market holidays.
pub async fn holidays(client: &Client) -> FinanceResult<Bytes> {
    let url = "https://www.nseindia.com/api/holiday-master?type=trading";
    fetch_bytes(client, url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}

/// Returns the current market status.
pub async fn market_status(client: &Client) -> FinanceResult<Bytes> {
    let url = "https://www.nseindia.com/api/marketStatus";
    fetch_bytes(client, url, Some(crate::common::NSE_ALL_REPORTS_URL)).await
}
