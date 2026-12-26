//! Menus and toolbars as data. An action is an engine command with JSON parameters, or `ui:` and a window action.
use crate::icons::{self, Icon};

pub(crate) struct Item {
    pub label: &'static str,
    pub keys: &'static str,
    pub act: &'static str,
}

const fn item(label: &'static str, keys: &'static str, act: &'static str) -> Item {
    Item { label, keys, act }
}

/// A line between groups.
const LINE: Item = item("", "", "");

pub(crate) struct Menu {
    pub title: &'static str,
    pub items: &'static [Item],
}

pub(crate) const MENUS: [Menu; 10] = [
    Menu {
        title: "&File",
        items: &[
            item("&New", "Ctrl+N", "ui:new"),
            item("&Open...", "Ctrl+O", "ui:open"),
            item("&Close", "Ctrl+W", "ui:close"),
            LINE,
            item("&Save", "Ctrl+S", "ui:save"),
            item("Save &As...", "F12", "ui:saveAs"),
            item("&Export PDF...", "", "ui:pdf"),
            LINE,
            item("Page Set&up...", "", "ui:pageSetup"),
            item("Set Print A&rea", "", "pageLayout.printArea"),
            item("C&lear Print Area", "", r#"pageLayout.printArea {"clear":true}"#),
            item("Print Pre&view", "", "ui:preview"),
            item("&Print...", "Ctrl+P", "ui:print"),
            LINE,
            item("Propert&ies...", "", "ui:properties"),
            LINE,
            item("E&xit", "Alt+F4", "ui:exit"),
        ],
    },
    Menu {
        title: "&Edit",
        items: &[
            item("&Undo", "Ctrl+Z", "edit.undo"),
            item("&Redo", "Ctrl+Y", "edit.redo"),
            LINE,
            item("Cu&t", "Ctrl+X", "edit.cut"),
            item("&Copy", "Ctrl+C", "edit.copy"),
            item("&Paste", "Ctrl+V", "ui:paste"),
            item("Paste &Special...", "Ctrl+Alt+V", "ui:pasteSpecial"),
            LINE,
            item("Fill &Down", "Ctrl+D", "edit.fillDown"),
            item("Fill Ri&ght", "Ctrl+R", "edit.fillRight"),
            item("Ser&ies...", "", "ui:series"),
            LINE,
            item("Clear Contents", "Del", "edit.clearContents"),
            item("Clear &Formats", "", "edit.clearFormats"),
            item("Clear &All", "", "edit.clearAll"),
            item("D&elete...", "Ctrl+-", "ui:deleteCells"),
            item("De&lete Sheet", "", "ui:deleteSheet"),
            LINE,
            item("Fi&nd...", "Ctrl+F", "ui:find"),
            item("Replace...", "Ctrl+H", "ui:replace"),
            item("G&o To...", "F5", "ui:goto"),
        ],
    },
    Menu {
        title: "&View",
        items: &[
            item("&Gridlines", "", "view.gridlines"),
            item("&Row and Column Headers", "", "view.headings"),
            item("&Formulas", "Ctrl+`", "formulas.showFormulas"),
            item("Zero &Values", "", "view.showZeros"),
            LINE,
            item("Page &Breaks", "", "ui:pageBreaks"),
            item("Freeze &Panes", "", "ui:freeze"),
            item("Freeze &Top Row", "", "view.freezeTopRow"),
            LINE,
            item("&Next Comment", "", "review.nextComment"),
            item("&Zoom...", "", "ui:zoom"),
        ],
    },
    Menu {
        title: "&Insert",
        items: &[
            item("C&ells...", "Ctrl+Shift+=", "ui:insertCells"),
            item("&Rows", "", "home.insertRows"),
            item("&Columns", "", "home.insertColumns"),
            item("&Worksheet", "Shift+F11", "home.insertSheet"),
            item("Remove Page Brea&k", "", "pageLayout.breaks {\"remove\":true}"),
            LINE,
            item("C&hart...", "F11", "ui:chart"),
            item("&Symbol...", "", "ui:symbol"),
            item("Page &Break", "", r#"pageLayout.breaks {"insert":true}"#),
            LINE,
            item("&Function...", "Shift+F3", "ui:function"),
            item("&Name...", "Ctrl+F3", "ui:name"),
            item("Co&mment...", "Shift+F2", "ui:comment"),
            LINE,
            item("&Picture...", "", "ui:picture"),
            item("Sh&ape...", "", "ui:shape"),
            item("Hyperl&ink...", "Ctrl+K", "ui:link"),
        ],
    },
    Menu {
        title: "F&ormat",
        items: &[
            item("C&ells...", "Ctrl+1", "ui:formatCells"),
            LINE,
            item("Row &Height...", "", "ui:rowHeight"),
            item("AutoFit &Row Height", "", "home.autofitRowHeight"),
            item("Hide R&ows", "Ctrl+9", "home.hideRows"),
            item("Unhide Ro&ws", "Ctrl+Shift+9", "home.unhideRows"),
            LINE,
            item("&Column Width...", "", "ui:columnWidth"),
            item("AutoFit Column W&idth", "", "home.autofitColumnWidth"),
            item("Hide Colu&mns", "Ctrl+0", "home.hideColumns"),
            item("&Unhide Columns", "Ctrl+Shift+0", "home.unhideColumns"),
            LINE,
            item("Re&name Sheet...", "", "ui:renameSheet"),
            item("Hide &Sheet", "", "sheet.hide"),
            item("Unhide Shee&t...", "", "ui:unhideSheet"),
            LINE,
            item("Con&ditional Formatting...", "", "ui:conditional"),
            item("St&yle...", "", "ui:style"),
        ],
    },
    Menu {
        title: "&Tools",
        items: &[
            item("&Spelling...", "F7", "ui:spelling"),
            LINE,
            item("&Protect Sheet...", "", "ui:protect"),
            item("&Unprotect Sheet...", "", "ui:unprotect"),
            LINE,
            item("&Goal Seek...", "", "ui:goalSeek"),
            item("Sce&narios...", "", "ui:scenarios"),
            item("Sol&ver...", "", "ui:solver"),
            item("Select P&recedents", "Ctrl+[", "formulas.selectPrecedents"),
            item("Select &Dependents", "Ctrl+]", "formulas.selectDependents"),
            LINE,
            item("Trace Precedents", "", "ui:tracePrecedents"),
            item("Trace Dependents", "", "ui:traceDependents"),
            item("Trace Error", "", "ui:traceError"),
            item("Remove Arrows", "", "ui:removeArrows"),
            item("Evaluate Formula...", "", "ui:evaluate"),
            item("Watch Window...", "", "ui:watch"),
            item("Error Checking...", "", "ui:errors"),
            LINE,
            item("&Automatic Calculation", "", "ui:automatic"),
            item("&Calculate Now", "F9", "formulas.calculateNow"),
        ],
    },
    Menu {
        title: "&Data",
        items: &[
            item("&Sort...", "", "ui:sort"),
            item("Auto&Filter", "Ctrl+Shift+L", "data.filter"),
            item("Show &All", "", "data.clearFilter"),
            item("Ad&vanced Filter...", "", "ui:advancedFilter"),
            LINE,
            item("Su&btotals...", "", "ui:subtotal"),
            item("Va&lidation...", "", "ui:validation"),
            item("T&ext to Columns...", "", "ui:textToColumns"),
            item("Flash F&ill", "", "data.flashFill"),
            item("&Consolidate...", "", "ui:consolidate"),
            item("&Table...", "", "ui:dataTable"),
            item("I&mport Text File...", "", "ui:import"),
            item("&Remove Duplicates", "", "data.removeDuplicates"),
            LINE,
            item("&Group", "Alt+Shift+Right", "data.group"),
            item("&Ungroup", "Alt+Shift+Left", "data.ungroup"),
            item("&Hide Detail", "", "data.hideDetail"),
            item("Sho&w Detail", "", "data.showDetail"),
            LINE,
            item("Refresh Data", "Alt+F5", "data.refreshAll"),
        ],
    },
    Menu {
        title: "&PivotTable",
        items: &[
            item("&Create or Edit Fields...", "", "ui:pivot"),
            item("Field &Settings...", "", "ui:pivotItems"),
            item("&Options...", "", "ui:pivotOptions"),
            LINE,
            item("Show &Details", "", "ui:pivotDetails"),
            item("&Refresh", "Alt+F5", "data.refreshAll"),
            item("De&lete", "", "ui:pivotDelete"),
        ],
    },
    // Filled with the open documents when shown.
    Menu { title: "&Window", items: &[] },
    Menu { title: "&Help", items: &[item("&Keyboard Shortcuts...", "F1", "ui:keys"), item("&About Ruztpi GridCraft...", "", "ui:about")] },
];

/// Shown by the right mouse button and Shift+F10.
pub(crate) const CONTEXT: &[Item] = &[
    item("Cu&t", "Ctrl+X", "edit.cut"),
    item("&Copy", "Ctrl+C", "edit.copy"),
    item("&Paste", "Ctrl+V", "ui:paste"),
    item("Paste &Special...", "Ctrl+Alt+V", "ui:pasteSpecial"),
    LINE,
    item("&Insert...", "Ctrl+Shift+=", "ui:insertCells"),
    item("&Delete...", "Ctrl+-", "ui:deleteCells"),
    item("Clear Co&ntents", "Del", "edit.clearContents"),
    LINE,
    item("Co&mment...", "Shift+F2", "ui:comment"),
    item("Delete Comm&ent", "", "review.deleteComment"),
    LINE,
    item("&Format Cells...", "Ctrl+1", "ui:formatCells"),
    item("Pick From &List...", "Alt+Down", "ui:pick"),
    item("&Hyperlink...", "Ctrl+K", "ui:link"),
];

/// On a sheet's tab.
pub(crate) const TABS: &[Item] = &[
    item("&Insert", "Shift+F11", "home.insertSheet"),
    item("&Delete", "", "ui:deleteSheet"),
    item("&Rename...", "", "ui:renameSheet"),
    item("&Move or Copy...", "", "ui:moveSheet"),
    LINE,
    item("&Hide Sheet", "", "sheet.hide"),
    item("&Unhide Sheet...", "", "ui:unhideSheet"),
];

/// On a selected chart.
pub(crate) const CHART: &[Item] = &[
    item("Chart &Type...", "", "ui:chartType"),
    item("Chart &Options...", "", "ui:chartOptions"),
    item("Add T&rendline...", "", "ui:trendline"),
    item("&Move Chart...", "", "ui:moveChart"),
    item("&Source Data...", "", "ui:chartData"),
    LINE,
    item("&Delete", "Del", "ui:deleteObject"),
];

/// On another selected object.
pub(crate) const OBJECT: &[Item] =
    &[item("&Size...", "", "ui:objectSize"), item("Edit Te&xt...", "", "ui:shapeText"), LINE, item("&Delete", "Del", "ui:deleteObject")];

pub(crate) enum Tool {
    Button {
        icon: &'static Icon,
        mirror: bool,
        tip: &'static str,
        act: &'static str,
    },
    /// A drop-down list: `ui:` action and width.
    Combo {
        tip: &'static str,
        act: &'static str,
        w: i32,
    },
    Gap,
}

const fn tool(icon: &'static Icon, tip: &'static str, act: &'static str) -> Tool {
    Tool::Button { icon, mirror: false, tip, act }
}

const fn flipped(icon: &'static Icon, tip: &'static str, act: &'static str) -> Tool {
    Tool::Button { icon, mirror: true, tip, act }
}

const fn combo(tip: &'static str, act: &'static str, w: i32) -> Tool {
    Tool::Combo { tip, act, w }
}

pub(crate) const BARS: [&[Tool]; 2] = [
    &[
        tool(&icons::NEW, "New (Ctrl+N)", "ui:new"),
        tool(&icons::OPEN, "Open (Ctrl+O)", "ui:open"),
        tool(&icons::SAVE, "Save (Ctrl+S)", "ui:save"),
        Tool::Gap,
        tool(&icons::PRINT, "Print (Ctrl+P)", "ui:print"),
        tool(&icons::SPELL, "Check spelling (F7)", "ui:spelling"),
        Tool::Gap,
        tool(&icons::CUT, "Cut (Ctrl+X)", "edit.cut"),
        tool(&icons::COPY, "Copy (Ctrl+C)", "edit.copy"),
        tool(&icons::PASTE, "Paste (Ctrl+V)", "ui:paste"),
        tool(&icons::BRUSH, "Copy formatting to the next cells you select", "ui:painter"),
        Tool::Gap,
        tool(&icons::UNDO, "Undo (Ctrl+Z)", "edit.undo"),
        flipped(&icons::UNDO, "Redo (Ctrl+Y)", "edit.redo"),
        Tool::Gap,
        tool(&icons::LINK, "Hyperlink (Ctrl+K)", "ui:link"),
        tool(&icons::SUM, "AutoSum (Alt+=)", "ui:autoSum"),
        tool(&icons::FUNCTION, "Insert function (Shift+F3)", "ui:function"),
        tool(&icons::ASCENDING, "Sort ascending", "data.sortAscending"),
        tool(&icons::DESCENDING, "Sort descending", "data.sortDescending"),
        Tool::Gap,
        tool(&icons::CHART, "Insert chart (F11)", "ui:chart"),
        tool(&icons::PICTURE, "Insert picture", "ui:picture"),
        tool(&icons::FIND, "Find (Ctrl+F)", "ui:find"),
        combo("Zoom", "ui:zoomList", 68),
    ],
    &[
        combo("Font", "ui:fontList", 142),
        combo("Font size", "ui:sizeList", 48),
        Tool::Gap,
        tool(&icons::BOLD, "Bold (Ctrl+B)", "home.bold"),
        tool(&icons::ITALIC, "Italic (Ctrl+I)", "home.italic"),
        tool(&icons::UNDERLINE, "Underline (Ctrl+U)", "home.underline"),
        Tool::Gap,
        tool(&icons::LEFT, "Align left (Ctrl+L)", "home.alignLeft"),
        tool(&icons::CENTER, "Center (Ctrl+E)", "home.alignCenter"),
        flipped(&icons::LEFT, "Align right", "home.alignRight"),
        tool(&icons::MERGE, "Merge and center", "home.mergeCenter"),
        Tool::Gap,
        tool(&icons::CURRENCY, "Currency style", "ui:currency"),
        tool(&icons::PERCENT, "Percent style (Ctrl+Shift+%)", "home.percent"),
        tool(&icons::COMMA, "Comma style", "home.comma"),
        tool(&icons::MORE, "Increase decimals", "home.increaseDecimal"),
        tool(&icons::FEWER, "Decrease decimals", "home.decreaseDecimal"),
        Tool::Gap,
        flipped(&icons::INDENT, "Decrease indent", "home.decreaseIndent"),
        tool(&icons::INDENT, "Increase indent", "home.increaseIndent"),
        Tool::Gap,
        tool(&icons::BORDERS, "Borders", "ui:borderList"),
        tool(&icons::FILL, "Fill color", "ui:fillList"),
        tool(&icons::COLOR, "Font color", "ui:colorList"),
    ],
];

/// Command and parameters of an engine action.
pub(crate) fn parse(act: &str) -> (&str, serde_json::Value) {
    let (id, json) = act.split_once(' ').unwrap_or((act, "{}"));
    (id, serde_json::from_str(json).unwrap_or_else(|_| serde_json::json!({})))
}

/// Position of the item whose access key is `key`.
pub(crate) fn access<'a>(mut labels: impl Iterator<Item = &'a str>, key: char) -> Option<usize> {
    labels.position(|l| l.split_once('&').and_then(|(_, rest)| rest.chars().next()).is_some_and(|c| c.eq_ignore_ascii_case(&key)))
}

#[cfg(test)]
mod tests {
    use super::{BARS, CHART, CONTEXT, Item, MENUS, OBJECT, TABS, Tool, access, parse};
    use crate::lang::tests::indonesian;

    fn popups() -> impl Iterator<Item = &'static [Item]> {
        MENUS.iter().map(|m| m.items).chain([CONTEXT, TABS, CHART, OBJECT])
    }

    /// Access keys are unique. Long menus have a few items without one.
    fn unique(labels: &[&str]) {
        for (i, label) in labels.iter().enumerate() {
            if let Some(key) = label.split_once('&').and_then(|(_, r)| r.chars().next()) {
                assert_eq!(access(labels.iter().copied(), key), Some(i), "{label}");
            }
        }
    }

    #[test]
    fn indonesian_menus_are_whole_and_their_access_keys_unique() {
        let words = indonesian();
        let word = |text: &str| words.get(text).unwrap_or_else(|| panic!("not translated: {text}")).as_str();
        unique(&MENUS.iter().map(|m| word(m.title)).collect::<Vec<_>>());
        for items in popups() {
            unique(&items.iter().filter(|i| !i.label.is_empty()).map(|i| word(i.label)).collect::<Vec<_>>());
        }
        for tool in BARS.iter().copied().flatten() {
            if let Tool::Button { tip, .. } | Tool::Combo { tip, .. } = tool {
                word(tip);
            }
        }
    }

    #[test]
    fn every_action_exists_and_access_keys_are_unique() {
        let known = |act: &str| {
            if !act.is_empty() && !act.starts_with("ui:") {
                assert!(gridcraft_engine::find_command(parse(act).0).is_some(), "{act}");
            }
        };
        for items in popups() {
            unique(&items.iter().map(|i| i.label).collect::<Vec<_>>());
            items.iter().for_each(|i| known(i.act));
        }
        for tool in BARS.iter().copied().flatten() {
            if let Tool::Button { act, .. } = tool {
                known(act);
            }
        }
    }
}
