//! Puts the version into the exe's Properties window.
fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    let mut r = winresource::WindowsResource::new();
    r.set("ProductName", "Peel").set("FileDescription", "Peel").set("LegalCopyright", "MIT License");
    r.compile().expect("the Windows SDK's rc.exe");
}
