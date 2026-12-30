use crate::error::FinanceResult;
use pyo3::IntoPyObjectExt;
use pyo3::prelude::*;
use pyo3_async_runtimes::tokio::future_into_py;
use reqwest::Client;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;

#[pyclass]
pub struct AsyncFinanceClient {
    client: Client,
    last_refresh: Arc<RwLock<Option<Instant>>>,
}

impl AsyncFinanceClient {
    async fn _refresh_session_async(
        client: &Client,
        last_refresh: &RwLock<Option<Instant>>,
    ) -> FinanceResult<()> {
        {
            let lock = last_refresh.read().await;
            if let Some(instant) = *lock
                && instant.elapsed() < crate::common::SESSION_REFRESH_INTERVAL
            {
                return Ok(());
            }
        }

        let mut lock = last_refresh.write().await;
        if let Some(instant) = *lock
            && instant.elapsed() < crate::common::SESSION_REFRESH_INTERVAL
        {
            return Ok(());
        }

        let response = client
            .get(crate::common::NSE_ALL_REPORTS_URL)
            .send()
            .await?;

        response.error_for_status()?;

        *lock = Some(Instant::now());
        Ok(())
    }
}

/// Centralized macro to reduce boilerplate in async methods.
/// Handles client cloning, lock cloning, session refresh, and future conversion.
macro_rules! dispatch_async {
    ($self:expr, $py:expr, $client:ident, $body:expr) => {{
        let $client = $self.client.clone();
        let refresh_lock = $self.last_refresh.clone();
        future_into_py($py, async move {
            let $client = &$client;
            // The future runs on a Tokio worker thread WITHOUT the GIL, so any
            // FinanceError -> PyErr conversion must happen under `with_gil`.
            Self::_refresh_session_async($client, &refresh_lock)
                .await
                .map_err(|e| Python::with_gil(|_| PyErr::from(e)))?;
            $body
        })
    }};
}

/// Like `dispatch_async!` but without the NSE session refresh, for non-NSE hosts
/// (BSE) that must keep working when NSE is blocked or unreachable.
macro_rules! dispatch_async_no_session {
    ($self:expr, $py:expr, $client:ident, $body:expr) => {{
        let $client = $self.client.clone();
        future_into_py($py, async move {
            let $client = &$client;
            $body
        })
    }};
}

#[pymethods]
impl AsyncFinanceClient {
    #[new]
    fn new() -> PyResult<Self> {
        let client = crate::common::build_client(None)?;
        Ok(AsyncFinanceClient {
            client,
            last_refresh: Arc::new(RwLock::new(None)),
        })
    }

    fn _initialize_session<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, Python::with_gil(|py| ().into_py_any(py)))
    }

    fn get_market_status<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::market_status(client).await?;
            Python::with_gil(|py| {
                crate::common::parse_json_to_py_typed::<crate::models::MarketStatusResponse>(
                    py, &bytes,
                )
            })
        })
    }

    fn get_holidays<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::holidays(client).await?;
            Python::with_gil(|py| {
                let response: crate::models::HolidaysResponse = serde_json::from_slice(&bytes)
                    .map_err(|e| PyErr::from(crate::error::FinanceError::Json(e)))?;
                crate::common::to_py_list(py, response.cbm)
            })
        })
    }

    fn get_fii_dii_activity<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::fii_dii_activity(client).await?;
            Python::with_gil(|py| {
                crate::common::parse_json_to_py_typed::<Vec<crate::models::FiiDiiActivity>>(
                    py, &bytes,
                )
            })
        })
    }

    fn get_market_turnover<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::market_turnover(client).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn price_volume_data_raw<'py>(
        &self,
        py: Python<'py>,
        symbol: String,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes =
                crate::equities::price_volume_data(&client, &symbol, &from_date, &to_date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn price_volume_data<'py>(
        &self,
        py: Python<'py>,
        symbol: String,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let csv_str =
                crate::equities::price_volume_data(&client, &symbol, &from_date, &to_date).await?;
            Python::with_gil(|py| crate::common::parse_price_volume_csv_to_py(py, &csv_str))
        })
    }

    fn deliverable_position_data_raw<'py>(
        &self,
        py: Python<'py>,
        symbol: String,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes =
                crate::equities::deliverable_position_data(&client, &symbol, &from_date, &to_date)
                    .await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn deliverable_position_data<'py>(
        &self,
        py: Python<'py>,
        symbol: String,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let csv_str =
                crate::equities::deliverable_position_data(&client, &symbol, &from_date, &to_date)
                    .await?;
            Python::with_gil(|py| crate::common::parse_csv_to_py(py, &csv_str))
        })
    }

    fn bhav_copy_equities_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::bhav_copy_equities(&client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn bhav_copy_equities<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let csv_str = crate::equities::bhav_copy_equities(&client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_to_py(py, &csv_str))
        })
    }

    fn get_equity_list_raw<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::equity_list(client).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn get_equity_list<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let csv_str = crate::equities::equity_list(client).await?;
            Python::with_gil(|py| crate::common::parse_equity_list_csv_to_py(py, &csv_str))
        })
    }

    fn bulk_deal_data_raw<'py>(
        &self,
        py: Python<'py>,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::bulk_deal_data(&client, &from_date, &to_date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn bulk_deal_data<'py>(
        &self,
        py: Python<'py>,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let csv_str = crate::equities::bulk_deal_data(&client, &from_date, &to_date).await?;
            Python::with_gil(|py| crate::common::parse_csv_to_py(py, &csv_str))
        })
    }

    fn block_deals_data_raw<'py>(
        &self,
        py: Python<'py>,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::block_deals_data(&client, &from_date, &to_date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn block_deals_data<'py>(
        &self,
        py: Python<'py>,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let csv_str = crate::equities::block_deals_data(&client, &from_date, &to_date).await?;
            Python::with_gil(|py| crate::common::parse_csv_to_py(py, &csv_str))
        })
    }

    fn short_selling_data_raw<'py>(
        &self,
        py: Python<'py>,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::short_selling_data(&client, &from_date, &to_date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn short_selling_data<'py>(
        &self,
        py: Python<'py>,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let csv_str =
                crate::equities::short_selling_data(&client, &from_date, &to_date).await?;
            Python::with_gil(|py| crate::common::parse_csv_to_py(py, &csv_str))
        })
    }

    fn get_52week_high_low<'py>(
        &self,
        py: Python<'py>,
        mode: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::equities::fifty_two_week_high_low(&client, &mode).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_top_gainers<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::equities::top_gainers(client).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_top_losers<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::equities::top_losers(client).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_most_active<'py>(&self, py: Python<'py>, mode: String) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::equities::most_active(&client, &mode).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_advances_declines<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::equities::advances_declines(client).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_monthly_settlement_stats<'py>(
        &self,
        py: Python<'py>,
        fin_year: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::equities::monthly_settlement_stats(&client, &fin_year).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_equity_quote<'py>(
        &self,
        py: Python<'py>,
        symbol: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::equities::equity_quote(&client, &symbol).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_all_indices<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::indices::all_indices(client).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_index_constituents<'py>(
        &self,
        py: Python<'py>,
        index: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::indices::index_constituents(&client, &index).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_index_history<'py>(
        &self,
        py: Python<'py>,
        index: String,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes =
                crate::indices::index_history(&client, &index, &from_date, &to_date).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_index_yield<'py>(
        &self,
        py: Python<'py>,
        index: String,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes =
                crate::indices::index_yield(&client, &index, &from_date, &to_date).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_india_vix_history<'py>(
        &self,
        py: Python<'py>,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes =
                crate::indices::india_vix_history(&client, &from_date, &to_date).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_total_returns_index<'py>(
        &self,
        py: Python<'py>,
        index: String,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async_no_session!(self, py, client, {
            let json_bytes =
                crate::indices::total_returns_index(&client, &index, &from_date, &to_date).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_option_chain<'py>(
        &self,
        py: Python<'py>,
        symbol: String,
        is_index: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::derivatives::option_chain(&client, &symbol, is_index).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn bhav_copy_derivatives_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
        segment: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::bhav_copy_derivatives(&client, &date, &segment).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn bhav_copy_derivatives<'py>(
        &self,
        py: Python<'py>,
        date: String,
        segment: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let csv_str =
                crate::derivatives::bhav_copy_derivatives(&client, &date, &segment).await?;
            Python::with_gil(|py| crate::common::parse_csv_to_py(py, &csv_str))
        })
    }

    fn get_fo_sec_ban<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::derivatives::fo_sec_ban(client).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_span_margins_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::span_margins(&client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn get_span_margins<'py>(&self, py: Python<'py>, date: String) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let xml = crate::derivatives::span_margins(&client, &date).await?;
            // CPU-heavy: keep it off the async workers and outside the GIL.
            let columns = tokio::task::spawn_blocking(move || crate::span::parse_span(&xml))
                .await
                .map_err(|e| crate::error::FinanceError::Runtime(e.to_string()))??;
            Python::with_gil(|py| columns.into_py(py))
        })
    }

    fn get_fo_ban_list_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::fo_sec_ban_csv(&client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn get_fo_ban_list<'py>(&self, py: Python<'py>, date: String) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let csv_str = crate::derivatives::fo_sec_ban_csv(&client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_to_py(py, &csv_str))
        })
    }

    fn get_participant_volume_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::participant_volume(&client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn get_participant_volume<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let csv_str = crate::derivatives::participant_volume(&client, &date).await?;
            Python::with_gil(|py| crate::common::parse_participant_csv_to_py(py, &csv_str))
        })
    }

    /// Returns the legacy (pre-UDiFF) equity bhavcopy for a date (1994-11-03 to 2024-07-05).
    fn bhav_copy_equities_legacy<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::bhav_copy_equities_legacy(client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_clean_to_py(py, &bytes))
        })
    }

    fn bhav_copy_equities_legacy_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::bhav_copy_equities_legacy(client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    /// Returns the legacy (pre-UDiFF) F&O bhavcopy for a date (2000-06-12 to 2024-07-05).
    fn bhav_copy_fo_legacy<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::bhav_copy_fo_legacy(client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_clean_to_py(py, &bytes))
        })
    }

    fn bhav_copy_fo_legacy_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::bhav_copy_fo_legacy(client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    /// Returns the full-market bhavcopy with delivery quantity and delivery % for a date.
    fn get_delivery_bhavcopy<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::delivery_bhavcopy(client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_clean_to_py(py, &bytes))
        })
    }

    fn get_delivery_bhavcopy_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::delivery_bhavcopy(client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    /// Returns the security-wise delivery position (MTO) for a date, normalised to named columns.
    fn get_mto_delivery<'py>(&self, py: Python<'py>, date: String) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::mto_delivery(client, &date).await?;
            Python::with_gil(|py| crate::common::parse_mto_to_py(py, &bytes))
        })
    }

    fn get_mto_delivery_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::mto_delivery(client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    /// Returns NSCCL's daily EWMA volatility file (CMVOLT) for a date.
    fn get_daily_volatility<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::daily_volatility(client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_clean_to_py(py, &bytes))
        })
    }

    fn get_daily_volatility_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::daily_volatility(client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    /// Returns the consolidated daily surveillance indicators (GSM, ASM, ESM, pledge, ...) for a date.
    fn get_surveillance_indicators<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::surveillance_indicators(client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_clean_to_py(py, &bytes))
        })
    }

    fn get_surveillance_indicators_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::surveillance_indicators(client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    /// Returns participant-wise open interest (Client, DII, FII, Pro, TOTAL) for a date.
    fn get_participant_oi<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::participant_oi(client, &date).await?;
            Python::with_gil(|py| crate::common::parse_participant_csv_to_py(py, &bytes))
        })
    }

    fn get_participant_oi_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::participant_oi(client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    /// Returns the market-wide position limit (MWPL) report for a date.
    fn get_mwpl<'py>(&self, py: Python<'py>, date: String) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::mwpl(client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_clean_to_py(py, &bytes))
        })
    }

    fn get_mwpl_raw<'py>(&self, py: Python<'py>, date: String) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::mwpl(client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    /// Returns the current F&O lot-size table (one column per expiry month).
    fn get_fo_lot_sizes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::fo_lot_sizes(client).await?;
            Python::with_gil(|py| crate::common::parse_csv_clean_to_py(py, &bytes))
        })
    }

    fn get_fo_lot_sizes_raw<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::fo_lot_sizes(client).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    /// Returns the end-of-day close file for all NSE indices (with P/E, P/B, yield) for a date.
    fn get_index_close_all<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::indices::index_close_all(client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_clean_to_py(py, &bytes))
        })
    }

    fn get_index_close_all_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::indices::index_close_all(client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    /// Returns corporate actions with ex-dates inside a date range.
    fn get_corporate_actions_range<'py>(
        &self,
        py: Python<'py>,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes =
                crate::corporate::corporate_actions_range(client, &from_date, &to_date).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_corporate_actions_range_raw<'py>(
        &self,
        py: Python<'py>,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes =
                crate::corporate::corporate_actions_range(client, &from_date, &to_date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    /// Returns the BSE cash-market UDiFF bhavcopy for a date.
    fn get_bse_bhavcopy<'py>(&self, py: Python<'py>, date: String) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async_no_session!(self, py, client, {
            let bytes = crate::bse::bse_bhavcopy(client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_clean_to_py(py, &bytes))
        })
    }

    fn get_bse_bhavcopy_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async_no_session!(self, py, client, {
            let bytes = crate::bse::bse_bhavcopy(client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    /// Returns the BSE derivatives UDiFF bhavcopy for a date.
    fn get_bse_derivatives_bhavcopy<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async_no_session!(self, py, client, {
            let bytes = crate::bse::bse_derivatives_bhavcopy(client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_clean_to_py(py, &bytes))
        })
    }

    fn get_bse_derivatives_bhavcopy_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async_no_session!(self, py, client, {
            let bytes = crate::bse::bse_derivatives_bhavcopy(client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn get_oi_limits_cli_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::oi_client_limits(&client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn get_oi_limits_cli<'py>(&self, py: Python<'py>, date: String) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::oi_client_limits(&client, &date).await?;
            Python::with_gil(|py| {
                let s = String::from_utf8(bytes.to_vec()).map_err(|e| {
                    PyErr::new::<pyo3::exceptions::PyUnicodeDecodeError, _>(e.to_string())
                })?;
                Ok(s.into_py_any(py)?)
            })
        })
    }

    fn get_corporate_actions<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::corporate::corporate_actions(client).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_financial_results<'py>(
        &self,
        py: Python<'py>,
        symbol: String,
        from_date: String,
        to_date: String,
        period: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::corporate::financial_results(
                &client, &symbol, &from_date, &to_date, &period,
            )
            .await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_financial_details<'py>(
        &self,
        py: Python<'py>,
        xbrl_url: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::corporate::parse_xbrl_data(&client, &xbrl_url).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_insider_trades<'py>(
        &self,
        py: Python<'py>,
        from_date: String,
        to_date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes =
                crate::corporate::insider_trades(&client, &from_date, &to_date).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_slb_bhavcopy_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::slb::slb_bhavcopy(&client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn get_slb_bhavcopy<'py>(&self, py: Python<'py>, date: String) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let csv_str = crate::slb::slb_bhavcopy(&client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_to_py(py, &csv_str))
        })
    }

    fn get_slb_eligible<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::slb::slb_eligible(client).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_slb_open_positions<'py>(
        &self,
        py: Python<'py>,
        series: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::slb::live_analysis_slb(&client, &series).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_slb_series_master<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::slb::slb_series_master(client).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_fii_stats<'py>(&self, py: Python<'py>, date: String) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::fii_stats(&client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn get_asm_stocks<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::asm_stocks(client).await?;
            Python::with_gil(|py| {
                let response: crate::models::ASMResponse = serde_json::from_slice(&bytes)
                    .map_err(|e| PyErr::from(crate::error::FinanceError::Json(e)))?;
                crate::common::to_py_list(py, response.into_stocks())
            })
        })
    }

    fn get_gsm_stocks<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::equities::gsm_stocks(client).await?;
            Python::with_gil(|py| {
                crate::common::parse_json_to_py_typed::<Vec<crate::models::GSMStock>>(py, &bytes)
            })
        })
    }

    fn get_short_ban_stocks<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::derivatives::fo_sec_ban(client).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_live_currency_market<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::currency::live_currency_market(client).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_currency_bhavcopy_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::currency::currency_bhavcopy(&client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn get_currency_bhavcopy<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let csv_str = crate::currency::currency_bhavcopy(&client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_to_py(py, &csv_str))
        })
    }

    fn get_live_commodities_market<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let json_bytes = crate::commodities::nse_live_commodities_market(client).await?;
            Python::with_gil(|py| {
                let value = crate::common::parse_json_value(&json_bytes)?;
                crate::to_py_obj(py, value)
            })
        })
    }

    fn get_nse_commodities_bhavcopy_raw<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let bytes = crate::commodities::nse_commodities_bhavcopy(&client, &date).await?;
            Python::with_gil(|py| Ok(pyo3::types::PyBytes::new(py, &bytes).into_any().unbind()))
        })
    }

    fn get_nse_commodities_bhavcopy<'py>(
        &self,
        py: Python<'py>,
        date: String,
    ) -> PyResult<Bound<'py, PyAny>> {
        dispatch_async!(self, py, client, {
            let csv_str = crate::commodities::nse_commodities_bhavcopy(&client, &date).await?;
            Python::with_gil(|py| crate::common::parse_csv_to_py(py, &csv_str))
        })
    }
}
