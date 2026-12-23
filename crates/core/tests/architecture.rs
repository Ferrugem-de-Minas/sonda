//! Dependencies point inward: the domain knows nothing but itself, the
//! application reaches databases and files only through its ports, and the
//! infrastructure doesn't know the service that puts it together.

use std::path::Path;

fn check(dir: &Path, forbidden: &[&str], problems: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            check(&path, forbidden, problems);
            continue;
        }
        // The JDBC bridge is a JAR among the sources.
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        // Tests may use the disk for temporary files.
        let code = text.split("#[cfg(test)]").next().unwrap();
        for (i, line) in code.lines().enumerate() {
            let code = line.split("//").next().unwrap();
            for f in forbidden.iter().filter(|f| code.contains(**f)) {
                problems.push(format!("{}:{}: {f}", path.display(), i + 1));
            }
        }
    }
}

#[test]
fn dependencies_point_inward() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let outer = ["crate::service", "crate::mcp", "crate::Service"];
    let io = [
        "sqlx",
        "reqwest",
        "russh",
        "keyring",
        "calamine",
        "parquet::",
        "rust_xlsxwriter",
        "std::fs",
        "tokio::fs",
        "tokio::net",
        "std::process",
        "tokio::process",
        "dirs::",
    ];
    let mut problems = vec![];
    for layer in ["domain", "application"] {
        check(&src.join(layer), &outer, &mut problems);
        check(&src.join(layer), &io, &mut problems);
        check(&src.join(layer), &["crate::infrastructure"], &mut problems);
    }
    check(
        &src.join("domain"),
        &["crate::application", "tokio::", "futures::"],
        &mut problems,
    );
    check(&src.join("infrastructure"), &outer, &mut problems);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
