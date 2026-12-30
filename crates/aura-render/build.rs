use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set by Cargo"));
    println!("cargo:rerun-if-changed=../../shaders/cell_graphics.glsl");
    // The second path holds QUASAR experiment shaders, compiled only so the
    // experiment harness can load them; production paths never use them.
    for (directory, shader) in [
        ("../../shaders", "background.vert"),
        ("../../shaders", "background.frag"),
        ("../../shaders", "text.vert"),
        ("../../shaders", "text.frag"),
        ("../../shaders/experiment", "bg_flat.vert"),
        ("../../shaders/experiment", "bg_flat.frag"),
    ] {
        let source = PathBuf::from(directory).join(shader);
        let target = out.join(format!("{shader}.spv"));
        let status = Command::new("glslc")
            .arg("--target-env=vulkan1.3")
            .arg(&source)
            .arg("-o")
            .arg(&target)
            .status()
            .unwrap_or_else(|error| panic!("cannot run glslc for {}: {error}", source.display()));
        assert!(
            status.success(),
            "glslc failed to compile {}",
            source.display()
        );
        println!("cargo:rerun-if-changed={}", source.display());
    }
}
