//! The README's Rust is the one `examples/readme.rs` compiles.

fn lines(text: &str) -> Vec<&str> {
    let lines = text.lines().map(str::trim);
    lines.filter(|line| !line.is_empty()).collect()
}

#[test]
fn the_examples_of_the_readme_compile() {
    let compiled = lines(include_str!("../examples/readme.rs"));
    let readme = include_str!("../README.md");
    let blocks: Vec<&str> = readme
        .split("```rust\n")
        .skip(1)
        .map(|rest| rest.split("```").next().unwrap())
        .collect();
    assert_eq!(blocks.len(), 2);
    for block in blocks {
        // The first line of a block may be its `use`, which stands at the top of the file.
        let block = lines(block);
        let (uses, code): (Vec<&str>, Vec<&str>) =
            block.into_iter().partition(|line| line.starts_with("use "));
        assert!(uses.iter().all(|line| compiled.contains(line)), "{uses:?}");
        assert!(
            compiled.windows(code.len()).any(|window| window == code),
            "not in examples/readme.rs: {code:#?}"
        );
    }
}
