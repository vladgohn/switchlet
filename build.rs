fn main() {
    let mut resource = winresource::WindowsResource::new();
    // 1: the program file. 2 and 3: the tray on a dark and on a light taskbar.
    for (id, name) in [("1", "switchlet"), ("2", "tray-white"), ("3", "tray-black")] {
        let file = format!("assets/{name}.ico");
        println!("cargo:rerun-if-changed={file}");
        resource.set_icon_with_id(&file, id);
    }
    resource.compile().expect("program icons");
}
