use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use thiserror::Error;

// Create Python exception classes
pyo3::create_exception!(financeindia, FinanceException, PyRuntimeError);
pyo3::create_exception!(financeindia, HTTPError, FinanceException);
pyo3::create_exception!(financeindia, ConnectionError, HTTPError);
pyo3::create_exception!(financeindia, TimeoutError, HTTPError);
pyo3::create_exception!(financeindia, StatusCodeError, HTTPError);
pyo3::create_exception!(financeindia, RateLimitError, HTTPError);
pyo3::create_exception!(financeindia, DataError, FinanceException);
pyo3::create_exception!(financeindia, JSONParseError, DataError);
pyo3::create_exception!(financeindia, CSVParseError, DataError);
pyo3::create_exception!(financeindia, XMLParseError, DataError);
pyo3::create_exception!(financeindia, ValidationError, FinanceException);
pyo3::create_exception!(financeindia, NetworkError, FinanceException);
pyo3::create_exception!(financeindia, UnknownError, FinanceException);

#[derive(Error, Debug)]
pub enum FinanceError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("CSV error: {0}")]
    Csv(#[from] csv::Error),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("XML error: {0}")]
    Xml(#[from] quick_xml::Error),
    #[error("URL parse error: {0}")]
    UrlParse(#[from] url::ParseError),
    #[error("Python error: {0}")]
    PyErr(PyErr),
    #[error("Runtime error: {0}")]
    Runtime(String),

    // New structured errors
    #[error("Rate limited: retry after {0:?} seconds")]
    RateLimited(Option<u64>),
    #[error("Invalid input: {0}")]
    Validation(String),
    #[error("Data error: {0}")]
    Data(String),
    #[error("Network error: {0}")]
    Network(String),
    #[error("HTTP status error: {0}")]
    StatusCode(u16, String),
}

fn add_original_error(err: PyErr, original: impl Into<String>) -> PyErr {
    let original = original.into();
    Python::with_gil(|py| {
        // Keep the public exception useful for diagnostics without exposing the
        // internal Rust error enum as part of the Python API.
        let _ = err.value(py).setattr("original_error", original);
    });
    err
}

fn add_retry_after(err: PyErr, retry_after: Option<u64>) -> PyErr {
    Python::with_gil(|py| {
        let _ = err.value(py).setattr("retry_after", retry_after);
    });
    err
}

impl From<PyErr> for FinanceError {
    fn from(err: PyErr) -> Self {
        FinanceError::PyErr(err)
    }
}

impl From<FinanceError> for PyErr {
    fn from(err: FinanceError) -> PyErr {
        match err {
            FinanceError::Http(e) => {
                let original = e.to_string();
                if e.is_timeout() {
                    add_original_error(TimeoutError::new_err(original.clone()), original)
                } else if e.is_connect() {
                    add_original_error(ConnectionError::new_err(original.clone()), original)
                } else {
                    add_original_error(HTTPError::new_err(original.clone()), original)
                }
            }
            FinanceError::Json(e) => {
                let original = e.to_string();
                add_original_error(JSONParseError::new_err(original.clone()), original)
            }
            FinanceError::Csv(e) => {
                let original = e.to_string();
                add_original_error(CSVParseError::new_err(original.clone()), original)
            }
            FinanceError::Io(e) => {
                let original = e.to_string();
                add_original_error(
                    NetworkError::new_err(format!("IO error: {}", original)),
                    original,
                )
            }
            FinanceError::Zip(e) => {
                let original = e.to_string();
                add_original_error(
                    DataError::new_err(format!("Zip error: {}", original)),
                    original,
                )
            }
            FinanceError::Xml(e) => {
                let original = e.to_string();
                add_original_error(XMLParseError::new_err(original.clone()), original)
            }
            FinanceError::UrlParse(e) => {
                let original = e.to_string();
                add_original_error(
                    ValidationError::new_err(format!("URL parse error: {}", original)),
                    original,
                )
            }
            FinanceError::PyErr(e) => e,
            FinanceError::Runtime(s) => add_original_error(UnknownError::new_err(s.clone()), s),
            FinanceError::RateLimited(retry_after) => {
                let msg = match retry_after {
                    Some(secs) => format!("Rate limited: retry after {} seconds", secs),
                    None => "Rate limited: retry later".to_string(),
                };
                let err = add_original_error(RateLimitError::new_err(msg), "HTTP 429");
                add_retry_after(err, retry_after)
            }
            FinanceError::Validation(msg) => {
                add_original_error(ValidationError::new_err(msg.clone()), msg)
            }
            FinanceError::Data(msg) => add_original_error(DataError::new_err(msg.clone()), msg),
            FinanceError::Network(msg) => {
                add_original_error(NetworkError::new_err(msg.clone()), msg)
            }
            FinanceError::StatusCode(code, msg) => {
                let original = msg.clone();
                add_original_error(
                    StatusCodeError::new_err(format!("HTTP {}: {}", code, msg)),
                    original,
                )
            }
        }
    }
}

pub type FinanceResult<T> = Result<T, FinanceError>;

// Helper to create rate limit errors from HTTP responses
pub fn rate_limited_error(retry_after: Option<u64>) -> FinanceError {
    FinanceError::RateLimited(retry_after)
}

// Helper to create network errors
pub fn network_error(msg: impl Into<String>) -> FinanceError {
    FinanceError::Network(msg.into())
}

// Helper to create status code errors
pub fn status_code_error(status: u16, message: impl Into<String>) -> FinanceError {
    FinanceError::StatusCode(status, message.into())
}
