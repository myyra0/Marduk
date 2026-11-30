use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=catalogue");
    let directory = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("catalogue");
    let mut paths: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    // The historical default is first; everything else sorts by filename.
    paths.sort_by(|a, b| {
        let a = a.file_name().unwrap();
        let b = b.file_name().unwrap();
        (a != "skyrim_se.json", a).cmp(&(b != "skyrim_se.json", b))
    });
    let mut sources = String::from("&[\n");
    for path in paths {
        let filename = path.file_name().unwrap().to_str().unwrap();
        let path = path.to_str().unwrap();
        sources.push_str(&format!("({filename:?}, include_str!({path:?})),\n"));
    }
    sources.push_str("]\n");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("catalogue.rs");
    fs::write(output, sources).unwrap();
}
