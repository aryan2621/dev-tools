use crate::db;
use serde::Serialize;

#[derive(Serialize)]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub subject: String,
    pub text: String,
}

pub fn list() -> Result<Vec<Template>, String> {
    let c = db::conn();
    let mut st = c
        .prepare("SELECT id, name, subject, text FROM templates ORDER BY name COLLATE NOCASE")
        .map_err(|e| e.to_string())?;
    let rows = st
        .query_map([], |r| Ok(Template { id: r.get(0)?, name: r.get(1)?, subject: r.get(2)?, text: r.get(3)? }))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string());
    rows
}

pub fn save(name: String, subject: String, text: String) -> Result<Template, String> {
    let c = db::conn();
    c.execute("INSERT INTO templates (name, subject, text) VALUES (?, ?, ?)", [&name, &subject, &text])
        .map_err(|e| e.to_string())?;
    Ok(Template { id: c.last_insert_rowid(), name, subject, text })
}

pub fn delete(id: i64) -> Result<(), String> {
    db::conn().execute("DELETE FROM templates WHERE id = ?", [id]).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_list_delete() {
        let dir = std::env::temp_dir().join(format!("mailbox-tpl-{}", std::process::id()));
        db::init(&dir).unwrap();
        let t = save("Hi".into(), "S".into(), "body".into()).unwrap();
        assert!(list().unwrap().iter().any(|x| x.id == t.id && x.text == "body"));
        delete(t.id).unwrap();
        assert!(!list().unwrap().iter().any(|x| x.id == t.id));
    }
}
