fn main() {
    // Common Controls 6: rfd's task dialog (custom button labels) only exists there, and dialogs get the modern look.
    // Also on test binaries, which link rfd too and would otherwise fail to start.
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );
    // A second start that only hands its file over never maps OpenGL; glutin loads it by name when the window is made.
    println!("cargo:rustc-link-arg-bins=/DELAYLOAD:opengl32.dll");
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    icon();
    copy_mpv();
}

/// Embeds assets\rustview.ico as icon resource 1: Explorer's icon for the exe and its files (`DefaultIcon` is `"<exe>",0`),
/// the window's and the tray's (src/background.rs, src/tray.rs). Compiled with the SDK's rc.exe, which the
/// vcvars environment puts on PATH; without it the build still works, with Windows' generic icon.
fn icon() {
    println!("cargo:rerun-if-changed=assets/rustview.ico");
    let Some(out) = std::env::var_os("OUT_DIR").map(std::path::PathBuf::from) else { return };
    // Everything next to each other with plain names, so no path with "açık" ever goes through the .rc file.
    let copied = std::fs::copy("assets/rustview.ico", out.join("rustview.ico")).is_ok();
    let written = std::fs::write(out.join("rustview.rc"), "1 ICON \"rustview.ico\"\n").is_ok();
    let compiled = copied
        && written
        && std::process::Command::new("rc.exe")
            .args(["/nologo", "/fo", "rustview.res", "rustview.rc"])
            .current_dir(&out)
            .status()
            .is_ok_and(|s| s.success());
    if compiled {
        println!("cargo:rustc-link-arg-bins={}", out.join("rustview.res").display());
    } else {
        println!("cargo:warning=rc.exe failed or is not on PATH (run from the vcvars environment): rustview.exe gets no icon");
    }
}

/// Puts vendor\libmpv-2.dll next to the exe (target\<profile>\), where the app loads it on first video use.
/// Not in the repository: without it the app still builds and runs, photos only.
fn copy_mpv() {
    println!("cargo:rerun-if-changed=vendor/libmpv-2.dll");
    let src = std::path::Path::new("vendor").join("libmpv-2.dll");
    let modified = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    // OUT_DIR is target\<profile>\build\rustview-<hash>\out.
    let Some(dst) = std::env::var_os("OUT_DIR").and_then(|o| std::path::Path::new(&o).ancestors().nth(3).map(|d| d.join("libmpv-2.dll"))) else { return };
    // Also runs again when the copy was deleted.
    println!("cargo:rerun-if-changed={}", dst.display());
    if let Some(new) = modified(&src)
        && modified(&dst).is_none_or(|old| old < new)
    {
        // Fails only while a running rustview holds the old copy; that one keeps working.
        let _ = std::fs::copy(&src, &dst);
    }
}
