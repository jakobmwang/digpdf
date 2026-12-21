//! digpdf: a PDF written as HTML for an agent to read.
//!
//!     digpdf FILE.pdf > FILE.pdf.html                        the pages
//!     digpdf FILE.pdf 3 > page-3.png                          page 3 as it is shown (image_of)
//!     digpdf FILE.pdf 3 120,40,880,300 > piece.png            the piece of page 3 in a box, as data-bbox gives it
//!     digpdf FILE.pdf 4ab275a3… > image                       the image a data-sha256 names, as a file of its own
use std::io::Write;

/// The output written to stdout, all of it. A write that fails - a full disk, a pipe closed at the other end - ends
/// digpdf with the exit code 1; it is said in a line on stderr, but for the closed pipe, whose reader left.
fn written(bytes: &[u8]) {
    let mut out = std::io::stdout().lock();
    if let Err(e) = out.write_all(bytes).and_then(|_| out.flush()) {
        if e.kind() != std::io::ErrorKind::BrokenPipe {
            eprintln!("digpdf: the output cannot be written: {}", digpdf::file::strerror(&e));
        }
        std::process::exit(1);
    }
}

fn main() {
    // a page whose reading fails is said in one line (page_texts), not with the panic's own report
    std::panic::set_hook(Box::new(|_| {}));
    // a process digpdf started of itself, to draw or to read pages, does that and ends
    digpdf::apart::serve_if_asked();
    // the file's name as the system gives it, whatever its bytes
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let usage = "usage: digpdf FILE.pdf [PAGE [X0,Y0,X1,Y1] | SHA256]";
    if !(2..=4).contains(&args.len()) {
        eprintln!("{usage}");
        std::process::exit(2);
    }
    let path = std::path::Path::new(&args[1]);
    if args.len() == 2 {
        match digpdf::print::document_of(path) {
            Ok(html) => written(html.as_bytes()),
            Err(e) => {
                eprintln!("digpdf: {}", e.0);
                std::process::exit(1);
            }
        }
        return;
    }
    // an image by its name, as data-sha256 gives it
    if let Some(sha) = args[2].to_str().map(str::trim).filter(|a| args.len() == 3 && digpdf::print::is_sha256(a)) {
        match digpdf::print::image_file_of(path, sha) {
            Ok(bytes) => written(&bytes),
            Err(e) => {
                eprintln!("digpdf: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let Some(n) = args[2].to_str().and_then(|a| a.trim().parse::<i64>().ok()) else {
        eprintln!("{usage} - the page is its number, from 1");
        std::process::exit(1);
    };
    let bx = args.get(3).map(|b| b.to_string_lossy().into_owned());
    match digpdf::print::image_of(path, n, bx.as_deref()) {
        Ok(png) => written(&png),
        Err(e) => {
            eprintln!("digpdf: {e}");
            std::process::exit(1);
        }
    }
}
