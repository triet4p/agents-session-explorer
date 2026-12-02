use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=ASE_PAYLOAD_PATH");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let source = match env::var_os("ASE_PAYLOAD_PATH") {
        Some(path) => {
            let path = PathBuf::from(path);
            println!("cargo:rerun-if-changed={}", path.display());
            format!("pub static CLI_PAYLOAD: &[u8] = include_bytes!({:?});\n", path)
        }
        None => "pub static CLI_PAYLOAD: &[u8] = &[];\n".to_owned(),
    };
    fs::write(out.join("payload.rs"), source).expect("write generated payload binding");
}
