fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() && cfg!(feature = "driver") {
        let compiler = "../../scripts/compile_cuda.py";
        let source = "kernels/kinejolt.cu";
        println!("cargo:rerun-if-changed={compiler}");
        println!("cargo:rerun-if-changed={source}");
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
        let success = std::process::Command::new("python")
            .args([compiler, source])
            .arg(out.join("kinejolt.ptx"))
            .status()
            .expect("CUDA カーネルのビルドには Python が必要です。");
        assert!(
            success.success(),
            "CUDA カーネルをコンパイルできませんでした。"
        );
    }
}
