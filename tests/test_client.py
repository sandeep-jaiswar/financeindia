import pytest
import financeindia

@pytest.fixture(scope="module")
def client():
    # Only init client once for the whole integration suite 
    # to avoid excessive connection setups
    return financeindia.FinanceClient()

# Core Macro & Utilities
def test_market_status(client):
    res = client.get_market_status()
    assert len(res.market_state) > 0

def test_holidays(client):
    assert client.get_holidays() is not None

# Equities Module
@pytest.mark.parametrize("mode", ["high", "low"])
def test_52_week(client, mode):
    data = client.get_52week_high_low(mode)
    assert data is not None

def test_top_gainers_losers(client):
    assert client.get_top_gainers() is not None
    assert client.get_top_losers() is not None

def test_equity_list(client):
    data = client.get_equity_list()
    assert len(data) > 0
    # Regression: company_name/isin used to deserialize to None because serde
    # renames never matched the real EQUITY_L.csv headers.
    assert all(row.symbol is not None for row in data)
    assert any(row.company_name is not None for row in data)
    assert any(row.isin is not None for row in data)

def test_price_volume_data(client):
    data = client.price_volume_data("RELIANCE", "01-03-2026", "05-03-2026")
    assert len(data) > 0
    row = data[0]
    assert row.symbol == "RELIANCE"
    assert row.close_price is not None
    assert isinstance(row.close_price, float)
    # Quantity/count fields are integers, not floats.
    assert row.total_traded_quantity is None or isinstance(row.total_traded_quantity, int)
    assert row.no_of_trades is None or isinstance(row.no_of_trades, int)

def test_equity_data_endpoints(client):
    # Test a few core equity data endpoints.
    # Note: get_equity_quote is tested separately; it can be environment-dependent
    # and may fail with HTTP 403 from datacenter IPs due to NSE/Akamai bot detection.
    assert client.get_most_active("NIFTY 50") is not None
    assert client.get_advances_declines() is not None

# Indices Module
def test_indices_endpoints(client):
    assert client.get_all_indices() is not None
    assert client.get_index_constituents("NIFTY 50") is not None

# Derivatives Module
def test_fo_sec_ban(client):
    data = client.get_fo_sec_ban()
    assert data is not None

def test_fo_ban_list_has_symbols(client):
    data = client.get_fo_ban_list("15-03-2024")
    assert list(data) == ["sr_no", "symbol"]
    assert "ABFRL" in data["symbol"]

def test_live_currency_market(client):
    data = client.get_live_currency_market()
    assert data is not None
    assert "data" in data

def test_currency_bhavcopy(client):
    data = client.get_currency_bhavcopy("30-07-2026")
    assert isinstance(data, dict)
    assert "TradDt" in data

def test_live_commodities_market(client):
    data = client.get_live_commodities_market()
    assert data is not None
    assert "marketStatus" in data

def test_equity_quote(client):
    quote = client.get_equity_quote("RELIANCE")
    assert isinstance(quote, dict)
    assert "tradeInfo" in quote
    assert "priceInfo" in quote
    assert quote["tradeInfo"]["lastPrice"] is not None

def test_nse_commodities_bhavcopy(client):
    data = client.get_nse_commodities_bhavcopy("30-07-2026")
    assert isinstance(data, dict)
    assert "TradDt" in data

def test_mcx_bhavcopy(client):
    try:
        data = client.get_mcx_bhavcopy("30-07-2026")
        assert isinstance(data, list)
        assert len(data) > 0
        row = data[0]
        assert isinstance(row, dict)
        assert "Symbol" in row
        assert "Close" in row
    except (ConnectionError, RuntimeError, ValueError, OSError, financeindia.NetworkError, financeindia.StatusCodeError, financeindia.DataError):
        pytest.skip("Skipping due to MCX network/API failure")

@pytest.mark.parametrize("symbol,is_index", [
    ("RELIANCE", False),
    ("NIFTY", True)
])
def test_option_chain(client, symbol, is_index):
    data = client.get_option_chain(symbol, is_index)
    assert data is not None

# Corporate & Surveillance
def test_corporate_surveillance(client):
    assert client.get_corporate_actions() is not None
    assert client.get_gsm_stocks() is not None
    assert client.get_asm_stocks() is not None

# SLB Module
def test_slb_endpoints(client):
    assert client.get_slb_eligible() is not None
    assert client.get_slb_series_master() is not None

# Error Handling Exception Tests
def test_missing_data_exception(client):
    # Invalid option chain symbol should surface as a DataError, not crash.
    with pytest.raises(financeindia.FinanceError):
        client.get_option_chain("INVALID_TICKER_9999", True)

def test_market_stream_ssrf_protection():
    # Only wss (and ws in the FINANCEINDIA_TEST_ENV=1 test mode) and valid
    # domains should be accepted.

    # Invalid schemes - code raises ValueError (not RuntimeError as originally expected)
    with pytest.raises(ValueError, match="Invalid URL scheme"):
        financeindia.MarketStream("https://nseindia.com/stream")
    with pytest.raises(ValueError, match="Invalid URL scheme"):
        financeindia.MarketStream("http://nseindia.com/stream")
    # Plain ws is rejected by default; only FINANCEINDIA_TEST_ENV=1 allows it.
    # Since FINANCEINDIA_TEST_ENV=1 is set during tests, this should not raise.
    try:
        financeindia.MarketStream("ws://mcxindia.com/stream")
    except ValueError as e:
        if "Invalid URL scheme" in str(e):
            pytest.fail("ws scheme should be allowed when FINANCEINDIA_TEST_ENV=1")

    # Invalid hosts - code raises ValueError
    with pytest.raises(ValueError, match="Invalid domain"):
        financeindia.MarketStream("wss://evil.com/stream")
    with pytest.raises(ValueError, match="Invalid domain"):
        financeindia.MarketStream("wss://nseindia.com.evil.com/stream")

    # Valid hosts
    # Creating an instance shouldn't raise exception during instantiation
    stream = financeindia.MarketStream("wss://nseindia.com/stream")
    assert stream is not None

    stream2 = financeindia.MarketStream("wss://mcxindia.com/stream")
    assert stream2 is not None
    # Valid URLs
    financeindia.MarketStream("wss://stream.nseindia.com/market")

    # Invalid scheme - already covered above
    # Invalid host - already covered above


# Research-data endpoints (archives, delivery, positioning, BSE). These hit live
# NSE/BSE files; 30-07-2026 is a trading day with data for all of them.
RESEARCH_DATE = "30-07-2026"


@pytest.mark.parametrize("name,expected_col", [
    ("get_delivery_bhavcopy", "DELIV_PER"),
    ("get_mto_delivery", "deliverable_qty"),
    ("get_daily_volatility", "Symbol"),
    ("get_surveillance_indicators", "Symbol"),
    ("get_index_close_all", "Index Name"),
    ("get_bse_bhavcopy", "TckrSymb"),
    ("get_bse_derivatives_bhavcopy", "TckrSymb"),
])
def test_research_daily_files(client, name, expected_col):
    data = getattr(client, name)(RESEARCH_DATE)
    assert isinstance(data, dict)
    assert expected_col in data, f"{name} columns: {list(data)[:8]}"
    assert len(data[expected_col]) > 0
    # Every column has the same length and headers carry no padding.
    assert len({len(v) for v in data.values()}) == 1
    assert all(h == h.strip() and h for h in data)
    assert len(getattr(client, name + "_raw")(RESEARCH_DATE)) > 0


def test_participant_oi_and_volume_skip_title_line(client):
    for name in ("get_participant_oi", "get_participant_volume"):
        data = getattr(client, name)(RESEARCH_DATE)
        assert "Client Type" in data, f"{name} should use the real header row"
        assert set(data["Client Type"]) >= {"Client", "DII", "FII", "Pro", "TOTAL"}
    oi = client.get_participant_oi(RESEARCH_DATE)
    total = oi["Client Type"].index("TOTAL")
    # Every contract has a long and a short side.
    assert oi["Total Long Contracts"][total] == oi["Total Short Contracts"][total]


def test_mwpl_reads_csv_member_of_zip(client):
    data = client.get_mwpl(RESEARCH_DATE)
    assert "NSE Symbol" in data and "MWPL" in data


def test_fo_lot_sizes_snapshot(client):
    data = client.get_fo_lot_sizes()
    assert "SYMBOL" in data
    assert "NIFTY" in data["SYMBOL"] and "BANKNIFTY" in data["SYMBOL"]


def test_legacy_bhavcopies_match_udiff_on_overlap_day(client):
    # 15-03-2024 is served in both the legacy and UDiFF formats.
    legacy = client.bhav_copy_fo_legacy("15-03-2024")
    assert "SETTLE_PR" in legacy and "TIMESTAMP" in legacy
    udiff = client.bhav_copy_derivatives("15-03-2024", "FO")
    assert len(legacy["SYMBOL"]) == len(udiff["TckrSymb"])
    equities = client.bhav_copy_equities_legacy("15-03-2024")
    assert "ISIN" in equities and len(equities["SYMBOL"]) > 1000


def test_legacy_fo_bhavcopy_is_gone_after_cutover(client):
    with pytest.raises(financeindia.StatusCodeError):
        client.bhav_copy_fo_legacy(RESEARCH_DATE)


def test_bse_bhavcopy_on_non_trading_day_raises(client):
    # BSE answers a missing date with an HTML page and HTTP 200; that must
    # surface as an error, not as garbage data. 01-08-2026 is a Saturday.
    with pytest.raises(financeindia.StatusCodeError):
        client.get_bse_bhavcopy("01-08-2026")


def test_corporate_actions_range(client):
    rows = client.get_corporate_actions_range("01-12-2026", "31-12-2026")
    assert isinstance(rows, list) and len(rows) > 0
    assert {"symbol", "subject", "exDate"} <= set(rows[0])
    with pytest.raises(financeindia.ValidationError):
        client.get_corporate_actions_range("31-12-2026", "01-12-2026")


def test_research_df_wrappers(client):
    pytest.importorskip("polars")
    df = client.get_delivery_bhavcopy_df(RESEARCH_DATE)
    assert df.height > 1000 and "DELIV_PER" in df.columns


def test_research_endpoints_reject_invalid_dates():
    """Integration check (touches NSE for the session refresh): an unparseable
    date must surface as a validation failure, not a transport error."""
    client = financeindia.FinanceClient()
    transport = (financeindia.HTTPError, financeindia.ConnectionError, financeindia.TimeoutError)
    for name in (
        "bhav_copy_fo_legacy",
        "bhav_copy_equities_legacy",
        "get_delivery_bhavcopy",
        "get_mto_delivery",
        "get_daily_volatility",
        "get_surveillance_indicators",
        "get_participant_oi",
        "get_mwpl",
        "get_index_close_all",
    ):
        with pytest.raises(financeindia.FinanceException) as exc:
            getattr(client, name)("not-a-date")
        assert not isinstance(exc.value, transport), f"{name}: {exc.value!r}"
