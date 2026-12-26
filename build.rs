fn main() {
    #[cfg(target_os = "windows")]
    embed_windows_resources();
}

#[cfg(target_os = "windows")]
fn embed_windows_resources() {
    use std::env;
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    println!("cargo:rerun-if-changed=assets/opendeepcool.ico");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let rc_path = out_dir.join("opendeepcool.rc");
    let manifest_path = out_dir.join("opendeepcool.exe.manifest");
    let res_path = out_dir.join("opendeepcool.o");

    let manifest_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="0.3.0.0" processorArchitecture="amd64" name="OpenDeepCool" type="win32"/>
  <description>OpenDeepCool — DeepCool Digital &amp; LP-Series Studio</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>
"#;
    fs::write(&manifest_path, manifest_xml).expect("Failed to write manifest");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico_path = manifest_dir
        .join("assets")
        .join("opendeepcool.ico")
        .to_string_lossy()
        .replace('\\', "/");
    let mf_str = manifest_path.to_string_lossy().replace('\\', "/");

    let rc_content = format!("1 ICON \"{ico_path}\"\n1 24 \"{mf_str}\"\n");
    fs::write(&rc_path, rc_content).expect("Failed to write .rc file");

    let status = Command::new("windres")
        .args([
            rc_path.to_str().unwrap(),
            "-O",
            "coff",
            "-o",
            res_path.to_str().unwrap(),
        ])
        .status();

    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg-bin=opendeepcool={}", res_path.display());
        }
        Ok(s) => {
            println!("cargo:warning=windres exited with status {s}; resources not embedded");
        }
        Err(e) => {
            println!("cargo:warning=windres not found ({e}); resources not embedded");
        }
    }
}
