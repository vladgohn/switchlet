fn main() {
    println!("cargo:rerun-if-changed=assets/switchlet.ico");
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon_with_id("assets/switchlet.ico", "1");
    resource.compile().expect("program icon");
}
