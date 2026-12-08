use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = dir.parent().unwrap().to_path_buf();
    let build = root.join("build");
    std::fs::create_dir_all(&build).unwrap();

    let asm = root.join("boot").join("demo.asm");
    let ld = root.join("boot").join("demo.ld");
    let obj = build.join("demo.o");
    let elf = build.join("demo.elf");

    println!("cargo:rerun-if-changed={}", asm.display());
    println!("cargo:rerun-if-changed={}", ld.display());
    println!("cargo:rerun-if-changed={}/linker.ld", dir.display());

    let status = Command::new("nasm")
        .arg("-f")
        .arg("elf64")
        .arg(&asm)
        .arg("-o")
        .arg(&obj)
        .status()
        .expect("nasm not available");
    assert!(status.success(), "demo assembly failed");

    let status = Command::new("ld.lld")
        .arg("-m")
        .arg("elf_x86_64")
        .arg("-pie")
        .arg("--no-dynamic-linker")
        .arg("--image-base=0")
        .arg("-T")
        .arg(&ld)
        .arg("-o")
        .arg(&elf)
        .arg(&obj)
        .status()
        .expect("ld.lld not available");
    assert!(status.success(), "demo link failed");

    let casm = root.join("boot").join("crash.asm");
    let cobj = build.join("crash.o");
    let celf = build.join("crash.elf");
    println!("cargo:rerun-if-changed={}", casm.display());
    let status = Command::new("nasm")
        .arg("-f").arg("elf64").arg(&casm).arg("-o").arg(&cobj)
        .status().expect("nasm not available");
    assert!(status.success(), "crash assembly failed");
    let status = Command::new("ld.lld")
        .arg("-m").arg("elf_x86_64").arg("-pie").arg("--no-dynamic-linker")
        .arg("--image-base=0").arg("-T").arg(&ld)
        .arg("-o").arg(&celf).arg(&cobj)
        .status().expect("ld.lld not available");
    assert!(status.success(), "crash link failed");

    let hasm = root.join("boot").join("hello.asm");
    let hobj = build.join("hello.o");
    let helf = build.join("hello.elf");
    println!("cargo:rerun-if-changed={}", hasm.display());
    let status = Command::new("nasm")
        .arg("-f").arg("elf64").arg(&hasm).arg("-o").arg(&hobj)
        .status().expect("nasm not available");
    assert!(status.success(), "hello assembly failed");
    let status = Command::new("ld.lld")
        .arg("-m").arg("elf_x86_64").arg("-pie").arg("--no-dynamic-linker")
        .arg("--image-base=0").arg("-T").arg(&ld)
        .arg("-o").arg(&helf).arg(&hobj)
        .status().expect("ld.lld not available");
    assert!(status.success(), "hello link failed");

    println!("cargo:rustc-link-arg=-T{}/linker.ld", dir.display());
}
