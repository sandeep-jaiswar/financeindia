"""Validates that `financeindia/financeindia.pyi` is the shipped, accurate
source of truth for the idiomatic Python API.

The Rust model types and the stub must not silently drift apart (the stub is
what IDEs, mypy and pyright show users). This test is offline - it only reads
the stub file bundled with the package.
"""

import re
from pathlib import Path

import pytest

import financeindia

STUB_PATH = Path(financeindia.__file__).parent / "financeindia.pyi"

# (class, attr) -> annotation that must appear in the stub. Keep in sync with
# src/models.rs whenever you change a Rust model field's type.
EXPECTED_FIELDS = {
    "Holiday": {
        "sr_no": "Optional[int]",
    },
    "PriceVolumeRow": {
        "prev_close": "Optional[float]",
        "open_price": "Optional[float]",
        "high_price": "Optional[float]",
        "low_price": "Optional[float]",
        "last_price": "Optional[float]",
        "close_price": "Optional[float]",
        "average_price": "Optional[float]",
        "total_traded_quantity": "Optional[int]",
        "turnover": "Optional[float]",
        "no_of_trades": "Optional[int]",
    },
    "EquityInfo": {
        "paid_up_value": "Optional[float]",
        "market_lot": "Optional[str]",
        "face_value": "Optional[float]",
    },
    "GSMStock": {
        "stage": "Optional[int]",
    },
}


def _class_block(stub: str, class_name: str) -> str:
    match = re.search(
        rf"^class {re.escape(class_name)}:\n(?:.*\n)*?(?=^class |\Z)",
        stub,
        re.MULTILINE,
    )
    assert match, f"class {class_name} is missing from the stub"
    return match.group(0)


def test_stub_ships_inside_package():
    # maturin only bundles `.pyi` files that live inside `python-packages`.
    assert STUB_PATH.exists(), "financeindia.pyi must live inside the financeindia package"


def test_stub_annotations_match_rust_models():
    stub = STUB_PATH.read_text(encoding="utf-8")
    for class_name, fields in EXPECTED_FIELDS.items():
        block = _class_block(stub, class_name)
        for attr, annotation in fields.items():
            assert re.search(
                rf"^\s+{re.escape(attr)}:\s*{re.escape(annotation)}\s*$",
                block,
                re.MULTILINE,
            ), f"{class_name}.{attr} should be annotated as {annotation} in the stub"


def test_stub_exports_error_classes():
    stub = STUB_PATH.read_text(encoding="utf-8")
    for cls in [
        "FinanceException",
        "HTTPError",
        "ConnectionError",
        "TimeoutError",
        "StatusCodeError",
        "RateLimitError",
        "DataError",
        "JSONParseError",
        "CSVParseError",
        "XMLParseError",
        "ValidationError",
        "NetworkError",
        "UnknownError",
    ]:
        assert f"class {cls}" in stub, f"stub is missing exception class {cls}"
    assert "FinanceError = FinanceException" in stub


# --- Research-data endpoints ---------------------------------------------------
# (name, takes_date) -- every one has a parsed form, a `_raw` form, and (for
# tabular data) a Polars `_df` form on the sync client.
RESEARCH_ENDPOINTS = [
    ("bhav_copy_equities_legacy", "date"),
    ("bhav_copy_fo_legacy", "date"),
    ("get_delivery_bhavcopy", "date"),
    ("get_mto_delivery", "date"),
    ("get_daily_volatility", "date"),
    ("get_surveillance_indicators", "date"),
    ("get_participant_oi", "date"),
    ("get_mwpl", "date"),
    ("get_fo_lot_sizes", None),
    ("get_index_close_all", "date"),
    ("get_corporate_actions_range", "range"),
    ("get_bse_bhavcopy", "date"),
    ("get_bse_derivatives_bhavcopy", "date"),
]


def test_research_endpoints_exposed_on_both_clients():
    for name, _ in RESEARCH_ENDPOINTS:
        for cls in (financeindia.FinanceClient, financeindia.AsyncFinanceClient):
            assert hasattr(cls, name), f"{cls.__name__}.{name} is missing"
            assert hasattr(cls, f"{name}_raw"), f"{cls.__name__}.{name}_raw is missing"
        assert hasattr(financeindia.FinanceClient, f"{name}_df"), f"{name}_df is missing"


def test_research_endpoints_declared_in_stub():
    stub = STUB_PATH.read_text(encoding="utf-8")
    sync_block = _class_block(stub, "FinanceClient")
    async_block = _class_block(stub, "AsyncFinanceClient")
    for name, arg in RESEARCH_ENDPOINTS:
        params = {
            "date": r"\(self, date: str\)",
            "range": r"\(self, from_date: str, to_date: str\)",
            None: r"\(self\)",
        }[arg]
        for suffix in ("", "_raw"):
            assert re.search(rf"^\s+def {name}{suffix}{params}", sync_block, re.MULTILINE), (
                f"stub is missing FinanceClient.{name}{suffix}"
            )
            assert re.search(rf"^\s+async def {name}{suffix}{params}", async_block, re.MULTILINE), (
                f"stub is missing AsyncFinanceClient.{name}{suffix}"
            )
        assert re.search(rf"^\s+def {name}_df{params}", sync_block, re.MULTILINE), (
            f"stub is missing FinanceClient.{name}_df"
        )


def test_bse_endpoints_validate_dates_without_network():
    # BSE methods do not refresh the NSE session, so date validation is purely local.
    client = financeindia.FinanceClient()
    for name in ("get_bse_bhavcopy", "get_bse_derivatives_bhavcopy"):
        for suffix in ("", "_raw"):
            with pytest.raises(financeindia.FinanceException) as exc:
                getattr(client, name + suffix)("not-a-date")
            assert not isinstance(
                exc.value,
                (financeindia.HTTPError, financeindia.ConnectionError, financeindia.TimeoutError),
            ), f"{name}{suffix} hit the network instead of validating the date"
