//! Draws the Mermaid diagram on the standard input, or those of the files named:
//! `cargo run -p vortex-mermaid --example draw -- [--ascii] [--width N] [FILE...]`.

use std::io::Read;

use vortex_mermaid::{draw, Charset, Options};

fn main() {
    let mut options = Options {
        width: 100,
        charset: Charset::Boxes,
    };
    let mut files = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--ascii" => options.charset = Charset::Ascii,
            "--width" => options.width = args.next().and_then(|n| n.parse().ok()).unwrap_or(100),
            _ => files.push(arg),
        }
    }
    let show = |source: &str| match draw(source, &options) {
        Ok(drawing) => print!("{}", drawing.to_text()),
        Err(error) => println!("{error}"),
    };
    if files.is_empty() {
        let mut source = String::new();
        std::io::stdin()
            .read_to_string(&mut source)
            .expect("the source");
        show(&source);
    }
    for file in files {
        println!("== {file}");
        show(&std::fs::read_to_string(&file).expect("a file"));
    }
}
