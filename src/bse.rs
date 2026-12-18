use crate::common::{ensure_not_html, fetch_bytes, parse_date_robust};
use crate::error::FinanceResult;
use bytes::Bytes;
use reqwest::Client;

const BSE_BHAVCOPY_REFERER: &str = "https://www.bseindia.com/markets/MarketInfo/BhavCopy.aspx";

/// Fetches the BSE cash-market UDiFF Bhavcopy for a given date.
///
/// The file shares the 34-column UDiFF schema with NSE's bhavcopies. BSE
/// answers a missing date with an HTML page and HTTP 200, so the response is
/// validated and an empty/HTML body becomes a `StatusCodeError(404)`.
pub async fn bse_bhavcopy(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://www.bseindia.com/download/BhavCopy/Equity/BhavCopy_BSE_CM_0_0_0_{}_F_0000.CSV",
        d.format("%Y%m%d")
    );
    let bytes = fetch_bytes(client, &url, Some(BSE_BHAVCOPY_REFERER)).await?;
    ensure_not_html(&bytes, &url)?;
    Ok(bytes)
}

/// Fetches the BSE derivatives UDiFF Bhavcopy (SENSEX, BANKEX and a few stock
/// contracts) for a given date, with the same HTML-response guard as
/// [`bse_bhavcopy`].
pub async fn bse_derivatives_bhavcopy(client: &Client, date: &str) -> FinanceResult<Bytes> {
    let d = parse_date_robust(date)?;
    let url = format!(
        "https://www.bseindia.com/download/Bhavcopy/Derivative/BhavCopy_BSE_FO_0_0_0_{}_F_0000.csv",
        d.format("%Y%m%d")
    );
    let bytes = fetch_bytes(client, &url, Some(BSE_BHAVCOPY_REFERER)).await?;
    ensure_not_html(&bytes, &url)?;
    Ok(bytes)
}
