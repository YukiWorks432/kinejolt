use pipl::{OutFlags, OutFlags2, PIPLType, Property, Stage};

fn main() {
    let mut flags2 = OutFlags2::FloatColorAware
        | OutFlags2::ParamGroupStartCollapsedFlag
        | OutFlags2::SupportsSmartRender
        | OutFlags2::AutomaticWideTimeInput
        | OutFlags2::SupportsThreadedRendering
        | OutFlags2::SupportsGetFlattenedSequenceData;
    flags2.set(
        OutFlags2::SupportsGpuRenderF32,
        cfg!(all(windows, feature = "cuda")),
    );
    pipl::plugin_build(vec![
        Property::Kind(PIPLType::AEEffect),
        Property::Name("Kinejolt"),
        Property::Category("Kinejolt"),
        #[cfg(target_os = "windows")]
        Property::CodeWin64X86("PluginMain"),
        #[cfg(target_os = "macos")]
        Property::CodeMacARM64("PluginMain"),
        Property::AE_PiPL_Version { major: 2, minor: 0 },
        Property::AE_Effect_Spec_Version {
            major: 13,
            minor: 28,
        },
        Property::AE_Effect_Version {
            version: env!("CARGO_PKG_VERSION_MAJOR").parse().unwrap(),
            subversion: env!("CARGO_PKG_VERSION_MINOR").parse().unwrap(),
            bugversion: env!("CARGO_PKG_VERSION_PATCH").parse().unwrap(),
            stage: Stage::Develop,
            build: 0,
        },
        Property::AE_Effect_Info_Flags(0),
        Property::AE_Effect_Global_OutFlags(
            OutFlags::DeepColorAware
                | OutFlags::NonParamVary
                | OutFlags::CustomUI
                | OutFlags::SendUpdateParamsUI
                | OutFlags::WideTimeInput,
        ),
        Property::AE_Effect_Global_OutFlags_2(flags2),
        Property::AE_Effect_Match_Name("Kinejolt"),
        Property::AE_Reserved_Info(8),
        Property::AE_Effect_Support_URL("https://github.com/YukiWorks432/kinejolt"),
    ]);
    println!("cargo:rustc-check-cfg=cfg(with_premiere)");
    println!("cargo:rustc-cfg=catch_panics");
    if cfg!(all(windows, feature = "cuda")) {
        let compiler = "../../scripts/compile_cuda.py";
        let source = "cuda/kinejolt.cu";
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
