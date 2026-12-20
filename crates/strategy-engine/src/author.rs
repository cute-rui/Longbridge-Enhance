//! A deliberately small Chinese grammar. Reject unconsumed words, including negation.
use super::*;
use serde_json::json;
fn number(s: &str) -> Option<f64> {
    if !s.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
        return None;
    }
    s.parse::<f64>().ok().filter(|n| n.is_finite())
}
fn translate(input: &str) -> Option<Value> {
    if input.len() > 512 {
        return None;
    }
    let cleaned = input
        .to_uppercase()
        .replace([' ', '，', ',', '。'], "")
        .replace('％', "%")
        .replace("超过", "高于")
        .replace("低过", "低于")
        .replace("收盘价", "价格")
        .replace("大于", "高于")
        .replace("小于", "低于")
        .replace("仓位限制在", "仓位上限")
        .replace("仓位降到", "仓位上限")
        .replace("仓位调至", "目标仓位")
        .replace("仓位调整为", "目标仓位");
    let phrase = cleaned.strip_prefix('当').unwrap_or(&cleaned);
    let (conditions, action) = phrase.split_once('时')?;
    let action = action.strip_prefix('将').unwrap_or(action);
    let (kind, weight) = if let Some(p) = action.strip_prefix("仓位上限") {
        ("cap_weight", p)
    } else {
        ("target_weight", action.strip_prefix("目标仓位")?)
    };
    let weight = number(weight.strip_suffix('%')?)? / 100.;
    let mut inputs = json!({});
    let mut checks = vec![];
    let (group, separator) = if conditions.contains('或') {
        ("any", '或')
    } else {
        ("all", '且')
    };
    for condition in conditions.split(separator) {
        let (op, left, right) = ["高于", "低于"].iter().find_map(|word| {
            let (l, r) = condition.split_once(word)?;
            Some((if *word == "高于" { "gt" } else { "lt" }, l, r))
        })?;
        let reference = match left {
            "VIX" => {
                inputs["vix"] = json!({"op":"close","symbol":".VIX.US"});
                "vix"
            }
            "价格" => {
                inputs["price"] = json!({"op":"close","symbol":"$symbol"});
                "price"
            }
            "RSI14" => {
                inputs["price"] = json!({"op":"close","symbol":"$symbol"});
                inputs["rsi"] = json!({"op":"rsi","input":"price","period":14});
                "rsi"
            }
            _ => return None,
        };
        let bound = if let Some(period) = right.strip_suffix("日均线") {
            if left != "价格" {
                return None;
            }
            let period = period.parse::<usize>().ok()?;
            let name = format!("ma{period}");
            inputs[&name] = json!({"op":"sma","input":"price","period":period});
            json!({"ref":name})
        } else {
            json!(number(right)?)
        };
        checks.push(json!({(op):[{"ref":reference},bound]}));
    }
    let mut draft: Value = serde_json::from_str(DRAFT).ok()?;
    draft["id"] = json!("local_rule");
    draft["name"] = json!("本地条件草案");
    draft["indicators"] = inputs;
    draft["rules"] =
        json!([{"id":"adjust","when":{(group):checks},"then":{"action":kind,"weight":weight}}]);
    Some(draft)
}

pub fn compose(input: &str) -> Result<String> {
    let value = translate(input).ok_or(Problem::Phrase)?;
    let draft = serde_json::to_string_pretty(&value).map_err(|_| Problem::Schema)?;
    Strategy::parse(&draft)?;
    Ok(draft)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chinese_conditions_compile_into_disabled_paper_rules() {
        let raw = compose("当 VIX 高于 25 且价格低于 60 日均线时，将仓位限制在 8%").unwrap();
        let draft: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(draft["enabled"], false);
        assert_eq!(draft["rules"][0]["then"]["weight"], 0.08);
        Strategy::parse(&raw)
            .unwrap()
            .prepare(&enhance_engine::demo::series(), "DEMO.US", Kind::Stock)
            .unwrap();
        assert!(compose("RSI14低于30或价格高于20日均线时目标仓位25%").is_ok());
        assert!(compose("价格低于15日均线时不要将仓位限制在8%").is_err());
        assert!(compose("VIX高于18时仓位上限110%").is_err());
        assert!(compose("VIX高于18时仓位上限10%并下单").is_err());
    }
}
