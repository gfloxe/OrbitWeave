//! Icône et description des deux programmes.
fn main() {
    println!("cargo:rerun-if-changed=assets/OrbitWeave.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/OrbitWeave.ico").set("ProductName", "OrbitWeave").set("FileDescription", "OrbitWeave");
    r.compile().expect("ressources Windows");
}
