use crate::Extractor;
use anyhow::Result;
use calamine::Reader;
use serde_json::{json, Map, Value};
use std::path::Path;

pub struct ExcelExtractor;

const EXCEL_EXTENSIONS: &[&str] = &["xlsx", "xls", "xlsm", "xlsb"];

impl Extractor for ExcelExtractor {
    fn name(&self) -> &'static str {
        "excel"
    }

    fn mime_matches(&self, mime: Option<&str>, ext: Option<&str>) -> bool {
        if let Some(m) = mime {
            if m.starts_with("application/vnd.ms-excel")
                || m.starts_with(
                    "application/vnd.openxmlformats-officedocument.spreadsheetml",
                )
            {
                return true;
            }
        }
        ext.map(|e| EXCEL_EXTENSIONS.contains(&e)).unwrap_or(false)
    }

    fn extract(&self, path: &Path) -> Result<Value> {
        let mut wb = match calamine::open_workbook_auto(path) {
            Ok(w) => w,
            Err(e) => {
                return Ok(json!({
                    "extractor": "excel",
                    "error": format!("{e}")
                }));
            }
        };

        let names = wb.sheet_names();
        let mut sheet_row_counts = Map::new();

        for name in &names {
            let count: Value = match wb.worksheet_range(name) {
                Ok(range) => json!(range.height() as u64),
                Err(_) => Value::Null,
            };
            sheet_row_counts.insert(name.clone(), count);
        }

        Ok(json!({
            "extractor": "excel",
            "sheet_names": names,
            "sheet_row_counts": sheet_row_counts,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tiny_xlsx_sheet_names_and_row_counts() {
        use rust_xlsxwriter::Workbook;
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("t.xlsx");
        let mut wb = Workbook::new();
        let s1 = wb.add_worksheet();
        s1.set_name("Alpha").unwrap();
        s1.write(0, 0, "a").unwrap();
        s1.write(1, 0, "b").unwrap();
        s1.write(2, 0, "c").unwrap();
        let s2 = wb.add_worksheet();
        s2.set_name("Beta").unwrap();
        s2.write(0, 0, "x").unwrap();
        wb.save(&p).unwrap();

        let v = ExcelExtractor.extract(&p).unwrap();
        assert_eq!(v["extractor"].as_str(), Some("excel"));
        let names = v["sheet_names"].as_array().unwrap();
        let name_strs: Vec<&str> = names.iter().map(|n| n.as_str().unwrap()).collect();
        assert!(name_strs.contains(&"Alpha"));
        assert!(name_strs.contains(&"Beta"));
        assert_eq!(v["sheet_row_counts"]["Alpha"].as_u64(), Some(3));
        assert_eq!(v["sheet_row_counts"]["Beta"].as_u64(), Some(1));
    }

    #[test]
    fn mime_matches_xlsx_extension() {
        assert!(ExcelExtractor.mime_matches(None, Some("xlsx")));
        assert!(ExcelExtractor.mime_matches(None, Some("xls")));
        assert!(ExcelExtractor.mime_matches(None, Some("xlsm")));
        assert!(ExcelExtractor.mime_matches(None, Some("xlsb")));
        assert!(!ExcelExtractor.mime_matches(None, Some("csv")));
    }

    #[test]
    fn mime_matches_ms_excel_mime() {
        assert!(ExcelExtractor.mime_matches(Some("application/vnd.ms-excel"), None));
        assert!(ExcelExtractor.mime_matches(
            Some("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
            None
        ));
        assert!(!ExcelExtractor.mime_matches(Some("application/pdf"), None));
    }
}
