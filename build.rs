use std::{env, path::PathBuf};

fn compile_web_scripts() {
    println!("cargo:rerun-if-changed=web");
    println!("cargo:rerun-if-changed=tsconfig.json");
    println!("cargo:rerun-if-changed=package-lock.json");
    println!("cargo:rerun-if-env-changed=SILUNE_TSC_PATH");
    let compiler = env::var_os("SILUNE_TSC_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("node_modules/typescript/bin/tsc"));
    assert!(
        compiler.is_file(),
        "Install the web build tools with npm ci."
    );
    let result = std::process::Command::new("node")
        .arg(compiler)
        .args(["-p", "tsconfig.json"])
        .status()
        .expect("Node.js is required to compile Silune's TypeScript.");
    assert!(result.success(), "TypeScript compilation failed.");
}

fn main() {
    compile_web_scripts();
    let source = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let resource = source.join("assets/windows/silune.rc");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let output = out_dir.join("silune.res");
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let component = |key| {
        env::var(key)
            .unwrap()
            .parse::<u16>()
            .expect("Windows version components must fit in 16 bits.")
    };
    let major = component("CARGO_PKG_VERSION_MAJOR");
    let minor = component("CARGO_PKG_VERSION_MINOR");
    let patch = component("CARGO_PKG_VERSION_PATCH");
    let manifest_source = source.join("assets/windows/silune.manifest");
    let manifest = out_dir.join("silune.manifest");
    let template =
        std::fs::read_to_string(&manifest_source).expect("Could not read the Windows manifest.");
    std::fs::write(
        &manifest,
        template.replace("@VERSION@", &format!("{major}.{minor}.{patch}.0")),
    )
    .expect("Could not write the Windows manifest.");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
        manifest.display()
    );
    println!("cargo:rerun-if-changed={}", manifest_source.display());
    std::fs::write(
        out_dir.join("silune-version.h"),
        format!("#define SILUNE_VERSION {major},{minor},{patch},0\n#define SILUNE_VERSION_TEXT \"{version}\"\n"),
    )
    .expect("Could not write the Windows version header.");
    let target = env::var("TARGET").unwrap();
    let mut compiler = find_msvc_tools::find(&target, "rc.exe")
        .expect("Install the Windows SDK resource compiler to build Silune.");
    let result = compiler
        .arg("/nologo")
        .arg("/i")
        .arg(&out_dir)
        .arg("/i")
        .arg(source.join("assets/windows"))
        .arg("/fo")
        .arg(&output)
        .arg(&resource)
        .status()
        .expect("Could not start the Windows resource compiler.");
    assert!(
        result.success(),
        "Could not compile Silune's version information."
    );
    println!("cargo:rustc-link-arg-bins={}", output.display());
    println!("cargo:rerun-if-changed={}", resource.display());
    println!("cargo:rerun-if-changed=assets/windows/silune.ico");
    println!("cargo:rerun-if-changed=assets/windows/update.ico");
    println!("cargo:rerun-if-changed=assets/windows/grab.cur");
    println!("cargo:rerun-if-changed=assets/windows/grabbing.cur");
}
