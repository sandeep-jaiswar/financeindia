//! Streaming parser for NSE Clearing's SPAN risk parameter file (XML).

use crate::error::{FinanceError, FinanceResult};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use quick_xml::events::Event;
use quick_xml::reader::Reader;

/// Number of SPAN price/volatility scenarios in every risk array.
const SCENARIOS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tag {
    Portfolio(&'static str),
    Contract,
    Series,
    ScanRate,
    RiskArray,
    PfCode,
    Expiry,
    OptionType,
    Strike,
    Price,
    Delta,
    Volatility,
    PriceScan,
    VolScan,
    Loss,
    Other,
}

fn classify(name: &[u8]) -> Tag {
    match name {
        b"phyPf" => Tag::Portfolio("PHY"),
        b"futPf" => Tag::Portfolio("FUT"),
        b"oopPf" => Tag::Portfolio("OPT"),
        b"phy" | b"fut" | b"opt" => Tag::Contract,
        b"series" => Tag::Series,
        b"scanRate" => Tag::ScanRate,
        b"ra" => Tag::RiskArray,
        b"pfCode" => Tag::PfCode,
        b"pe" => Tag::Expiry,
        b"o" => Tag::OptionType,
        b"k" => Tag::Strike,
        b"p" => Tag::Price,
        b"d" => Tag::Delta,
        b"v" => Tag::Volatility,
        b"priceScan" => Tag::PriceScan,
        b"volScan" => Tag::VolScan,
        b"a" => Tag::Loss,
        _ => Tag::Other,
    }
}

/// Values an option series shares with all of its strikes.
#[derive(Clone, Default)]
struct Shared {
    expiry: Option<String>,
    price_scan: Option<f64>,
    vol_scan: Option<f64>,
}

#[derive(Default)]
struct Contract {
    shared: Shared,
    option_type: Option<String>,
    strike: Option<f64>,
    price: Option<f64>,
    delta: Option<f64>,
    volatility: Option<f64>,
    composite_delta: Option<f64>,
    losses: Vec<f64>,
}

/// Column-oriented SPAN contracts, one row per underlying, future or option.
#[derive(Default)]
pub struct SpanColumns {
    symbol: Vec<String>,
    instrument: Vec<&'static str>,
    expiry: Vec<Option<String>>,
    option_type: Vec<Option<String>>,
    strike: Vec<Option<f64>>,
    price: Vec<Option<f64>>,
    delta: Vec<Option<f64>>,
    volatility: Vec<Option<f64>>,
    price_scan: Vec<Option<f64>>,
    vol_scan: Vec<Option<f64>>,
    composite_delta: Vec<Option<f64>>,
    risk: [Vec<f64>; SCENARIOS],
}

impl SpanColumns {
    fn push(&mut self, symbol: &str, instrument: &'static str, c: Contract) -> FinanceResult<()> {
        if c.losses.len() != SCENARIOS {
            return Err(FinanceError::Data(format!(
                "SPAN contract for {} has {} risk scenarios, expected {}",
                symbol,
                c.losses.len(),
                SCENARIOS
            )));
        }
        self.symbol.push(symbol.to_string());
        self.instrument.push(instrument);
        self.expiry.push(c.shared.expiry);
        self.option_type.push(c.option_type);
        self.strike.push(c.strike);
        self.price.push(c.price);
        self.delta.push(c.delta);
        self.volatility.push(c.volatility);
        self.price_scan.push(c.shared.price_scan);
        self.vol_scan.push(c.shared.vol_scan);
        self.composite_delta.push(c.composite_delta);
        for (column, loss) in self.risk.iter_mut().zip(c.losses) {
            column.push(loss);
        }
        Ok(())
    }

    /// Converts the parsed columns into a `{column: [values]}` dict.
    pub fn into_py(self, py: Python<'_>) -> PyResult<PyObject> {
        let dict = PyDict::new(py);
        dict.set_item("symbol", self.symbol)?;
        dict.set_item("instrument", self.instrument)?;
        dict.set_item("expiry", self.expiry)?;
        dict.set_item("option_type", self.option_type)?;
        dict.set_item("strike", self.strike)?;
        dict.set_item("price", self.price)?;
        dict.set_item("delta", self.delta)?;
        dict.set_item("volatility", self.volatility)?;
        dict.set_item("price_scan", self.price_scan)?;
        dict.set_item("vol_scan", self.vol_scan)?;
        dict.set_item("composite_delta", self.composite_delta)?;
        for (i, column) in self.risk.into_iter().enumerate() {
            dict.set_item(format!("risk_{}", i + 1), column)?;
        }
        Ok(dict.into_any().unbind())
    }
}

fn number(text: &str) -> FinanceResult<f64> {
    text.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| FinanceError::Data(format!("Invalid number in SPAN file: {:?}", text)))
}

/// Parses a SPAN XML file without building a document tree.
pub fn parse_span(xml: &[u8]) -> FinanceResult<SpanColumns> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(true);
    reader.config_mut().expand_empty_elements = true;

    let mut out = SpanColumns::default();
    let mut stack: Vec<Tag> = Vec::new();
    let mut symbol = String::new();
    let mut instrument = "";
    let mut series = Shared::default();
    let mut contract: Option<Contract> = None;

    loop {
        match reader.read_event()? {
            Event::Start(e) => {
                let tag = classify(e.local_name().as_ref());
                match tag {
                    Tag::Portfolio(kind) => {
                        instrument = kind;
                        symbol.clear();
                        series = Shared::default();
                    }
                    Tag::Series => series = Shared::default(),
                    Tag::Contract => {
                        contract = Some(Contract {
                            shared: series.clone(),
                            ..Contract::default()
                        });
                    }
                    _ => {}
                }
                stack.push(tag);
            }
            Event::Text(e) => {
                let (Some(&tag), Some(&parent)) = (stack.last(), stack.iter().nth_back(1)) else {
                    continue;
                };
                if tag == Tag::Other {
                    continue;
                }
                let text = e.unescape()?;
                let text = text.trim();
                match (parent, tag, contract.as_mut()) {
                    (Tag::Portfolio(_), Tag::PfCode, _) => symbol = text.to_string(),
                    (Tag::Series, Tag::Expiry, _) => series.expiry = Some(text.to_string()),
                    // The underlying has no expiry; NSE writes it as all zeros.
                    (Tag::Contract, Tag::Expiry, Some(c)) if text != "00000000" => {
                        c.shared.expiry = Some(text.to_string());
                    }
                    (Tag::ScanRate, Tag::PriceScan, c) => {
                        c.map_or(&mut series, |c| &mut c.shared).price_scan = Some(number(text)?);
                    }
                    (Tag::ScanRate, Tag::VolScan, c) => {
                        c.map_or(&mut series, |c| &mut c.shared).vol_scan = Some(number(text)?);
                    }
                    (Tag::Contract, Tag::OptionType, Some(c)) => {
                        c.option_type = Some(text.to_string());
                    }
                    (Tag::Contract, Tag::Strike, Some(c)) => c.strike = Some(number(text)?),
                    (Tag::Contract, Tag::Price, Some(c)) => c.price = Some(number(text)?),
                    (Tag::Contract, Tag::Delta, Some(c)) => c.delta = Some(number(text)?),
                    (Tag::Contract, Tag::Volatility, Some(c)) => c.volatility = Some(number(text)?),
                    (Tag::RiskArray, Tag::Loss, Some(c)) => c.losses.push(number(text)?),
                    (Tag::RiskArray, Tag::Delta, Some(c)) => {
                        c.composite_delta = Some(number(text)?);
                    }
                    _ => {}
                }
            }
            Event::End(_) => {
                if stack.pop() == Some(Tag::Contract)
                    && let Some(c) = contract.take()
                {
                    out.push(&symbol, instrument, c)?;
                }
            }
            Event::DocType(_) => {
                return Err(FinanceError::Data(
                    "DOCTYPE declarations are not allowed in SPAN files".to_string(),
                ));
            }
            Event::Eof => break,
            _ => {}
        }
    }

    if !stack.is_empty() {
        return Err(FinanceError::Data("Truncated SPAN file".to_string()));
    }
    if out.symbol.is_empty() {
        return Err(FinanceError::Data(
            "SPAN file contains no contracts".to_string(),
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn risk_array(composite: &str) -> String {
        let losses: String = (1..=16).map(|i| format!("<a>{i}.5</a>")).collect();
        format!("<ra><r>1</r>{losses}<d>{composite}</d></ra>")
    }

    fn sample() -> String {
        let ra = risk_array("0.35");
        format!(
            "<?xml version=\"1.0\"?><spanFile><exchange>\
             <phyPf><pfCode>M&amp;M</pfCode><phy><pe>00000000</pe><p>200.0</p><d>0.0</d>\
             <scanRate><priceScan>49.19</priceScan><volScan>0.10</volScan></scanRate>{ra}</phy></phyPf>\
             <futPf><pfCode>M&amp;M</pfCode><undPf><pfCode>WRONG</pfCode></undPf>\
             <fut><pe>20260825</pe><p>201.5</p><d>1.0</d>{ra}</fut></futPf>\
             <oopPf><pfCode>M&amp;M</pfCode><series><pe>20260730</pe>\
             <scanRate><priceScan>207.2</priceScan><volScan>0.1</volScan></scanRate>\
             <opt><o>C</o><k>1200</k><p>0.65</p><d>0.06</d><v>0.4</v>{ra}</opt>\
             <opt><o>P</o><k>1200</k><p>9.5</p><d>-0.94</d><v>0.4</v>{ra}</opt></series></oopPf>\
             </exchange></spanFile>"
        )
    }

    #[test]
    fn every_contract_becomes_one_row() {
        let s = parse_span(sample().as_bytes()).unwrap();
        assert_eq!(s.symbol, ["M&M"; 4]);
        assert_eq!(s.instrument, ["PHY", "FUT", "OPT", "OPT"]);
        assert_eq!(s.expiry[0], None);
        assert_eq!(s.expiry[1].as_deref(), Some("20260825"));
        assert_eq!(s.expiry[3].as_deref(), Some("20260730"));
        assert_eq!(s.option_type[2].as_deref(), Some("C"));
        assert_eq!(s.option_type[3].as_deref(), Some("P"));
        assert_eq!(s.strike, [None, None, Some(1200.0), Some(1200.0)]);
        assert_eq!(s.price_scan, [Some(49.19), None, Some(207.2), Some(207.2)]);
        // The contract delta and the risk array's composite delta share a tag.
        assert_eq!(s.delta[3], Some(-0.94));
        assert_eq!(s.composite_delta[3], Some(0.35));
        assert_eq!(s.risk[0], [1.5; 4]);
        assert_eq!(s.risk[15], [16.5; 4]);
    }

    #[test]
    fn malformed_files_are_rejected() {
        let xml = sample();
        assert!(parse_span(&xml.as_bytes()[..xml.len() - 20]).is_err());
        assert!(parse_span(xml.replacen("<a>1.5</a>", "", 1).as_bytes()).is_err());
        assert!(parse_span(xml.replacen("201.5", "oops", 1).as_bytes()).is_err());
        assert!(parse_span(b"<spanFile></spanFile>").is_err());
    }
}
