fn main() {
    #[cfg(windows)]
    {
        let target = std::env::var("TARGET").expect("Cargo target");
        if !target.ends_with("-windows-msvc") {
            return;
        }
        println!("cargo:rerun-if-changed=ara.rc");
        println!("cargo:rerun-if-changed=assets/ara.ico");
        let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo output"))
            .join("ara.res");
        let status = find_msvc_tools::find_tool(&target, "rc.exe")
            .expect("Windows SDK resource compiler rc.exe")
            .to_command()
            .arg("/nologo")
            .arg("/fo")
            .arg(&output)
            .arg("ara.rc")
            .status()
            .expect("run rc.exe");
        assert!(status.success(), "compile Ara icon resource: {status}");
        println!("cargo:rustc-link-arg-bin=ara-gui={}", output.display());
    }
}
