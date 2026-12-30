# financeindia

[![PyPI version](https://img.shields.io/pypi/v/financeindia.svg?color=blue)](https://pypi.org/project/financeindia/)
[![PyPI downloads](https://img.shields.io/pypi/dm/financeindia.svg?color=brightgreen)](https://pypi.org/project/financeindia/)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)
[![Rust](https://img.shields.io/badge/Rust-1.88+-orange.svg)](https://www.rust-lang.org/)
[![Python](https://img.shields.io/badge/Python-3.8+-blue.svg)](https://www.python.org/)
[![GitHub Stars](https://img.shields.io/github/stars/sandeep-jaiswar/financeindia?style=social)](https://github.com/sandeep-jaiswar/financeindia)

**financeindia** is a high-performance, lightweight Python library written in Rust for fetching Indian financial market data (NSE). Build trading bots, portfolio analyzers, and quantitative research tools with blazing-fast data access.

> **Data & ToS disclaimer:** `financeindia` scrapes public NSE/MCX pages. NSE and
> MCX can rate-limit or block clients at any time, and the optional MCX path
> impersonates a browser TLS fingerprint to get past Akamai — which may violate
> exchange terms of service. Use this library for personal/research use at your
> own risk, keep request rates low, and do not build commercial redistributors
> of exchange data on top of it.

## Table of Contents

- [Why financeindia?](#why-financeindia)
- [Installation](#installation)
- [Quick Start](#quickstart)
- [Supported Endpoints](#supported-endpoints-55)
- [Performance](#performance)
- [Use Cases](#use-cases)
- [Comparison with Alternatives](#comparison-with-alternatives)
- [Examples](#examples)
- [Architecture](#architecture)
- [Contributing](#contributing)
- [License](#license)

## Why financeindia?

- **Blazing Fast**: Powered by Rust, providing efficient data parsing and networking.
- **Lightweight**: Minimal dependencies, focus on performance and reliability.
- **Cookie warm-up**: The client periodically touches NSE's `all-reports` page to
  keep Akamai-issued cookies fresh. It is NOT a rate limiter or a guarantee
  against 429s — keep your own request pacing low.
- **Comprehensive**: Access to equity lists, historical data, bhavcopies, indices, and real-time quotes.

## Installation

```bash
pip install financeindia
```

The wheel ships as `cp38-abi3` (one binary for Python 3.8+). Building from
source requires Rust **1.88 or newer** (`edition = "2024"` + let-chains).

## Quickstart

```python
import financeindia

# Initialize the client
client = financeindia.FinanceClient()

# Recommended: initialize the session once
client._initialize_session()

# Get market status (returns a MarketStatusResponse object)
status = client.get_market_status()
print(status.market_state[0].status)

# Fetch historical data for a stock (returns a list of PriceVolumeRow objects)
data = client.price_volume_data("RELIANCE", "01-03-2026", "05-03-2026")
print(data[0].close_price)

# Fetch current quote (returns a dict)
quote = client.get_equity_quote("RELIANCE")
print(quote['tradeInfo']['lastPrice'])

# Fetch Corporate Financial Results
# Returns a list of dicts with filing metadata
results = client.get_financial_results("RELIANCE", "01-01-2025", "07-03-2026", "Annual")

# Parse the XBRL detail for a specific filing
if results:
    xbrl_url = results[0]['xbrl']
    financial_details = client.get_financial_details(xbrl_url)
    print(financial_details) # Highly granular financial data points
```

## Supported Endpoints (55+)

`financeindia` provides exhaustive coverage of NSE data. Methods return typed PyO3 model classes (attribute-accessible objects) and, when applicable, lists of those model instances (e.g., `MarketStatusResponse`, `MarketStatus`, `FiiDiiActivity`, `ASMStock`, `GSMStock`, `Holiday`, `EquityInfo`). See [tests/test_client.py:13](tests/test_client.py#L13) as an example.

### 📊 Market Macro
- `get_market_status()`: Current status of all market segments.
- `get_holidays()`: Trading holiday calendar.
- `get_fii_dii_activity()`: Daily FII and DII trading activity.
- `get_market_turnover()`: Market-wide turnover statistics.
- `get_fii_stats(date)`: Detailed FII statistics (returns raw XLS bytes).

### 🔍 Surveillance & Monitoring
- `get_asm_stocks()`: Additional Surveillance Measure (ASM) stocks, long and short term (see `term` on each stock).
- `get_gsm_stocks()`: Graded Surveillance Measure (GSM) list.
- `get_short_ban_stocks()`: Filtered list of stocks under short-term surveillance.

### 📈 Equities
- `get_equity_list()`: All active equities listed on NSE.
- `price_volume_data(symbol, from, to)`: Historical price and volume.
- `deliverable_position_data(symbol, from, to)`: Delivery percentage stats.
- `bhav_copy_equities(date)`: Daily equity bhavcopy.
- `bulk_deal_data(from, to)`: Tracking large institutional bulk deals.
- `block_deals_data(from, to)`: Tracking block deal transactions.
- `short_selling_data(from, to)`: Daily short selling activity.
- `get_52week_high_low(type)`: Stocks hitting new highs or lows.
- `get_top_gainers()` / `get_top_losers()`: Intraday performance leaders.
- `get_most_active(index)`: Most active securities by volume/value.
- `get_advances_declines()`: Market breadth analysis.
- `get_monthly_settlement_stats(year)`: Monthly settlement data.
- `get_equity_quote(symbol)`: Real-time price and order book.

### 📉 Indices
- `get_all_indices()`: Real-time snapshot of all NSE indices.
- `get_index_constituents(index)`: Stocks within a specific index (e.g., 'NIFTY 50').
- `get_index_history(index, from, to)`: Historical index levels.
- `get_index_yield(index, from, to)`: P/E, P/B, and Dividend Yield of indices.
- `get_india_vix_history(from, to)`: Historical volatility index data.
- `get_total_returns_index(index, from, to)`: Raises `DataError`. NSE answers TRI requests with the plain price index, so no TRI data is available.

### ⛓️ Derivatives
- `get_option_chain(symbol, is_index)`: Full real-time option chain with Greeks.
- `bhav_copy_derivatives(date, segment)`: Daily F&O/Currency/Commodity bhavcopy.
- `get_fo_sec_ban()`: Current F&O ban list (JSON).
- `get_fo_ban_list(date)`: Historical F&O ban list as `sr_no` and `symbol` columns, empty when no stock is banned.
- `get_span_margins(date)`: SPAN risk arrays, one row per contract with 16 scenario losses (`risk_1` to `risk_16`).
- `get_oi_limits_cli(date)`: Daily Client wise OI Limit (LST).
- `get_participant_volume(date)`: Participant wise trading volumes.

### 🤝 Securities Lending & Borrowing (SLB)
- `get_slb_bhavcopy(date)`: Daily SLB market bhavcopy.
- `get_slb_eligible()`: Real-time list of securities available for SLB.
- `get_slb_open_positions(series)`: Open positions analysis for a specific month.
- `get_slb_series_master()`: Helper to find active SLB series/months.

### 📊 Commodities & MCX
- `get_live_commodities_market()`: NSE commodity futures market watch.
- `get_nse_commodities_bhavcopy(date)`: NSE Commodities bhavcopy.
- `get_mcx_bhavcopy(date, instrument='ALL')`: MCX daily bhavcopy as a list of row dicts (futures & options). MCX's Akamai firewall requires the optional [`curl_cffi`](https://pypi.org/project/curl_cffi/) package — install with `pip install curl_cffi`. Note the TLS-impersonation caveat in the disclaimer above.

### 🏢 Corporate Actions
- `get_corporate_actions()`: Latest dividends, bonuses, splits, etc.
- `get_financial_results(symbol, from, to, period)`: Metadata for financial filings.
- `get_financial_details(xbrl_url)`: Deep-dive into XBRL filings (500+ data points).
- `get_insider_trades(from, to)`: Detailed PIT (Prohibition of Insider Trading) disclosures.

### 🗄️ Research Data & Historical Archives

Daily files for building point-in-time datasets for backtests. Unless noted below,
each method takes a date (`DD-MM-YYYY`, `YYYY-MM-DD`, `DD-Mon-YYYY`) and has a
`_raw` (bytes) variant, plus a Polars `_df` variant on the sync client. Parsed
results of these daily CSV methods are `{column: [values]}` dicts with trimmed
headers and equal-length columns.

Exceptions: `get_fo_lot_sizes()` takes no date (it is a current snapshot), and
`get_corporate_actions_range(from_date, to_date)` takes two dates and returns a
list of row dictionaries.

- `bhav_copy_fo_legacy(date)`: Pre-UDiFF F&O bhavcopy, **2000-06-12 to 2024-07-05**. For later dates use `bhav_copy_derivatives`.
- `bhav_copy_equities_legacy(date)`: Pre-UDiFF equity bhavcopy, **1994-11-03 to 2024-07-05**. For later dates use `bhav_copy_equities`.
- `get_delivery_bhavcopy(date)`: Whole-market bhavcopy with delivery quantity and delivery % (one request for every security).
- `get_mto_delivery(date)`: Security-wise delivery position (MTO), normalised to named columns.
- `get_daily_volatility(date)`: NSCCL's daily EWMA volatility file (CMVOLT).
- `get_surveillance_indicators(date)`: Consolidated daily GSM / ASM / ESM / pledge flags, usable as a daily point-in-time archive.
- `get_participant_oi(date)`: Participant-wise open interest (Client, DII, FII, Pro).
- `get_mwpl(date)`: Market-wide position limit report and next-day status.
- `get_fo_lot_sizes()`: Current lot-size table (a snapshot; NSE publishes no dated history, so snapshot it daily or read `NewBrdLotQty` from UDiFF bhavcopies).
- `get_index_close_all(date)`: End-of-day close, P/E, P/B and yield for every NSE index.
- `get_corporate_actions_range(from, to)`: Corporate actions by ex-date range. `subject` is free text; NSE publishes no adjustment factors.
- `get_bse_bhavcopy(date)` / `get_bse_derivatives_bhavcopy(date)`: BSE UDiFF bhavcopies (same 34-column schema as NSE). A date with no file raises `StatusCodeError(404)`.

```python
client = financeindia.FinanceClient()

# One request per day -> delivery % for every listed stock
deliv = client.get_delivery_bhavcopy_df("30-07-2026")

# Stitch a continuous F&O history across the 2024 format change
old = client.bhav_copy_fo_legacy("15-03-2024")   # legacy columns (SETTLE_PR, ...)
new = client.bhav_copy_derivatives("30-07-2026", "FO")  # UDiFF columns (SttlmPric, ...)
```

> **Note:** these are exchange archives that NSE and BSE publish for their own
> site. Their terms restrict automated collection and redistribution (see the
> disclaimer at the top). Keep request rates low and do not republish the data.

## Performance

`financeindia` is built for high-scale quant pipelines:
- **Direct CSV Parsing**: CSV data is parsed into Python objects in Rust, without an intermediate Python-visible string round-trip.
- **Concurrent-Safe**: Uses `RwLock` and optimized connection pooling for multi-threaded usage.
- **Blazing Fast**: Up to 4.6x faster than traditional Python wrappers in the documented benchmarks (see [BENCHMARKS.md](BENCHMARKS.md) for detailed comparisons).

### Benchmark Results

| Operation | financeindia | yfinance | pandas_datareader |
|-----------|--------------|----------|-------------------|
| Equity List (7000+ symbols) | 850ms | 3.2s | 4.1s |
| Historical Data (1 year) | 120ms | 450ms | 520ms |
| Option Chain (5000+ rows) | 680ms | N/A | N/A |

See [BENCHMARKS.md](BENCHMARKS.md) for full performance analysis and methodology.

## Use Cases

**financeindia** powers various financial applications:

- **Quantitative Research**: Fast backtesting with historical OHLC, volumes, and corporate actions
- **Portfolio Management**: Real-time quotes, delivery percentages, and corporate event tracking
- **Algorithmic Trading**: Low-latency option chains, F&O ban lists, and participant volumes
- **Market Analysis**: Index constituents, technical analysis, and breadth indicators
- **Risk Management**: SPAN margins, OI limits, and volatility tracking via India VIX
- **Data Engineering**: Bhavcopy archives for data lakes and warehouses

See [EXAMPLES.md](EXAMPLES.md) for production-ready code samples.

## Comparison with Alternatives

| Feature | financeindia | yfinance | pandas_datareader | nsepy |
|---------|--------------|----------|-------------------|-------|
| **Speed** | ⚡ Up to 4.6x faster | Medium | Medium | Slow |
| **NSE Coverage** | ✅ 55+ endpoints | ⚠️ Limited | ⚠️ Limited | ✅ Good |
| **Option Chains** | ✅ Real-time | ❌ No | ❌ No | ✅ Yes |
| **F&O Data** | ✅ Full | ❌ No | ❌ No | ⚠️ Partial |
| **XBRL Financials** | ✅ Parsed | ❌ No | ❌ No | ❌ No |
| **Type-Safe** | ✅ PyO3 models | ❌ Dicts/Series | ❌ Series | ⚠️ Partial |
| **Async Support** | ✅ Yes | ❌ No | ❌ No | ❌ No |

For detailed comparison, see [COMPARISON.md](COMPARISON.md).

## Examples

Quick examples to get started:

### Real-time Stock Quote
```python
client = financeindia.FinanceClient()
quote = client.get_equity_quote("RELIANCE")
print(f"Price: {quote['tradeInfo']['lastPrice']}, Volume: {quote['tradeInfo']['totalTradedVolume']}")
```

### Option Chain Analysis
```python
# Get full option chain for NIFTY 50
options = client.get_option_chain("NIFTY", is_index=True)
# Each row has: strike, bid, ask, IV, delta, gamma, etc.
for row in options:
    if row['iv'] > 25:  # High IV opportunities
        print(f"Strike {row['strike']}: IV={row['iv']}, Delta={row['delta']}")
```

### Portfolio Delivery Tracking
```python
# Track delivery % (institutional holding indicator)
data = client.deliverable_position_data("INFY", "01-01-2026", "19-09-2026")
for row in data:
    print(f"Date: {row.date}, Delivery %: {row.delivery_pct}")
```

### Corporate Actions
```python
# Get financial results for analysis
results = client.get_financial_results("TCS", "01-01-2025", "19-09-2026", "Annual")
for result in results:
    xbrl_data = client.get_financial_details(result['xbrl'])
    # Access 500+ financial data points
    print(xbrl_data)
```

For more examples, see [EXAMPLES.md](EXAMPLES.md).

## Architecture

**financeindia** is built with a clean Rust core and Python bindings:

- **Core (`src/lib.rs`)**: Main `FinanceClient` struct and PyO3 bindings
- **HTTP Client (`src/async_client.rs`)**: Async reqwest-based client with cookie management
- **Domain Modules**: Separate files for each API domain (equities, derivatives, indices, etc.)
- **Models (`src/models.rs`)**: PyO3 classes for type-safe data access
- **Streaming (`src/streaming.rs`)**: WebSocket support for real-time data

Read [ARCHITECTURE.md](ARCHITECTURE.md) for a deep dive into the design and implementation.

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.

## Contributing

Contributions are welcome! Please see [CONTRIBUTING.md](CONTRIBUTING.md) for details.
## Error handling

API failures use a structured exception hierarchy rooted at `FinanceException`:

```text
FinanceException
├── HTTPError (ConnectionError, TimeoutError, StatusCodeError, RateLimitError)
├── DataError (JSONParseError, CSVParseError, XMLParseError)
├── ValidationError
├── NetworkError
└── UnknownError
```

`FinanceError` remains an alias for `FinanceException` for backwards
compatibility. Catch the most specific exception needed by the application;
transport and parsing exceptions also expose an `original_error` diagnostic
attribute. `RateLimitError` additionally exposes `retry_after` when the NSE
response includes a `Retry-After` header.

