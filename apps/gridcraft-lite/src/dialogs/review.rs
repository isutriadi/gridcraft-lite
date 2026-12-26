//! Checking formulas, trendlines, and moving a chart.
use gridcraft_core::quote_sheet;
use gridcraft_engine::Session;
use gridcraft_model::{Chart, ObjRef, TrendlineKind};
use serde_json::{Value as Json, json};

use super::analysis::typed_number;
use super::{Answer, Place, Steps, pick, place, strings, value_of};
use crate::form::{Field, Form};
use crate::lang::{fill, tr};

const TRENDS: [(&str, &str); 6] = [
    ("Linear", "linear"),
    ("Exponential", "exponential"),
    ("Logarithmic", "logarithmic"),
    ("Polynomial", "polynomial"),
    ("Power", "power"),
    ("Moving Average", "movingAverage"),
];
const EVERY: &str = "(All)";
const NEW_SHEET: &str = "(New sheet)";
/// Most lines a list of errors or steps shows.
const LINES: usize = 500;

fn ask(s: &mut Session, id: &str, params: Json) -> Result<Json, String> {
    s.execute(id, params).map_err(|e| crate::app::told(&e))
}

/// A value the engine answered with, as the cell would show it.
fn shown(s: &Session, v: &Json) -> String {
    match v {
        Json::Null => String::new(),
        Json::Number(n) => typed_number(s, &n.to_string()),
        Json::String(t) => t.clone(),
        Json::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_owned(),
        Json::Object(o) => o.get("error").and_then(Json::as_str).unwrap_or_default().to_owned(),
        Json::Array(rows) => format!("{{{}}}", rows.len()),
    }
}

/// What the watch window and the list of errors hold: the reference of each line.
pub(crate) fn references(s: &mut Session, name: &str) -> Vec<String> {
    if name == "watch" {
        let rows = s.execute("formulas.watchWindow", json!({})).unwrap_or(Json::Null);
        return rows.as_array().into_iter().flatten().filter_map(|r| r["cell"].as_str().map(str::to_owned)).collect();
    }
    let found = s.execute("formulas.errorChecking", json!({})).unwrap_or(Json::Null);
    let cell = |e: &Json| Some(format!("{}!{}", quote_sheet(e["sheet"].as_str()?), e["cell"].as_str()?));
    found["errors"].as_array().into_iter().flatten().take(LINES).filter_map(cell).collect()
}

pub(super) fn form(s: &mut Session, name: &str) -> Result<Form, String> {
    Ok(match name {
        "evaluate" => {
            let out = ask(s, "formulas.evaluateFormula", json!({}))?;
            let mut lines: Vec<String> = out["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .take(LINES)
                .map(|step| format!("{}  →  {}", step["expression"].as_str().unwrap_or_default(), shown(s, &step["value"])))
                .collect();
            lines.push(fill(tr("Result: {0}"), &[&shown(s, &out["result"])]));
            let formula = out["formula"].as_str().unwrap_or_default().to_owned();
            Form::new("evaluate", "Evaluate Formula", vec![Field::note(formula), Field::list("list", lines, None, 10)], &["Close"])
        }
        "watch" => {
            let rows = ask(s, "formulas.watchWindow", json!({}))?;
            let lines = rows
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| {
                    let formula = r["formula"].as_str().map(|f| format!("   {f}")).unwrap_or_default();
                    format!("{}  =  {}{formula}", r["cell"].as_str().unwrap_or_default(), shown(s, &r["value"]))
                })
                .collect();
            Form::new("watch", "Watch Window", vec![Field::list("list", lines, None, 8)], &["Add", "Remove", "Close"])
        }
        "errors" => {
            let found = ask(s, "formulas.errorChecking", json!({}))?;
            let mut lines: Vec<String> = found["errors"]
                .as_array()
                .into_iter()
                .flatten()
                .take(LINES)
                .map(|e| {
                    let text = |key: &str| e[key].as_str().unwrap_or_default();
                    format!("{}!{}  {}  {}", text("sheet"), text("cell"), text("error"), text("formula"))
                })
                .collect();
            if lines.is_empty() {
                return Err(found["circular"][0]
                    .as_str()
                    .map_or_else(|| tr("No errors were found").to_owned(), |c| fill(tr("Circular reference: {0}"), &[c])));
            }
            lines.shrink_to_fit();
            Form::new("errors", "Error Checking", vec![Field::list("list", lines, Some(0), 10)], &["Go To", "Trace", "Close"])
        }
        _ => return Err(String::new()),
    })
}

/// Add or remove a watched cell.
pub(super) fn submit_watch(watched: Vec<String>, p: &Place, f: &Form, button: usize) -> Answer {
    let params = if button == 0 {
        json!({"add": format!("{}!{}", quote_sheet(&p.sh.name), p.at.a1())})
    } else {
        let chosen = f.fields.iter().find(|x| x.id == "list").and_then(|x| x.list.sel);
        let Some(cell) = chosen.and_then(|i| watched.into_iter().nth(i)) else { return Err(tr("Choose a line").into()) };
        json!({"remove": cell})
    };
    Ok(vec![("formulas.watchWindow", params)])
}

/// The names of a chart's series.
fn series(s: &Session, chart: &Chart) -> Vec<String> {
    let Some(d) = s.active() else { return Vec::new() };
    let data = gridcraft_chart::resolve(&d.wb, d.sheet_index(), chart);
    data.series.iter().enumerate().map(|(i, x)| if x.name.is_empty() { format!("{}", i + 1) } else { x.name.clone() }).collect()
}

pub(super) fn trendline_form(s: &Session, chart: &Chart) -> Form {
    let now = chart.series.iter().find_map(|x| x.trendlines.first());
    let (kind, order, period) = match now.map(|t| t.kind) {
        Some(TrendlineKind::Exponential) => ("exponential", 2, 2),
        Some(TrendlineKind::Logarithmic) => ("logarithmic", 2, 2),
        Some(TrendlineKind::Power) => ("power", 2, 2),
        Some(TrendlineKind::Polynomial(n)) => ("polynomial", u32::from(n), 2),
        Some(TrendlineKind::MovingAverage(n)) => ("movingAverage", 2, n),
        _ => ("linear", 2, 2),
    };
    let mut names = strings(&[tr(EVERY)]);
    names.extend(series(s, chart));
    let fields = vec![
        Field::choice("series", "Series", names, tr(EVERY)),
        pick("type", "Type", &TRENDS, TRENDS.iter().find(|t| t.1 == kind).map_or("Linear", |t| t.0)),
        Field::text("order", "Polynomial order", order.to_string()),
        Field::text("period", "Period", period.to_string()),
        Field::text("forward", "Forecast forward", typed_number(s, &now.map_or(0.0, |t| t.forward).to_string())),
        Field::text("backward", "Forecast backward", typed_number(s, &now.map_or(0.0, |t| t.backward).to_string())),
        Field::check("equation", "Show equation", now.is_none_or(|t| t.display_equation)),
        Field::check("rsquared", "Show R²", now.is_some_and(|t| t.display_r_squared)),
    ];
    Form::new("trendline", "Trendline", fields, &["OK", "Remove", "Cancel"])
}

pub(super) fn trendline(f: &Form, o: ObjRef, button: usize) -> Answer {
    let mut off = json!({"chart": o.id, "element": "trendline", "on": false});
    let which = f.fields.iter().find(|x| x.id == "series").and_then(|x| x.list.sel).and_then(|i| i.checked_sub(1));
    if let Some(i) = which {
        off["series"] = json!(i);
    }
    let mut steps: Steps = vec![("chart.addElement", off.clone())];
    if button == 1 {
        return Ok(steps);
    }
    let mut on = off;
    on["on"] = json!(true);
    on["type"] = json!(value_of(&TRENDS, &f.get("type")));
    on["order"] = json!(super::count(f, "order", 2..=6)?);
    on["period"] = json!(super::count(f, "period", 2..=255)?);
    on["forward"] = json!(f.num("forward")?);
    on["backward"] = json!(f.num("backward")?);
    on["displayEquation"] = json!(f.on("equation"));
    on["displayRSquared"] = json!(f.on("rsquared"));
    steps.push(("chart.addElement", on));
    Ok(steps)
}

pub(super) fn move_form(s: &Session) -> Option<Form> {
    let d = s.active()?;
    let here = d.sheet_index();
    let mut sheets = strings(&[tr(NEW_SHEET)]);
    sheets.extend(
        d.wb.sheets
            .iter()
            .enumerate()
            .filter(|(i, sh)| *i != here && sh.visibility == gridcraft_model::Visibility::Visible)
            .map(|(_, sh)| sh.name.clone()),
    );
    Some(Form::new("moveChart", "Move Chart", vec![Field::choice("sheet", "Move to", sheets, tr(NEW_SHEET))], &super::OK))
}

pub(super) fn move_chart(s: &Session, f: &Form, o: ObjRef) -> Answer {
    let p = place(s).ok_or_else(String::new)?;
    let here = p.sh.name.clone();
    let mut to = f.get("sheet");
    let mut steps: Steps = Vec::new();
    if f.fields.iter().find(|x| x.id == "sheet").and_then(|x| x.list.sel) == Some(0) {
        to = (1..).map(|n| format!("Chart{n}")).find(|n| p.wb.sheet_index(n).is_none()).unwrap_or_default();
        steps.push(("home.insertSheet", json!({"name": to})));
        // The chart is moved from the sheet it is on.
        steps.push(("sheet.activate", json!({"sheet": here})));
    }
    steps.push(("chart.move", json!({"chart": o.id, "sheet": to, "at": "B2"})));
    steps.push(("sheet.activate", json!({"sheet": to})));
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use gridcraft_core::CellRef;
    use gridcraft_engine::Session;
    use gridcraft_model::TrendlineKind;
    use serde_json::json;

    use super::references;
    use crate::app::execute;
    use crate::dialogs::{object_form, review_form, submit};
    use crate::form::Form;

    fn session() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        let values = json!([["X", "Y"], [1, 3], [2, 5], [3, 7]]);
        s.execute("range.setValues", json!({"range": "A1", "values": values})).expect("values");
        s
    }

    fn apply(s: &mut Session, f: &Form, button: usize, object: Option<gridcraft_model::ObjRef>) {
        let steps = submit(s, f, button, object).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        execute(s, &steps, true).unwrap_or_else(|e| panic!("{}: {e} {steps:?}", f.name));
    }

    fn set(f: &mut Form, id: &str, value: &str) {
        let field = f.field(id).unwrap_or_else(|| panic!("no field {id}"));
        field.list.sel = field.list.items.iter().position(|i| i == value).or(field.list.sel);
        field.set(value.to_owned());
    }

    fn chart(s: &Session) -> Option<gridcraft_model::Chart> {
        s.active().and_then(|d| d.wb.active()).and_then(|sh| sh.charts.first().cloned())
    }

    fn object(s: &Session) -> gridcraft_model::ObjRef {
        let sh = s.active().and_then(|d| d.wb.active()).expect("a sheet");
        chart(s).and_then(|c| sh.object_ref(c.id)).expect("a chart")
    }

    #[test]
    fn a_trendline_is_set_with_its_equation_replaced_and_removed() {
        let mut s = session();
        s.execute("insert.chart", json!({"range": "A1:B4", "type": "scatter"})).expect("a chart");
        let o = object(&s);
        let mut f = object_form(&s, o, "trendline").expect("a dialog");
        apply(&mut s, &f, 0, Some(o));
        let lines = |s: &Session| chart(s).map(|c| c.series.iter().flat_map(|x| x.trendlines.clone()).collect::<Vec<_>>()).unwrap_or_default();
        assert!(lines(&s).iter().all(|t| t.display_equation && t.kind == TrendlineKind::Linear));
        assert_eq!(lines(&s).len(), 1);
        set(&mut f, "type", "Polynomial");
        apply(&mut s, &f, 0, Some(o));
        assert_eq!(lines(&s).iter().map(|t| t.kind).collect::<Vec<_>>(), [TrendlineKind::Polynomial(2)]);
        apply(&mut s, &f, 1, Some(o));
        assert!(lines(&s).is_empty());
    }

    #[test]
    fn a_chart_moves_to_a_new_sheet() {
        let mut s = session();
        s.execute("insert.chart", json!({"range": "A1:B4"})).expect("a chart");
        let o = object(&s);
        let f = object_form(&s, o, "moveChart").expect("a dialog");
        let sheets = |s: &Session| s.active().map_or(0, |d| d.wb.sheets.len());
        let before = sheets(&s);
        apply(&mut s, &f, 0, Some(o));
        assert_eq!(sheets(&s), before + 1);
        assert!(chart(&s).is_some(), "the new sheet shows, with the chart on it");
    }

    #[test]
    fn errors_are_listed_and_cells_are_watched() {
        let mut s = session();
        assert!(review_form(&mut s, "errors").is_err(), "nothing is wrong yet");
        assert!(review_form(&mut s, "evaluate").is_err(), "no formula here");
        s.execute("cell.set", json!({"cell": "C2", "input": "=B2/0"})).expect("an error");
        s.execute("selection.set", json!({"range": "C2"})).expect("a selection");
        assert!(review_form(&mut s, "errors").is_ok());
        let found = references(&mut s, "errors");
        assert_eq!(found.first().and_then(|r| r.rsplit('!').next()).and_then(CellRef::parse), CellRef::parse("C2"));
        assert!(review_form(&mut s, "evaluate").is_ok());
        let f = review_form(&mut s, "watch").expect("a dialog");
        apply(&mut s, &f, 0, None);
        assert_eq!(references(&mut s, "watch").len(), 1);
        let mut f = review_form(&mut s, "watch").expect("a dialog");
        f.field("list").expect("a list").list.sel = Some(0);
        apply(&mut s, &f, 1, None);
        assert!(references(&mut s, "watch").is_empty());
    }
}
