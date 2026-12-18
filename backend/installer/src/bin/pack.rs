//! Build-time tool: `myle-pack <staged app folder> <version> <payload file> [--fast]`.
//! The setup embeds the file it writes (see scripts/build-setup.ps1).

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (dir, version, out, fast) = match args.as_slice() {
        [dir, version, out] => (dir, version, out, false),
        [dir, version, out, flag] if flag == "--fast" => (dir, version, out, true),
        _ => {
            eprintln!("usage: myle-pack <staged app folder> <version> <payload file> [--fast]");
            std::process::exit(2);
        }
    };
    let file = std::fs::File::create(out).unwrap_or_else(|e| {
        eprintln!("cannot create {out}: {e}");
        std::process::exit(1);
    });
    let writer = std::io::BufWriter::new(file);
    let dir = std::path::Path::new(dir);
    let packed = if fast {
        myle_setup::payload::pack_with_preset(dir, version, writer, 3)
    } else {
        myle_setup::payload::pack(dir, version, writer)
    };
    match packed {
        Ok(header) => {
            let size = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
            println!(
                "Packed {} files ({} bytes) into {out} ({size} bytes)",
                header.files.len(),
                header.total_size()
            );
        }
        Err(e) => {
            eprintln!("packing failed: {e}");
            std::process::exit(1);
        }
    }
}
