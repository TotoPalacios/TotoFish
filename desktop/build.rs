fn main() {
    println!("cargo:rerun-if-changed=assets/icons/totofish.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/totofish.ico");
        res.set("ProductName", "TotoFish");
        res.set("FileDescription", "TotoFish Chess Analysis and Training Suite");
        res.compile().expect("failed to compile Windows icon resource");
    }
}
