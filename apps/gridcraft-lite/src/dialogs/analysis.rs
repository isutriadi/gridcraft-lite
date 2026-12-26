//! PivotTable changes and the data tools: filtering, consolidating and what-if.
use gridcraft_core::col_to_letters;
use gridcraft_engine::Session;
use serde_json::{Value as Json, json};

use super::{Answer, FUNCTIONS, OK, Place, Steps, absolute, operand, pick, place, value_of};
use crate::edit::local;
use crate::form::{Field, Form};
use crate::lang::{fill, tr};

const AREAS: [(&str, &str); 4] = [("Rows", "rows"), ("Columns", "columns"), ("Values", "values"), ("Filters", "filters")];
const ORDERS: [(&str, &str); 3] = [("Unsorted", "none"), ("Ascending", "asc"), ("Descending", "desc")];
const GROUPS: [(&str, &str); 5] = [("No grouping", "none"), ("Days", "days"), ("Months", "months"), ("Quarters", "quarters"), ("Years", "years")];
const SUBTOTALS: [(&str, &str); 3] = [("No subtotals", "none"), ("Above the group", "top"), ("Below the group", "bottom")];
const LAYOUTS: [(&str, &str); 3] = [("Compact", "compact"), ("Outline", "outline"), ("Tabular", "tabular")];
const COMBINES: [(&str, &str); 6] =
    [("Sum", "sum"), ("Count", "count"), ("Average", "average"), ("Max", "max"), ("Min", "min"), ("Product", "product")];
const GOALS: [(&str, &str); 3] = [("Maximum", "max"), ("Minimum", "min"), ("Value of", "value")];
const METHODS: [(&str, &str); 3] = [("GRG Nonlinear", "grg"), ("Simplex LP", "simplex"), ("Evolutionary", "evolutionary")];
const SOURCES: [&str; 4] = ["source1", "source2", "source3", "source4"];
const CONSTRAINTS: [&str; 4] = ["constraint1", "constraint2", "constraint3", "constraint4"];
const TICK: &str = "[x] ";
const UNTICK: &str = "[  ] ";
const WRAP: usize = 48;

/// The PivotTable the cursor is in.
pub(crate) fn pivot_here(s: &Session) -> Option<u64> {
    let d = s.active()?;
    let sheet = d.wb.sheet(d.sheet_index())?;
    let at = d.selection.active;
    sheet.pivots.iter().find(|pt| pt.last_range.is_some_and(|r| r.contains(at))).map(|pt| u64::from(pt.id))
}

/// Ask the engine something without opening the dialogs it asks for in turn.
fn read(s: &mut Session, id: &str, params: Json) -> Json {
    let asked = s.ui_requests.len();
    let answer = s.execute(id, params).unwrap_or(Json::Null);
    s.ui_requests.truncate(asked);
    answer
}

fn text_of(v: &Json) -> &str {
    v.as_str().unwrap_or_default()
}

fn list_of<'a>(v: &'a Json, key: &str) -> &'a [Json] {
    v[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

/// The name a table of choices shows for an engine value.
fn shown(table: &[(&'static str, &'static str)], value: &str) -> &'static str {
    table.iter().find(|t| t.1.eq_ignore_ascii_case(value)).or_else(|| table.first()).map_or("", |t| t.0)
}

pub(super) fn form(s: &mut Session, name: &str) -> Option<Form> {
    match name {
        "pivotFields" => pivot_fields(s),
        "pivotItems" => pivot_items(s),
        "pivotOptions" => pivot_options(s),
        "advancedFilter" => {
            let range = absolute(place(s)?.data());
            let fields = vec![
                Field::text("range", "List range", range),
                Field::text("criteria", "Criteria range", ""),
                Field::text("copyTo", "Copy to", ""),
                Field::check("unique", "Unique records only", false),
                Field::note(tr("Leave Copy to empty to filter the list where it is.")),
            ];
            Some(Form::new("advancedFilter", "Advanced Filter", fields, &["OK", "Reset", "Cancel"]))
        }
        "consolidate" => {
            let mut fields = vec![pick("function", "Function", &COMBINES, "Sum")];
            for (id, label) in SOURCES.into_iter().zip(["Range 1", "Range 2", "Range 3", "Range 4"]) {
                fields.push(Field::text(id, label, ""));
            }
            fields.push(Field::check("topRow", "Top row labels", true));
            fields.push(Field::check("leftColumn", "Left column labels", true));
            fields.push(Field::note(tr("The result starts at the active cell. Ranges may name a sheet.")));
            Some(Form::new("consolidate", "Consolidate", fields, &OK))
        }
        "dataTable" => {
            let range = place(s).map(|p| absolute(p.range))?;
            let fields = vec![
                Field::text("range", "Table range", range),
                Field::text("rowInput", "Row input cell", ""),
                Field::text("columnInput", "Column input", ""),
                Field::note(tr("The results are written as values, not formulas.")),
            ];
            Some(Form::new("dataTable", "Data Table", fields, &OK))
        }
        "scenarios" => scenarios(s),
        "solver" => solver(s),
        _ => None,
    }
}

// ---- PivotTable ----

fn report(s: &mut Session) -> Option<(u64, Json)> {
    let id = pivot_here(s)?;
    Some((id, read(s, "pivot.fields", json!({"pivot": id}))))
}

/// The id a pivot dialog was opened for.
fn pivot_of(f: &Form) -> u64 {
    f.get("pivot").parse().unwrap_or_default()
}

/// The fields in the report, as (area, field or value name, function).
fn entries(report: &Json) -> Vec<(&'static str, String, String)> {
    let mut all = Vec::new();
    for (_, area) in AREAS {
        // A field of the rows or columns that is filtered is listed again among the filters.
        for e in list_of(report, area).iter().filter(|e| e["report"] != false) {
            let name = if area == "values" { &e["name"] } else { &e["field"] };
            all.push((area, text_of(name).to_owned(), text_of(&e["func"]).to_owned()));
        }
    }
    all
}

fn pivot_fields(s: &mut Session) -> Option<Form> {
    let (id, report) = report(s)?;
    let names: Vec<String> = list_of(&report, "fields").iter().map(|f| text_of(&f["name"]).to_owned()).collect();
    let rows = entries(&report).iter().map(|(area, name, _)| format!("{}: {name}", tr(shown(&AREAS, area)))).collect::<Vec<_>>();
    let first = names.first().cloned().unwrap_or_default();
    let fields = vec![
        Field::hidden("pivot", &id.to_string()),
        Field::list("list", rows, None, 7),
        Field::choice("field", "Field", names, &first),
        pick("area", "Area", &AREAS, "Rows"),
        pick("function", "Summarize by", &FUNCTIONS, "Sum"),
    ];
    Some(Form::new("pivotFields", "PivotTable Fields", fields, &["Add", "Change", "Remove", "Close"]))
}

fn choose(form: &mut Form, id: &str, value: &str) {
    if let Some(f) = form.field(id) {
        f.list.sel = f.list.items.iter().position(|i| i == value);
        f.set(value.to_owned());
    }
}

fn selected(form: &mut Form, id: &str) -> Option<usize> {
    form.field(id).and_then(|f| f.list.sel)
}

/// Show the chosen entry's field, area and function.
pub(crate) fn pivot_picked(s: &mut Session, form: &mut Form) {
    let Some(at) = selected(form, "list") else { return };
    let report = read(s, "pivot.fields", json!({"pivot": pivot_of(form)}));
    let Some((area, name, func)) = entries(&report).into_iter().nth(at) else { return };
    let source = if area == "values" {
        let before = entries(&report).iter().take(at).filter(|e| e.0 == "values").count();
        list_of(&report, "values").get(before).map(|v| text_of(&v["field"]).to_owned()).unwrap_or(name)
    } else {
        name
    };
    choose(form, "field", &source);
    choose(form, "area", shown(&AREAS, area));
    if area == "values" {
        choose(form, "function", shown(&FUNCTIONS, &func));
    }
}

fn change_fields(s: &mut Session, f: &Form, button: usize) -> Answer {
    let pivot = pivot_of(f);
    let area = value_of(&AREAS, &f.get("area")).unwrap_or("rows");
    let func = value_of(&FUNCTIONS, &f.get("function")).unwrap_or("sum");
    if button == 0 {
        let mut params = json!({"pivot": pivot, "field": f.get("field"), "area": area});
        if area == "values" {
            params["func"] = json!(func);
        }
        return Ok(vec![("pivot.addField", params)]);
    }
    let chosen = f.fields.iter().find(|x| x.id == "list").and_then(|x| x.list.sel);
    let report = read(s, "pivot.fields", json!({"pivot": pivot}));
    let all = entries(&report);
    let Some((from, name, _)) = chosen.and_then(|i| all.get(i)) else { return Err(tr("Choose a field in the list").into()) };
    if button == 2 {
        return Ok(vec![("pivot.removeField", json!({"pivot": pivot, "field": name, "area": from}))]);
    }
    if *from != area {
        return Ok(vec![("pivot.moveField", json!({"pivot": pivot, "field": name, "from": from, "to": area}))]);
    }
    if area != "values" {
        return Err(tr("Choose another area to move the field to").into());
    }
    let index = all.iter().take(chosen.unwrap_or_default()).filter(|e| e.0 == "values").count();
    Ok(vec![("pivot.valueSettings", json!({"pivot": pivot, "index": index, "func": func}))])
}

/// The fields that can be sorted and filtered.
fn axis_fields(report: &Json) -> Vec<String> {
    entries(report).into_iter().filter(|e| e.0 != "values").map(|e| e.1).collect()
}

/// A field's order, grouping and ticked items.
fn field_state(s: &mut Session, pivot: u64, field: &str) -> (&'static str, &'static str, Vec<String>) {
    let report = read(s, "pivot.fields", json!({"pivot": pivot, "items": field}));
    let entry = ["rows", "columns", "filters"].into_iter().flat_map(|area| list_of(&report, area)).find(|e| text_of(&e["field"]) == field);
    let sort = shown(&ORDERS, entry.map_or("", |e| text_of(&e["sort"])));
    let group = shown(&GROUPS, entry.map_or("", |e| text_of(&e["group"])));
    // Rows and columns are filtered through this list too.
    let kept = list_of(&report, "filters").iter().find(|e| text_of(&e["field"]) == field).and_then(|e| e["selected"].as_array());
    let items = list_of(&report, "items")
        .iter()
        .map(|i| {
            let ticked = kept.as_ref().is_none_or(|k| k.contains(i));
            format!("{}{}", if ticked { TICK } else { UNTICK }, text_of(i))
        })
        .collect();
    (sort, group, items)
}

fn pivot_items(s: &mut Session) -> Option<Form> {
    let (id, report) = report(s)?;
    let names = axis_fields(&report);
    let first = names.first().cloned().unwrap_or_default();
    let (sort, group, items) = field_state(s, id, &first);
    let fields = vec![
        Field::hidden("pivot", &id.to_string()),
        Field::choice("field", "Field", names, &first),
        pick("sort", "Order", &ORDERS, sort),
        pick("group", "Group dates by", &GROUPS, group),
        Field::list("list", items, Some(0), 8),
        Field::note(tr("Double-click an item to tick or untick it.")),
    ];
    Some(Form::new("pivotItems", "Field Settings", fields, &["OK", "Tick/Untick", "All", "Cancel"]))
}

/// Another field was chosen in Field Settings.
pub(crate) fn filter_picked(s: &mut Session, form: &mut Form) {
    let (sort, group, items) = field_state(s, pivot_of(form), &form.get("field"));
    choose(form, "sort", sort);
    choose(form, "group", group);
    if let Some(list) = form.field("list") {
        list.list.items = items;
        list.list.sel = Some(0);
        list.list.top = 0;
    }
}

/// Tick or untick the chosen item, or with `all`, tick every one.
pub(crate) fn toggle_item(form: &mut Form, all: bool) {
    let Some(list) = form.field("list") else { return };
    let at = list.list.sel;
    for (i, item) in list.list.items.iter_mut().enumerate() {
        let flipped = if let Some(text) = item.strip_prefix(UNTICK) {
            (all || at == Some(i)).then(|| format!("{TICK}{text}"))
        } else {
            item.strip_prefix(TICK).filter(|_| !all && at == Some(i)).map(|text| format!("{UNTICK}{text}"))
        };
        if let Some(new) = flipped {
            *item = new;
        }
    }
}

fn change_items(s: &mut Session, f: &Form) -> Answer {
    let (pivot, field) = (pivot_of(f), f.get("field"));
    if field.is_empty() {
        return Ok(Vec::new());
    }
    let items = f.fields.iter().find(|x| x.id == "list").map(|x| x.list.items.clone()).unwrap_or_default();
    let ticked: Vec<&str> = items.iter().filter_map(|i| i.strip_prefix(TICK)).collect();
    if ticked.is_empty() && !items.is_empty() {
        return Err(tr("Tick at least one item").into());
    }
    let (sort, group, before) = field_state(s, pivot, &field);
    let mut steps: Steps = Vec::new();
    if f.get("group") != group {
        // Grouping renames the items, so the old ticks no longer mean anything.
        steps.push(("pivot.group", json!({"pivot": pivot, "field": field, "by": value_of(&GROUPS, &f.get("group"))})));
    } else if before != items {
        let selected = if ticked.len() == items.len() { Json::Null } else { json!(ticked) };
        steps.push(("pivot.filter", json!({"pivot": pivot, "field": field, "selected": selected})));
    }
    if f.get("sort") != sort {
        steps.push(("pivot.sort", json!({"pivot": pivot, "field": field, "order": value_of(&ORDERS, &f.get("sort"))})));
    }
    Ok(steps)
}

fn pivot_options(s: &mut Session) -> Option<Form> {
    let (id, report) = report(s)?;
    let source = text_of(&report["source"]).to_owned();
    let fields = vec![
        Field::hidden("pivot", &id.to_string()),
        Field::hidden("source0", &source),
        Field::text("source", "Source range", source),
        pick("layout", "Layout", &LAYOUTS, shown(&LAYOUTS, text_of(&report["layout"]))),
        pick("subtotals", "Subtotals", &SUBTOTALS, shown(&SUBTOTALS, text_of(&report["subtotals"]))),
        Field::check("rows", "Row totals", report["grandTotalsRows"].as_bool().unwrap_or(true)),
        Field::check("columns", "Column totals", report["grandTotalsCols"].as_bool().unwrap_or(true)),
    ];
    Some(Form::new("pivotOptions", "PivotTable Options", fields, &OK))
}

fn change_options(f: &Form) -> Answer {
    let pivot = pivot_of(f);
    let mut steps: Steps = Vec::new();
    if f.get("source") != f.get("source0") {
        steps.push(("pivot.changeSource", json!({"pivot": pivot, "source": f.get("source")})));
    }
    let layout = json!({
        "pivot": pivot,
        "layout": value_of(&LAYOUTS, &f.get("layout")),
        "subtotals": value_of(&SUBTOTALS, &f.get("subtotals")),
        "grandTotalsRows": f.on("rows"),
        "grandTotalsCols": f.on("columns"),
    });
    steps.push(("pivot.layout", layout));
    Ok(steps)
}

// ---- Scenarios ----

fn scenario_names(s: &mut Session) -> Vec<String> {
    let list = read(s, "data.scenarioManager", json!({}));
    list_of(&list, "scenarios").iter().map(|x| text_of(&x["name"]).to_owned()).collect()
}

fn scenarios(s: &mut Session) -> Option<Form> {
    let names = scenario_names(s);
    let changing = place(s).map(|p| absolute(p.range))?;
    let fields = vec![
        Field::list("list", names, None, 5),
        Field::text("name", "Name", ""),
        Field::text("changing", "Changing cells", changing),
        Field::text("results", "Result cells", ""),
        Field::note(tr("Add keeps the values the changing cells have now.")),
    ];
    Some(Form::new("scenarios", "Scenario Manager", fields, &["Add", "Show", "Delete", "Summary", "Close"]))
}

pub(crate) fn scenario_picked(s: &mut Session, form: &mut Form) {
    let Some(at) = selected(form, "list") else { return };
    let list = read(s, "data.scenarioManager", json!({}));
    let Some(one) = list_of(&list, "scenarios").get(at) else { return };
    let (name, changing) = (text_of(&one["name"]).to_owned(), text_of(&one["changing"]).to_owned());
    for (id, value) in [("name", name), ("changing", changing)] {
        if let Some(f) = form.field(id) {
            f.set(value);
        }
    }
}

fn change_scenarios(s: &mut Session, f: &Form, button: usize) -> Answer {
    if button == 0 {
        if f.get("name").is_empty() {
            return Err(tr("Enter a name").into());
        }
        return Ok(vec![("data.scenarioAdd", json!({"name": f.get("name"), "changing": f.get("changing"), "replace": true}))]);
    }
    if button == 3 {
        return Ok(vec![("data.scenarioSummary", json!({"resultCells": f.get("results")}))]);
    }
    let chosen = f.fields.iter().find(|x| x.id == "list").and_then(|x| x.list.sel);
    let Some(name) = chosen.and_then(|i| scenario_names(s).into_iter().nth(i)) else {
        return Err(tr("Choose a scenario").into());
    };
    let id = if button == 1 { "data.scenarioShow" } else { "data.scenarioDelete" };
    Ok(vec![(id, json!({"name": name}))])
}

// ---- Solver ----

/// A number as it is typed with the region's decimal sign.
pub(super) fn typed_number(s: &Session, text: &str) -> String {
    let Some(d) = s.active().filter(|_| text.parse::<f64>().is_ok()) else { return text.to_owned() };
    local(&format!("={text}"), &d.wb, d.sheet_index()).trim_start_matches('=').to_owned()
}

fn solver(s: &mut Session) -> Option<Form> {
    let saved = read(s, "data.solver", json!({}));
    let model = &saved["model"];
    let at = place(s).map(|p| format!("${}${}", col_to_letters(p.at.col), p.at.row + 1))?;
    let kept = |key: &str, other: &str| model[key].as_str().map_or_else(|| other.to_owned(), str::to_owned);
    let value = model["value"].as_f64().map_or_else(|| "0".to_owned(), |v| typed_number(s, &v.to_string()));
    let mut fields = vec![
        Field::text("objective", "Set objective", kept("objective", &at)),
        pick("goal", "To", &GOALS, shown(&GOALS, text_of(&model["goal"]))),
        Field::text("value", "Value", value),
        Field::text("variables", "By changing", kept("variables", "")),
    ];
    for (i, (id, label)) in CONSTRAINTS.into_iter().zip(["Constraint 1", "Constraint 2", "Constraint 3", "Constraint 4"]).enumerate() {
        let text = list_of(model, "constraints").get(i).map(text_of).unwrap_or_default();
        let text = match text.rsplit_once(' ') {
            Some((left, right)) => format!("{left} {}", typed_number(s, right)),
            None => text.to_owned(),
        };
        fields.push(Field::text(id, label, text));
    }
    // Constraints the dialog has no room for are kept as they are.
    let more: Vec<&str> = list_of(model, "constraints").iter().skip(CONSTRAINTS.len()).map(text_of).collect();
    fields.push(Field::hidden("more", &more.join("\n")));
    fields.push(pick("method", "Method", &METHODS, shown(&METHODS, text_of(&model["method"]))));
    fields.push(Field::check("nonNegative", "No negative values", model["nonNegative"].as_bool().unwrap_or(true)));
    Some(Form::new("solver", "Solver", fields, &["Solve", "Close"]))
}

/// One constraint as typed: `B5 <= 10`, `B2 int` or `B3 bin`.
fn constraint(p: &Place, text: &str) -> Result<Json, String> {
    for op in ["<=", ">=", "="] {
        if let Some((left, right)) = text.split_once(op) {
            return Ok(json!({"lhs": left.trim(), "op": op, "rhs": operand(p, right.trim())?}));
        }
    }
    Ok(json!(text))
}

/// A sentence as lines that fit a message box.
fn wrap(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.chars().count() + word.chars().count() < WRAP => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

/// Run Solver with what the dialog says; the lines to tell about the result.
pub(crate) fn solve(s: &mut Session, f: &Form) -> Result<Vec<String>, String> {
    let params = {
        let p = place(s).ok_or_else(String::new)?;
        let goal = value_of(&GOALS, &f.get("goal")).unwrap_or("max");
        if f.get("objective").is_empty() || f.get("variables").is_empty() {
            return Err(tr("Enter the objective and the changing cells").into());
        }
        let mut constraints = Vec::new();
        for id in CONSTRAINTS {
            let text = f.get(id);
            if !text.is_empty() {
                constraints.push(constraint(&p, &text)?);
            }
        }
        constraints.extend(f.get("more").lines().map(|l| json!(l)));
        let mut params = json!({
            "objective": f.get("objective"),
            "goal": goal,
            "variables": f.get("variables"),
            "constraints": constraints,
            "method": value_of(&METHODS, &f.get("method")),
            "nonNegative": f.on("nonNegative"),
            // The dialog states no bounds of its own, so Evolutionary must not require them.
            "requireBounds": false,
        });
        if goal == "value" {
            params["value"] = json!(f.num("value")?);
        }
        params
    };
    let out = s.execute("data.solver", params).map_err(|e| e.to_string())?;
    let mut lines: Vec<String> = text_of(&out["message"]).split_inclusive(". ").flat_map(|l| wrap(tr(l.trim()))).collect();
    if let Some(v) = out["objective"].as_f64() {
        lines.push(fill(tr("Objective: {0}"), &[&typed_number(s, &v.to_string())]));
    }
    Ok(lines)
}

pub(super) fn submit(s: &mut Session, f: &Form, button: usize) -> Answer {
    match f.name {
        "pivotFields" => change_fields(s, f, button),
        "pivotItems" => change_items(s, f),
        "pivotOptions" => change_options(f),
        "advancedFilter" if button == 1 => Ok(vec![("edit.goTo", json!({"reference": f.get("range")})), ("home.unhideRows", json!({}))]),
        "advancedFilter" => {
            let mut params = json!({"range": f.get("range"), "unique": f.on("unique")});
            for id in ["criteria", "copyTo"] {
                if !f.get(id).is_empty() {
                    params[id] = json!(f.get(id));
                }
            }
            Ok(vec![("data.advancedFilter", params)])
        }
        "consolidate" => {
            let sources: Vec<String> = SOURCES.into_iter().map(|id| f.get(id)).filter(|t| !t.is_empty()).collect();
            if sources.is_empty() {
                return Err(tr("Enter a range").into());
            }
            let function = value_of(&COMBINES, &f.get("function"));
            let params = json!({"sources": sources, "function": function, "topRow": f.on("topRow"), "leftColumn": f.on("leftColumn")});
            Ok(vec![("data.consolidate", params)])
        }
        "dataTable" => {
            let mut params = json!({"range": f.get("range")});
            for id in ["rowInput", "columnInput"] {
                if !f.get(id).is_empty() {
                    params[id] = json!(f.get(id));
                }
            }
            Ok(vec![("data.dataTable", params)])
        }
        "scenarios" => change_scenarios(s, f, button),
        _ => Ok(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use gridcraft_core::CellRef;
    use gridcraft_engine::Session;
    use serde_json::json;

    use super::{pivot_here, pivot_picked, read, solve, toggle_item};
    use crate::app::execute;
    use crate::dialogs::{build, submit};
    use crate::form::Form;
    use crate::lang::tr;

    fn session() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        let values = json!([["City", "Month", "Total"], ["Solo", "Jan", 5], ["Solo", "Feb", 7], ["Tegal", "Jan", 9]]);
        s.execute("range.setValues", json!({"range": "A1", "values": values})).expect("values");
        s.execute("selection.set", json!({"range": "A1"})).expect("a selection");
        s
    }

    /// A report of totals per city, with the cursor in it.
    fn report() -> Session {
        let mut s = session();
        let made = json!({"source": "Sheet1!A1:C4", "destination": "Sheet1!F1", "rows": ["City"], "values": [{"field": "Total"}]});
        s.execute("insert.pivotTable", made).expect("a report");
        s.execute("selection.set", json!({"range": "F1"})).expect("a selection");
        assert!(pivot_here(&s).is_some());
        s
    }

    fn open(s: &mut Session, name: &str) -> Form {
        build(s, name).unwrap_or_else(|| panic!("no dialog {name}"))
    }

    fn set(f: &mut Form, id: &str, value: &str) {
        let field = f.field(id).unwrap_or_else(|| panic!("no field {id}"));
        field.list.sel = field.list.items.iter().position(|i| i == value).or(field.list.sel);
        field.set(value.to_owned());
    }

    fn apply(s: &mut Session, f: &Form, button: usize) {
        let steps = submit(s, f, button, None).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        execute(s, &steps, true).unwrap_or_else(|e| panic!("{}: {e} {steps:?}", f.name));
    }

    fn number(s: &Session, a1: &str) -> Option<f64> {
        s.active().and_then(|d| d.wb.active()).and_then(|sh| sh.value(CellRef::parse(a1)?).as_f64())
    }

    /// The numbers in the report's columns.
    fn totals(s: &Session) -> Vec<f64> {
        (1..=8).filter_map(|row| number(s, &format!("G{row}"))).collect()
    }

    fn choose(s: &mut Session, f: &mut Form, at: usize) {
        f.field("list").expect("a list").list.sel = Some(at);
        pivot_picked(s, f);
    }

    #[test]
    fn pivot_fields_are_added_changed_and_removed_from_the_dialog() {
        let mut s = report();
        let mut f = open(&mut s, "pivotFields");
        set(&mut f, "field", "Month");
        set(&mut f, "area", "Columns");
        apply(&mut s, &f, 0);
        let mut f = open(&mut s, "pivotFields");
        let listed = |f: &mut Form| f.field("list").map(|l| l.list.items.clone()).unwrap_or_default();
        let entry = |area: &str, name: &str| format!("{}: {name}", tr(area));
        assert_eq!(listed(&mut f), [entry("Rows", "City"), entry("Columns", "Month"), entry("Values", "Sum of Total")]);
        choose(&mut s, &mut f, 2);
        assert_eq!(f.get("field"), "Total");
        set(&mut f, "function", "Count");
        apply(&mut s, &f, 1);
        let mut f = open(&mut s, "pivotFields");
        assert_eq!(listed(&mut f).last(), Some(&entry("Values", "Count of Total")));
        choose(&mut s, &mut f, 1);
        set(&mut f, "area", "Filters");
        apply(&mut s, &f, 1);
        let mut f = open(&mut s, "pivotFields");
        assert!(listed(&mut f).contains(&entry("Filters", "Month")), "{:?}", listed(&mut f));
        choose(&mut s, &mut f, 0);
        apply(&mut s, &f, 2);
        let mut f = open(&mut s, "pivotFields");
        assert!(!listed(&mut f).iter().any(|i| i.ends_with("City")), "{:?}", listed(&mut f));
    }

    #[test]
    fn unticked_items_leave_the_report_and_ticking_all_brings_them_back() {
        let mut s = report();
        let before = totals(&s);
        let mut f = open(&mut s, "pivotItems");
        f.field("list").expect("a list").list.sel = Some(1);
        toggle_item(&mut f, false);
        apply(&mut s, &f, 0);
        assert!(!totals(&s).contains(&9.0), "{:?}", totals(&s));
        let mut f = open(&mut s, "pivotItems");
        toggle_item(&mut f, true);
        apply(&mut s, &f, 0);
        assert_eq!(totals(&s), before);
        // An untouched dialog changes nothing.
        let f = open(&mut s, "pivotItems");
        assert!(submit(&mut s, &f, 0, None).is_ok_and(|steps| steps.is_empty()));
        let mut f = open(&mut s, "pivotItems");
        set(&mut f, "sort", "Descending");
        apply(&mut s, &f, 0);
        assert!(totals(&s).first() < totals(&s).get(1), "{:?}", totals(&s));
        let mut f = open(&mut s, "pivotItems");
        assert_eq!(f.get("sort"), "Descending");
        f.field("list").expect("a list").list.items.iter_mut().for_each(|i| *i = i.replace("[x]", "[  ]"));
        assert!(submit(&mut s, &f, 0, None).is_err(), "nothing would be left");
    }

    #[test]
    fn pivot_options_change_the_totals_shown() {
        let mut s = report();
        let before = totals(&s).len();
        let mut f = open(&mut s, "pivotOptions");
        f.field("rows").expect("a box").set(String::new());
        let steps = submit(&mut s, &f, 0, None).expect("steps");
        assert!(!steps.iter().any(|x| x.0 == "pivot.changeSource"));
        execute(&mut s, &steps, true).expect("options");
        assert_eq!(totals(&s).len(), before);
        let id = pivot_here(&s).expect("a report");
        let mut off = steps;
        off.iter_mut().for_each(|x| x.1["grandTotalsCols"] = json!(false));
        off.iter_mut().for_each(|x| x.1["pivot"] = json!(id));
        execute(&mut s, &off, true).expect("no totals");
        assert!(totals(&s).len() < before);
    }

    #[test]
    fn consolidate_data_table_and_advanced_filter_run_from_their_dialogs() {
        let mut s = session();
        s.execute("selection.set", json!({"range": "E1"})).expect("a selection");
        let mut f = open(&mut s, "consolidate");
        set(&mut f, "source1", "B1:C4");
        apply(&mut s, &f, 0);
        // Jan is 5 + 9.
        assert_eq!(number(&s, "F2"), Some(14.0));

        s.execute("range.setValues", json!({"range": "H1", "values": [[2, "=H1*10"], [1, ""], [3, ""]]})).expect("a table");
        s.execute("selection.set", json!({"range": "H1"})).expect("a selection");
        s.execute("range.setValues", json!({"range": "H5", "values": [["", "=H1*10"], [4, ""], [6, ""]]})).expect("a table");
        let mut f = open(&mut s, "dataTable");
        set(&mut f, "range", "H5:I7");
        set(&mut f, "columnInput", "H1");
        apply(&mut s, &f, 0);
        assert_eq!((number(&s, "I6"), number(&s, "I7")), (Some(40.0), Some(60.0)));

        s.execute("range.setValues", json!({"range": "K1", "values": [["City"], ["Tegal"]]})).expect("criteria");
        let mut f = open(&mut s, "advancedFilter");
        set(&mut f, "range", "A1:C4");
        set(&mut f, "criteria", "K1:K2");
        apply(&mut s, &f, 0);
        let hidden = |s: &Session| (1..4).filter(|r| s.active().and_then(|d| d.wb.active()).is_some_and(|sh| sh.is_row_hidden(*r))).count();
        assert_eq!(hidden(&s), 2);
        apply(&mut s, &f, 1);
        assert_eq!(hidden(&s), 0);
    }

    #[test]
    fn scenarios_are_kept_shown_and_deleted() {
        let mut s = session();
        s.execute("selection.set", json!({"range": "C2"})).expect("a selection");
        let mut f = open(&mut s, "scenarios");
        set(&mut f, "name", "Low");
        apply(&mut s, &f, 0);
        s.execute("range.setValues", json!({"range": "C2", "values": [[100]]})).expect("values");
        let mut f = open(&mut s, "scenarios");
        assert!(submit(&mut s, &f, 1, None).is_err(), "nothing is chosen yet");
        f.field("list").expect("a list").list.sel = Some(0);
        apply(&mut s, &f, 1);
        assert_eq!(number(&s, "C2"), Some(5.0));
        apply(&mut s, &f, 2);
        assert_eq!(read(&mut s, "data.scenarioManager", json!({}))["scenarios"], json!([]));
    }

    #[test]
    fn solver_takes_its_model_from_the_dialog_and_keeps_it() {
        let mut s = session();
        s.execute("range.setValues", json!({"range": "E1", "values": [[1, "=E1*3"]]})).expect("values");
        let mut f = open(&mut s, "solver");
        assert!(solve(&mut s, &f).is_err(), "no changing cells");
        for (id, value) in [("objective", "F1"), ("variables", "E1"), ("constraint1", "E1 <= 4"), ("method", "Simplex LP")] {
            set(&mut f, id, value);
        }
        assert!(!solve(&mut s, &f).expect("a result").is_empty());
        assert_eq!(number(&s, "F1"), Some(12.0));
        // Reading the saved model must not ask for another dialog.
        s.ui_requests.clear();
        let f = open(&mut s, "solver");
        assert!(s.ui_requests.is_empty());
        assert!(f.get("constraint1").ends_with("<= 4"), "{}", f.get("constraint1"));
    }
}
