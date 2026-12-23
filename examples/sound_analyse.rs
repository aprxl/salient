//! `cargo run --release --example sound_analyse -- [dir ...]` measures every
//! OGG and MP3 in the given directories (assets/sounds by default).

use salient::sound::{analysis, clip};

fn main() {
    let mut dirs: Vec<String> = std::env::args().skip(1).collect();
    if dirs.is_empty() {
        dirs.push(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/sounds").to_string());
    }
    for dir in dirs {
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .expect("no such directory")
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "ogg" || x == "mp3"))
            .collect();
        files.sort();
        for path in files {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let bytes: &'static [u8] = std::fs::read(&path).expect("unreadable").leak();
            match clip::decode(bytes, 600.) {
                Ok(w) => println!("{name:22} {}", analysis::report(&w)),
                Err(e) => println!("{name:22} FAILED: {e}"),
            }
        }
    }
}
