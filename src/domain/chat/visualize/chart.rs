//! Bounded, data-only chart contract for agents and local tools.
use super::valid_title;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chart {
    pub title: String,
    #[serde(rename = "type")]
    kind: Kind,
    labels: Vec<String>,
    series: Vec<Series>,
    #[serde(default)]
    unit: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Line,
    Bar,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Series {
    name: String,
    values: Vec<f64>,
}

impl Chart {
    pub fn parse(json: &str) -> Option<Self> {
        if json.len() > 128 * 1024 {
            return None;
        }
        let chart = serde_json::from_str::<Self>(json).ok()?;
        let count = chart.labels.len();
        let max = match chart.kind {
            Kind::Line => 512,
            Kind::Bar => 80,
        };
        (valid_title(&chart.title)
            && (1..=max).contains(&count)
            && chart.labels.iter().all(|s| valid_title(s))
            && (chart.unit.is_empty() || valid_title(&chart.unit))
            && (1..=6).contains(&chart.series.len())
            && chart.series.iter().all(|s| {
                valid_title(&s.name)
                    && s.values.len() == count
                    && s.values.iter().all(|x| x.is_finite() && x.abs() <= 1e100)
            }))
        .then_some(chart)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn chart_rejects_mismatched_unsafe_or_unbounded_input() {
        let data = json!({"type":"line","title":"Power","labels":["A","B"],"unit":"kWh",
            "series":[{"name":"Load","values":[-1.2,3]}]});
        assert!(Chart::parse(&data.to_string()).is_some());
        for (key, value) in [
            ("type", json!("script")),
            ("labels", json!(["A"])),
            ("series", json!([])),
            ("series", json!([{"name":"bad","values":[1,"2"]}])),
            ("series", json!(vec![data["series"][0].clone(); 7])),
            ("title", json!("\u{202e}hidden")),
            ("url", json!("/tmp/a")),
        ] {
            let mut input = data.clone();
            input[key] = value;
            assert!(Chart::parse(&input.to_string()).is_none());
        }
    }
}
