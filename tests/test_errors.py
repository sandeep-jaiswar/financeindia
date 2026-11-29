"""Offline tests for the public exception hierarchy."""

import financeindia


def test_exception_hierarchy_and_compatibility_alias():
    assert financeindia.FinanceError is financeindia.FinanceException
    assert issubclass(financeindia.ConnectionError, financeindia.HTTPError)
    assert issubclass(financeindia.TimeoutError, financeindia.HTTPError)
    assert issubclass(financeindia.StatusCodeError, financeindia.HTTPError)
    assert issubclass(financeindia.RateLimitError, financeindia.HTTPError)
    assert issubclass(financeindia.JSONParseError, financeindia.DataError)
    assert issubclass(financeindia.CSVParseError, financeindia.DataError)
    assert issubclass(financeindia.XMLParseError, financeindia.DataError)
    assert issubclass(financeindia.UnknownError, financeindia.FinanceException)


def test_exception_instances_support_diagnostics():
    error = financeindia.RateLimitError("retry later")
    error.original_error = "HTTP 429"
    error.retry_after = 30

    assert str(error) == "retry later"
    assert error.original_error == "HTTP 429"
    assert error.retry_after == 30
