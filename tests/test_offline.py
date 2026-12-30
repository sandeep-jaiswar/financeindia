"""Offline regression tests for data accuracy (no network access)."""

import inspect
from types import SimpleNamespace

import pytest

import financeindia
from financeindia import _MODEL_COLUMNS, _mcx

MODELS = {
    "get_market_status": financeindia.MarketStatus,
    "get_fii_dii_activity": financeindia.FiiDiiActivity,
    "price_volume_data": financeindia.PriceVolumeRow,
    "get_equity_list": financeindia.EquityInfo,
}


@pytest.mark.parametrize("method", MODELS)
def test_df_columns_match_model_fields(method):
    fields = {n for n, v in vars(MODELS[method]).items() if inspect.isgetsetdescriptor(v)}
    assert set(_MODEL_COLUMNS[method]) == fields


@pytest.mark.parametrize("method", MODELS)
def test_df_unpacks_model_objects(method):
    pytest.importorskip("polars")
    columns = _MODEL_COLUMNS[method]
    rows = [SimpleNamespace(**{c: f"{c}{i}" for c in columns}) for i in range(2)]
    result = SimpleNamespace(market_state=rows) if method == "get_market_status" else rows
    client = SimpleNamespace(**{method: lambda: result})
    df = getattr(financeindia.FinanceClient, method + "_df")(client)
    assert df.columns == list(columns)
    assert df.rows() == [tuple(f"{c}{i}" for c in columns) for i in range(2)]


def test_insider_trades_df_uses_the_data_rows():
    pytest.importorskip("polars")
    payload = {"acqNameList": ["x"], "data": [{"symbol": "AAA"}, {"symbol": "BBB"}]}
    client = SimpleNamespace(get_insider_trades=lambda: payload)
    df = financeindia.FinanceClient.get_insider_trades_df(client)
    assert df["symbol"].to_list() == ["AAA", "BBB"]


def test_total_returns_index_never_returns_price_data():
    client = financeindia.FinanceClient()
    with pytest.raises(financeindia.DataError, match="price index"):
        client.get_total_returns_index("NIFTY 50", "01-12-2026", "10-12-2026")


@pytest.mark.parametrize("text", ["20010203", "03022001", "2001-02-03", "03-Feb-2001"])
def test_mcx_dates(text):
    assert _mcx._parse_date(text) == "03/02/2001"
