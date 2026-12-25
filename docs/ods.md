# OpenDocument spreadsheets

Open an `.ods` file with File → Open, drag it onto GridCraft, or pass it to the CLI. Save As
writes one: pick `.ods` as the file type.

Both ways keep values, formulas (as OpenFormula, with their results), array formulas, defined names,
fonts, fills, borders, alignment, number formats, column widths, row heights, hidden and grouped
lines, merged cells, notes, links, filter buttons, frozen panes, zoom, sheet and workbook
protection, page setup with headers and footers, and the document's properties.

## What is left out

These are not written yet, and saving says which of them the workbook has: charts, pictures and
drawings, conditional formatting, data validation, PivotTables, table styles (a table's cells and
its formulas stay, as plain ranges), filter criteria, sparklines, slicers and form controls,
threaded comment replies, and macros. An `.xlsx` file keeps them.

They are not read either. A file that has any of them opens as a new workbook with a warning, and
Save asks for a new file, so the original is never replaced by a copy with less in it. A file
that was read in full is saved in place like an `.xlsx` one.

A formula that OpenFormula has no words for (`A1#`, for example) is written in Excel's own notation:
GridCraft reads it back, other applications may show an error there. A formula GridCraft cannot read keeps its last saved result as a
value, with a warning. Files protected by a password to open are refused.

```sh
gridcraft-cli info source.ods
gridcraft-cli convert source.ods book.xlsx
gridcraft-cli convert book.xlsx book.ods
```

CLI warnings go to stderr, leaving structured output on stdout available for scripts.
