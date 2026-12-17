fn main() {
    println!("cargo:rerun-if-changed=PinyinBreak.ico");
    winresource::WindowsResource::new()
        .set_icon("PinyinBreak.ico")
        .set("FileDescription", "学习休息站")
        .compile()
        .unwrap();
}
