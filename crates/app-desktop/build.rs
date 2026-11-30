//! Embeds the application icon and version info into the Windows executable.
fn main() {
    println!("cargo:rerun-if-changed=../../packaging/icons/git-herder.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../packaging/icons/git-herder.ico");
        res.set("ProductName", "Git Herder");
        res.set("FileDescription", "Native multi-repository Git manager");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the Windows icon: {e}");
        }
    }
}
