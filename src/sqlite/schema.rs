//! What a table's CREATE TABLE statement says about its columns.

/// Column names from a CREATE TABLE statement.
pub(super) fn column_names(sql: &str) -> Vec<String> {
    let (Some(open), Some(close)) = (sql.find('('), sql.rfind(')')) else {
        return Vec::new();
    };
    if close < open {
        return Vec::new();
    }
    let mut columns = Vec::new();
    let (mut depth, mut start) = (0, open + 1);
    let body = &sql[..close];
    for (i, c) in body.char_indices().skip_while(|&(i, _)| i <= open) {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                columns.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    columns.push(&body[start..]);
    const CONSTRAINTS: [&str; 5] = ["PRIMARY", "UNIQUE", "CHECK", "FOREIGN", "CONSTRAINT"];
    columns
        .iter()
        .filter_map(|def| {
            def.split(|c: char| c.is_whitespace() || c == '(')
                .find(|t| !t.is_empty())
        })
        .map(|name| name.trim_matches(['"', '`', '[', ']', '\'']).to_string())
        .filter(|name| !CONSTRAINTS.iter().any(|k| name.eq_ignore_ascii_case(k)))
        .collect()
}

/// Which column, if any, is an alias for the rowid (`x INTEGER PRIMARY KEY`).
pub(super) fn rowid_alias(sql: &str) -> Option<usize> {
    let names = column_names(sql);
    let upper = sql.to_uppercase();
    names.iter().position(|name| {
        let pattern = format!("{} INTEGER PRIMARY KEY", name.to_uppercase());
        upper.contains(&pattern)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_and_rowid_alias() {
        let sql = "CREATE TABLE Files (fileID TEXT PRIMARY KEY, domain TEXT, flags INTEGER, \
                   file BLOB, UNIQUE(fileID))";
        assert_eq!(column_names(sql), ["fileID", "domain", "flags", "file"]);
        assert_eq!(
            rowid_alias("CREATE TABLE t (z_pk INTEGER PRIMARY KEY, a)"),
            Some(0)
        );
        assert_eq!(rowid_alias(sql), None);
    }
}
