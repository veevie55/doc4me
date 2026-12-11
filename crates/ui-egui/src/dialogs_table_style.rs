//! New and modify table-style dialog initialization.

use crate::WordApp;
use crate::dialogs::{Dialog, TableRegion};

/// Open the existing table-style editor for the New or Modify Table Style command.
pub(crate) fn open(app: &WordApp, kind: &str) -> Option<Dialog> {
    match kind {
        "newTableStyle" => {
            let based_on = crate::dialogs::current_table_style(app).unwrap_or_else(|| "TableGrid".into());
            let name = (1..1000).map(|i| format!("Table Style {i}")).find(|name| app.session.doc.styles.find(name).is_none()).unwrap_or_default();
            let regions = crate::dialogs::table_regions(app, &based_on);
            Some(Dialog::TableStyle { id: None, name, based_on, region: 0, basis: regions.clone(), regions })
        }
        "modifyTableStyle" => {
            let id = crate::dialogs::current_table_style(app)?;
            let style = app.session.doc.styles.get(&id)?;
            let (name, based_on) = (style.name.clone(), style.based_on.clone().unwrap_or_default());
            let regions: Box<[TableRegion; 7]> = crate::dialogs::table_regions(app, &id);
            Some(Dialog::TableStyle { id: Some(id), name, based_on, region: 0, basis: regions.clone(), regions })
        }
        _ => None,
    }
}
